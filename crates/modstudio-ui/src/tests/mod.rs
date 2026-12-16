mod themes;

use std::path::Path;

use super::normalize_windows_shell_path;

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
