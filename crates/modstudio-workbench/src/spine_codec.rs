//! Spine 骨架编解码器：调度由上游 SpineSkeletonDataConverter 编译的原生 Win-x64 CLI 工具。

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// 目标导出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpineFormat {
    Json,
    Skel,
}

/// 原生 Win-x64 Spine 骨架转换器客户端（彻底脱离 WASM 与 JS 运行时）。
#[derive(Debug, Clone)]
pub struct NativeSpineConverter {
    executable: PathBuf,
}

impl NativeSpineConverter {
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn is_available(&self) -> bool {
        self.executable.is_file()
    }

    /// 调用原生转换器完成 JSON 与 SKEL 骨架文件的双向转换。
    pub fn convert_file(
        &self,
        input: &Path,
        output: &Path,
        target_format: SpineFormat,
        target_version: &str,
    ) -> Result<()> {
        if !self.is_available() {
            bail!(
                "缺少原生 Spine 转换器可执行文件：{}",
                self.executable.display()
            );
        }
        let format_flag = match target_format {
            SpineFormat::Json => "json",
            SpineFormat::Skel => "skel",
        };
        let status = Command::new(&self.executable)
            .arg("--input")
            .arg(input)
            .arg("--output")
            .arg(output)
            .arg("--format")
            .arg(format_flag)
            .arg("--version")
            .arg(target_version)
            .status()
            .with_context(|| format!("无法启动原生 Spine 转换器：{}", self.executable.display()))?;
        if !status.success() {
            bail!("原生 Spine 转换器执行失败（退出码 {:?}）", status.code());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_missing_native_executable_cleanly() {
        let converter =
            NativeSpineConverter::new(r"E:\Projects\ModStudio\libs\spine-converter\missing.exe");
        assert!(!converter.is_available());
        let error = converter
            .convert_file(
                Path::new("in.skel"),
                Path::new("out.json"),
                SpineFormat::Json,
                "4.2",
            )
            .unwrap_err();
        assert!(error.to_string().contains("缺少原生 Spine 转换器"));
    }
}
