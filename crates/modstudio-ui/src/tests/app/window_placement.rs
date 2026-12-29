use nyui::gpui::{self, DisplayId, point};

use super::*;

#[gpui::test]
fn old_state_keeps_size_and_opens_centered(cx: &mut gpui::TestAppContext) {
    let state: SavedWindowState = serde_json::from_str(r#"{"width":1200,"height":800,"maximized":true}"#).unwrap();
    assert!(state.maximized);
    assert!(state.position.is_none());
    cx.read(|cx| {
        let bounds = restore(state, cx).bounds.get_bounds();
        assert_eq!(bounds.center(), cx.primary_display().unwrap().visible_bounds().center());
        assert_eq!(bounds.size, size(px(1200.), px(800.)));
    });
}

#[test]
fn captured_state_preserves_uuid_and_fractional_work_area_offset() {
    let captured = SavedPlacement {
        display_uuid: Some(Uuid::from_bytes([2; 16]).to_string()),
        x:            120.5,
        y:            65.25,
        width:        1100.,
        height:       700.,
        maximized:    false,
    };
    let mut state = SavedWindowState::default();
    update_state(&mut state, captured, size(px(1084.), px(692.)));
    let json = serde_json::to_string(&state).unwrap();
    let saved: SavedWindowState = serde_json::from_str(&json).unwrap();
    assert_eq!(saved, state);
    assert_eq!(
        saved.position,
        Some(WindowPosition {
            display: [2; 16],
            x:       120.5,
            y:       65.25,
        })
    );
    assert_eq!((saved.width, saved.height, saved.maximized), (1084., 692., false));
}

#[gpui::test]
fn stored_dimensions_respect_product_minimum_and_primary_work_area(cx: &mut gpui::TestAppContext) {
    cx.read(|cx| {
        let state = SavedWindowState {
            width: 1.,
            height: 4000.,
            ..Default::default()
        };
        let work = cx.primary_display().unwrap().visible_bounds();
        let bounds = restore(state, cx).bounds.get_bounds();
        assert_eq!(bounds.center(), work.center());
        assert_eq!(bounds.size, size(px(MIN_WINDOW_WIDTH), work.size.height));
    });
}

#[gpui::test]
fn maximized_window_targets_saved_display_until_disconnected(cx: &mut gpui::TestAppContext) {
    let secondary = DisplayId::new(2);
    cx.simulate_display_added(secondary, None);
    let state = cx.read(|cx| {
        let display = cx.find_display(secondary).unwrap();
        SavedWindowState {
            position: Some(WindowPosition {
                display: display.uuid().unwrap().into_bytes(),
                x:       100.,
                y:       50.,
            }),
            maximized: true,
            ..Default::default()
        }
    });
    let restored = cx.read(|cx| restore(state, cx));
    assert_eq!(restored.display_id, Some(secondary));
    assert_eq!(restored.bounds.get_bounds().origin, point(px(100.), px(50.)));

    cx.simulate_display_removed(secondary);
    cx.read(|cx| {
        let primary = cx.primary_display().unwrap();
        let restored = restore(state, cx);
        assert_eq!(restored.display_id, Some(primary.id()));
        assert_eq!(restored.bounds.get_bounds().center(), primary.visible_bounds().center());
    });
}

#[test]
fn missing_display_id_preserves_normal_size_and_maximization() {
    let mut saved = SavedWindowState {
        width: 1024.,
        height: 660.,
        ..Default::default()
    };
    update_state(
        &mut saved,
        SavedPlacement {
            display_uuid: None,
            x:            110.,
            y:            35.,
            width:        1040.,
            height:       668.,
            maximized:    true,
        },
        size(px(1920.), px(1080.)),
    );
    assert!(saved.position.is_none());
    assert_eq!((saved.width, saved.height, saved.maximized), (1024., 660., true));
}
