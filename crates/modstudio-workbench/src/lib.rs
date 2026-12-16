//! 工作台领域层：原生工具定位、CUE4Parse 资源索引／预览／导出、UE 5.6 项目构建、蓝图词法高亮与 Spine 二进制／骨骼引擎。

pub mod assets;
pub mod blueprint_lex;
pub mod ice_bone;
pub mod projects;
pub mod spine_codec;
pub mod spine_native;
pub mod tools;

fn retry_workbench_io<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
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
                modstudio_core::logger::AppLogger::global()
                    .warning("工作台文件暂时被占用，正在重试。");
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
}
