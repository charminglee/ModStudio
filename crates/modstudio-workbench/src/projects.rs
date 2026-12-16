//! 工作台 UE 5.6 模组项目：本地绑定兼容读写、素材管理、回收站删除与异步 Cook／容器校验构建。

use std::collections::BTreeSet;
use std::fs;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::{modstudio_data_dir, ntemm_home_dir};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::tools::{repak_executable, retoc_executable};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PROJECT_MANIFEST_NAME: &str = "ntemm-project.json";
const DEFAULT_UE56_DIR: &str = r"E:\NteMod\UE_5.6";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkbenchProject {
    pub directory: PathBuf,
    pub engine: String,
    pub uproject: String,
    pub assets: Vec<String>,
    pub files: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectManifestFile {
    version: u32,
    assets: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LocalBindingFile {
    #[serde(default)]
    engine: String,
    #[serde(default)]
    uproject: String,
}

#[derive(Debug, Deserialize)]
struct BuildVersionJson {
    #[serde(rename = "MajorVersion", default)]
    major_version: u32,
    #[serde(rename = "MinorVersion", default)]
    minor_version: u32,
}

/// 校验工程 Content 相对资产路径，防止目录穿越与非法字符。
pub fn validate_asset_rel_path(asset: &str) -> Result<()> {
    let lower = asset.to_ascii_lowercase();
    if !(lower.ends_with(".uasset") || lower.ends_with(".umap")) {
        bail!("无效的工程资源路径（仅支持 .uasset 与 .umap）：{asset}");
    }
    for part in asset.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with('.')
            || part.ends_with(' ')
            || part.chars().any(|c| {
                matches!(
                    c,
                    '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '+' | ' '
                ) || (c as u32) < 0x20
            })
        {
            bail!("无效的工程资源路径：{asset}");
        }
    }
    Ok(())
}

/// 校验 UE 5.6 引擎目录并返回 `UnrealEditor-Cmd.exe` 路径。
pub fn validate_ue56_editor(engine_dir: &Path) -> Result<PathBuf> {
    let ver_path = engine_dir
        .join("Engine")
        .join("Build")
        .join("Build.version");
    let raw = fs::read_to_string(&ver_path)
        .with_context(|| format!("找不到引擎版本文件：{}", ver_path.display()))?;
    let ver: BuildVersionJson =
        serde_json::from_str(&raw).context("解析引擎 Build.version 失败")?;
    if ver.major_version != 5 || ver.minor_version != 6 {
        bail!(
            "请选择 UE 5.6 安装目录（当前检测为 {}.{}）。",
            ver.major_version,
            ver.minor_version
        );
    }
    let editor = engine_dir
        .join("Engine")
        .join("Binaries")
        .join("Win64")
        .join("UnrealEditor-Cmd.exe");
    if !editor.is_file() {
        bail!("找不到 UnrealEditor-Cmd.exe：{}", editor.display());
    }
    Ok(editor)
}

fn binding_hash_key(directory: &Path) -> String {
    let normalized = directory
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .unwrap_or(&directory.to_string_lossy())
        .to_ascii_lowercase();
    let digest = Sha256::digest(normalized.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

fn new_binding_path(directory: &Path) -> PathBuf {
    modstudio_data_dir()
        .join("workbench-projects")
        .join(format!("{}.json", binding_hash_key(directory)))
}

fn legacy_binding_path(directory: &Path) -> PathBuf {
    ntemm_home_dir()
        .join("electron")
        .join("app")
        .join("workbench-projects")
        .join(format!("{}.json", binding_hash_key(directory)))
}

fn read_local_binding(directory: &Path) -> LocalBindingFile {
    let target = new_binding_path(directory);
    if target.is_file()
        && let Ok(raw) = fs::read_to_string(&target)
        && let Ok(parsed) = serde_json::from_str::<LocalBindingFile>(&raw)
    {
        return parsed;
    }
    // 首次打开旧版项目时只读兼容拷贝旧绑定，绝不修改或删除旧文件。
    let legacy = legacy_binding_path(directory);
    if legacy.is_file()
        && let Ok(raw) = fs::read_to_string(&legacy)
        && let Ok(parsed) = serde_json::from_str::<LocalBindingFile>(&raw)
    {
        let _ = write_json_atomically(&target, &parsed);
        return parsed;
    }
    LocalBindingFile::default()
}

fn retry_project_io<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut delays = [40, 120, 240].into_iter();
    loop {
        match op() {
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                ) || matches!(error.raw_os_error(), Some(32 | 33)) =>
            {
                let Some(delay) = delays.next() else {
                    return Err(error);
                };
                AppLogger::global().warning("项目文件暂时被占用，正在重试。");
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
}

fn write_json_atomically<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    write_atomically(path, &serde_json::to_vec_pretty(data)?)
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path.parent().context("项目文件路径无效。")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    let tmp = file.into_temp_path();
    retry_project_io(|| fs::rename(&tmp, path))
        .with_context(|| format!("保存项目文件失败：{}", path.display()))
}

fn refresh_files(project: &mut WorkbenchProject) -> Result<()> {
    let files_dir = project.directory.join("Files");
    fs::create_dir_all(&files_dir)?;
    let mut names = Vec::new();
    for entry in fs::read_dir(&files_dir)? {
        let entry = entry?;
        if entry.path().is_file() {
            names.push(entry.file_name().to_string_lossy().to_string());
        }
    }
    names.sort();
    project.files = names;
    Ok(())
}

/// 在空目录中新建工作台模组项目。
pub fn create_project(directory: &Path) -> Result<WorkbenchProject> {
    fs::create_dir_all(directory)?;
    if fs::read_dir(directory)?.next().is_some() {
        bail!("新项目需要一个空目录。");
    }
    let engine = if Path::new(DEFAULT_UE56_DIR)
        .join("Engine")
        .join("Build")
        .join("Build.version")
        .is_file()
    {
        DEFAULT_UE56_DIR.to_string()
    } else {
        String::new()
    };
    let mut project = WorkbenchProject {
        directory: directory.to_path_buf(),
        engine,
        uproject: String::new(),
        assets: Vec::new(),
        files: Vec::new(),
    };
    refresh_files(&mut project)?;
    if let Err(error) = save_project(&project) {
        let _ = fs::remove_dir(directory.join("Files"));
        return Err(error);
    }
    AppLogger::global().info(format!("已新建工作台模组项目：{}", directory.display()));
    Ok(project)
}

/// 打开已有工作台模组项目（兼容读取旧 Electron 本地绑定）。
pub fn open_project(directory: &Path) -> Result<WorkbenchProject> {
    let manifest_path = directory.join(PROJECT_MANIFEST_NAME);
    let raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("找不到模组项目清单：{}", manifest_path.display()))?;
    let manifest: ProjectManifestFile =
        serde_json::from_str(&raw).context("模组项目清单格式错误")?;
    if manifest.version != 1 {
        bail!("不支持的项目清单版本：{}", manifest.version);
    }
    let mut uniq = BTreeSet::new();
    for asset in &manifest.assets {
        validate_asset_rel_path(asset)?;
        if !uniq.insert(asset) {
            bail!("模组项目清单中存在重复资源：{asset}");
        }
    }
    let binding = read_local_binding(directory);
    let mut project = WorkbenchProject {
        directory: directory.to_path_buf(),
        engine: binding.engine,
        uproject: binding.uproject,
        assets: manifest.assets,
        files: Vec::new(),
    };
    refresh_files(&mut project)?;
    AppLogger::global().info(format!("已打开工作台模组项目：{}", directory.display()));
    Ok(project)
}

pub fn save_project(project: &WorkbenchProject) -> Result<()> {
    let manifest_path = project.directory.join(PROJECT_MANIFEST_NAME);
    let previous = match retry_project_io(|| fs::read(&manifest_path)) {
        Ok(bytes) => Some(bytes),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    save_manifest(&project.directory, &project.assets)?;
    if let Err(error) = save_binding(project) {
        let restored = match previous {
            Some(bytes) => write_atomically(&manifest_path, &bytes),
            None => {
                retry_project_io(|| fs::remove_file(&manifest_path)).map_err(anyhow::Error::from)
            }
        };
        if let Err(rollback) = restored {
            bail!("{error:#}。撤回项目清单失败：{rollback}");
        }
        return Err(error);
    }
    Ok(())
}

fn save_manifest(directory: &Path, assets: &[String]) -> Result<()> {
    write_json_atomically(
        &directory.join(PROJECT_MANIFEST_NAME),
        &ProjectManifestFile {
            version: 1,
            assets: assets.to_vec(),
        },
    )
}

fn save_binding(project: &WorkbenchProject) -> Result<()> {
    let binding = LocalBindingFile {
        engine: project.engine.clone(),
        uproject: project.uproject.clone(),
    };
    write_json_atomically(&new_binding_path(&project.directory), &binding)
}

pub fn bind_engine(project: &mut WorkbenchProject, engine_dir: &Path) -> Result<()> {
    validate_ue56_editor(engine_dir)?;
    let before = std::mem::replace(&mut project.engine, engine_dir.display().to_string());
    if let Err(error) = save_binding(project) {
        project.engine = before;
        return Err(error);
    }
    Ok(())
}

pub fn bind_uproject(project: &mut WorkbenchProject, uproject_path: &Path) -> Result<()> {
    if !uproject_path.is_file() {
        bail!("找不到虚幻工程文件：{}", uproject_path.display());
    }
    let next = uproject_path.display().to_string();
    if project.uproject == next {
        return Ok(());
    }
    if !project.uproject.is_empty() && !project.assets.is_empty() {
        bail!("请先从打包清单中移除旧工程的资源。");
    }
    let before = std::mem::replace(&mut project.uproject, next);
    if let Err(error) = save_binding(project) {
        project.uproject = before;
        return Err(error);
    }
    Ok(())
}

pub fn add_project_assets(project: &mut WorkbenchProject, files: &[PathBuf]) -> Result<()> {
    if project.uproject.trim().is_empty() {
        bail!("请先绑定虚幻工程。");
    }
    let uproj = Path::new(&project.uproject);
    let content_dir = fs::canonicalize(
        uproj
            .parent()
            .ok_or_else(|| anyhow::anyhow!("虚幻工程路径无效"))?
            .join("Content"),
    )
    .context("找不到工程 Content 目录")?;

    let mut set: BTreeSet<String> = project.assets.iter().cloned().collect();
    for file in files {
        let real = fs::canonicalize(file)
            .with_context(|| format!("找不到所选资源：{}", file.display()))?;
        let rel = real.strip_prefix(&content_dir).map_err(|_| {
            anyhow::anyhow!("所选资源不在当前工程 Content 目录内：{}", file.display())
        })?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        validate_asset_rel_path(&rel_str)?;
        set.insert(rel_str);
    }
    let next: Vec<_> = set.into_iter().collect();
    save_manifest(&project.directory, &next)?;
    project.assets = next;
    Ok(())
}

pub fn remove_project_asset(project: &mut WorkbenchProject, asset: &str) -> Result<()> {
    let mut next = project.assets.clone();
    next.retain(|a| a != asset);
    save_manifest(&project.directory, &next)?;
    project.assets = next;
    Ok(())
}

/// 在同卷暂存完整批次。发布时不覆盖同名文件，失败只撤回本次新建的条目。
pub fn import_project_files(project: &mut WorkbenchProject, files: &[PathBuf]) -> Result<()> {
    let folder = project.directory.join("Files");
    fs::create_dir_all(&folder)?;
    let stage = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(&folder)?;
    let mut items = Vec::with_capacity(files.len());
    for src in files {
        let name = src.file_name().context("素材文件名无效。")?;
        let dst = folder.join(name);
        if dst.try_exists()? {
            bail!("Files 目录中已存在同名文件：{}", name.to_string_lossy());
        }
        let mut file = tempfile::NamedTempFile::new_in(stage.path())?;
        let mut source = retry_project_io(|| fs::File::open(src))
            .with_context(|| format!("打开素材失败：{}", src.display()))?;
        std::io::copy(&mut source, &mut file)
            .with_context(|| format!("复制素材失败：{}", src.display()))?;
        file.as_file().sync_all()?;
        items.push((file.into_temp_path(), dst));
    }
    let mut published = Vec::new();
    let result = (|| -> Result<()> {
        for (tmp, dst) in items {
            tmp.persist_noclobber(&dst)
                .with_context(|| format!("写入素材失败，请检查是否重名：{}", dst.display()))?;
            published.push(dst);
        }
        refresh_files(project)
    })();
    if let Err(error) = result {
        let mut failed = Vec::new();
        for path in published.into_iter().rev() {
            if let Err(cleanup) = retry_project_io(|| fs::remove_file(&path))
                && cleanup.kind() != std::io::ErrorKind::NotFound
            {
                failed.push(format!("{}（{cleanup}）", path.display()));
            }
        }
        if !failed.is_empty() {
            bail!("{error:#}。以下文件回滚失败：{}", failed.join("、"));
        }
        return Err(error);
    }
    Ok(())
}

/// 使用 Win32 Shell `FO_DELETE` ＋ `FOF_ALLOWUNDO` 将项目素材文件安全移入系统回收站。
pub fn trash_project_file(project: &mut WorkbenchProject, file_name: &str) -> Result<()> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        bail!("素材文件名无效。");
    }
    let path = project.directory.join("Files").join(file_name);
    if !path.is_file() {
        bail!("素材文件不存在：{file_name}");
    }
    move_to_recycle_bin(&path)?;
    refresh_files(project)
}

fn move_to_recycle_bin(path: &Path) -> Result<()> {
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    use windows::core::PCWSTR;

    // SHFileOperationW 要求以双 NUL 结尾的 UTF-16 路径。
    let mut wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain([0u16, 0u16])
        .collect();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_mut_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted.as_bool() {
        bail!("移动文件到回收站已取消。");
    }
    if code != 0 {
        bail!("移动文件到回收站失败（Win32 错误码 {code}）。");
    }
    Ok(())
}

/// 执行完整 UE 5.6 烘焙（Cook）→ `retoc to-zen` → `repak list` → `retoc verify` 与条目逐一对账。
pub fn build_project<F>(project: &WorkbenchProject, mut report: F) -> Result<PathBuf>
where
    F: FnMut(&str),
{
    if project.engine.trim().is_empty()
        || project.uproject.trim().is_empty()
        || project.assets.is_empty()
    {
        bail!("请先绑定 UE 5.6 引擎与虚幻工程，并至少添加一个待打包资源。");
    }

    let editor = validate_ue56_editor(Path::new(&project.engine))?;
    let uproj = Path::new(&project.uproject);
    if !uproj.is_file() {
        bail!("找不到虚幻工程：{}", uproj.display());
    }
    let project_name = uproj
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .ok_or_else(|| anyhow::anyhow!("无法解析虚幻工程名称"))?;
    let content_dir = fs::canonicalize(
        uproj
            .parent()
            .ok_or_else(|| anyhow::anyhow!("虚幻工程路径无效"))?
            .join("Content"),
    )
    .context("找不到工程 Content 目录")?;

    for asset in &project.assets {
        validate_asset_rel_path(asset)?;
        if !content_dir.join(asset).is_file() {
            bail!("找不到待烘焙资源：{asset}");
        }
    }

    let retoc = retoc_executable()?;
    let repak = repak_executable()?;

    let work = tempfile::Builder::new()
        .prefix(".cook-")
        .tempdir_in(&project.directory)
        .context("创建烘焙临时目录失败")?;
    let work_path = work.path().to_path_buf();
    let log_file = work_path.join("Cook.log");
    let pkg_list = work_path.join("Packages.txt");

    let pkg_args: Vec<String> = project
        .assets
        .iter()
        .map(|a| {
            let no_ext = a.rsplit_once('.').map(|(s, _)| s).unwrap_or(a);
            format!("-PACKAGE=/Game/{no_ext}")
        })
        .collect();
    fs::write(&pkg_list, pkg_args.join(" "))?;

    report(&format!("正在烘焙 {} 个虚幻资源……", project.assets.len()));
    let cook_out = Command::new(&editor)
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            project.uproject.as_str(),
            "-run=Cook",
            "-TargetPlatform=Windows",
            "-CookSinglePackageNoRefs",
            "-SkipZenStore",
            "-unattended",
            "-nop4",
            "-nosplash",
            "-nullrhi",
            "-UTF8Output",
            &format!("-AbsLog={}", log_file.display()),
            "-ini:Game:[/Script/UnrealEd.ProjectPackagingSettings]:bShareMaterialShaderCode=False",
            &format!(
                "-OutputDir={}",
                work_path.join("Cooked").join("[Platform]").display()
            ),
            &format!("-CmdLineFile={}", pkg_list.display()),
        ])
        .output()
        .context("启动 UnrealEditor-Cmd.exe 失败")?;

    if !cook_out.status.success() {
        let kept = work.keep();
        bail!(
            "UE 5.6 资源烘焙失败（退出码 {:?}），构建日志与现场已保留：{}",
            cook_out.status.code(),
            kept.display()
        );
    }

    let cooked_root = work_path
        .join("Cooked")
        .join("Windows")
        .join(&project_name)
        .join("Content");
    let input_dir = work_path.join("Input");
    let mut expected: BTreeSet<String> = BTreeSet::new();

    for asset in &project.assets {
        let rel_dir = asset.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let file_name = asset.rsplit_once('/').map(|(_, f)| f).unwrap_or(asset);
        let (base, ext_raw) = file_name.rsplit_once('.').unwrap_or((file_name, ""));
        let ext_dot = format!(".{ext_raw}");
        let cooked_dir = if rel_dir.is_empty() {
            cooked_root.clone()
        } else {
            cooked_root.join(rel_dir)
        };
        let parts: Vec<String> = fs::read_dir(&cooked_dir)
            .with_context(|| format!("找不到烘焙输出目录：{}", cooked_dir.display()))?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(&format!("{base}.")))
            .collect();

        if !parts.iter().any(|p| p == &format!("{base}.uexp"))
            || !parts.iter().any(|p| p == file_name)
        {
            bail!("烘焙产物不完整：{asset}");
        }
        for part in parts {
            let suffix = &part[base.len()..];
            if !(suffix == ext_dot || matches!(suffix, ".uexp" | ".ubulk" | ".uptnl" | ".m.ubulk"))
            {
                bail!("不支持的烘焙伴随文件：{part}");
            }
            let rel_out = if rel_dir.is_empty() {
                format!("HT/Content/{part}")
            } else {
                format!("HT/Content/{rel_dir}/{part}")
            };
            let dst = input_dir.join(&rel_out);
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(cooked_dir.join(&part), &dst)?;
            if !part.ends_with(".uexp") {
                expected.insert(rel_out);
            }
        }
    }

    report("正在生成并校验 UE5.6 IO Store 容器……");
    let result_dir = work_path.join("Result");
    fs::create_dir_all(&result_dir)?;
    let folder_stem = project
        .directory
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Mod".to_string());
    let stem = result_dir.join(format!("{folder_stem}_P"));
    let utoc = PathBuf::from(format!("{}.utoc", stem.display()));
    let pak = PathBuf::from(format!("{}.pak", stem.display()));
    let ucas = PathBuf::from(format!("{}.ucas", stem.display()));

    let zen = Command::new(&retoc)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["to-zen", "--version", "UE5_6"])
        .arg(&input_dir)
        .arg(&utoc)
        .output()
        .context("启动 retoc 转换失败")?;
    if !zen.status.success() {
        bail!("retoc 容器打包失败（退出码 {:?}）。", zen.status.code());
    }

    for f in [&pak, &ucas, &utoc] {
        let len = fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        if len == 0 {
            bail!("生成的容器文件为空：{}", f.display());
        }
    }

    let pak_list = Command::new(&repak)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["list"])
        .arg(&pak)
        .output()
        .context("执行 repak 校验失败")?;
    if !pak_list.status.success() {
        bail!(
            "repak 无法校验辅助 pak（退出码 {:?}）。",
            pak_list.status.code()
        );
    }
    if !String::from_utf8_lossy(&pak_list.stdout).trim().is_empty() {
        bail!("辅助 pak 中含有意外文件。");
    }

    let verify = Command::new(&retoc)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["verify"])
        .arg(&utoc)
        .output()
        .context("执行 retoc verify 失败")?;
    if !verify.status.success() {
        bail!("retoc 容器完整性校验失败。");
    }

    let list_out = Command::new(&retoc)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["list", "--path"])
        .arg(&utoc)
        .output()
        .context("读取 retoc 容器清单失败")?;
    if !list_out.status.success() {
        bail!(
            "retoc 无法读取容器清单（退出码 {:?}）。",
            list_out.status.code()
        );
    }
    for line in String::from_utf8_lossy(&list_out.stdout).lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.contains("ContainerHeader") {
            continue;
        }
        let Some((_, entry_rel)) = trimmed.split_once("../../../") else {
            bail!("容器包含清单外条目：{trimmed}");
        };
        if !expected.remove(entry_rel) {
            bail!("容器包含清单外条目：{entry_rel}");
        }
    }
    if !expected.is_empty() {
        let missing: Vec<String> = expected.into_iter().collect();
        bail!("容器缺少预期条目：{}", missing.join("、"));
    }

    let builds_dir = project.directory.join("Builds");
    fs::create_dir_all(&builds_dir)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let short_id = &Uuid::new_v4().simple().to_string()[..8];
    let final_dir = builds_dir.join(format!("{ts}-{short_id}"));
    fs::rename(&result_dir, &final_dir).context("发布最终构建产物目录失败")?;

    AppLogger::global().info(format!("模组已烘焙并完成容器校验：{}", final_dir.display()));
    Ok(final_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_asset_relative_paths_strictly() {
        assert!(validate_asset_rel_path("Characters/Hero/SK_Hero.uasset").is_ok());
        assert!(validate_asset_rel_path("Maps/Test.umap").is_ok());
        assert!(validate_asset_rel_path("../escape.uasset").is_err());
        assert!(validate_asset_rel_path("bad space.uasset").is_err());
        assert!(validate_asset_rel_path("readme.txt").is_err());
    }

    #[test]
    fn creates_and_reopens_project_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("MyModProject");
        let created = create_project(&dir).unwrap();
        assert!(dir.join(PROJECT_MANIFEST_NAME).is_file());
        assert!(dir.join("Files").is_dir());

        let reopened = open_project(&dir).unwrap();
        assert_eq!(reopened.directory, created.directory);
        assert!(reopened.assets.is_empty());
    }
    #[test]
    fn importing_files_preserves_existing_data_and_rolls_back_publish_conflicts() {
        let tmp = tempfile::tempdir().unwrap();
        let mut project = create_project(&tmp.path().join("Project")).unwrap();
        let src = tmp.path().join("a.txt");
        fs::write(&src, "原文").unwrap();
        let next = tmp.path().join("b.txt");
        fs::write(&next, "新增").unwrap();
        import_project_files(&mut project, std::slice::from_ref(&src)).unwrap();
        fs::write(&src, "替换").unwrap();
        for bad in [src.clone(), next.clone(), tmp.path().join("missing.txt")] {
            assert!(import_project_files(&mut project, &[next.clone(), bad]).is_err());
            assert_eq!(project.files, ["a.txt"]);
            let folder = project.directory.join("Files");
            assert_eq!(fs::read_to_string(folder.join("a.txt")).unwrap(), "原文");
            assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
        }
        import_project_files(&mut project, &[next]).unwrap();
        assert_eq!(
            open_project(&project.directory).unwrap().files,
            ["a.txt", "b.txt"]
        );
    }

    #[test]
    fn sharing_violation_retries_are_bounded() {
        let mut attempts = 0;
        let file = retry_project_io(|| {
            attempts += 1;
            if attempts > 1 {
                Ok("已读取")
            } else {
                Err(std::io::Error::from_raw_os_error(32))
            }
        })
        .unwrap();
        assert_eq!(file, "已读取");
        assert_eq!(attempts, 2);
        let err =
            retry_project_io(|| Err::<(), _>(std::io::Error::from_raw_os_error(33))).unwrap_err();
        assert_eq!(err.raw_os_error(), Some(33));
    }
    #[test]
    fn failed_binding_restores_manifest_without_reformatting_it() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let temp = tempfile::tempdir().unwrap();
        let mut project = create_project(&temp.path().join("Mod")).unwrap();
        let manifest = project.directory.join(PROJECT_MANIFEST_NAME);
        let original = r#"{"version":1,"assets":[]}"#;
        fs::write(&manifest, original).unwrap();
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(new_binding_path(&project.directory))
            .unwrap();
        project.assets.push("Game/Test.uasset".into());
        assert!(save_project(&project).is_err());
        assert_eq!(fs::read_to_string(&manifest).unwrap(), original);
        drop(locked);
        save_project(&project).unwrap();
        assert_eq!(
            open_project(&project.directory).unwrap().assets,
            project.assets
        );
    }
}
