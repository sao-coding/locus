//! Changing shortcuts and the header's buttons in Settings, with real clicks and keys.
use super::ui_inspect::{assert_clean, assert_left_aligned, assert_v_centers_aligned, bounds};
use super::ui_tests::{frame, in_window, locus, sqlite};
use super::*;
use crate::settings::page::Cat;
use crate::shell::keymap::{command_keys, first_key};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, TestAppContext};
use locus_core::connection::store::Env;
// `super::*` brings GPUI's `test` macro.
use std::prelude::v1::test;

fn frames(cx: &mut TestAppContext, h: AnyWindowHandle) {
    for _ in 0..4 {
        frame(cx, h);
    }
}

fn open_cat(cx: &mut TestAppContext, w: f32, cat: Cat) -> (AnyWindowHandle, Entity<Locus>) {
    let (h, l) = locus(
        cx,
        w,
        vec![sqlite("d1", "demo", Env::Dev)],
        &["d1"],
        Some("d1"),
    );
    in_window(cx, h, |window, cx| {
        l.update(cx, |l, cx| l.open_settings_cat(cat, window, cx))
    });
    frames(cx, h);
    (h, l)
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let id = SharedString::from(id.to_string());
    in_window(cx, h, |w, cx| w.click(id, cx));
    frames(cx, h);
}

fn press(cx: &mut TestAppContext, h: AnyWindowHandle, keys: &str) {
    cx.simulate_keystrokes(h, keys);
    frames(cx, h);
}

fn keys(cx: &mut TestAppContext, s: Shortcut) -> String {
    cx.update(|cx| command_keys(s, cx))
}

fn shown(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    in_window(cx, h, |w, _| !w.find_all(id).is_empty())
}

#[gpui_kit::test]
fn f5_runs_and_the_button_names_ctrl_enter(cx: &mut TestAppContext) {
    let (_, _l) = open_cat(cx, 1300., Cat::General);
    assert_eq!(keys(cx, Shortcut::Run), "Ctrl+Enter / F5");
    assert_eq!(cx.update(|cx| first_key(Shortcut::Palette, cx)), "Ctrl+K");
}

#[gpui_kit::test]
fn a_shortcut_is_added_taken_over_reset_and_undone(cx: &mut TestAppContext) {
    let (h, _l) = open_cat(cx, 1300., Cat::Shortcuts);
    click(cx, h, "key-add-Run");
    press(cx, h, "f9");
    assert_eq!(keys(cx, Shortcut::Run), "F9 / Ctrl+Enter / F5");
    assert!(!shown(cx, h, "key-listening"), "done after one key");

    // Not one to use, then one of another command, which has to be confirmed.
    click(cx, h, "key-add-Run");
    press(cx, h, "ctrl-c");
    assert!(shown(cx, h, "key-listening") && !shown(cx, h, "key-take"));
    press(cx, h, "ctrl-e");
    assert_eq!(keys(cx, Shortcut::Explain), "Ctrl+E", "not before a yes");
    click(cx, h, "key-take");
    assert_eq!(keys(cx, Shortcut::Run), "Ctrl+E / F9 / Ctrl+Enter / F5");
    assert_eq!(keys(cx, Shortcut::Explain), "");

    // A click on a key replaces it.
    click(cx, h, "key-chip-Run-f9");
    press(cx, h, "f10");
    assert_eq!(keys(cx, Shortcut::Run), "F10 / Ctrl+E / Ctrl+Enter / F5");
    click(cx, h, "key-cut-Run-ctrl-enter");
    assert_eq!(keys(cx, Shortcut::Run), "F10 / Ctrl+E / F5");

    click(cx, h, "reset-key-Explain");
    assert_eq!(keys(cx, Shortcut::Explain), "Ctrl+E");
    assert_eq!(keys(cx, Shortcut::Run), "F10 / F5");
    click(cx, h, "reset-page");
    assert_eq!(keys(cx, Shortcut::Run), "Ctrl+Enter / F5");
    in_window(cx, h, |w, cx| {
        let undo = (0..9usize)
            .rev()
            .find(|i| w.try_find(("toast-do", *i)).is_some());
        w.click(("toast-do", undo.expect("a toast with Undo")), cx);
    });
    frames(cx, h);
    assert_eq!(keys(cx, Shortcut::Run), "F10 / F5");
}

#[gpui_kit::test]
fn esc_and_leaving_the_page_end_the_wait_for_a_key(cx: &mut TestAppContext) {
    let (h, l) = open_cat(cx, 1300., Cat::Shortcuts);
    click(cx, h, "key-add-Run");
    press(cx, h, "escape");
    assert!(!shown(cx, h, "key-listening"));

    // Another tab comes to the front: its keys are not swallowed.
    click(cx, h, "key-add-Run");
    let first = cx.update(|cx| l.read(cx).space().tabs[0].read(cx).id.clone());
    in_window(cx, h, |window, cx| {
        l.update(cx, |l, cx| l.show_tab(&first, window, cx))
    });
    frames(cx, h);
    let tabs = |cx: &mut TestAppContext| cx.update(|cx| l.read(cx).space().tabs.len());
    let before = tabs(cx);
    press(cx, h, "ctrl-t");
    assert_eq!(tabs(cx), before + 1);
    assert_eq!(keys(cx, Shortcut::NewTab), "Ctrl+T");
}

/// The keys stand beside a name that leaves room for them, and end at the same edge as the
/// others where they do not.
#[gpui_kit::test]
fn keys_stand_beside_the_name(cx: &mut TestAppContext) {
    for w in [1300., 1180., 880.] {
        let (h, _l) = open_cat(cx, w, Cat::Shortcuts);
        in_window(cx, h, |win, _| {
            let label = bounds(win, "key-TxCommit-label");
            let chip = bounds(win, "key-chip-TxCommit-ctrl-alt-enter");
            // At 880 the two do not fit in one line.
            if w > 1000. {
                assert_v_centers_aligned(&[("name", label), ("key", chip)], 1.);
            }
            let edge = bounds(win, "key-add-TxCommit").right();
            for id in ["key-add-Run", "key-add-Cancel", "key-add-RunScript"] {
                let right = bounds(win, id).right();
                assert!((right - edge).abs() < px(1.), "{w} {id}: {right} {edge}");
            }
        });
    }
}

/// Waiting for a key, refusing one and asking about one fit at every width.
#[gpui_kit::test]
fn sweep_waiting_for_a_key(cx: &mut TestAppContext) {
    for w in [1300., 880., 720.] {
        let (h, _l) = open_cat(cx, w, Cat::Shortcuts);
        click(cx, h, "key-add-Run");
        for (name, key) in [
            ("wait", ""),
            ("refused", "ctrl-shift-k"),
            ("taken", "ctrl-e"),
        ] {
            if !key.is_empty() {
                press(cx, h, key);
            }
            in_window(cx, h, |w, _| {
                assert_clean(w, name);
                let chip = bounds(w, "key-chip-Run-ctrl-enter");
                let add = bounds(w, "key-add-Run");
                assert_v_centers_aligned(&[("key", chip), ("add", add)], 0.5);
            });
        }
    }
}

#[gpui_kit::test]
fn a_button_is_added_moved_and_used(cx: &mut TestAppContext) {
    let (h, l) = open_cat(cx, 1300., Cat::Toolbar);
    click(cx, h, "tool-add-OpenSaved");
    click(cx, h, "tool-cut-Find");
    click(cx, h, "tool-up-OpenSaved");
    in_window(cx, h, |w, cx| {
        assert_clean(w, "toolbar page");
        assert_left_aligned(
            &[
                ("first", bounds(w, "tool-row-Explain")),
                ("last", bounds(w, "tool-row-Save")),
            ],
            0.5,
        );
        let on = crate::settings::get(cx).toolbar.clone();
        let want = ["Explain", "Format", "OpenSaved", "Save"].map(String::from);
        assert_eq!(on, Some(want.into()));
    });
    let first = cx.update(|cx| l.read(cx).space().tabs[0].read(cx).id.clone());
    in_window(cx, h, |window, cx| {
        l.update(cx, |l, cx| l.show_tab(&first, window, cx))
    });
    frames(cx, h);
    in_window(cx, h, |w, _| {
        assert_clean(w, "header with other buttons");
        assert!(w.find_all("find").is_empty());
        let (a, b) = (bounds(w, "tool-open-saved"), bounds(w, "header-save"));
        assert!(a.right() < b.left());
        assert_v_centers_aligned(&[("saved", a), ("save", b)], 0.5);
    });
    click(cx, h, "tool-open-saved");
    cx.update(|cx| {
        let l = l.read(cx);
        let page = l.active_tab(cx).read(cx).pageslot.kind;
        assert_eq!(page, Some(locus_core::workspace::spaces::TabPage::Saved));
    });
    cx.update(|cx| cx.set_global(crate::settings::AppSettings(Default::default())));
}

/// The most and the fewest buttons, in wide and narrow windows.
#[gpui_kit::test]
fn sweep_header_with_many_and_no_buttons(cx: &mut TestAppContext) {
    let all: Vec<String> = toolbar::TOOLS.iter().map(|t| t.name.to_string()).collect();
    let default = ["Explain", "Format", "Find", "Save"].map(String::from);
    for (names, env) in [
        (all.clone(), Env::Dev),
        (all, Env::Prod),
        (default.to_vec(), Env::Prod),
        (Vec::new(), Env::Dev),
    ] {
        let (h, _l) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", env)],
            &["d1"],
            Some("d1"),
        );
        for w in [1500., 1100., 880., 720.] {
            in_window(cx, h, |_, cx| {
                crate::settings::update(cx, |s| s.toolbar = Some(names.clone()));
                cx.refresh_windows();
            });
            cx.simulate_window_resize(h, size(px(w), px(800.)));
            frames(cx, h);
            in_window(cx, h, |win, _| {
                assert_clean(win, &format!("{} buttons at {w}", names.len()));
                let (run, panel) = (bounds(win, "run-split"), bounds(win, "panel-toggle"));
                assert!(run.right() < panel.left());
                assert!(f32::from(panel.right()) <= w, "off the window at {w}");
                let rest = !win.find_all("tools-rest").is_empty();
                // With its English words the full header needs more than 1100 px.
                let fit = if names.len() > 4 { 1500. } else { 1200. };
                // A folded transaction mode is offered there too.
                let moded = !win.find_all("tx-mode").is_empty();
                assert_eq!(
                    rest,
                    !moded || (!names.is_empty() && w < fit),
                    "menu at {w}"
                );
            });
        }
    }
    cx.update(|cx| cx.set_global(crate::settings::AppSettings(Default::default())));
}

/// Connections with the same name are told apart by their environment, also in long rows.
#[gpui_kit::test]
fn the_connection_menu_shows_environments(cx: &mut TestAppContext) {
    let long = "a connection with a name much longer than a menu has room for in one row";
    let (h, _l) = locus(
        cx,
        1300.,
        vec![
            sqlite("a", "orders", Env::Prod),
            sqlite("b", "orders", Env::Dev),
            sqlite("c", long, Env::Staging),
        ],
        &["a", "b", "c"],
        Some("b"),
    );
    frames(cx, h);
    click(cx, h, "conn-picker");
    in_window(cx, h, |w, _| {
        assert_clean(w, "connection menu");
        let tags: Vec<_> = (0..3usize)
            .map(|i| w.find(("menu-tag", i)).bounds())
            .collect();
        let panel = bounds(w, "popup-menu");
        for t in &tags {
            assert_eq!(t.right(), tags[0].right(), "one right edge");
            assert!(t.right() < panel.right());
        }
    });
}
