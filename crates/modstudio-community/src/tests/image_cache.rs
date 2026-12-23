use super::*;

#[test]
fn validates_gamebanana_image_origins_strictly() {
    assert!(
        parse_gamebanana_image_url("https://images.gamebanana.com/img/ss/mods/123.jpg").is_some()
    );
    assert!(parse_gamebanana_image_url("/img/ico/Mod.png").is_some());
    assert!(parse_gamebanana_image_url("https://evil.example.com/a.jpg").is_none());
    assert!(parse_gamebanana_image_url("https://user:pass@images.gamebanana.com/a.jpg").is_none());
    assert!(parse_gamebanana_image_url("http://images.gamebanana.com/a.jpg").is_none());
}

#[test]
fn accepts_only_the_expected_patreon_post_origin_and_path() {
    let path = "/4/patreon-media/p/post/123/image/1.png?token-hash=abc%3D&token-time=123";
    let url = format!("https://c10.patreonusercontent.com{path}");
    assert_eq!(parse_gamebanana_image_url(&url).unwrap().as_str(), url);
    for origin in [
        "http://c10.patreonusercontent.com",
        "https://c10.patreonusercontent.com.example.org",
        "https://c10.patreonusercontent.com:8443",
        "https://user@c10.patreonusercontent.com",
    ] {
        assert!(parse_gamebanana_image_url(&format!("{origin}{path}")).is_none());
    }
    assert!(parse_gamebanana_image_url("https://c10.patreonusercontent.com/other.png").is_none());
}

#[test]
fn allows_only_htmlhoster_post_gifs() {
    let url = "https://htmlhoster.com/p/8R1A7ZST/SnowShot_Video_2026-12-21_21-14-14.gif";
    assert_eq!(parse_gamebanana_image_url(url).unwrap().as_str(), url);
    for invalid in [
        "http://htmlhoster.com/p/id/a.gif",
        "https://htmlhoster.com.example.org/p/id/a.gif",
        "https://htmlhoster.com:8443/p/id/a.gif",
        "https://user@htmlhoster.com/p/id/a.gif",
        "https://htmlhoster.com/other/a.gif",
        "https://htmlhoster.com/p/id/a.html?name=a.gif",
    ] {
        assert!(parse_gamebanana_image_url(invalid).is_none());
    }
}

#[test]
fn accepts_only_postimages_direct_image_links() {
    for file in [
        "image.png",
        "demo.JPG",
        "preview.jpeg",
        "photo.webp",
        "clip.gif?version=2",
    ] {
        let url = format!("https://i.postimg.cc/QM1yjzSn/{file}");
        assert_eq!(parse_gamebanana_image_url(&url).unwrap().as_str(), url);
    }
    for invalid in [
        "http://i.postimg.cc/QM1yjzSn/image.png",
        "https://i.postimg.cc.example.org/QM1yjzSn/image.png",
        "https://i.postimg.cc:8443/QM1yjzSn/image.png",
        "https://user@i.postimg.cc/QM1yjzSn/image.png",
        "https://i.postimg.cc/image.png",
        "https://i.postimg.cc//image.png",
        "https://i.postimg.cc/QM1yjzSn/extra/image.png",
        "https://i.postimg.cc/QM1yjzSn/page.html?name=image.png",
    ] {
        assert!(parse_gamebanana_image_url(invalid).is_none());
    }
}
