//! The title bar and the card headers under it, measured.
use super::ui_inspect::{assert_clean, assert_v_centers_aligned, bounds, dump_to_file};
use super::ui_tests::{frame, in_window, locus, sqlite, text_named};
use super::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, Bounds, TestAppContext};
use locus_core::connection::store::Env;
// `super::*` brings GPUI's `test` macro.
use std::prelude::v1::test;

const WIDTHS: [f32; 7] = [720., 800., 900., 1000., 1200., 1440., 1600.];

fn frames(cx: &mut TestAppContext, h: AnyWindowHandle) {
    for _ in 0..4 {
        frame(cx, h);
    }
}

fn open(cx: &mut TestAppContext, w: f32, env: Env) -> (AnyWindowHandle, Entity<Locus>) {
    let (h, l) = locus(
        cx,
        w,
        vec![sqlite("d1", "訂單測試資料庫", env)],
        &["d1"],
        Some("d1"),
    );
    frames(cx, h);
    (h, l)
}

fn resize(cx: &mut TestAppContext, h: AnyWindowHandle, w: f32) {
    cx.simulate_window_resize(h, size(px(w), px(800.)));
    frames(cx, h);
}

fn set(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    l: &Entity<Locus>,
    sidebar: SidebarMode,
    panel: bool,
) {
    l.update(cx, |l, cx| {
        l.set_sidebar_mode(sidebar, cx);
        l.set_right_panel(panel.then_some(RightPanel::Schema), cx);
    });
    frames(cx, h);
}

fn manual_open(cx: &mut TestAppContext, h: AnyWindowHandle, l: &Entity<Locus>) {
    cx.update(|cx| {
        let tab = l.read(cx).active_tab(cx);
        tab.update(cx, |t, cx| {
            t.tx.mode = locus_core::query::txn::TxMode::Manual;
            t.tx.open = true;
            t.tx.statements = 3;
            cx.notify();
        });
        l.update(cx, |_, cx| cx.notify());
    });
    frames(cx, h);
}

fn found(w: &Window, id: &'static str) -> Option<Bounds<Pixels>> {
    w.try_find(id).map(|e| e.bounds())
}

/// Everything the query header can hold.
const HEADER: [&str; 14] = [
    "toggle-sidebar",
    "conn-picker",
    "crumb-title",
    "mode-chip",
    "tx-mode",
    "tx-pill",
    "tx-commit-btn",
    "tx-rollback-btn",
    "conn-state",
    "run-split",
    "explain",
    "header-save",
    "tools-rest",
    "panel-toggle",
];

/// The header stays inside its card, its two end buttons equally far from the edges, and
/// all of it on one centre line.
fn check_header(window: &Window, what: &str) {
    let head = bounds(window, "card-header");
    // The card ends 8 px inside the window.
    let edge = window.viewport_size().width - px(scale::S4);
    assert!(
        head.right() <= edge,
        "{what}: header {head:?} past {edge:?}"
    );
    let shown: Vec<(&str, Bounds<Pixels>)> = HEADER
        .iter()
        .filter_map(|id| Some((*id, found(window, id)?)))
        .collect();
    for (id, b) in &shown {
        assert!(
            b.left() >= head.left() && b.right() <= head.right(),
            "{what}: {id} {b:?} outside the header {head:?}"
        );
    }
    for pair in shown.windows(2) {
        assert!(
            f32::from(pair[0].1.right()) <= f32::from(pair[1].1.left()) + 0.5,
            "{what}: {} {:?} runs into {} {:?}",
            pair[0].0,
            pair[0].1,
            pair[1].0,
            pair[1].1
        );
    }
    let toggle = bounds(window, "toggle-sidebar");
    let panel = bounds(window, "panel-toggle");
    assert_eq!(
        toggle.left() - head.left(),
        head.right() - panel.right(),
        "{what}: the end buttons' distance to the edges"
    );
    assert_v_centers_aligned(&shown, 0.5);
    assert!(
        bounds(window, "conn-picker").size.width >= px(80.),
        "{what}: the connection picker is squashed"
    );
}

#[gpui_kit::test]
fn the_query_header_stays_inside_its_card(cx: &mut TestAppContext) {
    for env in [Env::Dev, Env::Prod] {
        let (h, l) = open(cx, 1600., env);
        for open_tx in [false, true] {
            if open_tx {
                manual_open(cx, h, &l);
            }
            for sidebar in [SidebarMode::Full, SidebarMode::Icons, SidebarMode::Hidden] {
                for panel in [false, true] {
                    set(cx, h, &l, sidebar, panel);
                    for w in WIDTHS {
                        resize(cx, h, w);
                        let what = format!("{env:?} tx {open_tx} {sidebar:?} panel {panel} at {w}");
                        in_window(cx, h, |window, _| {
                            check_header(window, &what);
                            assert_clean(window, &what);
                        });
                    }
                }
            }
        }
        in_window(cx, h, |window, _| window.remove_window());
    }
}

#[gpui_kit::test]
fn a_wide_header_has_words_and_a_narrow_one_icons(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 1600., Env::Dev);
    in_window(cx, h, |w, _| {
        assert!(found(w, "tx-mode").is_some() && found(w, "tools-rest").is_none());
        assert!(found(w, "explain").is_some());
        assert!(bounds(w, "mode-chip").size.width > px(scale::H_CONTROL));
        assert!(bounds(w, "conn-state").size.width > px(scale::S6));
    });
    resize(cx, h, 720.);
    in_window(cx, h, |w, _| {
        assert!(found(w, "tools-rest").is_some() && found(w, "explain").is_none());
        assert_eq!(bounds(w, "conn-state").size.width, px(scale::S6));
    });
}

#[gpui_kit::test]
fn the_title_is_in_the_header_only_while_the_sidebar_is_hidden(cx: &mut TestAppContext) {
    let (h, l) = open(cx, 1440., Env::Dev);
    for (mode, shown) in [
        (SidebarMode::Full, false),
        (SidebarMode::Icons, false),
        (SidebarMode::Hidden, true),
    ] {
        set(cx, h, &l, mode, false);
        in_window(cx, h, |w, _| {
            assert_eq!(found(w, "crumb-title").is_some(), shown, "{mode:?}");
        });
    }
}

#[gpui_kit::test]
fn the_title_bar_is_one_row_with_the_search_in_the_middle(cx: &mut TestAppContext) {
    let (h, l) = open(cx, 1280., Env::Dev);
    let space = l.read_with(cx, |l, _| l.space().name.clone());
    for (w, search_w) in [(1280., 360.), (800., 240.), (720., 240.), (1600., 360.)] {
        resize(cx, h, w);
        in_window(cx, h, |win, _| {
            dump_to_file(win, "title-bar");
            let bar = bounds(win, "title-bar");
            assert_eq!(bar.size.height, px(scale::H_TITLEBAR));
            let search = bounds(win, "title-search");
            assert_eq!(search.size.width, px(search_w));
            assert!(
                (f32::from(search.center().x) - w / 2.).abs() <= 0.5,
                "search at {search:?} in {w}"
            );
            let logo = bounds(win, "title-logo");
            let chip = bounds(win, "space-chip");
            let mut row = vec![("logo", logo), ("chip", chip), ("search", search)];
            if cfg!(target_os = "windows") {
                row.push(("minimize", bounds(win, "win-minimize-face")));
                row.push(("close", bounds(win, "win-close-face")));
            }
            assert_v_centers_aligned(&row, 0.5);
            assert!(
                search.left() - chip.right() >= px(24.),
                "room to drag: {chip:?} {search:?}"
            );
            // The Space is named once, by its chip.
            assert_eq!(
                text_named(win, &space)
                    .iter()
                    .filter(|t| t.bounds().top() < bar.bottom())
                    .count(),
                1
            );
            assert_clean(win, "title bar");
        });
    }
}

#[gpui_kit::test]
fn a_long_space_name_keeps_off_the_search_button(cx: &mut TestAppContext) {
    let (h, l) = open(cx, 720., Env::Dev);
    l.update(cx, |l, cx| {
        l.spaces[0].name = "一個名字非常非常非常非常長的工作空間".into();
        cx.notify();
    });
    frames(cx, h);
    in_window(cx, h, |w, _| {
        let chip = bounds(w, "space-chip");
        let search = bounds(w, "title-search");
        assert!(
            search.left() - chip.right() >= px(24.),
            "{chip:?} {search:?}"
        );
    });
}

#[gpui_kit::test]
fn the_search_button_opens_the_palette(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 1280., Env::Dev);
    in_window(cx, h, |w, cx| w.click("title-search", cx));
    frames(cx, h);
    in_window(cx, h, |w, cx| {
        use gpui_kit::component::WindowExt as _;
        assert!(w.has_active_dialog(cx));
    });
}

/// The click areas run to the window's corner; the hover fill keeps 6 px from it.
#[cfg(target_os = "windows")]
#[gpui_kit::test]
fn caption_buttons_are_hit_up_to_the_corner_and_fill_inside_it(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 1280., Env::Dev);
    in_window(cx, h, |w, _| {
        let bar = bounds(w, "title-bar");
        let [min, max, close] =
            ["win-minimize", "win-maximize", "win-close"].map(|id| bounds(w, id));
        assert_eq!((close.right(), close.top()), (px(1280.), px(0.)));
        for b in [min, max, close] {
            assert_eq!(b.size.height, bar.size.height);
        }
        assert_eq!(min.right(), max.left(), "no dead strip between them");
        assert_eq!(max.right(), close.left());
        let faces =
            ["win-minimize-face", "win-maximize-face", "win-close-face"].map(|id| bounds(w, id));
        for face in faces {
            assert_eq!(face.size, size(px(40.), px(scale::H_CONTROL)));
            assert_eq!(face.top(), px(6.));
        }
        assert_eq!(px(1280.) - faces[2].right(), px(titlebar::CAPTION_EDGE));
        assert_eq!(faces[1].left() - faces[0].right(), px(2.));
        assert_eq!(faces[2].left() - faces[1].right(), px(2.));
    });
}

/// Every measured thing of the header, whichever kind of tab it is for, is inside it.
fn check_inside(window: &Window, what: &str) {
    let head = bounds(window, "card-header");
    let edge = window.viewport_size().width - px(scale::S4);
    assert!(
        head.right() <= edge,
        "{what}: header {head:?} past {edge:?}"
    );
    for e in window.elements() {
        let path = e.path();
        if !e.visible() || !path.iter().any(|p| p.to_string() == "card-header") {
            continue;
        }
        let b = e.bounds();
        assert!(
            b.left() >= head.left() && b.right() <= head.right() + px(0.5),
            "{what}: {:?} {b:?} outside the header {head:?}",
            path.last()
        );
    }
    if let Some(toggle) = found(window, "toggle-sidebar") {
        assert_eq!(toggle.left() - head.left(), px(scale::S4), "{what}");
        // Half a pixel up: the hairline under the header is part of its height.
        let off = f32::from(head.center().y - toggle.center().y);
        assert!(off.abs() <= 1., "{what}: {off}");
    }
}

#[gpui_kit::test]
fn the_other_headers_stay_inside_their_card(cx: &mut TestAppContext) {
    // A table view or diagram shown for the first time connects (a driver thread).
    cx.executor().allow_parking();
    let (h, l) = open(cx, 1600., Env::Prod);
    for kind in ["table", "structure", "diagram", "settings"] {
        in_window(cx, h, |window, cx| {
            l.update(cx, |l, cx| {
                let (c, s, t) = ("d1".to_string(), "main".to_string(), "users".to_string());
                match kind {
                    "table" => drop(l.add_table_view(c, s, t, window, cx)),
                    "structure" => l.open_structure(c, s, t, window, cx),
                    "diagram" => l.open_relations(c, s, t, window, cx),
                    _ => l.open_settings(window, cx),
                }
            })
        });
        frames(cx, h);
        for sidebar in [SidebarMode::Full, SidebarMode::Hidden] {
            set(cx, h, &l, sidebar, true);
            for w in WIDTHS {
                resize(cx, h, w);
                in_window(cx, h, |window, _| {
                    check_inside(window, &format!("{kind} {sidebar:?} at {w}"));
                });
            }
        }
    }
}
