use super::*;

#[test]
fn ayakamods_source_keeps_only_the_mod_page() {
    let page = "https://ayakamods.com/mods/example.123/";
    for suffix in ["", "download?version=45&file=1", "version/10325/download?file=50237", "history#updates"] {
        assert_eq!(ayakamods_mod_url(&format!("{page}{suffix}")).as_deref(), Some(page));
    }
    for url in ["https://ayakamods.com/login/", "https://ayakamods.com/mods/", "https://example.com/mods/123"] {
        assert_eq!(ayakamods_mod_url(url), None);
    }
}

#[test]
fn only_ayakamods_download_popups_reuse_the_current_page() {
    for url in [
        "https://ayakamods.com/mods/example.123/download?version=45&file=1",
        "https://www.ayakamods.com/mods/%E6%A8%A1%E7%BB%84.1/download/",
        "https://ayakamods.com/mods/nitsa-simple-mod-base-nighty.6546/version/10325/download?file=50237",
        "https://www.ayakamods.com/mods/example.123/version/1-1.10325/download/",
        "https://ayakamods.com/mods/example.123/version/10325/download",
    ] {
        assert_eq!(
            ayakamods_download_script(url).unwrap(),
            format!(r#"location.assign("{url}")"#)
        );
    }
    for url in [
        "about:blank",
        "https://ayakamods.com/login/",
        "https://ayakamods.com/mods/example.123/",
        "https://ayakamods.com/mods//download",
        "https://ayakamods.com//mods/example.123/download",
        "https://ayakamods.com/mods/example.123/other/download",
        "https://ayakamods.com/mods/example.123/version/abc/download",
        "https://ayakamods.com/mods/example.123/version/.10325/download",
        "https://ayakamods.com/mods/example.123/version//download",
        "https://ayakamods.com/mods/example.123/version/10325/download/extra",
        "https://ayakamods.com/mods/example.123/version/10325/",
        "https://ayakamods.com.evil.example/mods/example.123/download",
        "https://ayakamods.com@elsewhere.example/mods/example.123/download",
        "http://ayakamods.com/mods/example.123/download",
    ] {
        assert!(ayakamods_download_script(url).is_none(), "{url}");
    }
}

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
