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
    assert!(layer.tick_fade(now));
    assert_eq!(layer.incoming_opacity(now), 0.);
    assert!(!layer.apply_frame(frame(1, 0, None), None, now, motion));
    assert!(layer.apply_frame(frame(1, 1, None), None, at(500), motion));
    assert!(Arc::ptr_eq(
        &original,
        &layer.current.as_ref().unwrap().image
    ));
    assert_eq!(layer.incoming_opacity(at(1500)), 0.5);
    assert!(layer.tick_fade(at(2999)));
    assert!(!layer.tick_fade(at(3000)));
    assert_eq!(layer.incoming_opacity(at(3000)), 1.);

    let now = at(3000);
    let at = |ms| now + Duration::from_millis(ms);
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

#[test]
fn parallax_preserves_focus_and_reaches_both_edges_without_gaps() {
    let offset = |pan| pan_offset(600., 1000., 0.4, pan);
    assert_eq!(offset(-1.), 0.);
    assert_eq!(offset(-0.5), -50.);
    assert_eq!(offset(0.), -100.);
    assert_eq!(offset(0.5), -250.);
    assert_eq!(offset(1.), -400.);
    for step in -120..=120 {
        let pan = step as f32 / 100.;
        assert_eq!(pan_offset(600., 600., 0.1, pan), 0.);
        for focus in [0., 0.1, 0.5, 0.9, 1.] {
            let offset = pan_offset(601.5, 1000., focus, pan);
            assert!((-398.5..=0.).contains(&offset));
        }
    }
}

#[test]
fn parallax_tracks_only_cropped_axes_and_returns_to_focus_on_exit() {
    let mut layer = BackgroundLayerState::default();
    let frame = |generation, width, height| DecodedBackgroundFrame {
        path: PathBuf::from("背景.png"),
        generation,
        width,
        height,
        crop: BackgroundRect {
            x: 0,
            y: 0,
            width: width as i32,
            height: height as i32,
        },
        bgra_pixels: Some(vec![0; (width * height * 4) as usize]),
        debug_overlay_png: None,
        debug_status: String::new(),
    };
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    let motion = Motion::new(100, Easing::Linear);
    let corner = Some([199., 0.]);
    let square = [200., 200.];
    assert!(!layer.track_pointer(square, corner, motion, now));
    layer.apply_frame(frame(1, 4, 2), None, now, motion);
    assert!(!layer.track_pointer([400., 200.], corner, motion, now));
    assert!(layer.track_pointer(square, corner, motion, now));
    assert_eq!(layer.pan.unwrap().map(|axis| axis.value(at(50))), [0.5, 0.]);
    assert!(!layer.track_pointer(square, corner, motion, at(100)));
    assert!(layer.track_pointer(square, None, motion, at(110)));
    assert!(layer.track_pointer(square, None, motion, at(150)));
    assert!(!layer.track_pointer(square, corner, motion, at(180)));
    assert_eq!(layer.pan.unwrap().map(|axis| axis.value(at(180))), [1., 0.]);

    layer.apply_frame(frame(2, 2, 4), None, at(200), motion);
    assert!(layer.track_pointer(square, corner, motion, at(200)));
    assert_eq!(layer.pan.unwrap().map(|axis| axis.value(at(250))), [1., -0.5]);
    assert!(!layer.tick_fade(at(300)));
    assert!(layer.track_pointer(square, None, motion, at(300)));
    assert!(layer.track_pointer(square, None, motion, at(400)));
    assert_eq!(layer.pan.unwrap().map(|axis| axis.value(at(450))), [0., -0.5]);
    assert!(!layer.track_pointer(square, None, motion, at(500)));
    assert_eq!(layer.pan.unwrap().map(|axis| axis.value(at(500))), [0., 0.]);
}
