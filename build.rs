//! Windows 构建脚本：为 ModStudio 可执行文件嵌入应用图标与规范版本元数据。

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/nte-mod-manager.ico");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        if std::path::Path::new("assets/icons/nte-mod-manager.ico").is_file() {
            res.set_icon("assets/icons/nte-mod-manager.ico");
        }
        res.set("ProductName", "ModStudio");
        res.set("FileDescription", "ModStudio - NTE 模组管理器");
        res.set("OriginalFilename", "modstudio.exe");
        res.set("InternalName", "modstudio");
        res.set("LegalCopyright", "Copyright (c) ModStudio");
        if let Err(error) = res.compile() {
            println!("cargo:warning=嵌入 Windows 资源失败：{error}");
        }
    }
}
