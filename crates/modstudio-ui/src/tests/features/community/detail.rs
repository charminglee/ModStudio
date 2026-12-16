use super::*;

#[test]
fn formats_numbers_with_thousands_separators() {
    assert_eq!(format_number_zh(0), "0");
    assert_eq!(format_number_zh(42), "42");
    assert_eq!(format_number_zh(999), "999");
    assert_eq!(format_number_zh(1000), "1,000");
    assert_eq!(format_number_zh(12345), "12,345");
    assert_eq!(format_number_zh(1234567), "1,234,567");
}

#[test]
fn formats_zero_and_valid_unix_timestamps() {
    assert_eq!(format_unix_timestamp(0), "未提供");
    let rendered = format_unix_timestamp(1_700_000_000);
    assert!(rendered.contains('/'));
    assert!(rendered.contains(':'));
}
