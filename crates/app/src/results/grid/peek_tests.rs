//! The card of a linked row in the real window, headless.
use super::ResultGrid;
use super::nav::{FkCtx, Place};
use crate::query::tab::TabEvent;
use crate::shell::Locus;
use crate::shell::ui_inspect::dump_to_file;
use crate::shell::ui_tests::{frame, in_window, locus, sqlite, text_named};
use gpui_kit::component::table::TableState;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, Entity, TestAppContext, px};
use locus_core::connection::db::{
    BatchBuilder, Catalog, ColumnInfo, ColumnMeta, DbError, Driver, ForeignKey, Outcome,
    QueryEvent, QueryHandle, QueryOptions, SchemaObject, channel, finished,
};
use locus_core::connection::driver::DriverHandle;
use locus_core::connection::store::{DbKind, Env};
use locus_core::util::copyfmt::Dialect;
use rust_i18n::t;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Fut<T> = Pin<Box<dyn Future<Output = Result<T, DbError>> + Send>>;

struct Noop;
impl locus_core::connection::db::QueryControl for Noop {
    fn cancel(&self) {}
}

fn meta(name: &str, type_name: &str) -> ColumnMeta {
    ColumnMeta {
        name: name.into(),
        type_name: type_name.into(),
        nullable: None,
        origin: None,
    }
}

/// A finished result of one row, or of none.
fn result(cols: &[(String, Option<String>)], found: bool) -> QueryHandle {
    let (sink, handle) = channel(4, Arc::new(Noop));
    let metas = cols
        .iter()
        .map(|(n, _)| meta(n, if n.ends_with("id") { "INT" } else { "TEXT" }))
        .collect();
    let mut b = BatchBuilder::new(cols.len());
    if found {
        for (_, v) in cols {
            b.push(v.as_deref().map(str::as_bytes));
        }
        b.end_row();
    }
    let batch = b.finish();
    gpui_kit::block_on(async {
        let _ = sink.send(QueryEvent::Columns(metas)).await;
        let _ = sink.send(QueryEvent::Batch(batch)).await;
        let _ = sink
            .send(QueryEvent::Finished(Outcome::Done { rows: 1 }))
            .await;
    });
    handle
}

fn key(table: &str, column: &str, to: &str) -> ForeignKey {
    ForeignKey {
        name: format!("fk_{table}_{column}"),
        table: table.into(),
        columns: vec![column.into()],
        ref_schema: "main".into(),
        ref_table: to.into(),
        ref_columns: vec!["id".into()],
    }
}

fn keys() -> Vec<ForeignKey> {
    vec![
        key("orders", "customer_id", "customers"),
        key("customers", "region_id", "regions"),
    ]
}

struct Shop;

impl Catalog for Shop {
    fn foreign_keys(&self, _: &str) -> Fut<Vec<ForeignKey>> {
        Box::pin(async { Ok(keys()) })
    }
    fn schemas(&self) -> Fut<Vec<String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn objects(&self, _: &str) -> Fut<Vec<SchemaObject>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn columns(&self, _: &str, _: &str) -> Fut<Vec<ColumnInfo>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn current_schema(&self) -> Fut<Option<String>> {
        Box::pin(async { Ok(None) })
    }
}

impl Driver for Shop {
    fn kind(&self) -> &'static str {
        "sqlite"
    }
    /// `customers` has 126 columns, 120 of them NULL; there is no customer 9.
    fn query(&self, sql: String, _: QueryOptions) -> QueryHandle {
        let some = |n: &str, v: &str| (n.to_string(), Some(v.to_string()));
        if sql.contains("\"regions\"") {
            return result(&[some("id", "2"), some("name", "North")], true);
        }
        let mut c = vec![
            some("note", &"a long note about this customer ".repeat(4)),
            some("name", "Ann"),
            some("region_id", "2"),
            some("id", "7"),
            some("level", "VIP"),
            some("city", "Taichung"),
        ];
        c.extend((1..=120).map(|i| (format!("attribute{i}"), None)));
        result(&c, !sql.ends_with("= 9"))
    }
    fn kill_session(&self, _: u64) -> QueryHandle {
        finished(Outcome::Done { rows: 0 })
    }
    fn catalog(&self) -> Option<&dyn Catalog> {
        Some(self)
    }
}

type Table = Entity<TableState<ResultGrid>>;

/// `SELECT id, customer_id FROM orders`, four rows; the last customer does not exist.
fn orders(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Locus>, Table) {
    let (h, view) = locus(
        cx,
        1300.,
        vec![sqlite("d1", "demo", Env::Dev)],
        &["d1"],
        Some("d1"),
    );
    let table = in_window(cx, h, |window, cx| {
        let tab = view.read(cx).active_tab(cx);
        let cols = vec![meta("id", "INT"), meta("customer_id", "INT")];
        tab.update(cx, |t, cx| t.test_push_columns(cols, window, cx));
        let table = tab.read(cx).current_table().unwrap().clone();
        table.update(cx, |t, cx| {
            let mut b = BatchBuilder::new(2);
            for (id, customer) in [("1", "7"), ("2", "8"), ("3", "7"), ("4", "9")] {
                b.push(Some(id.as_bytes()));
                b.push(Some(customer.as_bytes()));
                b.end_row();
            }
            let driver = Arc::new(DriverHandle::from_driver(DbKind::Sqlite, Shop));
            let g = t.delegate_mut();
            g.push(b.finish());
            g.driver = Some(driver.clone());
            g.fk = vec![FkCtx {
                schema: "main".into(),
                table: "orders".into(),
                cols: vec!["id".into(), "customer_id".into()],
                fks: Vec::new(),
                out_cols: Vec::new(),
                driver,
                dialect: Dialect::Sqlite,
                per_table: false,
            }];
            g.set_fks(0, keys());
            t.refresh(cx);
        });
        table
    });
    settle(cx, h);
    (h, view, table)
}

fn settle(cx: &mut TestAppContext, h: AnyWindowHandle) {
    for _ in 0..4 {
        frame(cx, h);
    }
}

/// Clicks the link of the customer in row `r`.
fn click_link(cx: &mut TestAppContext, h: AnyWindowHandle, r: usize) {
    in_window(cx, h, |w, cx| {
        w.hover(format!("table-cell-{r}:1"), cx);
    });
    frame(cx, h);
    in_window(cx, h, |w, cx| w.click(("fk-link", r * 4096 + 1), cx));
    settle(cx, h);
}

fn open(cx: &mut TestAppContext, table: &Table) -> Option<(usize, usize)> {
    cx.update(|cx| table.read(cx).delegate().peek_cell())
}

fn seen(cx: &mut TestAppContext, h: AnyWindowHandle, text: &str) -> bool {
    in_window(cx, h, |w, _| !text_named(w, text).is_empty())
}

#[gpui_kit::test]
fn a_link_shows_its_row_and_leads_on_and_back(cx: &mut TestAppContext) {
    let (h, view, table) = orders(cx);
    let tabs = cx.update(|cx| view.read(cx).space().tabs.len());
    click_link(cx, h, 0);
    assert_eq!(open(cx, &table), Some((0, 1)));
    in_window(cx, h, |w, _| {
        dump_to_file(w, "linked-row");
        let card = w.find("linked-row").bounds();
        let view = w.viewport_size();
        assert!(card.left() >= px(0.) && card.right() <= view.width);
        assert!(card.top() >= px(0.) && card.bottom() <= view.height);
        // Every line is as high as the others and inside the card.
        for c in [0usize, 1, 2, 3] {
            let l = w.find(("pk-line", c)).bounds();
            assert_eq!(l.size.height, px(super::peek::LINE_H), "line {c}");
            assert!(l.left() >= card.left() && l.right() <= card.right());
        }
        // The key columns stand first, though the table has them later.
        assert!(
            w.find(("pk-line", 3usize)).bounds().top() < w.find(("pk-line", 0usize)).bounds().top()
        );
        assert!(
            w.try_find(("pk-line", 6usize)).is_none(),
            "NULL columns are folded"
        );
    });
    assert!(seen(cx, h, &t!("fk.count", shown = 6, all = 126)));
    // On to the region, in the same card, and back.
    in_window(cx, h, |w, cx| w.click(("pk-link", 2usize), cx));
    settle(cx, h);
    assert!(seen(cx, h, "regions") && seen(cx, h, "North"));
    in_window(cx, h, |w, cx| {
        assert!(
            w.try_find("pk-search").is_none(),
            "two columns need no search"
        );
        w.click("pk-back", cx)
    });
    settle(cx, h);
    assert!(seen(cx, h, "customers"));
    assert_eq!(
        cx.update(|cx| view.read(cx).space().tabs.len()),
        tabs,
        "no tab was opened"
    );
}

#[gpui_kit::test]
fn esc_a_click_outside_and_the_link_close_the_card(cx: &mut TestAppContext) {
    let (h, _view, table) = orders(cx);
    click_link(cx, h, 0);
    in_window(cx, h, |w, cx| w.press("escape", cx));
    settle(cx, h);
    assert_eq!(open(cx, &table), None, "Esc");
    // Also from the search field.
    click_link(cx, h, 0);
    in_window(cx, h, |w, cx| w.click("pk-search-field", cx));
    settle(cx, h);
    assert_eq!(open(cx, &table), Some((0, 1)));
    in_window(cx, h, |w, cx| w.press("escape", cx));
    settle(cx, h);
    assert_eq!(open(cx, &table), None, "Esc in the search field");
    click_link(cx, h, 0);
    click_link(cx, h, 0);
    assert_eq!(open(cx, &table), None, "the link again");
    // A click on another cell closes it; one inside the card does not.
    click_link(cx, h, 0);
    in_window(cx, h, |w, cx| w.click("pk-header", cx));
    settle(cx, h);
    assert_eq!(open(cx, &table), Some((0, 1)), "a click inside");
    in_window(cx, h, |w, cx| w.click("table-cell-3:0", cx));
    settle(cx, h);
    assert_eq!(open(cx, &table), None, "a click outside");
    // The link of another row: the same card shows that one.
    click_link(cx, h, 0);
    in_window(cx, h, |w, cx| w.click("pk-close", cx));
    settle(cx, h);
    assert_eq!(open(cx, &table), None, "the close button");
    click_link(cx, h, 0);
    click_link(cx, h, 3);
    assert_eq!(open(cx, &table), Some((3, 1)));
    in_window(cx, h, |w, _| {
        assert!(w.try_find("pk-note").is_some(), "customer 9 does not exist");
        assert!(w.try_find("pk-list").is_none());
    });
}

#[gpui_kit::test]
fn a_wide_row_is_searched_and_its_nulls_shown(cx: &mut TestAppContext) {
    let (h, _view, _table) = orders(cx);
    click_link(cx, h, 0);
    in_window(cx, h, |w, cx| w.click("pk-search-field", cx));
    frame(cx, h);
    for k in ["t", "a", "i", "c", "h"] {
        in_window(cx, h, |w, cx| w.press(k, cx));
    }
    settle(cx, h);
    assert!(seen(cx, h, "Taichung"), "found by its value");
    assert!(seen(cx, h, &t!("fk.count", shown = 1, all = 126)));
    for _ in 0..5 {
        in_window(cx, h, |w, cx| w.press("backspace", cx));
    }
    settle(cx, h);
    in_window(cx, h, |w, cx| w.click("pk-nulls", cx));
    settle(cx, h);
    assert!(seen(cx, h, &t!("fk.count", shown = 126, all = 126)));
    in_window(cx, h, |w, cx| {
        // Only what is in view is drawn.
        let drawn = (0..126usize)
            .filter(|c| w.try_find(("pk-line", *c)).is_some())
            .count();
        assert!((5..40).contains(&drawn), "{drawn} lines drawn");
        // A long value unfolds and folds.
        w.click(("pk-value", 0usize), cx);
    });
    settle(cx, h);
    in_window(cx, h, |w, cx| {
        let l = w.find(("pk-line", 0usize)).bounds();
        assert!(l.size.height > px(super::peek::LINE_H * 1.5), "{l:?}");
        w.click(("pk-value", 0usize), cx);
    });
    settle(cx, h);
    in_window(cx, h, |w, _| {
        let l = w.find(("pk-line", 0usize)).bounds();
        assert_eq!(l.size.height, px(super::peek::LINE_H));
    });
}

/// Beside the result: one pane, which the next rows take over; the result keeps the focus.
#[gpui_kit::test]
fn rows_opened_beside_a_result_take_one_pane(cx: &mut TestAppContext) {
    // The pane connects when it is shown (a driver thread).
    cx.executor().allow_parking();
    let (h, view, _table) = orders(cx);
    let from = cx.update(|cx| view.read(cx).active_tab(cx).read(cx).id.clone());
    let filter = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let l = view.read(cx);
            let panes = l.space().panes();
            assert_eq!(l.space().focused_tab_id(), from);
            assert_eq!(panes.len(), 2, "{panes:?}");
            let t = l.space().tab(&panes[1], cx).unwrap();
            t.read(cx).table_view_now(cx).unwrap().filter
        })
    };
    click_link(cx, h, 0);
    in_window(cx, h, |w, cx| w.click("pk-split", cx));
    settle(cx, h);
    assert_eq!(filter(cx), "\"id\" = 7");
    // The first pane is waiting for a connection that never opens here: not busy, it is reused.
    let (tab, to) = cx.update(|cx| {
        let tab = view.read(cx).active_tab(cx);
        let g = tab.read(cx).current_table().unwrap().read(cx).delegate();
        (tab.clone(), g.link_cell(1, 1).unwrap().to)
    });
    let busy = cx.update(|cx| {
        let l = view.read(cx);
        let id = l.space().panes()[1].clone();
        l.space().tab(&id, cx).unwrap().read(cx).busy(cx)
    });
    if busy {
        in_window(cx, h, |_, cx| {
            let l = view.read(cx);
            let id = l.space().panes()[1].clone();
            let t = l.space().tab(&id, cx).unwrap();
            t.update(cx, |t, cx| t.cancel(cx));
        });
        settle(cx, h);
    }
    cx.update(|cx| {
        tab.update(cx, |_, cx| {
            cx.emit(TabEvent::OpenRows {
                conn_id: "d1".into(),
                to,
                place: Place::Split,
            })
        })
    });
    settle(cx, h);
    assert_eq!(filter(cx), "\"id\" = 8");
}
