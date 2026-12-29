//! The relationship diagram's detail panel, headless (`cargo test -p app ui_inspect`).
use crate::shell::ui_inspect::{assert_clean, bounds, dump_to_file};
use crate::shell::ui_tests::{frame, in_window, open};
use er_diagram::{Column, DiagramModel, ErDiagram, Index, Labels, TableNode};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AppContext as _, ElementId, Entity, TestAppContext, point, px};

const LONG: &str = "a_very_long_name_without_any_space_that_can_never_fit_into_the_detail_panel";
const ENUM: &str = "enum('TRANSACTION','STATEMENT','STAGE','WAIT')";

fn column(name: &str, type_name: &str, comment: Option<&str>) -> Column {
    Column {
        name: name.into(),
        type_name: type_name.into(),
        nullable: true,
        primary_key: false,
        default: None,
        comment: comment.map(Into::into),
    }
}

fn table(name: &str, columns: Vec<Column>) -> TableNode {
    TableNode {
        schema: "s".into(),
        name: name.into(),
        columns,
        indexes: vec![],
        comment: None,
        has_details: true,
    }
}

/// A window with the panel of `s.{LONG}` open: overlong texts, `extra` short columns.
fn panel(cx: &mut TestAppContext, extra: usize) -> (AnyWindowHandle, Entity<ErDiagram>) {
    let no_spaces = LONG.repeat(3);
    let mut columns = vec![
        column("id", "int", None),
        column("kind", ENUM, None),
        column(LONG, LONG, Some(&no_spaces)),
    ];
    columns.extend((0..extra).map(|i| column(&format!("c{i}"), "text", None)));
    let mut long = table(LONG, columns);
    long.comment = Some(no_spaces);
    long.indexes = vec![Index {
        name: LONG.into(),
        columns: vec![LONG.into()],
        unique: true,
        primary: false,
    }];
    let model = DiagramModel {
        tables: vec![
            long,
            table(
                "other",
                (0..extra)
                    .map(|i| column(&format!("o{i}"), "int", None))
                    .collect(),
            ),
        ],
        relations: vec![],
    };
    let (h, view) = open(cx, 900., 700., move |window, cx| {
        crate::shell::style::apply_theme(window, cx);
        cx.new(|cx| ErDiagram::new(model, Labels::default(), None, cx))
    });
    select(cx, h, &view, &format!("s.{LONG}"));
    (h, view)
}

fn select(cx: &mut TestAppContext, h: AnyWindowHandle, view: &Entity<ErDiagram>, key: &str) {
    cx.update(|cx| view.update(cx, |v, cx| v.set_selection(&[key.to_string()], cx)));
    for _ in 0..2 {
        frame(cx, h);
    }
}

#[gpui_kit::test]
fn ui_inspect_diagram_panel_keeps_long_texts_inside_its_padding(cx: &mut TestAppContext) {
    let (h, _) = panel(cx, 0);
    in_window(cx, h, |w, _| {
        dump_to_file(w, "diagram-panel");
        assert_clean(w, "diagram-panel");
        let panel = bounds(w, "er-panel");
        let ids: [ElementId; 8] = [
            "er-panel-title".into(),
            "er-panel-table-comment".into(),
            ("er-panel-name", 1usize).into(),
            ("er-panel-type", 1usize).into(),
            ("er-panel-name", 2usize).into(),
            ("er-panel-type", 2usize).into(),
            ("er-panel-comment", 2usize).into(),
            ("er-panel-index", 0usize).into(),
        ];
        // Left as the panel pads (rem based, 10.5 px here), right clear of the scrollbar.
        for (n, id) in ids.iter().enumerate() {
            let b = w.find(id.clone()).bounds();
            let right = if n == 0 { px(10.) } else { Scrollbar::width() };
            assert!(
                b.left() >= panel.left() + px(10.) && b.right() <= panel.right() - right + px(0.5),
                "{id}: {b:?} is not inside the padding of {panel:?}"
            );
        }
        // The long type wraps to a second line and stops there.
        let line = w.find(("er-panel-type", 0usize)).bounds().size.height;
        for i in [1usize, 2] {
            let tall = w.find(("er-panel-type", i)).bounds().size.height;
            assert!(
                tall > line * 1.5 && tall < line * 2.5,
                "type {i}: {tall:?} high, one line is {line:?}"
            );
        }
        // A comment without spaces breaks into lines.
        assert!(w.find(("er-panel-comment", 2usize)).bounds().size.height > line * 2.5);
    });
}

#[gpui_kit::test]
fn ui_inspect_diagram_panel_scrolls_with_a_scrollbar(cx: &mut TestAppContext) {
    let (h, view) = panel(cx, 40);
    let top = |cx: &mut TestAppContext| {
        in_window(cx, h, |w, _| {
            w.find(("er-panel-name", 0usize)).bounds().top()
        })
    };
    let before = top(cx);
    // The content starts clear of the buttons' divider and ends before the scrollbar.
    let (from, to) = in_window(cx, h, |w, _| {
        let body = bounds(w, "er-panel-body");
        let area = bounds(w, "er-panel-scroll");
        assert!(area.top() - body.top() >= px(6.), "gap under the divider");
        let row = w.find(("er-panel-type", 1usize)).bounds();
        assert!(row.right() <= body.right() - Scrollbar::width() + px(0.5));
        // the middle of the thumb, at the top of its track
        let x = body.right() - px(7.);
        (
            point(x, area.top() + px(10.)),
            point(x, area.top() + px(200.)),
        )
    });
    // Dragging the thumb moves the content: there is a scrollbar.
    in_window(cx, h, |w, cx| w.drag(from, to, cx));
    frame(cx, h);
    let dragged = top(cx);
    assert!(dragged < before - px(100.), "{before:?} -> {dragged:?}");
    // Dragged to the end, the last row is wholly in view.
    let (from, to) = in_window(cx, h, |w, _| {
        let body = bounds(w, "er-panel-body");
        let x = body.right() - px(7.);
        (
            point(x, body.bottom() - px(20.)),
            point(x, body.bottom() + px(2000.)),
        )
    });
    in_window(cx, h, |w, cx| w.drag(from, to, cx));
    frame(cx, h);
    in_window(cx, h, |w, _| {
        dump_to_file(w, "diagram-panel-end");
        let area = bounds(w, "er-panel-scroll");
        let last = w.find(("er-panel-index", 0usize)).bounds();
        assert!(
            last.bottom() <= area.bottom() + px(0.5),
            "last row {last:?} below {area:?}"
        );
    });
    // Another table's panel starts at its top: its first row is level with the columns' title.
    select(cx, h, &view, "s.other");
    in_window(cx, h, |w, _| {
        let area = bounds(w, "er-panel-scroll");
        let first = w.find(("er-panel-name", 0usize)).bounds().top();
        assert!(
            first > area.top() && first < area.top() + px(40.),
            "{first:?} in {area:?}"
        );
    });
}
