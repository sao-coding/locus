//! Rows of the sidebar's tab list: their height, and tabs dropped on them with a real drag.
use super::tab_list::RowDrop;
use super::ui_inspect::{assert_clean, assert_left_aligned};
use super::ui_tests::{frame, in_window, locus, sqlite};
use super::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, PlatformInput, TestAppContext};
use locus_core::connection::store::Env;
// `super::*` brings GPUI's `test` macro.
use std::prelude::v1::test;

fn frames(cx: &mut TestAppContext, h: AnyWindowHandle) {
    // The focus glides: wait it out.
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(200));
        frame(cx, h);
    }
}

/// Tabs t0.. on the given connections, the first one in front, in the order of the list.
fn open(cx: &mut TestAppContext, on: &[&str]) -> (AnyWindowHandle, Entity<Locus>, Vec<String>) {
    let conns = vec![
        sqlite("d1", "demo", Env::Dev),
        sqlite("d2", "other", Env::Prod),
    ];
    let (h, l) = locus(cx, 1300., conns, &["d1", "d2"], Some(on[0]));
    in_window(cx, h, |window, cx| {
        l.update(cx, |l, cx| {
            for c in &on[1..] {
                l.new_tab_on(Some(c.to_string()), window, cx);
            }
            let first = l.space().tabs[0].read(cx).id.clone();
            l.show_tab(&first, window, cx);
        })
    });
    frames(cx, h);
    let ids = listed(&l, cx);
    (h, l, ids)
}

fn listed(l: &Entity<Locus>, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| {
        let tabs = l.read(cx).listed_tabs(cx);
        tabs.iter().map(|(_, t)| t.read(cx).id.clone()).collect()
    })
}

fn panes(l: &Entity<Locus>, id: &str, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| {
        let g = l.read(cx).space().groups.group_of(id);
        g.map(|g| g.panes.clone()).unwrap_or_default()
    })
}

fn at(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> Bounds<Pixels> {
    let id = id.into();
    in_window(cx, h, |w, _| w.find(id).bounds())
}

fn row(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) -> Bounds<Pixels> {
    at(cx, h, SharedString::from(format!("tab-{id}")))
}

/// Drags from the middle of `from` to height `y` (0 to 1) of `to`; whether a hint showed.
fn drag(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    from: Bounds<Pixels>,
    to: Bounds<Pixels>,
    y: f32,
) -> bool {
    let send = |cx: &mut TestAppContext, e: PlatformInput| {
        in_window(cx, h, |w, cx| {
            w.dispatch_event(e, cx);
        });
        frame(cx, h);
    };
    let start = from.center();
    let end = point(to.center().x, to.top() + to.size.height * y);
    let button = MouseButton::Left;
    let mv = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(button),
            modifiers: Default::default(),
        })
    };
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: start,
            click_count: 1,
            ..Default::default()
        }),
    );
    for p in [point(start.x + px(6.), start.y), end, end] {
        send(cx, mv(p));
    }
    let hint = in_window(cx, h, |w, _| w.try_find("row-drop").is_some());
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: end,
            click_count: 1,
            ..Default::default()
        }),
    );
    frames(cx, h);
    hint
}

#[test]
fn the_edges_of_a_row_move_and_the_middle_splits() {
    use RowDrop::*;
    let all = |moves, splits| [0.1, 0.4, 0.6, 0.9].map(|y| RowDrop::at(y, moves, splits));
    assert_eq!(
        all(true, true),
        [Some(Before), Some(Split), Some(Split), Some(After)]
    );
    assert_eq!(
        all(true, false),
        [Some(Before), Some(Before), Some(After), Some(After)]
    );
    assert_eq!(all(false, true), [Some(Split); 4]);
    assert_eq!(all(false, false), [None; 4]);
}

/// Selecting a tab moves no other row; a split and its panes are as high as tabs are.
#[gpui_kit::test]
fn every_row_has_the_same_height(cx: &mut TestAppContext) {
    let (h, l, ids) = open(cx, &["d1", "d1", "d1", "d2"]);
    let tops = |cx: &mut TestAppContext| {
        ids.iter()
            .map(|id| row(cx, h, id))
            .inspect(|b| assert_eq!(b.size.height, px(scale::H_ROW)))
            .map(|b| b.top())
            .collect::<Vec<_>>()
    };
    let before = tops(cx);
    in_window(cx, h, |w, cx| {
        l.update(cx, |l, cx| l.show_tab(&ids[1], w, cx))
    });
    frames(cx, h);
    assert_eq!(tops(cx), before);

    in_window(cx, h, |w, cx| {
        l.update(cx, |l, cx| l.split_with(&ids[1], &ids[0], w, cx))
    });
    let gid = cx.update(|cx| l.read(cx).space().groups.0[0].id.clone());
    for open in [true, false] {
        in_window(cx, h, |_, cx| {
            l.update(cx, |l, cx| {
                l.space_mut().groups.0[0].open = open;
                cx.notify();
            })
        });
        frames(cx, h);
        let head = at(cx, h, SharedString::from(format!("grp-{gid}")));
        assert_eq!(head.size.height, px(scale::H_ROW));
        let plain = row(cx, h, &ids[2]);
        assert_left_aligned(&[("split", head), ("tab", plain)], 0.5);
        if open {
            let segs = [0usize, 1].map(|i| at(cx, h, ("seg", i)));
            assert!(segs.iter().all(|s| s.size.height == px(scale::H_ROW)));
        }
        // One step from row to row all the way down.
        let rows = if open { 3. } else { 1. };
        let step = f32::from(plain.top() - head.top()) / rows;
        assert!((step - scale::H_ROW - 1.).abs() <= 0.5, "step {step}");
        in_window(cx, h, |w, _| assert_clean(w, "split-rows"));
    }
}

/// The dot of a connection and that of its tabs' header are one column.
#[gpui_kit::test]
fn connection_dots_share_a_column(cx: &mut TestAppContext) {
    let (h, _, _) = open(cx, &["d1", "d2"]);
    let dots = [
        at(cx, h, ("conn-dot", 0usize)),
        at(cx, h, ("conn-dot", 1usize)),
        at(cx, h, ("tab-group-dot", 0usize)),
        at(cx, h, ("tab-group-dot", 1usize)),
    ];
    for d in dots {
        assert_left_aligned(&[("first", dots[0]), ("dot", d)], 0.5);
        assert_eq!(d.size, dots[0].size);
    }
}

#[gpui_kit::test]
fn a_tab_dropped_on_the_middle_of_another_splits(cx: &mut TestAppContext) {
    let (h, l, ids) = open(cx, &["d1", "d1", "d1", "d2"]);
    let [a, b, c, other] = [0, 1, 2, 3].map(|i| ids[i].clone());
    let (from, to) = (row(cx, h, &c), row(cx, h, &a));
    assert!(drag(cx, h, from, to, 0.5));
    assert_eq!(panes(&l, &a, cx), [a.clone(), c.clone()]);
    assert_eq!(listed(&l, cx), [&a, &c, &b, &other].map(Clone::clone));
    assert_eq!(cx.update(|cx| l.read(cx).space().panes().len()), 2);

    // Another connection's tab can only join, wherever on the row it is dropped.
    let (from, to) = (row(cx, h, &other), row(cx, h, &b));
    assert!(drag(cx, h, from, to, 0.05));
    assert_eq!(panes(&l, &b, cx), [b.clone(), other.clone()]);
    // The first split is as it was.
    assert_eq!(panes(&l, &a, cx), [a, c]);
}

#[gpui_kit::test]
fn a_tab_dropped_on_an_edge_moves(cx: &mut TestAppContext) {
    let (h, l, ids) = open(cx, &["d1", "d1", "d1"]);
    let [a, b, c] = [0, 1, 2].map(|i| ids[i].clone());
    let (from, to) = (row(cx, h, &a), row(cx, h, &c));
    assert!(drag(cx, h, from, to, 0.95));
    assert_eq!(listed(&l, cx), [&b, &c, &a].map(Clone::clone));
    let (from, to) = (row(cx, h, &a), row(cx, h, &b));
    assert!(drag(cx, h, from, to, 0.05));
    assert_eq!(listed(&l, cx), [&a, &b, &c].map(Clone::clone));
    assert!(panes(&l, &a, cx).is_empty());
    // On itself: nothing.
    let from = row(cx, h, &a);
    assert!(!drag(cx, h, from, from, 0.5));
    assert_eq!(listed(&l, cx), [a, b, c]);
}

/// Settings never joins a split; its row can still be moved.
#[gpui_kit::test]
fn a_page_dropped_on_a_tab_does_not_split(cx: &mut TestAppContext) {
    let (h, l, ids) = open(cx, &["d1", "d1"]);
    in_window(cx, h, |w, cx| {
        l.update(cx, |l, cx| {
            l.open_settings_cat(crate::settings::page::Cat::General, w, cx)
        })
    });
    frames(cx, h);
    let page = cx.update(|cx| l.read(cx).space().focused_tab_id());
    let (from, to) = (row(cx, h, &page), row(cx, h, &ids[0]));
    drag(cx, h, from, to, 0.4);
    assert!(panes(&l, &ids[0], cx).is_empty());
    let (from, to) = (row(cx, h, &ids[1]), row(cx, h, &page));
    drag(cx, h, from, to, 0.5);
    assert!(panes(&l, &page, cx).is_empty());
}
