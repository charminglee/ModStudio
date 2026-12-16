use super::*;
use modstudio_ui_kit::motion::Easing;
use std::io::Cursor;
use std::time::Duration;

#[test]
fn crops_reuse_pixels_and_fades_release_only_the_outgoing_image() {
    let mut layer = BackgroundLayerState::default();
    let frame = |generation, x, pixels| DecodedBackgroundFrame {
        path: PathBuf::from("背景.png"),
        generation,
        width: 2,
        height: 2,
        crop: BackgroundRect {
            x,
            y: 0,
            width: 1,
            height: 1,
        },
        bgra_pixels: pixels,
        debug_overlay_png: None,
        debug_status: String::new(),
    };
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    let motion = Motion::new(900, Easing::EaseInOut);
    assert!(!layer.apply_frame(frame(1, 0, None), None, now, motion));
    assert!(layer.apply_frame(frame(1, 0, Some(vec![0; 16])), None, now, motion));
    let original = layer.current.as_ref().unwrap().image.clone();
    assert!(!layer.tick_fade(now));
    assert!(!layer.apply_frame(frame(1, 0, None), None, now, motion));
    assert!(layer.apply_frame(frame(1, 1, None), None, now, motion));
    assert!(Arc::ptr_eq(
        &original,
        &layer.current.as_ref().unwrap().image
    ));
    assert!(layer.apply_frame(frame(2, 0, Some(vec![1; 16])), None, now, motion));
    assert!(layer.apply_frame(frame(2, 1, None), None, at(200), motion));
    assert!(!layer.apply_frame(frame(1, 0, None), None, at(300), motion));
    assert_eq!(layer.incoming_opacity(at(450)), 0.5);
    assert!(layer.tick_fade(at(899)));
    assert!(Arc::ptr_eq(
        &layer.previous.as_ref().unwrap().image,
        &original
    ));
    assert!(!layer.tick_fade(at(900)));
    assert!(layer.previous.is_none());
    assert_eq!(layer.current.as_ref().unwrap().crop.x, 1);
    assert_eq!(layer.incoming_opacity(at(900)), 1.);
    layer.clear();
    assert!(layer.current_path().is_none());
    assert!(!layer.apply_frame(frame(2, 1, None), None, at(901), motion));
}

#[test]
fn debug_overlay_keeps_alpha_and_swaps_red_and_blue() {
    let mut bytes = Cursor::new(Vec::new());
    let rgba = RgbaImage::from_pixel(2, 1, image::Rgba([215, 93, 22, 147]));
    rgba.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let decoded = decode_debug_overlay(bytes.into_inner()).unwrap();
    assert_eq!(decoded.as_bytes(0).unwrap(), [22, 93, 215, 147].repeat(2));
    assert!(decode_debug_overlay(vec![1, 2]).is_none());
}
