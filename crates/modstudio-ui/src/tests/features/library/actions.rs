use super::retryable_error;

#[test]
fn only_requested_errors_offer_retry() {
    for message in [
        "模组任务异常：任务中止",
        "无法读取模组备份目录：D:/backup：拒绝访问",
        "移动文件夹失败：文件被占用，已回滚目录名称",
        "无法启动 7-Zip：访问被拒绝",
        "重命名模组文件失败（被占用）。已回滚已完成的文件操作。",
        "无法识别备份目录项「甲」：拒绝访问\n无法读取「乙」安装文件：被占用",
        "无法获取模组父目录",
        "安装失败，旧源文件保留在 D:/old",
    ] {
        assert!(retryable_error(message), "{message}");
    }
    for message in [
        "模组名称不能为空。",
        "无法识别备份目录项「甲」：拒绝访问",
        "重命名模组文件失败（被占用）。部分文件无法回滚，请检查源文件夹和安装文件夹。",
        "模组已变化，请刷新后重试。",
        "游戏进程「client.exe」正在运行，无法覆盖或替换已安装的模组。",
    ] {
        assert!(!retryable_error(message), "{message}");
    }
}
