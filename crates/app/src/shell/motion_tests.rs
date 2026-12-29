//! The transitions, with motion on and the clock moved by hand: start, on the way, end,
//! turned back midway, with "reduce motion", and no frames asked for at rest.
use super::Locus;
use super::ui_tests::{frame, in_window, locus, sqlite};
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, Bounds, Context, Entity, Pixels, SharedString, TestAppContext, Window,
};
use locus_core::connection::store::Env;
use std::time::Duration;

struct Harness<'a> {
    cx: &'a mut TestAppContext,
    h: AnyWindowHandle,
    l: Entity<Locus>,
}

impl Harness<'_> {
    /// A window with connections `d1` and `d2`, motion on, at rest.
    fn open(cx: &mut TestAppContext) -> Harness<'_> {
        let conns = vec![
            sqlite("d1", "one", Env::Dev),
            sqlite("d2", "two", Env::Prod),
        ];
        let (h, l) = locus(cx, 1300., conns, &["d1", "d2"], Some("d1"));
        cx.update(|cx| crate::ui::theme::set_reduce_motion(false, cx));
        let mut app = Harness { cx, h, l };
        app.settle();
        app
    }

    /// Runs the frames asked for, as a display would, and returns how many there were.
    fn tick(&mut self, ms: u64) -> usize {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        let asked = in_window(self.cx, self.h, |w, cx| w.simulate_next_frame(cx));
        frame(self.cx, self.h);
        asked
    }

    /// Past the end of every transition.
    fn settle(&mut self) {
        for _ in 0..4 {
            self.tick(400);
        }
    }

    /// Nothing moves, so nothing may ask for a frame.
    fn assert_still(&mut self, what: &str) {
        self.settle();
        for _ in 0..3 {
            assert_eq!(self.tick(16), 0, "{what}: frames asked for at rest");
        }
    }

    fn act(&mut self, f: impl FnOnce(&mut Locus, &mut Window, &mut Context<Locus>)) {
        let l = self.l.clone();
        in_window(self.cx, self.h, |w, cx| l.update(cx, |l, cx| f(l, w, cx)));
        frame(self.cx, self.h);
    }

    fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let id = id.into();
        in_window(self.cx, self.h, |w, cx| w.click(id, cx));
        frame(self.cx, self.h);
    }

    fn bounds(&mut self, id: impl Into<gpui_kit::ElementId>) -> Bounds<Pixels> {
        let id = id.into();
        in_window(self.cx, self.h, |w, _| w.find(id).bounds())
    }

    fn tab_ids(&mut self) -> Vec<String> {
        let l = self.l.clone();
        self.cx.update(|cx| {
            let tabs = l.read(cx).space().tabs.iter();
            tabs.map(|t| t.read(cx).id.clone()).collect()
        })
    }

    fn top_of_tab(&mut self, id: &str) -> f32 {
        f32::from(self.bounds(SharedString::from(format!("tab-{id}"))).top())
    }

    fn reduce_motion(&mut self) {
        self.cx
            .update(|cx| crate::ui::theme::set_reduce_motion(true, cx));
        self.settle();
    }
}

fn between(v: f32, a: f32, b: f32, what: &str) {
    assert!(
        v > a.min(b) && v < a.max(b),
        "{what}: {v} is not between {a} and {b}"
    );
}

#[gpui_kit::test]
fn the_fill_of_the_result_tabs_slides(cx: &mut TestAppContext) {
    let mut app = Harness::open(cx);
    app.act(|l, window, cx| {
        let tab = l.active_tab(cx);
        tab.update(cx, |t, cx| {
            t.test_push_results(&[("a", 7), ("b", 500)], window, cx)
        });
    });
    app.settle();
    let fill = |app: &mut Harness| app.bounds("result-on-fill");
    let tab = |app: &mut Harness, i: usize| app.bounds(("rtab", i));
    let first = fill(&mut app);
    assert_eq!(first, tab(&mut app, 0), "the fill is the selected tab");
    app.assert_still("result strip");

    app.click(("rtab", 1usize));
    let second = tab(&mut app, 1);
    assert_eq!(
        fill(&mut app).left(),
        first.left(),
        "it starts where it was"
    );
    assert!(app.tick(60) > 0, "a running slide asks for frames");
    let midway = fill(&mut app);
    between(
        midway.left().into(),
        first.left().into(),
        second.left().into(),
        "on the way",
    );
    // Turned back: from where it is, not from either end.
    app.click(("rtab", 0usize));
    assert_eq!(fill(&mut app).left(), midway.left(), "no jump");
    app.tick(60);
    between(
        fill(&mut app).left().into(),
        first.left().into(),
        midway.left().into(),
        "on the way back",
    );
    app.settle();
    assert_eq!(fill(&mut app), first);
    app.assert_still("result strip, after");

    app.reduce_motion();
    app.click(("rtab", 1usize));
    assert_eq!(fill(&mut app), tab(&mut app, 1), "at once");
}

#[gpui_kit::test]
fn a_new_row_opens_and_a_closed_one_closes(cx: &mut TestAppContext) {
    let mut app = Harness::open(cx);
    app.act(|l, window, cx| {
        l.new_tab(window, cx);
        l.new_tab(window, cx);
    });
    // Two at once: nothing moves.
    let ids = app.tab_ids();
    let last = app.top_of_tab(&ids[2]);
    app.tick(16);
    assert_eq!(app.top_of_tab(&ids[2]), last);
    app.settle();
    let tops: Vec<f32> = ids.iter().map(|id| app.top_of_tab(id)).collect();
    let step = tops[1] - tops[0];

    // Closing the first: the others move up, and its data is gone at once.
    let weak = {
        let l = app.l.clone();
        let id = ids[0].clone();
        app.cx
            .update(|cx| l.read(cx).space().tab(&id, cx).unwrap().downgrade())
    };
    app.act(|l, window, cx| l.close_tab(&ids[0], window, cx));
    assert_eq!(app.top_of_tab(&ids[1]), tops[1], "starts where it was");
    assert!(weak.upgrade().is_none(), "the closed tab is released");
    app.tick(80);
    between(app.top_of_tab(&ids[1]), tops[0], tops[1], "closing");
    app.settle();
    assert_eq!(app.top_of_tab(&ids[1]), tops[1] - step);
    app.assert_still("tab list");

    // Opening: put at the top, it pushes the others down.
    app.act(|_, _, cx| crate::settings::update(cx, |s| s.new_tab_position = Some("top".into())));
    // Saving a setting puts the tests' "reduce motion" back.
    app.cx
        .update(|cx| crate::ui::theme::set_reduce_motion(false, cx));
    app.settle();
    // The switch turned the list around: the last tab is the upper one now.
    let from = app.top_of_tab(&ids[2]);
    app.act(|l, window, cx| l.new_tab(window, cx));
    assert_eq!(app.top_of_tab(&ids[2]), from, "the new row starts shut");
    app.tick(80);
    between(app.top_of_tab(&ids[2]), from, from + step, "opening");
    // Closed again before it was open.
    let midway = app.top_of_tab(&ids[2]);
    let new = app
        .tab_ids()
        .into_iter()
        .find(|t| !ids.contains(t))
        .unwrap();
    app.act(|l, window, cx| l.close_tab(&new, window, cx));
    assert!((app.top_of_tab(&ids[2]) - midway).abs() <= 1.0, "no jump");
    app.settle();
    assert_eq!(app.top_of_tab(&ids[2]), from);
    app.assert_still("tab list, after");

    app.reduce_motion();
    app.act(|l, window, cx| l.close_tab(&ids[2], window, cx));
    assert_eq!(app.top_of_tab(&ids[1]), from, "at once");
}

#[gpui_kit::test]
fn a_connection_group_folds(cx: &mut TestAppContext) {
    let mut app = Harness::open(cx);
    app.act(|l, window, cx| l.new_tab_on(Some("d2".into()), window, cx));
    app.settle();
    let head = |app: &mut Harness| f32::from(app.bounds(("tab-group", 1usize)).top());
    let open = head(&mut app);
    let first = SharedString::from(format!("tab-{}", app.tab_ids()[0]));
    let width = app.bounds(first.clone()).size.width;
    app.click(("tab-group", 0usize));
    assert_eq!(head(&mut app), open, "starts open");
    app.tick(80);
    let midway = head(&mut app);
    let folding = app.bounds(first).size.width;
    assert_eq!(folding, width, "a folding row stays as wide");
    // Back again from here.
    app.click(("tab-group", 0usize));
    assert!((head(&mut app) - midway).abs() <= 1.0, "no jump");
    app.tick(40);
    between(head(&mut app), midway, open, "opening again");
    app.settle();
    assert_eq!(head(&mut app), open);
    app.click(("tab-group", 0usize));
    app.settle();
    let shut = head(&mut app);
    between(midway, shut, open, "it was on the way");
    app.assert_still("folded group");

    app.reduce_motion();
    app.click(("tab-group", 0usize));
    assert_eq!(head(&mut app), open, "at once");
}

#[gpui_kit::test]
fn a_dialog_rises_and_gives_the_focus_back_at_once(cx: &mut TestAppContext) {
    let mut app = Harness::open(cx);
    app.act(|l, window, cx| l.focus_editor(window, cx));
    let editor = in_window(app.cx, app.h, |w, cx| w.focused(cx));
    app.act(|l, window, cx| l.open_form(None, window, cx));
    let top = |app: &mut Harness| f32::from(app.bounds("surface").top());
    let start = top(&mut app);
    app.tick(60);
    let midway = top(&mut app);
    app.settle();
    let rest = top(&mut app);
    assert!(
        start > midway && midway > rest,
        "{start} > {midway} > {rest}"
    );
    app.assert_still("dialog");

    // Step 1 to step 2 and back: the new step comes from the right, then from the left.
    let cancel = app.bounds("conn-form");
    in_window(app.cx, app.h, |w, cx| w.input("post", cx));
    frame(app.cx, app.h);
    in_window(app.cx, app.h, |w, cx| w.press("enter", cx));
    frame(app.cx, app.h);
    let name = |app: &mut Harness| f32::from(app.bounds("conn-kind").left());
    let start = name(&mut app);
    app.tick(80);
    let midway = name(&mut app);
    assert_eq!(app.bounds("conn-form"), cancel, "the dialog keeps its size");
    app.settle();
    let rest = name(&mut app);
    assert!(
        start > midway && midway > rest,
        "{start} > {midway} > {rest}"
    );
    app.click("conn-change");
    let back = |app: &mut Harness| f32::from(app.bounds("conn-search").left());
    let start = back(&mut app);
    app.settle();
    assert!(start < back(&mut app), "step 1 comes from the left");
    app.assert_still("steps");

    // Closing: the focus is back in the editor before the dialog has faded. The first
    // Escape goes back to the form from "change the source".
    in_window(app.cx, app.h, |w, cx| w.press("escape", cx));
    app.settle();
    in_window(app.cx, app.h, |w, cx| w.press("escape", cx));
    frame(app.cx, app.h);
    let (open, focused) = in_window(app.cx, app.h, |w, cx| {
        (w.has_active_dialog(cx), w.focused(cx))
    });
    assert!(!open);
    assert!(focused == editor, "focus is back at once");
    app.assert_still("after the dialog");
}

#[gpui_kit::test]
fn a_folded_row_of_the_form_opens_by_height(cx: &mut TestAppContext) {
    let mut app = Harness::open(cx);
    app.act(|l, window, cx| {
        let c = l.conns[0].clone();
        l.open_form(Some(c), window, cx);
    });
    app.settle();
    // The panel below the rows: its top moves as the one above it closes.
    let panel = |app: &mut Harness| {
        in_window(app.cx, app.h, |w, _| {
            w.try_find("conn-panel")
                .map(|p| (f32::from(p.bounds().top()), p.visible()))
        })
    };
    assert_eq!(panel(&mut app), None);
    app.click("conn-fold-look");
    app.settle();
    assert!(panel(&mut app).is_some_and(|p| p.1), "open");
    app.assert_still("open panel");
    app.click("conn-fold-look");
    let closing = |app: &mut Harness| {
        in_window(app.cx, app.h, |w, _| {
            w.try_find("conn-panel-closing").is_some()
        })
    };
    assert!(closing(&mut app), "still drawn while it closes");
    app.tick(80);
    assert!(closing(&mut app));
    app.settle();
    assert!(!closing(&mut app), "gone");
    app.assert_still("shut panel");

    app.reduce_motion();
    app.click("conn-fold-look");
    assert!(panel(&mut app).is_some());
    app.click("conn-fold-look");
    assert!(panel(&mut app).is_none() && !closing(&mut app), "at once");
}

#[gpui_kit::test]
fn swapped_areas_slide_out_through_their_own_edges(cx: &mut TestAppContext) {
    let mut app = Harness::open(cx);
    app.cx
        .update(|cx| crate::settings::update(cx, |s| s.tabs_right = true));
    // Saving a setting reads "reduce motion" from the settings and the system again.
    app.cx
        .update(|cx| crate::ui::theme::set_reduce_motion(false, cx));
    app.act(|l, _, cx| l.set_right_panel(Some(super::RightPanel::Schema), cx));
    app.settle();
    let left = |b: Bounds<Pixels>| f32::from(b.left());

    // The panel on the left: it leaves through the window's edge, the card following.
    let (panel, card) = (app.bounds("right-panel"), app.bounds("card-header"));
    app.click("panel-toggle");
    assert_eq!(app.bounds("right-panel"), panel, "no step aside first");
    assert_eq!(app.bounds("card-header"), card, "no step aside first");
    app.tick(60);
    let (mid, mid_card) = (app.bounds("right-panel"), app.bounds("card-header"));
    assert_eq!(mid.size.width, panel.size.width, "not squeezed");
    between(left(mid), -f32::from(panel.size.width), 0., "the panel");
    assert!(left(mid_card) < left(card));
    assert!(mid.right() <= mid_card.left(), "never under the card");
    app.assert_still("the left area closed");

    // The tabs inside the card: they leave to the right, under the card's edge.
    let area = app.bounds("right-area");
    app.click("toggle-sidebar");
    app.tick(60);
    let mid = app.bounds("right-area");
    assert_eq!(mid.size.width, area.size.width, "not squeezed");
    between(left(mid), left(area), f32::from(area.right()), "the tabs");
    app.assert_still("the right area closed");
}
