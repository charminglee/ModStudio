use super::*;
use crate::theme::{NTE, ThemeRegistry};
use gpui::{Context, Modifiers, MouseButton, Render, TestAppContext, point, size};

struct Fixture {
    width: Pixels,
    height: Pixels,
    changes: [usize; 2],
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = |id: &'static str| div().debug_selector(move || id.into()).size_full();
        let right = SplitPane::vertical("vertical", pane("top"), pane("bottom"))
            .first_size(self.height)
            .minimums(px(90.0), px(70.0))
            .on_resize(cx.listener(|this, &height, _, cx| {
                this.height = height;
                this.changes[1] += 1;
                cx.notify();
            }));
        SplitPane::horizontal("horizontal", pane("left"), right)
            .first_size(self.width)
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
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture {
        width: px(240.0),
        height: px(160.0),
        changes: [0; 2],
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
        view.update(cx, |this, cx| {
            this.width = px(240.0);
            this.height = px(160.0);
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("left").unwrap().size.width, px(240.0));
    assert_eq!(cx.debug_bounds("top").unwrap().size.height, px(160.0));
}
