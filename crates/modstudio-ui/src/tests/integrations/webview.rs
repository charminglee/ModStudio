use super::*;

#[test]
fn ayakamods_url_filter_allows_site_and_blank_only() {
    assert!(is_ayakamods_url(
        "https://ayakamods.com/games/neverness-to-everness.417/"
    ));
    assert!(is_ayakamods_url("https://www.ayakamods.com/mods/123"));
    assert!(is_ayakamods_url("https://ayakamods.com?page=2"));
    assert!(is_ayakamods_url("https://ayakamods.com:443/login"));
    assert!(is_ayakamods_url("about:blank"));
    assert!(!is_ayakamods_url(
        "https://accounts.google.com/o/oauth2/v2/auth?redirect_uri=https%3A%2F%2Fayakamods.com"
    ));
    assert!(!is_ayakamods_url("https://evil-ayakamods.com/"));
    assert!(!is_ayakamods_url("https://ayakamods.com.evil.example/"));
    assert!(!is_ayakamods_url(
        "https://ayakamods.com:443@other.example/"
    ));
    assert!(!is_ayakamods_url("https://ayakamods.com:invalid/download"));
    assert!(is_ayakamods_url("https://AYAKAMODS.COM/#updates"));
    assert!(!is_ayakamods_url("http://ayakamods.com/"));
}
