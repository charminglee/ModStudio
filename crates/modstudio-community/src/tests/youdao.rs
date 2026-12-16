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
fn v3_signature_and_sse_parser_work_correctly() {
    let sign = compute_v3_sign("app", "Hello world", "salt-1", "1700000000", "secret");
    assert_eq!(sign.len(), 64);

    let sse = "data: {\"code\":\"0\",\"message\":\"ok\",\"successful\":true,\"data\":{\"transFull\":\"<p>你好</p>\"}}\n";
    let out = parse_sse_translation("<p>Hello</p>", sse).unwrap();
    assert_eq!(out, "<p>你好</p>");

    let err_110 = "data: {\"code\":\"110\",\"message\":\"no service\",\"successful\":false}\n";
    assert!(parse_sse_translation("<p>Hello</p>", err_110).is_err());
}
