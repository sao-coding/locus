//! Tooltips and menus: none over an open menu, and all of them back once it is closed.
use super::ui_tests::{frame, in_window, locus, sqlite, text_named};
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, MouseButton, TestAppContext, point, px};
use locus_core::connection::store::Env;
use rust_i18n::t;
use std::time::Duration;

/// Moves the pointer to the sidebar's "+" and says whether its tooltip shows.
fn plus_shows_its_tooltip(cx: &mut TestAppContext, h: AnyWindowHandle) -> bool {
    in_window(cx, h, |w, cx| {
        w.pointer_move(point(px(640.), px(790.)), None, cx)
    });
    frame(cx, h);
    in_window(cx, h, |w, cx| {
        let plus = w.find("add-conn").bounds().center();
        w.pointer_move(plus, None, cx)
    });
    // Once around the executor, so that the delay's timer is running before time passes.
    frame(cx, h);
    cx.executor().advance_clock(Duration::from_millis(600));
    frame(cx, h);
    in_window(cx, h, |w, _| !w.find_all("tip").is_empty())
}

fn window(cx: &mut TestAppContext) -> (AnyWindowHandle, gpui_kit::Entity<super::Locus>) {
    cx.update(crate::ui::tooltip::watch_menus);
    locus(
        cx,
        1300.,
        vec![
            sqlite("d1", "demo", Env::Dev),
            sqlite("o1", "other", Env::Dev),
        ],
        &["d1", "o1"],
        None,
    )
}

#[gpui_kit::test]
fn tooltips_come_back_when_a_right_click_menu_closes(cx: &mut TestAppContext) {
    let (h, l) = window(cx);
    in_window(cx, h, |w, cx| {
        l.update(cx, |l, cx| {
            let n = l.push_space(w, cx);
            l.spaces[n].name = "Elsewhere".into();
        })
    });
    assert!(plus_shows_its_tooltip(cx, h), "before any menu");
    let menu = |cx: &mut TestAppContext| {
        in_window(cx, h, |w, _| !text_named(w, &t!("sidebar.edit")).is_empty())
    };
    for how in [
        "click elsewhere",
        "escape",
        "choose an item",
        "choose in a submenu",
    ] {
        in_window(cx, h, |w, cx| w.right_click(("conn", 0usize), cx));
        frame(cx, h);
        assert!(menu(cx), "{how}: the menu is open");
        assert!(
            !plus_shows_its_tooltip(cx, h),
            "{how}: not over an open menu"
        );
        match how {
            "escape" => cx.simulate_keystrokes(h, "escape"),
            "click elsewhere" => in_window(cx, h, |w, cx| {
                let away = point(px(640.), px(790.));
                w.pointer_down(away, MouseButton::Left, cx);
                w.pointer_up(away, MouseButton::Left, cx);
            }),
            "choose in a submenu" => {
                in_window(cx, h, |w, cx| {
                    let row = text_named(w, &t!("t4.menu_move_space"))[0]
                        .bounds()
                        .center();
                    w.pointer_move(row, None, cx);
                });
                frame(cx, h);
                assert!(
                    !plus_shows_its_tooltip(cx, h),
                    "{how}: not over an open submenu"
                );
                in_window(cx, h, |w, cx| {
                    let row = text_named(w, &t!("t4.menu_move_space"))[0]
                        .bounds()
                        .center();
                    w.pointer_move(row, None, cx);
                });
                frame(cx, h);
                in_window(cx, h, |w, cx| {
                    let item = text_named(w, "Elsewhere")[0].bounds().center();
                    w.pointer_down(item, MouseButton::Left, cx);
                    w.pointer_up(item, MouseButton::Left, cx);
                });
            }
            _ => in_window(cx, h, |w, cx| {
                let item = text_named(w, &t!("sidebar.remove_conn"))[0]
                    .bounds()
                    .center();
                w.pointer_down(item, MouseButton::Left, cx);
                w.pointer_up(item, MouseButton::Left, cx);
            }),
        }
        frame(cx, h);
        assert!(!menu(cx), "{how}: the menu is closed");
        assert!(plus_shows_its_tooltip(cx, h), "{how}: the tooltip is back");
    }
}

/// The kit's table makes a menu of its own at every right click. Locus leaves it empty, so it
/// is never shown and never closed.
#[gpui_kit::test]
fn a_right_click_in_a_table_leaves_tooltips_alone(cx: &mut TestAppContext) {
    use locus_core::connection::db::ColumnMeta;
    let (h, view) = window(cx);
    let cols = vec![ColumnMeta {
        name: "id".into(),
        type_name: "TEXT".into(),
        nullable: None,
        origin: None,
    }];
    in_window(cx, h, |window, cx| {
        view.update(cx, |l, cx| {
            l.add_table_view("d1".into(), "main".into(), "users".into(), window, cx);
        });
        let tab = view.read(cx).active_tab(cx);
        tab.update(cx, |t, cx| t.test_push_columns(cols, window, cx));
        let table = tab.read(cx).current_table().unwrap().clone();
        table.update(cx, |t, cx| t.refresh(cx));
    });
    frame(cx, h);
    in_window(cx, h, |w, cx| {
        let head = w.find(("th", 0usize)).bounds();
        let body = point(head.center().x, head.bottom() + px(60.));
        w.pointer_move(body, None, cx);
        w.pointer_down(body, MouseButton::Right, cx);
        w.pointer_up(body, MouseButton::Right, cx);
    });
    frame(cx, h);
    assert!(plus_shows_its_tooltip(cx, h));
}

#[gpui_kit::test]
fn a_long_tooltip_wraps_inside_the_window(cx: &mut TestAppContext) {
    cx.update(crate::ui::tooltip::watch_menus);
    let long = "analytics_production_replica_".repeat(8);
    let conns = vec![sqlite("d1", &long, Env::Prod)];
    let (h, _) = locus(cx, 720., conns, &["d1"], Some("d1"));
    in_window(cx, h, |w, cx| {
        let row = w.find(("conn", 0usize)).bounds().center();
        w.pointer_move(row, None, cx)
    });
    frame(cx, h);
    cx.executor().advance_clock(Duration::from_millis(600));
    frame(cx, h);
    let text = in_window(cx, h, |w, _| w.find("tip-text").bounds());
    assert!(text.size.width <= px(420.5), "{text:?}");
    assert!(text.size.height > px(30.), "wrapped: {text:?}");
    assert!(
        text.left() >= px(0.) && text.right() <= px(720.),
        "{text:?}"
    );
}
