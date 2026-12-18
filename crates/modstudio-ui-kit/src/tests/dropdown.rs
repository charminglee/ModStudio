use super::*;
use crate::theme::fixture;
use gpui::{Render, TestAppContext, VisualTestContext};

#[derive(Default)]
struct Fixture {
    single: usize,
    multiple: Vec<usize>,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let single = DropdownMenu::single(
            "single",
            self.single,
            cx.listener(|this, &next, _, cx| {
                this.single = next;
                cx.notify();
            }),
        )
        .option("first", "第一项", 0)
        .option("second", "第二项", 1);
        let multiple = DropdownMenu::multiple(
            "multiple",
            self.multiple.clone(),
            cx.listener(|this, next: &[usize], _, cx| {
                this.multiple = next.to_vec();
                cx.notify();
            }),
        )
        .clearable()
        .option("alpha", "第一项", 0)
        .option_with_icon("beta", "第二项", 1, IconName::Check.path());
        div()
            .flex()
            .items_start()
            .gap(px(24.))
            .child(Dropdown::new(Button::new("one").label("请选择"), "单选").menu(single, theme))
            .child(Dropdown::new(Button::new("many").label("请选择"), "多选").menu(multiple, theme))
            .children(["disabled", "loading"].map(|id| {
                Dropdown::new(
                    Button::new(id)
                        .label("请选择")
                        .disabled(id == "disabled")
                        .loading(id == "loading"),
                    id,
                )
                .menu(
                    DropdownMenu::single(id, 0, |_, _, _| {}).option("blocked", "不可用", 0),
                    theme,
                )
            }))
    }
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("缺少控件：{id}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

#[gpui::test]
fn single_and_multiple_share_layout_and_report_controlled_values(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.run_until_parked();
    for id in ["disabled", "loading"] {
        click(cx, id);
        assert!(cx.debug_bounds("blocked").is_none());
    }
    click(cx, "one");
    let row = cx.debug_bounds("first").unwrap();
    let label = cx.debug_bounds("first-label").unwrap();
    let dot = cx.debug_bounds("first-dot").unwrap();
    assert!(cx.debug_bounds("first-check").is_none());
    assert!(dot.left() > label.right());
    assert_eq!(dot.center().y, row.center().y);
    assert_eq!(
        label.left(),
        cx.debug_bounds("second-label").unwrap().left()
    );
    assert!(cx.debug_bounds("second-dot").is_none());
    click(cx, "second");
    assert!(cx.debug_bounds("single-options").is_none());
    cx.update(|_, cx| assert_eq!(view.read(cx).single, 1));
    click(cx, "one");
    assert!(cx.debug_bounds("first-dot").is_none());
    assert!(cx.debug_bounds("second-dot").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("single-options").is_none());
    click(cx, "many");
    click(cx, "alpha");
    let multi = cx.debug_bounds("alpha").unwrap();
    let check = cx.debug_bounds("alpha-check").unwrap();
    assert_eq!(multi.size, row.size);
    assert_eq!(
        cx.debug_bounds("alpha-label").unwrap().left() - multi.left(),
        label.left() - row.left()
    );
    assert_eq!(multi.right() - check.right(), label.left() - row.left());
    assert_eq!(multi.right() - check.center().x, row.right() - dot.center().x);
    assert_eq!(check.center().y, multi.center().y);
    assert!(cx.debug_bounds("alpha-dot").is_none());
    let icon = cx.debug_bounds("beta-icon").unwrap();
    let beta = cx.debug_bounds("beta").unwrap();
    let gap = cx.update(|_, cx| ThemeManager::current(cx).dimensions.gap);
    assert_eq!(icon.size, gpui::size(px(15.), px(15.)));
    assert_eq!(icon.left() - beta.left(), gap);
    assert_eq!(cx.debug_bounds("beta-label").unwrap().left() - icon.right(), gap);
    assert_eq!(beta.size.height, multi.size.height);
    assert!(cx.debug_bounds("alpha-icon").is_none());
    assert!(cx.debug_bounds("multiple-clear-icon").is_none());
    click(cx, "beta-icon");
    cx.update(|_, cx| assert_eq!(view.read(cx).multiple, [0, 1]));
    assert!(cx.debug_bounds("alpha-check").is_some());
    assert!(cx.debug_bounds("beta-check").is_some());
    click(cx, "alpha");
    cx.update(|_, cx| assert_eq!(view.read(cx).multiple, [1]));
    assert!(cx.debug_bounds("alpha-check").is_none());
    click(cx, "multiple-clear");
    assert!(cx.debug_bounds("multiple-options").is_none());
    cx.update(|_, cx| assert!(view.read(cx).multiple.is_empty()));
}
