use nyui::gpui;

use super::*;

#[test]
fn old_state_keeps_size_and_maximization_and_opens_centered() {
    let state: SavedWindowState = serde_json::from_str(r#"{"width":1200,"height":800,"maximized":true}"#).unwrap();
    assert!(state.maximized);
    assert!(state.position.is_none());
    let area = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1040.)));
    let bounds = fit_window(state, Some([1; 16]), area);
    assert_eq!(bounds.origin, point(px(360.), px(120.)));
    assert_eq!(bounds.size, size(px(1200.), px(800.)));
}

#[test]
fn relative_position_follows_rearranged_display_with_negative_coordinates() {
    let state = SavedWindowState {
        position: Some(WindowPosition {
            display: [2; 16],
            x: 120.5,
            y: 65.25,
        }),
        width: 1100.,
        height: 700.,
        maximized: false,
    };
    let json = serde_json::to_string(&state).unwrap();
    let saved = serde_json::from_str(&json).unwrap();
    assert_eq!(state, saved);
    for origin in [point(px(-1600.), px(0.)), point(px(0.), px(-900.))] {
        let area = Bounds::new(origin, size(px(1600.), px(860.)));
        let bounds = fit_window(saved, Some([2; 16]), area);
        assert_eq!(bounds.origin, origin + point(px(120.5), px(65.25)));
    }
}

#[test]
fn missing_display_centers_on_primary_and_shrinking_work_area_clamps_position() {
    let state = SavedWindowState {
        position: Some(WindowPosition {
            display: [2; 16],
            x: 700.,
            y: -40.,
        }),
        width: 1050.,
        ..Default::default()
    };
    let area = Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(720.)));
    let primary = fit_window(state, Some([1; 16]), area);
    assert_eq!(primary.origin, point(px(115.), px(0.)));
    assert_eq!(primary.size, size(px(1050.), px(720.)));
    let resized = fit_window(state, Some([2; 16]), area);
    assert_eq!(resized.origin, point(px(230.), px(0.)));
}

#[gpui::test]
fn maximized_window_targets_saved_display_until_disconnected(cx: &mut gpui::TestAppContext) {
    let secondary = DisplayId::new(2);
    cx.simulate_display_added(secondary, None);
    let state = cx.read(|cx| {
        let display = cx.displays().into_iter().find(|item| item.id() == secondary).unwrap();
        SavedWindowState {
            position: Some(WindowPosition {
                display: display.uuid().unwrap().into_bytes(),
                x: 100.,
                y: 50.,
            }),
            maximized: true,
            ..Default::default()
        }
    });
    let (id, bounds) = cx.read(|cx| restore(state, cx));
    assert_eq!(id, Some(secondary));
    assert!(matches!(bounds, WindowBounds::Maximized(_)));
    assert_eq!(bounds.get_bounds().origin, point(px(100.), px(50.)));

    cx.simulate_display_removed(secondary);
    cx.read(|cx| {
        let primary = cx.primary_display().unwrap();
        let (id, bounds) = restore(state, cx);
        assert_eq!(id, Some(primary.id()));
        assert!(matches!(bounds, WindowBounds::Maximized(_)));
        assert_eq!(bounds.get_bounds().center(), primary.visible_bounds().center());
    });
}

#[test]
fn mixed_dpi_reopen_compensates_for_cached_frame_without_size_drift() {
    let target = size(px(1000.), px(800.));
    let actual = size(px(1252.), px(1000.8));
    let reported = size(px(1253.6), px(1001.6));
    let request = resize_request(target, actual, reported).to_device_pixels(1.25);
    assert_eq!(request.width.0 - 2, 1250);
    assert_eq!(request.height.0 - 1, 1000);
    assert_eq!(resize_request(target, actual, actual), target);
}
