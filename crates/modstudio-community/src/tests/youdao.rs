use super::*;

#[test]
fn dpapi_roundtrip_encrypts_and_decrypts_credentials() {
    let secret = br#"{"appId":"demo-id","appSecret":"super-secret"}"#;
    let cipher = dpapi_protect(secret).expect("DPAPI 加密失败");
    assert_ne!(cipher.as_slice(), secret);
    let plain = dpapi_unprotect(&cipher).expect("DPAPI 解密失败");
    assert_eq!(plain.as_slice(), secret);
}

#[test]
fn v3_signature_truncates_by_utf16_code_units() {
    for (text, input) in [
        ("Hello world", "Hello world"),
        ("123456789🎮123456789", "123456789🎮123456789"),
        ("🎮12345678中12345678🎮", "🎮123456782112345678🎮"),
        ("<p>Install this mod 🎮 before playing.</p>", "<p>Install42aying.</p>"),
        ("<p>Press 🎮 to start 🎮 now!</p>", "<p>Press ?32? now!</p>"),
    ] {
        let expected = Sha256::digest(format!("app{input}salt1700000000secret"));
        let sign = compute_v3_sign("app", text, "salt", "1700000000", "secret");
        assert_eq!(sign, format!("{expected:x}"), "原文为「{text}」");
    }
}

#[test]
fn sse_parser_returns_translation_or_service_error() {
    let sse =
        "data: {\"code\":\"0\",\"message\":\"ok\",\"successful\":true,\"data\":{\"transFull\":\"<p>你好</p>\"}}\n";
    let out = parse_sse_translation("<p>Hello</p>", sse).unwrap();
    assert_eq!(out, "<p>你好</p>");

    let err_110 = "data: {\"code\":\"110\",\"message\":\"no service\",\"successful\":false}\n";
    assert!(parse_sse_translation("<p>Hello</p>", err_110).is_err());
}
