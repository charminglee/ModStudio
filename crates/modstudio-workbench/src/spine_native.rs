//! UE 5.6 Spine 二进制资产读写、游戏内 Spine 提取与基于 IceBone 的 2D 骨骼实时姿态求解。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use serde::Deserialize;

use crate::assets::decode_game_texture;
use crate::ice_bone::IceBone;
use crate::retry_workbench_io;
use crate::tools::retoc_executable;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UE_PACKAGE_MAGIC: u32 = 0x9e2a_83c1;

#[derive(Debug, Clone)]
pub struct SpineFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// 解包后的 UE 5.6 原生 SpineSkeletonDataAsset 句柄（支持替换内部 `.skel` 字节并重算头部偏移写回）。
pub struct NativeSpineAsset {
    header_name: String,
    header_bytes: Vec<u8>,
    body_name: String,
    body_bytes: Vec<u8>,
    size_field: usize,
    bulk_field: usize,
    skel_len: usize,
    pub skeleton_bytes: Vec<u8>,
}

fn read_u16_le(buf: &[u8], off: usize) -> Result<u16> {
    let slice = buf
        .get(off..off + 2)
        .ok_or_else(|| anyhow::anyhow!("二进制长度不足"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Result<u32> {
    let slice = buf
        .get(off..off + 4)
        .ok_or_else(|| anyhow::anyhow!("二进制长度不足"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_le(buf: &[u8], off: usize) -> Result<i32> {
    Ok(read_u32_le(buf, off)? as i32)
}

fn read_i64_le(buf: &[u8], off: usize) -> Result<i64> {
    let slice = buf
        .get(off..off + 8)
        .ok_or_else(|| anyhow::anyhow!("二进制长度不足"))?;
    Ok(i64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn write_u32_le(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

fn write_i64_le(buf: &mut [u8], off: usize, val: i64) {
    buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
}

/// 解析 UE 5.6 原生 `SpineSkeletonDataAsset` `.uasset` ＋ `.uexp` 文件对。
pub fn unpack_native_skeleton(header: &SpineFile, body: &SpineFile) -> Result<NativeSpineAsset> {
    let h = &header.bytes;
    let b = &body.bytes;
    if h.len() < 64
        || b.len() < 12
        || read_u32_le(h, 0)? != UE_PACKAGE_MAGIC
        || read_i32_le(h, 4)? != -9
        || read_u32_le(h, 44)? as usize != h.len()
        || !h
            .windows(b"SpineSkeletonDataAsset\0".len())
            .any(|w| w == b"SpineSkeletonDataAsset\0")
        || read_u32_le(b, b.len() - 4)? != UE_PACKAGE_MAGIC
    {
        bail!("需要 UE 5.6 的 SpineSkeletonDataAsset 文件对。");
    }

    let path_len = read_i32_le(h, 52)?;
    let path_bytes = if path_len < 0 {
        (-2 * path_len) as usize
    } else {
        path_len as usize
    };
    let fields = 56 + path_bytes;
    let exports = read_i32_le(h, fields + 32)? as usize;
    let size_field = exports + 28;
    let bulk_field = fields + 144;
    let serial_size = (b.len() - 4) as i64;

    if read_i32_le(h, fields + 28)? != 1
        || read_i64_le(h, size_field)? != serial_size
        || read_i64_le(h, size_field + 8)? != h.len() as i64
        || read_i64_le(h, bulk_field)? != h.len() as i64 + serial_size
        || read_u16_le(b, 0)? != 0x0507
    {
        bail!("该骨架资源的 UE 导出布局尚未支持。");
    }

    let skel_len = read_u32_le(b, 2)? as usize;
    if skel_len + 6 > b.len() - 4 {
        bail!("骨架数据长度超出导出范围。");
    }
    let skeleton_bytes = b[6..6 + skel_len].to_vec();

    Ok(NativeSpineAsset {
        header_name: header.name.clone(),
        header_bytes: h.clone(),
        body_name: body.name.clone(),
        body_bytes: b.clone(),
        size_field,
        bulk_field,
        skel_len,
        skeleton_bytes,
    })
}

impl NativeSpineAsset {
    /// 将新骨架二进制写回并同步更新 `.uasset` 头部的 `SerialSize` 与 `BulkDataStartOffset`。
    pub fn write_skeleton(&self, next_skel: &[u8]) -> [SpineFile; 2] {
        let mut next_body =
            Vec::with_capacity(self.body_bytes.len() - self.skel_len + next_skel.len());
        next_body.extend_from_slice(&self.body_bytes[..6]);
        write_u32_le(&mut next_body, 2, next_skel.len() as u32);
        next_body.extend_from_slice(next_skel);
        next_body.extend_from_slice(&self.body_bytes[6 + self.skel_len..]);

        let mut next_header = self.header_bytes.clone();
        let next_header_len = next_header.len() as i64;
        let next_serial = (next_body.len() - 4) as i64;
        write_i64_le(&mut next_header, self.size_field, next_serial);
        write_i64_le(
            &mut next_header,
            self.bulk_field,
            next_header_len + next_serial,
        );

        [
            SpineFile {
                name: self.header_name.clone(),
                bytes: next_header,
            },
            SpineFile {
                name: self.body_name.clone(),
                bytes: next_body,
            },
        ]
    }
}

/// 从 UE 5.6 `SpineAtlasAsset` `.uexp` 字节中提取 UTF-8 图集文本。
pub fn unpack_native_atlas(body: &[u8]) -> Result<String> {
    if body.len() < 14
        || read_u16_le(body, 0)? != 0x0700
        || read_u32_le(body, body.len() - 4)? != UE_PACKAGE_MAGIC
    {
        bail!("原生 Spine 图集的导出布局无效。");
    }
    let page_count = read_u32_le(body, 2)? as usize;
    let field = 6 + 4 * page_count;
    if field + 4 > body.len() - 4 {
        bail!("原生 Spine 图集长度字段越界。");
    }
    let length = read_i32_le(body, field)?;
    if length < 2 {
        bail!("原生 Spine 图集文本为空。");
    }
    let start = field + 4;
    let end = start + length as usize;
    if end > body.len() - 4 || body[end - 1] != 0 {
        bail!("原生 Spine 图集文本结尾无效。");
    }
    String::from_utf8(body[start..end - 1].to_vec()).context("解码图集 UTF-8 文本失败")
}

fn parse_atlas_texture_packages(
    project: &str,
    header: &[u8],
    body: &[u8],
) -> Result<Vec<Option<String>>> {
    let path_len = read_i32_le(header, 52)?;
    let fields = 56
        + if path_len < 0 {
            (-2 * path_len) as usize
        } else {
            path_len as usize
        };
    let name_count = read_u32_le(header, fields + 4)? as usize;
    let mut cursor = read_u32_le(header, fields + 8)? as usize;
    let mut names = Vec::with_capacity(name_count);
    for _ in 0..name_count {
        let len = read_i32_le(header, cursor)?;
        if len == 0 {
            bail!("图集名称表无效。");
        }
        let is_utf16 = len < 0;
        let byte_len = if is_utf16 {
            (-2 * len) as usize
        } else {
            len as usize
        };
        let end = cursor + 4 + byte_len;
        if end + 4 > header.len() {
            bail!("图集名称表越界。");
        }
        let s = if is_utf16 {
            let u16s: Vec<u16> = header[cursor + 4..end - 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&u16s)
        } else {
            String::from_utf8_lossy(&header[cursor + 4..end - 1]).into_owned()
        };
        names.push(s);
        cursor = end + 4;
    }

    let name_at = |offset: usize| -> Result<String> {
        let idx = read_u32_le(header, offset)? as usize;
        let num = read_u32_le(header, offset + 4)?;
        let base = names
            .get(idx)
            .ok_or_else(|| anyhow::anyhow!("图集名称索引无效"))?;
        Ok(if num > 0 {
            format!("{base}_{}", num - 1)
        } else {
            base.clone()
        })
    };

    let import_count = read_u32_le(header, fields + 36)? as i32;
    let imports_off = read_u32_le(header, fields + 40)? as usize;
    let import_at = |index: i32| -> Result<usize> {
        if index >= 0 || -index > import_count {
            bail!("图集纹理导入索引无效。");
        }
        Ok(imports_off + ((-index - 1) as usize) * 32)
    };

    let page_count = read_u32_le(body, 2)? as usize;
    let mut paths = Vec::with_capacity(page_count);
    for i in 0..page_count {
        let reference = read_i32_le(body, 6 + i * 4)?;
        if reference == 0 {
            paths.push(None);
            continue;
        }
        let tex_imp = import_at(reference)?;
        if name_at(tex_imp + 8)? != "Texture2D" {
            bail!("图集引用的对象类型不是 Texture2D。");
        }
        let outer = import_at(read_i32_le(header, tex_imp + 16)?)?;
        let pkg = name_at(outer + 20)?;
        if let Some(rest) = pkg.strip_prefix("/Game/") {
            paths.push(Some(format!("{project}/Content/{rest}.uasset")));
        } else {
            paths.push(None);
        }
    }
    Ok(paths)
}

/// 从游戏容器中直接提取完整 Spine 资产包（骨架 `.uasset`/`.uexp`、`.atlas` 与 PNG 贴图页）。
pub fn load_game_spine(config: &AppConfigData, skeleton_name: &str) -> Result<Vec<SpineFile>> {
    let trimmed = skeleton_name.trim();
    if trimmed.is_empty()
        || !trimmed.ends_with("_Data")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        bail!("请输入完整骨架资源名，例如 SP_YEMJX_Data。");
    }
    let key = config.workbench_aes_key.trim();
    let hex_part = key
        .strip_prefix("0x")
        .or_else(|| key.strip_prefix("0X"))
        .unwrap_or(key);
    if hex_part.len() != 64 || !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("请在工作台设置中填写有效的 64 位十六进制游戏 AES 密钥。");
    }

    let paks = crate::assets::game_paks_dir(config);
    let content_dir = paks.parent().context("未配置游戏资源目录")?;
    let base = paks
        .file_name()
        .and_then(|name| name.to_str())
        .context("游戏资源目录无效")?;
    if !content_dir.is_dir() {
        bail!("找不到游戏 Content 目录：{}", content_dir.display());
    }

    let temp = tempfile::Builder::new()
        .prefix(".ntemm-spine-")
        .tempdir_in(content_dir)
        .context("创建临时 Spine 提取目录失败")?;
    let staging = temp.path().join("containers");
    let output = temp.path().join("legacy");
    fs::create_dir_all(&staging)?;
    fs::create_dir_all(&output)?;

    // 按基础包 → 热更新包顺序硬链接聚合容器。
    let mut sources: HashMap<String, PathBuf> = HashMap::new();
    for group in [base, "PatchPaks", "TagPatchPaks"] {
        let dir = content_dir.join(group);
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&dir)?.flatten() {
            let p = entry.path();
            if p.is_file() {
                let name = entry.file_name().to_string_lossy().to_string();
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(".utoc") || lower.ends_with(".ucas") {
                    sources.insert(lower, p);
                }
            }
        }
    }
    if !sources.contains_key("global.utoc") || !sources.contains_key("global.ucas") {
        bail!("未找到完整的游戏 global 容器。");
    }
    for src in sources.values() {
        if let Some(name) = src.file_name() {
            let dst = staging.join(name);
            let _ = fs::hard_link(src, &dst).or_else(|_| fs::copy(src, &dst).map(|_| ()));
        }
    }

    let retoc = retoc_executable()?;
    let run_retoc = |filter: &str| -> Result<()> {
        let status = Command::new(&retoc)
            .creation_flags(CREATE_NO_WINDOW)
            .current_dir(retoc.parent().unwrap_or(Path::new(".")))
            .args([
                "-a",
                key,
                "to-legacy",
                "--version",
                &config.game.engine,
                "--no-shaders",
                "--no-script-objects",
                "--filter",
                filter,
            ])
            .arg(&staging)
            .arg(&output)
            .status()
            .context("无法启动内置 retoc，请检查 libs/retoc 目录")?;
        if !status.success() {
            bail!(
                "retoc 读取游戏资源失败（退出码 {:?}），请检查工作台 AES 密钥及游戏容器。",
                status.code()
            );
        }
        Ok(())
    };

    run_retoc(&format!("/{trimmed}.uasset"))?;
    let mut matched_dirs = Vec::new();
    let mut stack = vec![output.clone()];
    while let Some(cur) = stack.pop() {
        for entry in fs::read_dir(&cur)?.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().and_then(|n| n.to_str()) == Some(&format!("{trimmed}.uasset")) {
                matched_dirs.push(cur.clone());
            }
        }
    }
    if matched_dirs.is_empty() {
        bail!("未找到骨架「{trimmed}」，请核对资源名的大小写。");
    }
    if matched_dirs.len() > 1 {
        bail!("多个目录含有同名骨架「{trimmed}」。");
    }

    let asset_dir = &matched_dirs[0];
    let folder = asset_dir
        .strip_prefix(&output)
        .unwrap_or(asset_dir)
        .to_string_lossy()
        .replace('\\', "/");
    let atlas_name = trimmed.strip_suffix("_Data").unwrap_or(trimmed);
    run_retoc(&format!("/{folder}/{atlas_name}.uasset"))?;

    let header = fs::read(asset_dir.join(format!("{trimmed}.uasset")))?;
    let body = fs::read(asset_dir.join(format!("{trimmed}.uexp")))?;
    let atlas_header = fs::read(asset_dir.join(format!("{atlas_name}.uasset")))?;
    let atlas_body = fs::read(asset_dir.join(format!("{atlas_name}.uexp")))?;

    let atlas_text = unpack_native_atlas(&atlas_body)?;
    let pages: Vec<String> = atlas_text
        .trim()
        .split("\n\n")
        .filter_map(|block| block.lines().next().map(|l| l.trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    let unique_pages: HashSet<&String> = pages.iter().collect();
    if unique_pages.len() != pages.len() {
        bail!("图集包含重复的页名。");
    }

    let mut result = vec![
        SpineFile {
            name: format!("{trimmed}.uasset"),
            bytes: header,
        },
        SpineFile {
            name: format!("{trimmed}.uexp"),
            bytes: body,
        },
        SpineFile {
            name: format!("{atlas_name}.atlas"),
            bytes: atlas_text.into_bytes(),
        },
    ];

    let tex_refs = parse_atlas_texture_packages(&config.game.project, &atlas_header, &atlas_body)
        .unwrap_or_default();
    for (idx, page) in pages.iter().enumerate() {
        let tex_stem = if pages.len() == 1 {
            atlas_name.to_string()
        } else {
            Path::new(page)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| atlas_name.to_string())
        };
        let conventional = format!("{folder}/Textures/{tex_stem}.uasset");
        let tex_path = tex_refs
            .get(idx)
            .and_then(|o| o.as_deref())
            .unwrap_or(&conventional);
        if let Ok(png_bytes) = decode_game_texture(config, tex_path) {
            result.push(SpineFile {
                name: page.clone(),
                bytes: png_bytes,
            });
        }
    }

    AppLogger::global().info(format!(
        "已从游戏提取 Spine 骨架「{trimmed}」（共 {} 个文件）",
        result.len()
    ));
    Ok(result)
}

pub fn load_local_spine(paths: &[PathBuf]) -> Result<Vec<SpineFile>> {
    paths
        .iter()
        .map(|path| {
            let name = path
                .file_name()
                .context("无法识别骨架文件名。")?
                .to_string_lossy()
                .into_owned();
            let bytes = retry_workbench_io(|| fs::read(path))
                .with_context(|| format!("无法读取骨架文件「{}」", path.display()))?;
            Ok(SpineFile { name, bytes })
        })
        .collect()
}

pub fn skeleton_files(files: Vec<SpineFile>) -> Result<Vec<SpineFile>> {
    let mut primary = None;
    let mut body = None;
    for file in files {
        let extension = Path::new(&file.name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let slot = match extension.as_str() {
            "json" | "skel" | "uasset" => &mut primary,
            "uexp" => &mut body,
            _ => continue,
        };
        if slot.replace(file).is_some() {
            bail!("请一次选择一个骨架或一对同名 UE 骨架文件。");
        }
    }
    let main = primary.context("未找到骨架文件。")?;
    if main.name.to_ascii_lowercase().ends_with(".uasset") {
        let data = body.context("缺少同名 .uexp 文件。")?;
        if !Path::new(&main.name)
            .file_stem()
            .unwrap_or_default()
            .eq_ignore_ascii_case(Path::new(&data.name).file_stem().unwrap_or_default())
        {
            bail!("骨架文件对名称不一致。");
        }
        unpack_native_skeleton(&main, &data)?;
        Ok(vec![main, data])
    } else {
        if body.is_some() {
            bail!("缺少与 .uexp 配对的 .uasset 文件。");
        }
        Ok(vec![main])
    }
}

/// 将 Spine 导出文件安全保存至目标目录下的新建时间戳子目录。
pub fn save_spine_files(files: &[SpineFile], parent_dir: &Path) -> Result<PathBuf> {
    if files.is_empty() || files.len() > 2 {
        bail!("Spine 导出文件数量无效（须为 1～2 个文件）。");
    }
    for file in files {
        if Path::new(&file.name).file_name() != Some(file.name.as_ref())
            || file.name.contains(['/', '\\', ':'])
            || file.name.contains("..")
        {
            bail!("Spine 输出文件名无效：{}", file.name);
        }
    }
    let stem = Path::new(&files[0].name)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    retry_workbench_io(|| {
        use std::io::Write as _;
        fs::create_dir_all(parent_dir)?;
        let stage = tempfile::Builder::new()
            .prefix(&format!("{stem}-{ts}-"))
            .tempdir_in(parent_dir)?;
        for f in files {
            let mut file = fs::File::create_new(stage.path().join(&f.name))?;
            file.write_all(&f.bytes)?;
            file.sync_all()?;
        }
        Ok(stage.keep())
    })
    .with_context(|| {
        format!(
            "保存 Spine 骨架失败，目标目录为「{}」",
            parent_dir.display()
        )
    })
}

/// 简化 Spine JSON 结构（用于工作台骨骼检查器与 IceBone 实时 2D 渲染预览）。
#[derive(Debug, Clone, Deserialize)]
pub struct SpineJsonDocument {
    #[serde(default)]
    pub skeleton: SpineJsonHeader,
    #[serde(default)]
    pub bones: Vec<SpineJsonBone>,
    #[serde(default)]
    pub animations: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SpineJsonHeader {
    #[serde(default)]
    pub spine: String,
    #[serde(default)]
    pub width: f32,
    #[serde(default)]
    pub height: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpineJsonBone {
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub length: f32,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "default_one")]
    pub scale_x: f32,
    #[serde(default = "default_one")]
    pub scale_y: f32,
    #[serde(default)]
    pub shear_x: f32,
    #[serde(default)]
    pub shear_y: f32,
}

fn default_one() -> f32 {
    1.0
}

/// 求解后的单个骨骼世界空间几何状态（供检查器与 `wgpu` 2D 渲染器消费）。
#[derive(Debug, Clone)]
pub struct SolvedBone {
    pub name: String,
    pub parent_name: Option<String>,
    pub world_x: f32,
    pub world_y: f32,
    pub tip_x: f32,
    pub tip_y: f32,
    pub world_rotation: f32,
}

/// 使用纯 Rust `IceBone` 逐级求解 Spine JSON 全部骨骼的世界坐标与端点。
pub fn solve_spine_json_pose(doc: &SpineJsonDocument, anim_phase: f32) -> Vec<SolvedBone> {
    let mut solved_bones: Vec<IceBone> = Vec::with_capacity(doc.bones.len());
    let mut index_by_name: HashMap<&str, usize> = HashMap::with_capacity(doc.bones.len());
    let mut out = Vec::with_capacity(doc.bones.len());

    for (idx, b) in doc.bones.iter().enumerate() {
        let sway = if idx > 0 {
            (anim_phase * std::f32::consts::TAU).sin() * 4.0
        } else {
            0.0
        };
        let parent_idx = b
            .parent
            .as_deref()
            .and_then(|pname| index_by_name.get(pname).copied());
        let mut bone = IceBone::new(&b.name, parent_idx, b.length);
        bone.x = b.x;
        bone.y = b.y;
        bone.rotation = b.rotation + sway;
        bone.scale_x = b.scale_x;
        bone.scale_y = b.scale_y;
        let parent_ref = parent_idx.and_then(|pidx| solved_bones.get(pidx));
        bone.update_world_transform(parent_ref);

        let len = if b.length > 0.0 { b.length } else { 24.0 };
        let tip_x = bone.world_x + len * bone.a;
        let tip_y = bone.world_y + len * bone.c;
        let world_rotation = bone.c.atan2(bone.a).to_degrees();

        out.push(SolvedBone {
            name: b.name.clone(),
            parent_name: b.parent.clone(),
            world_x: bone.world_x,
            world_y: bone.world_y,
            tip_x,
            tip_y,
            world_rotation,
        });
        index_by_name.insert(&b.name, idx);
        solved_bones.push(bone);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skeleton_selection_ignores_attachments_and_rejects_mismatches() {
        let file = |name: &str| SpineFile {
            name: name.into(),
            bytes: vec![],
        };
        for files in [
            vec![file("a.atlas"), file("a.json"), file("texture.png")],
            vec![file("a.json"), file("a.atlas")],
        ] {
            let selected = skeleton_files(files).unwrap();
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0].name, "a.json");
        }
        assert!(skeleton_files(vec![file("a.uexp"), file("b.uasset")]).is_err());
        assert!(skeleton_files(vec![file("a.json"), file("b.json")]).is_err());
    }

    #[test]
    fn repeated_exports_are_independent() {
        let dir = tempfile::tempdir().unwrap();
        let file = |b| SpineFile {
            name: "pose.json".into(),
            bytes: vec![b],
        };
        let a = save_spine_files(&[file(1)], dir.path()).unwrap();
        let b = save_spine_files(&[file(2)], dir.path()).unwrap();
        assert_ne!(a, b);
        assert!(save_spine_files(&[file(3), file(4)], dir.path()).is_err());
        for name in ["../outside.json", "bad:name.skel", "", "."] {
            let invalid = SpineFile {
                name: name.to_string(),
                bytes: vec![],
            };
            assert!(save_spine_files(&[invalid], dir.path()).is_err());
        }
        let loaded = load_local_spine(&[a.join("pose.json")]).unwrap();
        assert_eq!(loaded[0].bytes, [1]);
        assert_eq!(loaded[0].name, "pose.json");
        assert_eq!(fs::read(a.join("pose.json")).unwrap(), [1]);
        assert_eq!(fs::read(b.join("pose.json")).unwrap(), [2]);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn native_skeleton_unpack_and_repack_updates_header_sizes() {
        // 构造合法的最小 UE 5.6 SpineSkeletonDataAsset 假样本
        let path_bytes = b"/Game/Test\0";
        let fields = 56 + path_bytes.len();
        let exports = fields + 160;
        let header_len = exports + 64;
        let mut header = vec![0u8; header_len];
        write_u32_le(&mut header, 0, UE_PACKAGE_MAGIC);
        write_u32_le(&mut header, 4, (-9i32) as u32);
        write_u32_le(&mut header, 44, header_len as u32);
        write_u32_le(&mut header, 52, path_bytes.len() as u32);
        header[56..56 + path_bytes.len()].copy_from_slice(path_bytes);
        let tag = b"SpineSkeletonDataAsset\0";
        header[fields + 60..fields + 60 + tag.len()].copy_from_slice(tag);
        write_u32_le(&mut header, fields + 28, 1);
        write_u32_le(&mut header, fields + 32, exports as u32);

        let orig_skel = b"OLD_SKEL";
        let mut body = Vec::new();
        body.extend_from_slice(&0x0507u16.to_le_bytes());
        body.extend_from_slice(&(orig_skel.len() as u32).to_le_bytes());
        body.extend_from_slice(orig_skel);
        body.extend_from_slice(&[0xAA, 0xBB]);
        body.extend_from_slice(&UE_PACKAGE_MAGIC.to_le_bytes());

        let serial_size = (body.len() - 4) as i64;
        write_i64_le(&mut header, exports + 28, serial_size);
        write_i64_le(&mut header, exports + 36, header_len as i64);
        write_i64_le(&mut header, fields + 144, header_len as i64 + serial_size);

        let h_file = SpineFile {
            name: "Demo.uasset".into(),
            bytes: header,
        };
        let b_file = SpineFile {
            name: "Demo.uexp".into(),
            bytes: body,
        };

        let unpacked = unpack_native_skeleton(&h_file, &b_file).unwrap();
        assert_eq!(unpacked.skeleton_bytes, orig_skel);

        let replacement = b"LONGER_NEW_SKELETON_BYTES";
        let [new_h, new_b] = unpacked.write_skeleton(replacement);
        let repacked = unpack_native_skeleton(&new_h, &new_b).unwrap();
        assert_eq!(repacked.skeleton_bytes, replacement);
    }

    #[test]
    fn solves_spine_json_bone_chain() {
        let json = r#"{
            "skeleton": {"spine": "4.2", "width": 200, "height": 300},
            "bones": [
                {"name": "root", "x": 0, "y": 0, "length": 50},
                {"name": "torso", "parent": "root", "x": 50, "y": 0, "rotation": 90, "length": 60}
            ]
        }"#;
        let doc: SpineJsonDocument = serde_json::from_str(json).unwrap();
        let solved = solve_spine_json_pose(&doc, 0.0);
        assert_eq!(solved.len(), 2);
        assert!((solved[1].world_x - 50.0).abs() < 1e-3);
        assert!((solved[1].tip_y + 60.0).abs() < 1e-3);
    }
}
