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
