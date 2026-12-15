use super::*;
use gpui::{Entity, Modifiers, ScrollDelta, ScrollEvent, VisualTestContext, point};

struct Fixture {
    app: Entity<ModStudioApp>,
    hits: usize,
}
impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .on_any_mouse_down(cx.listener(|this, _, _, _| this.hits += 1))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.hits += 1),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.hits += 1),
            )
            .on_scroll(cx.listener(|this, _, _, _| this.hits += 1))
            .child(self.app.clone())
    }
}

fn attempt(cx: &mut VisualTestContext) {
    let p = point(px(32.), px(90.));
    let mods = Modifiers::default();
    cx.simulate_event(ScrollEvent {
        position: p,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(p, MouseButton::Right, mods);
    cx.simulate_mouse_up(p, MouseButton::Right, mods);
    cx.simulate_click(p, mods);
}

#[gpui::test]
fn overlay_interactions(cx: &mut gpui::TestAppContext) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        theme::apply_ntemm_theme(cx);
    });
    let mut handles = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let app = cx.new(|cx| {
            ModStudioApp::new(window, cx, rt.handle().clone(), SavedWindowState::default())
        });
        let fixture = cx.new(|_| Fixture {
            app: app.clone(),
            hits: 0,
        });
        handles = Some((app, fixture.clone()));
        gpui::base::Root::new(fixture, window, cx)
    });
    let (app, fixture) = handles.unwrap();
    let edit = |cx: &mut VisualTestContext,
                f: fn(&mut ModStudioApp, &mut Window, &mut Context<ModStudioApp>)| {
        cx.update(|w, c| {
            app.update(c, |a, c| {
                f(a, w, c);
                c.notify();
            })
        });
        cx.run_until_parked();
    };
    let hits = |cx: &mut VisualTestContext| {
        cx.update(|_, c| fixture.update(c, |a, _| std::mem::take(&mut a.hits)))
    };
    cx.run_until_parked();
    cx.update(|_, c| assert!(app.read(c).workbench.spine.renderer.is_none()));
    attempt(cx);
    assert_eq!(hits(cx), 5);
    edit(cx, |a, w, c| {
        w.focus(&a.mod_lib.search_input.focus_handle(c), c)
    });
    edit(cx, |a, w, c| {
        a.open_modal_with_text(
            ActiveModal::RenameMod {
                mod_name: "abc".into(),
            },
            "abc",
            w,
            c,
        )
    });
    cx.update(|w, c| assert!(app.read(c).modal.text_input.focus_handle(c).is_focused(w)));
    for key in ["tab", "shift-tab", "f9"] {
        cx.simulate_keystrokes(key);
        cx.update(|w, c| {
            assert!(app.read(c).overlay_focus.contains_focused(w, c) && !app.read(c).chrome_hidden)
        });
    }
    attempt(cx);
    assert_eq!(hits(cx), 0);
    cx.simulate_keystrokes("escape");
    cx.update(|_, c| assert!(!app.read(c).modal.is_open()));
    edit(cx, |a, _, _| a.modal.close(Instant::now(), true));
    cx.update(|w, c| {
        assert!(
            app.read(c)
                .mod_lib
                .search_input
                .focus_handle(c)
                .is_focused(w)
        )
    });
    edit(cx, |a, _, _| {
        a.mod_lib.backups_unavailable = false;
        a.config.categories = vec!["角色".into()];
        a.mod_lib.selected_category = modstudio_mods::logic::ALL_CATEGORY.into();
        a.mod_lib.mods = (0..100)
            .map(|index| modstudio_mods::ModInfo {
                name: format!("角色-组{index:03}-A"),
                source_path: String::new(),
                files: vec![],
                size_bytes: 0,
                imported_at: String::new(),
                installed: false,
                installation: None,
                invalid: false,
                sub_mods: None,
            })
            .collect();
        a.mod_lib.mark_filter_changed();
    });
    let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
    assert!(cx.debug_bounds("mod-row-角色-组099-A").is_none());
    cx.simulate_event(ScrollEvent {
        position: row.center(),
        delta: ScrollDelta::Lines(point(0., -30.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
    edit(cx, |a, w, c| {
        a.mod_lib
            .search_input
            .update(c, |input, c| input.set_value("099", w, c))
    });
    let row = cx.debug_bounds("mod-row-角色-组099-A").unwrap();
    cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::default());
    cx.update(|_, c| assert!(app.read(c).mod_lib.is_context_menu_open()));
    hits(cx);
    let outside = point(px(32.), px(540.));
    cx.simulate_event(ScrollEvent {
        position: outside,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
    cx.update(|_, c| assert!(!app.read(c).mod_lib.is_context_menu_open()));
    assert_eq!(hits(cx), 0);
    edit(cx, |a, _, _| {
        a.mod_lib
            .open_context_menu("角色-组099-A".into(), 200., 160., Instant::now(), true)
    });
    cx.simulate_click(point(px(240.), px(178.)), Modifiers::default());
    cx.update(|_, c| {
        assert_eq!(
            app.read(c).mod_lib.selected_mod_name.as_deref(),
            Some("角色-组099-A")
        )
    });
    edit(cx, |a, _, _| {
        a.mod_lib.close_context_menu(Instant::now(), true);
        a.mod_lib.toggle_detail_more(Instant::now(), true);
    });
    cx.simulate_keystrokes("escape");
    cx.update(|_, c| {
        assert!(app.read(c).mod_lib.is_detail_open() && !app.read(c).mod_lib.is_detail_more_open())
    });
    edit(cx, |a, _, _| {
        a.mod_lib.close_detail(Instant::now(), true);
        a.active_page = AppPage::Settings;
        a.settings.section = SettingsSection::Preferences;
    });
    edit(cx, |a, _, _| a.settings.group_picker_open = true);
    cx.update(|_, c| assert!(app.read(c).top_overlay == Some(Overlay::GroupPicker)));
    cx.simulate_event(ScrollEvent {
        position: outside,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
    cx.update(|_, c| assert!(!app.read(c).settings.group_picker_open));
    edit(cx, |a, _, _| a.settings.group_picker_open = true);
    cx.simulate_click(outside, Modifiers::default());
    cx.update(|_, c| assert!(!app.read(c).settings.group_picker_open));
    assert_eq!(hits(cx), 0);
    edit(cx, |a, _, c| {
        use modstudio_mods::operations::{BatchInstall, InstallConflict, InstallScope};
        let names: Vec<_> = (0..5).map(|i| format!("角色-组{}-{i}", i / 2)).collect();
        a.mod_lib.selected_batch = names.iter().cloned().collect();
        a.install_batch(
            BatchInstall {
                conflicts: names
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(idx, items)| InstallConflict {
                        category: "角色".into(),
                        group: format!("组{idx}"),
                        selected: None,
                        candidates: items.iter().map(|name| (name.clone(), false)).collect(),
                    })
                    .collect(),
                scope: InstallScope::Selected(names),
            },
            c,
        );
    });
    for selector in ["install-choice-1", "install-choice-next"] {
        let bounds = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    }
    edit(cx, |a, _, _| {
        let Some(ActiveModal::InstallChoice { request, selection }) = a.modal.active_mut() else {
            panic!()
        };
        assert_eq!(request.pending().unwrap().0, 1);
        assert_eq!(request.conflicts[0].selected.as_deref(), Some("角色-组0-1"));
        assert!(selection.is_none());
    });
    cx.simulate_keystrokes("escape");
    edit(cx, |a, _, _| {
        assert!(!a.modal.is_open() && a.busy_activity.is_none());
        assert_eq!(a.mod_lib.selected_batch.len(), 5);
        a.modal.close(Instant::now(), true);
    });
    edit(cx, |a, _, _| {
        for name in ["A.zip", "B.7z"] {
            a.community
                .ayaka_download_tx
                .send(crate::hosted_webview::InterceptedDownload {
                    url: format!("https://example.invalid/{name}"),
                    suggested_file_name: name.into(),
                })
                .unwrap();
        }
    });
    for expected in ["A.zip", "B.7z"] {
        cx.update(|w, c| {
            app.update(c, |a, c| {
                let Some(ActiveModal::CommunityDownload { file_name, .. }) = a.modal.active_mut()
                else {
                    panic!()
                };
                assert_eq!(file_name, expected);
                assert!(a.modal.text_input.focus_handle(c).is_focused(w));
            })
        });
        cx.simulate_keystrokes("escape");
        edit(cx, |a, _, _| a.modal.close(Instant::now(), true));
    }
    cx.update(|_, c| assert!(!app.read(c).modal.is_open()));
    edit(cx, |a, _, _| {
        a.modal.open(
            ActiveModal::ClearCache {
                selection: vec![],
                clearing: true,
            },
            Instant::now(),
            true,
        )
    });
    cx.simulate_keystrokes("escape");
    attempt(cx);
    assert_eq!(hits(cx), 0);
    cx.update(|_, c| assert!(app.read(c).modal.is_open()));
    edit(cx, |a, _, _| a.modal.close(Instant::now(), false));
    attempt(cx);
    assert_eq!(hits(cx), 0);
}
