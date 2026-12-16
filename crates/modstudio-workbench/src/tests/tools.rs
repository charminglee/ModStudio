use super::*;
#[test]
fn skips_partial_tool_directories() {
    let temp = tempfile::tempdir().unwrap();
    let roots = [temp.path().join("first"), temp.path().join("second")];
    let find = || find_tool(roots.iter().cloned(), "tool", &["tool.exe", "tool.dll"]);
    for root in &roots {
        std::fs::create_dir_all(root.join("tool")).unwrap();
        std::fs::write(root.join("tool/tool.exe"), b"exe").unwrap();
    }
    assert!(find().unwrap_err().to_string().contains("tool.dll"));
    for root in roots.iter().rev() {
        std::fs::write(root.join("tool/tool.dll"), b"dll").unwrap();
        assert_eq!(find().unwrap(), root.join("tool/tool.exe"));
    }
}
