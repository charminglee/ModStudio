use super::*;

#[test]
fn reports_missing_native_executable_cleanly() {
    let converter =
        NativeSpineConverter::new(r"E:\Projects\ModStudio\libs\spine-converter\missing.exe");
    assert!(!converter.is_available());
    let error = converter
        .convert_file(
            Path::new("in.skel"),
            Path::new("out.json"),
            SpineFormat::Json,
            "4.2",
        )
        .unwrap_err();
    assert!(error.to_string().contains("缺少原生 Spine 转换器"));
}
