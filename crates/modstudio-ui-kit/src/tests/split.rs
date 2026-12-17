use super::*;
use crate::theme::fixture;
use gpui::{
    Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Render, TestAppContext, point,
    size,
};

struct Fixture {
    width: Pixels,
    height: Pixels,
    changes: [usize; 2],
    edge: bool,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = |id: &'static str| div().debug_selector(move || id.into()).size_full();
        let right = SplitPane::vertical("vertical", pane("top"), pane("bottom"))
            .first_size(self.height)
            .reset_size(px(160.))
            .minimums(px(90.0), px(70.0))
            .on_resize(cx.listener(|this, &height, _, cx| {
                this.height = height;
                this.changes[1] += 1;
                cx.notify();
            }));
        SplitPane::horizontal("horizontal", pane("left"), right)
            .first_size(self.width)
            .reset_size(if self.edge { px(205.) } else { px(240.) })
            .when(self.edge, |split| split.first_max(px(400.)).edge_divider())
            .minimums(px(120.0), px(180.0))
            .on_resize(cx.listener(|this, &width, _, cx| {
                this.width = width;
                this.changes[0] += 1;
                cx.notify();
            }))
    }
}

#[gpui::test]
fn nested_drags_commit_once_and_window_changes_keep_preferences(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture {
        width: px(240.0),
        height: px(160.0),
        changes: [0; 2],
        edge: false,
    });
    let full = size(px(800.0), px(480.0));
    cx.simulate_resize(full);
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(240.0));
    assert_eq!(cx.debug_bounds("top").unwrap().size.height, px(160.0));
    let mods = Modifiers::default();
    let left = MouseButton::Left;
    for (i, (start, end)) in [
        (point(px(248.0), px(60.0)), point(px(308.0), px(60.0))),
        (point(px(600.0), px(168.0)), point(px(600.0), px(218.0))),
    ]
    .into_iter()
    .enumerate()
    {
        cx.simulate_mouse_down(start, left, mods);
        cx.simulate_mouse_move(start + point(px(10.0), px(10.0)), left, mods);
        cx.simulate_mouse_move(end, left, mods);
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).changes[i], 0));
        let preview = if i == 0 {
            cx.debug_bounds("left").unwrap().size.width
        } else {
            cx.debug_bounds("top").unwrap().size.height
        };
        assert_eq!(preview, [px(300.0), px(210.0)][i]);
        cx.simulate_mouse_up(end, left, mods);
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).changes[i], 1));
    }
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(300.0));
    assert_eq!(cx.debug_bounds("top").unwrap().size.height, px(210.0));
    cx.simulate_resize(size(px(420.0), px(260.0)));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(224.0));
    assert_eq!(cx.debug_bounds("top").unwrap().size.height, px(174.0));
    cx.simulate_resize(size(px(260.0), px(120.0)));
    cx.run_until_parked();
    let bottom = cx.debug_bounds("bottom").unwrap();
    assert!(
        bottom.right() <= px(260.5) && bottom.bottom() <= px(120.5),
        "{bottom:?}"
    );
    cx.simulate_resize(full);
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(300.0));
    assert_eq!(cx.debug_bounds("top").unwrap().size.height, px(210.0));
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).changes, [1, 1]);
    });
    for (position, expected) in [
        (point(px(308.), px(60.)), [2, 1]),
        (point(px(600.), px(218.)), [2, 2]),
    ] {
        cx.simulate_click(position, mods);
        cx.simulate_event(MouseDownEvent {
            position,
            button: left,
            modifiers: mods,
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button: left,
            modifiers: mods,
            click_count: 2,
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).changes, expected));
    }
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(240.0));
    assert_eq!(cx.debug_bounds("top").unwrap().size.height, px(160.0));
}

#[gpui::test]
fn edge_drag_obeys_limits_and_double_click_restores_preference(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture {
        width: px(205.),
        height: px(160.),
        changes: [0; 2],
        edge: true,
    });
    let full = size(px(800.), px(480.));
    cx.simulate_resize(full);
    cx.run_until_parked();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    for x in [200.5, 209.5] {
        let end = point(px(250.), px(70.));
        cx.simulate_mouse_down(point(px(x), end.y), button, modifiers);
        cx.simulate_mouse_move(end, button, modifiers);
        cx.simulate_mouse_up(end, button, modifiers);
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).changes, [0, 0]));
    }
    for (index, (start, end, expected)) in
        [(202., 520., 400.), (403., 70., 120.), (120., 300., 300.)]
            .into_iter()
            .enumerate()
    {
        let start = point(px(start), px(70.));
        let end = point(px(end), px(70.));
        cx.simulate_mouse_down(start, button, modifiers);
        cx.simulate_mouse_move(end, button, modifiers);
        cx.run_until_parked();
        let left = cx.debug_bounds("left").unwrap();
        assert_eq!(left.size.width, px(expected));
        assert_eq!(left.right(), cx.debug_bounds("top").unwrap().left());
        cx.update(|_, cx| assert_eq!(view.read(cx).changes, [index, 0]));
        cx.simulate_mouse_up(end, button, modifiers);
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).changes, [index + 1, 0]));
    }
    cx.simulate_resize(size(px(350.), px(480.)));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(170.));
    let position = point(px(168.), px(80.));
    cx.simulate_click(position, modifiers);
    cx.update(|_, cx| assert_eq!(view.read(cx).changes, [3, 0]));
    cx.simulate_event(MouseDownEvent {
        position,
        button,
        modifiers,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position,
        button,
        modifiers,
        click_count: 2,
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).changes, [4, 0]));
    cx.simulate_resize(full);
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(205.));
}
