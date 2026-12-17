mod themes;

use std::path::Path;

use super::{ShellTarget, normalize_windows_shell_path};

#[test]
fn browser_argument_preserves_google_login_url() {
    let url = concat!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id=example",
        "&redirect_uri=https%3A%2F%2Fayakamods.com%2Fconnected_account.php",
        "&scope=openid%20email&state=a%2Bb%2Fc%3D&prompt=select_account#login"
    );
    assert_eq!(ShellTarget::external_url(url).unwrap().into_argument(), url);
    assert_eq!(
        ShellTarget::external_url("http://example.org/a//b")
            .unwrap()
            .into_argument(),
        "http://example.org/a//b"
    );
}

#[test]
fn browser_rejects_paths_and_non_web_targets() {
    for raw in [
        "",
        r"C:\Users\Public\Documents",
        "file:///C:/Users/Public/Documents",
        "javascript:void(0)",
        "about:blank",
        "https://",
        "https://accounts.google.com@other.example/",
        "https://example.org:invalid/",
    ] {
        assert!(ShellTarget::external_url(raw).is_none(), "{raw}");
    }
}

#[test]
fn normalize_windows_shell_path_handles_slashes_and_verbatim_prefixes() {
    assert_eq!(
        normalize_windows_shell_path(Path::new(r"D:/pictures/真人\01\sample image.jpg")),
        r"D:\pictures\真人\01\sample image.jpg"
    );
    assert_eq!(
        normalize_windows_shell_path(Path::new(r"\\?\D:\pictures//wallpapers\\bg.png")),
        r"D:\pictures\wallpapers\bg.png"
    );
    assert_eq!(
        normalize_windows_shell_path(Path::new(r"\\?\UNC\fileserver\share/sub\\img.png")),
        r"\\fileserver\share\sub\img.png"
    );
    assert_eq!(
        normalize_windows_shell_path(Path::new(r"\\fileserver\share/sub//img.png")),
        r"\\fileserver\share\sub\img.png"
    );
}
