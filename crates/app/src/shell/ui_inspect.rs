//! UI inspection for agents and tests: dump the last frame's geometry to JSON and
//! assert alignment with a tolerance, instead of guessing from code or pixels.
//!
//! Elements show up when they carry an id registered with `.test_support()` (or
//! are Kit controls that register themselves); every painted text shows up with
//! its `ElementId` path. See `docs/ui-inspect.md`.
#![allow(dead_code)] // a toolkit: not every helper is used by a test yet
use gpui_kit::base::test_support::texts;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Bounds, ElementId, Pixels, Window};
use serde_json::{Value, json};
use std::path::PathBuf;

fn path_str(path: &[ElementId]) -> String {
    path.iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn rect(b: Bounds<Pixels>) -> Value {
    let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    json!({ "x": x, "y": y, "w": w, "h": h, "right": x + w, "bottom": y + h,
            "cx": x + w / 2., "cy": y + h / 2. })
}

/// Every observed element and painted text of the last frame, in window pixels.
pub(crate) fn dump(window: &Window) -> Value {
    let elements: Vec<Value> = window
        .elements()
        .iter()
        .map(|e| {
            json!({
                "path": path_str(e.path()),
                "role": e.role().map(|r| format!("{r:?}")),
                "label": e.label(),
                "visible": e.visible(),
                "bounds": rect(e.bounds()),
            })
        })
        .collect();
    let texts: Vec<Value> = texts(window)
        .iter()
        .map(|t| {
            json!({
                "text": t.text(),
                "path": path_str(t.path()),
                "visible": t.visible(),
                "bounds": rect(t.bounds()),
            })
        })
        .collect();
    json!({ "elements": elements, "texts": texts })
}

/// Writes [`dump`] to `target/ui-inspect/<name>.json` and returns the path.
pub(crate) fn dump_to_file(window: &Window, name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-inspect");
    std::fs::create_dir_all(&dir).expect("create target/ui-inspect");
    let file = dir.join(format!("{name}.json"));
    let body = serde_json::to_string_pretty(&dump(window)).expect("serialize dump");
    std::fs::write(&file, body).expect("write dump");
    file
}

/// Bounds of the unique observed element `id` (panics with the registered paths).
pub(crate) fn bounds(window: &Window, id: &'static str) -> Bounds<Pixels> {
    window.find(id).bounds()
}

/// Bounds of the unique visible painted text equal to `text`.
pub(crate) fn text_bounds(window: &Window, text: &str) -> Bounds<Pixels> {
    let found: Vec<_> = texts(window)
        .into_iter()
        .filter(|t| t.text() == text && t.visible())
        .collect();
    assert_eq!(
        found.len(),
        1,
        "painted text {text:?}: {} matches",
        found.len()
    );
    found[0].bounds()
}

fn spread(
    what: &str,
    items: &[(&str, Bounds<Pixels>)],
    key: impl Fn(Bounds<Pixels>) -> f32,
    tol: f32,
) {
    let vals: Vec<(&str, f32)> = items.iter().map(|(n, b)| (*n, key(*b))).collect();
    let min = vals.iter().map(|v| v.1).fold(f32::INFINITY, f32::min);
    let max = vals.iter().map(|v| v.1).fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max - min <= tol,
        "{what} differ by {} px (tolerance {tol}): {vals:?}",
        max - min
    );
}

/// The left edges agree within `tol` px.
pub(crate) fn assert_left_aligned(items: &[(&str, Bounds<Pixels>)], tol: f32) {
    spread("left edges", items, |b| f32::from(b.left()), tol);
}

/// The right edges agree within `tol` px.
pub(crate) fn assert_right_aligned(items: &[(&str, Bounds<Pixels>)], tol: f32) {
    spread("right edges", items, |b| f32::from(b.right()), tol);
}

/// The vertical centers agree within `tol` px.
pub(crate) fn assert_v_centers_aligned(items: &[(&str, Bounds<Pixels>)], tol: f32) {
    spread("vertical centers", items, |b| f32::from(b.center().y), tol);
}

/// `inner` lies inside `outer` with at least `min` px on every side.
pub(crate) fn assert_inset(outer: Bounds<Pixels>, inner: Bounds<Pixels>, min: f32, what: &str) {
    let sides = [
        ("left", f32::from(inner.left() - outer.left())),
        ("top", f32::from(inner.top() - outer.top())),
        ("right", f32::from(outer.right() - inner.right())),
        ("bottom", f32::from(outer.bottom() - inner.bottom())),
    ];
    for (side, gap) in sides {
        assert!(
            gap + 0.01 >= min,
            "{what}: {side} padding {gap} px < {min} px"
        );
    }
}

/// One measured box of the frame: an observed element or a painted text.
struct Node {
    name: String,
    path: Vec<String>,
    b: Bounds<Pixels>,
    text: bool,
}

fn nodes(window: &Window) -> Vec<Node> {
    let ids = |p: &[ElementId]| p.iter().map(|i| i.to_string()).collect::<Vec<_>>();
    let mut out: Vec<Node> = window
        .elements()
        .iter()
        .filter(|e| e.visible())
        .map(|e| Node {
            name: path_str(e.path()),
            path: ids(e.path()),
            b: e.bounds(),
            text: false,
        })
        .collect();
    out.extend(texts(window).iter().filter(|t| t.visible()).map(|t| Node {
        name: format!("{:?} @ {}", t.text(), path_str(t.path())),
        path: ids(t.path()),
        b: t.bounds(),
        text: true,
    }));
    out
}

/// Index of the nearest observed element whose path is a prefix of `n`'s (a text
/// carries the id path of the element it is painted in, so an equal path counts).
fn parent_of(all: &[Node], n: &Node) -> Option<usize> {
    all.iter()
        .enumerate()
        .filter(|(_, p)| {
            !p.text
                && (p.path.len() < n.path.len() || (n.text && p.path.len() == n.path.len()))
                && n.path.starts_with(&p.path)
        })
        .max_by_key(|(_, p)| p.path.len())
        .map(|(i, _)| i)
}

/// Automatic layout sweep over everything measurable in the last frame, no
/// per-element assertions needed. Returns one line per problem:
/// - a text in a row-sized box (`<= max_row_h` px tall) that is not vertically centred;
/// - an element or text sticking out of its nearest observed parent;
/// - two sibling elements (same parent) that overlap.
///
/// `tol` is in px; use 1.0 (text boxes snap to whole pixels).
pub(crate) fn sweep(window: &Window, max_row_h: f32, tol: f32) -> Vec<String> {
    let all = nodes(window);
    let parents: Vec<Option<usize>> = all.iter().map(|n| parent_of(&all, n)).collect();
    let f = |p: Pixels| f32::from(p);
    let mut issues = Vec::new();
    for (n, parent) in all.iter().zip(&parents) {
        let Some(p) = parent.map(|i| &all[i]) else {
            continue;
        };
        let (nb, pb) = (n.b, p.b);
        if n.text && f(pb.size.height) <= max_row_h && nb.size.height < pb.size.height {
            let off = f(nb.center().y) - f(pb.center().y);
            if off.abs() > tol {
                issues.push(format!(
                    "off-centre by {off:+.1} px: {} in {} (h {})",
                    n.name,
                    p.name,
                    f(pb.size.height)
                ));
            }
        }
        let out = [
            ("left", f(pb.left() - nb.left())),
            ("top", f(pb.top() - nb.top())),
            ("right", f(nb.right() - pb.right())),
            ("bottom", f(nb.bottom() - pb.bottom())),
        ];
        for (side, by) in out {
            if by > tol {
                issues.push(format!(
                    "sticks out {side} by {by:.1} px: {} of {}",
                    n.name, p.name
                ));
            }
        }
    }
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            let (a, b) = (&all[i], &all[j]);
            if a.text || b.text || parents[i].is_none() || parents[i] != parents[j] {
                continue;
            }
            let w = f(a.b.right().min(b.b.right()) - a.b.left().max(b.b.left()));
            let h = f(a.b.bottom().min(b.b.bottom()) - a.b.top().max(b.b.top()));
            if w > tol && h > tol {
                issues.push(format!(
                    "overlap {w:.1}x{h:.1} px: {} and {}",
                    a.name, b.name
                ));
            }
        }
    }
    issues
}

/// [`sweep`] with row height 40 and 1 px tolerance; panics listing every problem.
pub(crate) fn assert_clean(window: &Window, what: &str) {
    let issues = sweep(window, 40., 1.);
    assert!(
        issues.is_empty(),
        "{what}: {} layout problem(s)\n  {}",
        issues.len(),
        issues.join("\n  ")
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::ui_tests::{in_window, locus, sqlite};
    use gpui_kit::{TestAppContext, px};
    use locus_core::connection::store::Env;

    /// A table opened from the object tree: no editor, the filter bar on top and
    /// the results filling the rest of the tab.
    #[gpui_kit::test]
    fn table_view_grid_fills_the_tab(cx: &mut TestAppContext) {
        let (h, view) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            None,
        );
        in_window(cx, h, |window, cx| {
            view.update(cx, |l, cx| {
                l.add_table_view("d1".into(), "main".into(), "users".into(), window, cx)
            });
        });
        crate::shell::ui_tests::frame(cx, h);
        in_window(cx, h, |w, _| {
            dump_to_file(w, "table-view");
            let pane = bounds(w, "table-pane");
            let bar = bounds(w, "table-bar");
            let results = bounds(w, "table-results");
            let tol = px(0.5);
            assert!(
                (bar.top() - pane.top()).abs() < tol,
                "bar at the top: {bar:?} in {pane:?}"
            );
            assert!(
                (results.top() - bar.bottom()).abs() < tol,
                "results right under the bar: {results:?} after {bar:?}"
            );
            assert!(
                (results.bottom() - pane.bottom()).abs() < tol,
                "results reach the bottom: {results:?} in {pane:?}"
            );
            assert!(bar.size.height < px(48.), "compact bar: {bar:?}");
            assert!(
                results.size.height > pane.size.height * 0.85,
                "results fill the tab: {results:?} of {pane:?}"
            );
            assert!((results.size.width - pane.size.width).abs() < tol);
        });
        // The editor holds the view's SQL, quoted for the engine.
        let sql = cx.update(|cx| view.read(cx).active_tab(cx).read(cx).table_sql().unwrap());
        assert_eq!(sql, r#"SELECT * FROM "main"."users""#);
    }

    /// Table view: a header sort is the view's ORDER BY (run on the server), not a
    /// reorder of the loaded rows; the next result shows the arrow on that column.
    #[gpui_kit::test]
    fn table_view_header_sort_is_order_by(cx: &mut TestAppContext) {
        use gpui_kit::component::table::{ColumnSort, TableDelegate as _};
        use locus_core::connection::db::ColumnMeta;
        use std::{cell::RefCell, rc::Rc};
        let (h, view) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            None,
        );
        let cols = || {
            ["id", "name"]
                .iter()
                .map(|n| ColumnMeta {
                    name: (*n).into(),
                    type_name: if *n == "id" { "INTEGER" } else { "TEXT" }.into(),
                    nullable: None,
                    origin: None,
                })
                .collect::<Vec<_>>()
        };
        let sent: Rc<RefCell<Vec<Option<(String, bool)>>>> = Rc::default();
        in_window(cx, h, |window, cx| {
            view.update(cx, |l, cx| {
                l.add_table_view("d1".into(), "main".into(), "users".into(), window, cx);
            });
            let tab = view.read(cx).active_tab(cx);
            tab.update(cx, |t, cx| t.test_push_columns(cols(), window, cx));
            let table = tab.read(cx).current_table().unwrap().clone();
            table.update(cx, |t, cx| {
                // Capture the order instead of running it: a real run would start a query.
                let s = sent.clone();
                t.delegate_mut().on_sort = Some(Rc::new(move |o, _, _| s.borrow_mut().push(o)));
                t.delegate_mut()
                    .perform_sort(1, ColumnSort::Ascending, window, cx);
                assert_eq!(
                    t.delegate().sort_state(),
                    (Some((1, ColumnSort::Ascending)), false),
                    "arrow on `name`, rows left in server order"
                );
                t.delegate_mut()
                    .perform_sort(1, ColumnSort::Descending, window, cx);
                t.delegate_mut()
                    .perform_sort(1, ColumnSort::Default, window, cx);
                assert_eq!(t.delegate().sort_state(), (None, false));
            });
        });
        assert_eq!(
            *sent.borrow(),
            vec![
                Some(("name".into(), false)),
                Some(("name".into(), true)),
                None
            ]
        );
        // What the tab does with it: the view's ORDER BY, and the re-run's grid shows it.
        in_window(cx, h, |window, cx| {
            let tab = view.read(cx).active_tab(cx);
            tab.update(cx, |t, cx| {
                t.table_mode.as_mut().unwrap().view.order = Some(("name".into(), true));
                assert_eq!(
                    t.table_sql().unwrap(),
                    r#"SELECT * FROM "main"."users" ORDER BY "name" DESC"#
                );
                t.test_push_columns(cols(), window, cx);
                let sort = t.current_table().unwrap().read(cx).delegate().sort_state();
                assert_eq!(sort, (Some((1, ColumnSort::Descending)), false));
            });
        });
    }

    /// Table view, restored with `ORDER BY name ASC`: clicking the header's sort icon goes
    /// asc -> desc -> none -> asc (the table's own cycle would go asc -> none).
    #[gpui_kit::test]
    fn table_view_header_click_cycles_from_the_view_order(cx: &mut TestAppContext) {
        use gpui_kit::component::table::ColumnSort;
        use locus_core::connection::db::ColumnMeta;
        use std::{cell::RefCell, rc::Rc};
        let (h, view) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            None,
        );
        let cols: Vec<ColumnMeta> = ["id", "name"]
            .iter()
            .map(|n| ColumnMeta {
                name: (*n).into(),
                type_name: "TEXT".into(),
                nullable: None,
                origin: None,
            })
            .collect();
        let sent: Rc<RefCell<Vec<Option<(String, bool)>>>> = Rc::default();
        in_window(cx, h, |window, cx| {
            view.update(cx, |l, cx| {
                l.add_table_view("d1".into(), "main".into(), "users".into(), window, cx);
            });
            let tab = view.read(cx).active_tab(cx);
            tab.update(cx, |t, cx| {
                t.table_mode.as_mut().unwrap().view.order = Some(("name".into(), false));
                t.test_push_columns(cols, window, cx);
            });
            let table = tab.read(cx).current_table().unwrap().clone();
            table.update(cx, |t, cx| {
                // Capture the order instead of running it: a real run would start a query.
                let s = sent.clone();
                t.delegate_mut().on_sort = Some(Rc::new(move |o, _, _| s.borrow_mut().push(o)));
                t.refresh(cx);
            });
        });
        let table = cx.update(|cx| {
            let tab = view.read(cx).active_tab(cx);
            tab.read(cx).current_table().unwrap().clone()
        });
        let sort = |cx: &mut TestAppContext| cx.update(|cx| table.read(cx).delegate().sort_state());
        crate::shell::ui_tests::frame(cx, h);
        assert_eq!(sort(cx), (Some((1, ColumnSort::Ascending)), false));
        let expect = [
            (
                Some(("name".to_string(), true)),
                Some((1, ColumnSort::Descending)),
            ),
            (None, None),
            (
                Some(("name".to_string(), false)),
                Some((1, ColumnSort::Ascending)),
            ),
        ];
        for (i, (order, shown)) in expect.into_iter().enumerate() {
            in_window(cx, h, |w, cx| w.click(("icon-sort", 1usize), cx));
            crate::shell::ui_tests::frame(cx, h);
            assert_eq!(
                sent.borrow().last().cloned(),
                Some(order),
                "click {}",
                i + 1
            );
            assert_eq!(sort(cx), (shown, false), "click {}", i + 1);
        }
        assert_eq!(sent.borrow().len(), 3);
    }

    /// A window with `results` result tabs (`(name, rows)`) in the active query tab.
    fn with_results(
        cx: &mut TestAppContext,
        w: f32,
        results: &[(&str, u64)],
    ) -> gpui_kit::AnyWindowHandle {
        let (h, l) = locus(
            cx,
            w,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            Some("d1"),
        );
        in_window(cx, h, |window, cx| {
            let tab = l.read(cx).active_tab(cx);
            tab.update(cx, |t, cx| t.test_push_results(results, window, cx));
        });
        // The strip measures its width on one frame and fits its tabs on the next.
        for _ in 0..3 {
            crate::shell::ui_tests::frame(cx, h);
        }
        h
    }

    /// The result tabs of the strip (`rtab` ids), left to right.
    fn result_tabs(w: &Window) -> Vec<(String, Bounds<Pixels>)> {
        let mut v: Vec<_> = w
            .elements()
            .iter()
            .filter(|e| e.path().iter().any(|id| id.to_string().starts_with("rtab")))
            .map(|e| (path_str(e.path()), e.bounds()))
            .collect();
        v.sort_by(|a, b| a.1.left().partial_cmp(&b.1.left()).unwrap());
        v
    }

    /// "資料" and its row count are centered on one line inside their tab.
    #[test]
    fn result_tab_label_and_count_are_vertically_centered() {
        crate::shell::ui_tests::with_fallback_text(|cx| {
            let h = with_results(cx, 1300., &[("資料", 17), ("資料表", 3)]);
            in_window(cx, h, |w, _| {
                dump_to_file(w, "result-tab");
                let tab = result_tabs(w).remove(0).1;
                let label = text_bounds(w, "資料");
                let count = text_bounds(w, "17");
                println!("tab {tab:?}\nlabel {label:?}\ncount {count:?}");
                assert_v_centers_aligned(&[("label", label), ("count", count)], 1.0);
                assert_v_centers_aligned(&[("tab", tab), ("label", label)], 1.0);
            });
        });
    }

    /// Many result tabs: each keeps its side padding around its text.
    #[test]
    fn many_result_tabs_keep_their_padding() {
        for win_w in [620., 760., 900., 1100., 1300.] {
            crate::shell::ui_tests::with_fallback_text(|cx| {
                let names = [
                    "eng_revise_items",
                    "eng_revise_parts",
                    "eng_revise_orders",
                    "eng_revise_lines",
                    "eng_revise_stock",
                    "eng_revise_users",
                    "eng_revise_notes",
                    "eng_revise_logs",
                ];
                let results: Vec<(&str, u64)> = names.iter().map(|n| (*n, 1)).collect();
                let h = with_results(cx, win_w, &results);
                in_window(cx, h, |w, _| {
                    dump_to_file(w, "result-tabs-many");
                    let tabs = result_tabs(w);
                    assert!(tabs.len() >= 3, "window {win_w}: tabs: {tabs:?}");
                    let pad = crate::shell::scale::S5;
                    let all = texts(w);
                    let mut checked = 0;
                    for (path, tab) in &tabs {
                        let inside: Vec<_> = all
                            .iter()
                            .filter(|t| t.visible() && tab.contains(&t.bounds().center()))
                            .collect();
                        // Only the result tabs (rtab-0..N) are under test, not Plan, Messages, Stats.
                        if inside.is_empty()
                            || !path
                                .rsplit('-')
                                .next()
                                .and_then(|n| n.parse::<usize>().ok())
                                .is_some_and(|n| n < results.len())
                        {
                            continue;
                        }
                        for t in inside {
                            let b = t.bounds();
                            let path = path.rsplit('/').next().unwrap_or(path);
                            let (l, r) = (
                                f32::from(b.left() - tab.left()),
                                f32::from(tab.right() - b.right()),
                            );
                            println!("{path}: {:?} left {l} right {r}", t.text());
                            assert!(
                                l + 0.5 >= pad && r + 0.5 >= pad,
                                "window {win_w}: {path} {:?}: left {l} right {r} px < padding {pad}",
                                t.text()
                            );
                            checked += 1;
                        }
                    }
                    assert!(checked >= 2, "window {win_w}: texts checked: {checked}");
                });
            });
        }
    }

    /// The search field and the Connections section header start at one left edge.
    #[gpui_kit::test]
    fn sidebar_search_and_section_header_share_a_left_edge(cx: &mut TestAppContext) {
        let (h, _) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            None,
        );
        in_window(cx, h, |w, _| {
            let file = dump_to_file(w, "sidebar");
            let search = bounds(w, "sb-search");
            let header = bounds(w, "conns-toggle");
            assert!(file.exists());
            assert_left_aligned(&[("search", search), ("connections header", header)], 0.5);
            // The `+` button's hover box ends where the search box ends.
            let add = bounds(w, "add-conn");
            assert_right_aligned(&[("search", search), ("add connection", add)], 0.5);
        });
    }

    /// The Connections header: label centered in its toggle with the side padding,
    /// and the `+` button on the same row center.
    #[gpui_kit::test]
    fn sidebar_connections_header_is_centered_and_padded(cx: &mut TestAppContext) {
        let (h, _) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            None,
        );
        in_window(cx, h, |w, _| {
            let toggle = bounds(w, "conns-toggle");
            let label = text_bounds(w, &rust_i18n::t!("sidebar.connections"));
            assert_v_centers_aligned(&[("toggle", toggle), ("label", label)], 1.0);
            assert_inset(toggle, label, 0.0, "Connections label in its toggle");
            assert!(label.left() - toggle.left() >= px(crate::shell::scale::S3));
            let add = bounds(w, "add-conn");
            assert_v_centers_aligned(&[("connections toggle", toggle), ("+", add)], 0.5);
        });
    }

    fn sweep_after(
        cx: &mut TestAppContext,
        name: &str,
        act: impl FnOnce(
            &mut crate::shell::Locus,
            &mut Window,
            &mut gpui_kit::Context<crate::shell::Locus>,
        ),
    ) {
        let (h, view) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            Some("d1"),
        );
        in_window(cx, h, |window, cx| {
            view.update(cx, |l, cx| act(l, window, cx))
        });
        for _ in 0..3 {
            crate::shell::ui_tests::frame(cx, h);
        }
        in_window(cx, h, |w, _| {
            dump_to_file(w, name);
            assert_clean(w, name);
        });
    }

    /// Automatic sweep: the main window with a query tab.
    #[gpui_kit::test]
    fn sweep_main_window(cx: &mut TestAppContext) {
        sweep_after(cx, "sweep-main", |_, _, _| {});
    }

    /// Automatic sweep: a table view (filter bar and grid).
    #[gpui_kit::test]
    fn sweep_table_view(cx: &mut TestAppContext) {
        sweep_after(cx, "sweep-table-view", |l, window, cx| {
            l.add_table_view("d1".into(), "main".into(), "users".into(), window, cx);
        });
    }

    /// Automatic sweep: the settings page.
    #[gpui_kit::test]
    fn sweep_settings(cx: &mut TestAppContext) {
        sweep_after(cx, "sweep-settings", |l, window, cx| {
            l.open_settings(window, cx)
        });
    }

    /// Empty state: welcome card with "新增連線" button, paste-URL input, and 3 shortcut rows.
    #[gpui_kit::test]
    fn welcome_card_layout_and_primary_action(cx: &mut TestAppContext) {
        let (h, view) = locus(cx, 1300., vec![], &[], None);
        for _ in 0..3 {
            crate::shell::ui_tests::frame(cx, h);
        }
        in_window(cx, h, |w, cx| {
            dump_to_file(w, "welcome");
            assert_clean(w, "welcome");
            let card = bounds(w, "welcome-card");
            let add = bounds(w, "welcome-add");
            let url = bounds(w, "welcome-url");
            let open = bounds(w, "welcome-open");
            let pal = bounds(w, "welcome-palette");
            let cfg = bounds(w, "welcome-settings");
            // Primary button centered horizontally in the card.
            assert!(
                (f32::from(add.center().x) - f32::from(card.center().x)).abs() <= 1.0,
                "add button centered in card: add={add:?} card={card:?}"
            );
            assert!(add.bottom() < url.top(), "button above URL input");
            assert!(url.bottom() < open.top(), "URL input above shortcuts");
            assert_left_aligned(
                &[("url", url), ("open", open), ("pal", pal), ("cfg", cfg)],
                0.5,
            );
            assert_right_aligned(
                &[("url", url), ("open", open), ("pal", pal), ("cfg", cfg)],
                0.5,
            );
            w.click("welcome-add", cx);
        });
        crate::shell::ui_tests::frame(cx, h);
        let opened = cx.update(|cx| view.read(cx).form.is_some());
        assert!(opened, "clicking 新增連線 opens the connection form");
    }

    /// New connection dialog: sweep + 4-column grid, host/port, user/password, footer alignments.
    #[gpui_kit::test]
    fn new_connection_dialog_grid_and_footer_alignments(cx: &mut TestAppContext) {
        let (h, view) = locus(
            cx,
            1300.,
            vec![sqlite("other", "192.168.0.11", Env::Dev)],
            &[],
            None,
        );
        in_window(cx, h, |window, cx| {
            view.update(cx, |l, cx| l.open_form(None, window, cx));
        });
        for _ in 0..3 {
            crate::shell::ui_tests::frame(cx, h);
        }
        in_window(cx, h, |w, cx| {
            dump_to_file(w, "new-conn");
            assert_clean(w, "new-conn");

            let form = bounds(w, "conn-form");
            let header = bounds(w, "conn-header");
            let rail = bounds(w, "conn-rail");
            let footer = bounds(w, "conn-footer");
            let url = bounds(w, "conn-url");
            let name = bounds(w, "conn-name");
            let env = bounds(w, "conn-env");
            let host = bounds(w, "conn-host");
            let port = bounds(w, "conn-port");
            let user = bounds(w, "conn-user");
            let pw = bounds(w, "conn-password");
            let db = bounds(w, "conn-database");
            let test_btn = bounds(w, "test");
            let cancel_btn = bounds(w, "cancel");
            let save_btn = bounds(w, "save");

            // Left edges of full/first-col fields match.
            assert_left_aligned(
                &[
                    ("url", url),
                    ("name", name),
                    ("env", env),
                    ("host", host),
                    ("user", user),
                    ("db", db),
                ],
                0.5,
            );
            // Right edges of full/last-col fields match.
            assert_right_aligned(
                &[
                    ("url", url),
                    ("name", name),
                    ("env", env),
                    ("port", port),
                    ("pw", pw),
                    ("db", db),
                ],
                0.5,
            );
            // Host (3 cols) + Port (1 col).
            assert_v_centers_aligned(&[("host", host), ("port", port)], 0.5);
            assert!(host.right() < port.left(), "host left of port");
            assert!(
                f32::from(host.size.width) > f32::from(port.size.width) * 2.5,
                "host 3 cols vs port 1 col: host={host:?} port={port:?}"
            );
            // User (2 cols) + Password (2 cols).
            assert_v_centers_aligned(&[("user", user), ("pw", pw)], 0.5);
            assert!(user.right() < pw.left(), "user left of password");
            assert!(
                (f32::from(user.size.width) - f32::from(pw.size.width)).abs() <= 1.0,
                "user/pw equal width: user={user:?} pw={pw:?}"
            );
            // Full-bleed header, rail, and footer.
            assert_left_aligned(
                &[
                    ("form", form),
                    ("header", header),
                    ("rail", rail),
                    ("footer", footer),
                ],
                0.5,
            );
            assert_right_aligned(
                &[("form", form), ("header", header), ("footer", footer)],
                0.5,
            );
            assert_v_centers_aligned(
                &[
                    ("test", test_btn),
                    ("cancel", cancel_btn),
                    ("save", save_btn),
                ],
                0.5,
            );
            assert!(test_btn.right() < cancel_btn.left(), "test on left");
            assert!(cancel_btn.right() < save_btn.left(), "cancel before save");

            // Switch to 正式 (Prod) and verify clean single-line hint.
            w.click("conn-env-4", cx);
        });
        for _ in 0..2 {
            crate::shell::ui_tests::frame(cx, h);
        }
        in_window(cx, h, |w, _| {
            dump_to_file(w, "new-conn-prod");
            assert_clean(w, "new-conn-prod");
            let hint = bounds(w, "env-hint");
            assert!(
                hint.size.height <= px(24.),
                "prod env hint stays single-line: {hint:?}"
            );
        });
    }

    /// A deliberately broken row: the sweep must report it.
    struct Broken;
    impl gpui_kit::Render for Broken {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::base::TestTextExt as _;
            use gpui_kit::{
                InteractiveElement as _, ParentElement as _, Styled as _, TestSupportExt as _, div,
            };
            div().p(px(10.)).child(
                div()
                    .id("bad-row")
                    .flex()
                    .items_start() // text pinned to the top: off-centre
                    .h(px(32.))
                    .w(px(200.))
                    .child(div().id("bad-a").w(px(60.)).h(px(20.)).test_support())
                    // pulled left onto `bad-a`: overlap
                    .child(
                        div()
                            .id("bad-b")
                            .ml(px(-8.))
                            .w(px(60.))
                            .h(px(20.))
                            .test_support(),
                    )
                    .child(div().text_size(px(12.)).child("Hi").test_text("Hi"))
                    .test_support(),
            )
        }
    }

    #[test]
    fn sweep_reports_overlap_and_off_centre_text() {
        crate::shell::ui_tests::with_fallback_text(|cx| {
            let (h, _) = crate::shell::ui_tests::open(cx, 400., 100., |_, cx| {
                gpui_kit::AppContext::new(cx, |_| Broken)
            });
            in_window(cx, h, |w, _| {
                let issues = sweep(w, 40., 1.);
                println!("{issues:#?}");
                assert!(
                    issues.iter().any(|i| i.starts_with("overlap")
                        && i.contains("bad-a")
                        && i.contains("bad-b")),
                    "{issues:#?}"
                );
                assert!(
                    issues
                        .iter()
                        .any(|i| i.starts_with("off-centre") && i.contains("\"Hi\"")),
                    "{issues:#?}"
                );
            });
        });
    }
}
