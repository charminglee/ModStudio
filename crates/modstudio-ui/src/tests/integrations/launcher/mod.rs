use super::*;

#[test]
fn recognizes_only_configured_official_launchers() {
    let path = Path::new(r"D:\Games\NTELauncher.exe");
    assert_eq!(GameLauncher::detect("nte", path), Some(GameLauncher::Nte));
    assert_eq!(
        GameLauncher::detect("nte", Path::new("ntelauncher.EXE")),
        Some(GameLauncher::Nte)
    );
    assert_eq!(GameLauncher::detect("sp", path), None);
    assert_eq!(GameLauncher::detect("nte", Path::new("NTEGame.exe")), None);
    assert_eq!(GameLauncher::detect("nte", Path::new("CustomNTELauncher.exe")), None);
    assert_eq!(GameLauncher::detect("sp", Path::new("CustomLauncher.exe")), None);
    assert_eq!(GameLauncher::detect("other", Path::new("Launcher.exe")), None);
}
