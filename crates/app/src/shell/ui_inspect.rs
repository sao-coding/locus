//! UI inspection for agents and tests: dump the last frame's geometry to JSON and
//! assert alignment with a tolerance, instead of guessing from code or pixels.
//!
//! Elements show up when they carry an id registered with `.test_support()` (or
//! are Kit controls that register themselves); every painted text shows up with
//! its `ElementId` path. See `.claude/skills/ui-inspect/SKILL.md`.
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

    // ---- menus -------------------------------------------------------------------

    use crate::shell::menu;
    use gpui_kit::component::menu::PopupMenu;
    use gpui_kit::{
        AppContext as _, Context, ElementId, Entity, IntoElement, ParentElement as _, Point,
        Render, Role, Styled as _, div,
    };

    /// The open menu's rows (kit menu items, separators left out) and our label boxes.
    fn menu_rows(w: &Window) -> (Vec<Bounds<Pixels>>, Vec<Bounds<Pixels>>) {
        let rows = w
            .find_all_by_role(Role::MenuItem)
            .into_iter()
            .map(|e| e.bounds())
            .filter(|b| b.size.height > px(8.))
            .collect();
        let labels = gpui_kit::base::test_support::find_all(w, &[], &ElementId::from("menu-row"))
            .into_iter()
            .map(|e| e.bounds())
            .collect();
        (rows, labels)
    }

    /// Rows are 32 px (section titles 28), every label box starts at one x, every label is
    /// centred in its row, the menu is at least 224 px wide and nothing leaves the menu.
    fn assert_menu_geometry(w: &Window, what: &str) {
        let panel = bounds(w, "popup-menu");
        let (rows, labels) = menu_rows(w);
        assert!(rows.len() >= 3, "{what}: rows found: {rows:?}");
        for r in &rows {
            let h = f32::from(r.size.height);
            assert!(
                (h - menu::ROW).abs() <= 0.5 || (h - 28.).abs() <= 0.5,
                "{what}: row height {h} px, want {} px: {r:?}",
                menu::ROW
            );
            assert_inset(panel, *r, 0.0, &format!("{what}: row in the menu"));
        }
        assert!(
            f32::from(panel.size.width) >= menu::MIN_W - 0.5,
            "{what}: menu width {} px < {} px",
            f32::from(panel.size.width),
            menu::MIN_W
        );
        let named: Vec<(&str, Bounds<Pixels>)> = labels.iter().map(|b| ("label", *b)).collect();
        assert_left_aligned(&named, 0.5);
        for l in &labels {
            let row = rows
                .iter()
                .find(|r| r.contains(&l.center()))
                .unwrap_or_else(|| panic!("{what}: label box {l:?} outside every row"));
            assert_v_centers_aligned(&[("row", *row), ("label", *l)], 0.5);
            assert_inset(*row, *l, 0.0, &format!("{what}: label in its row"));
            // The icon column: 8 px + 16 px + 8 px from the row's left edge.
            let lead = f32::from(l.left() - row.left());
            assert!(
                (lead - 32.).abs() <= 0.5,
                "{what}: label starts {lead} px into its row, want 32"
            );
        }
        for t in gpui_kit::base::test_support::texts(w)
            .iter()
            .filter(|t| t.visible() && panel.contains(&t.bounds().center()))
        {
            let b = t.bounds();
            let row = rows.iter().find(|r| r.contains(&b.center()));
            if let Some(row) = row {
                assert_v_centers_aligned(&[("row", *row), (t.text(), b)], 1.0);
                assert!(
                    b.right() <= row.right() + px(0.5),
                    "{what}: text {:?} runs out of its row: {b:?} vs {row:?}",
                    t.text()
                );
            }
        }
    }

    struct MenuHost {
        menu: Entity<PopupMenu>,
        at: Point<Pixels>,
    }

    impl Render for MenuHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(menu::popup_at(&self.menu, self.at))
        }
    }

    type Build = dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu;

    /// A window showing the menu `build` makes, opened at `at`.
    fn menu_host(
        cx: &mut TestAppContext,
        at: (f32, f32),
        build: Box<Build>,
    ) -> gpui_kit::AnyWindowHandle {
        let (h, _) = crate::shell::ui_tests::open(cx, 800., 600., move |window, cx| {
            crate::shell::style::apply_theme(window, cx);
            let m = PopupMenu::build(window, cx, move |m, window, cx| build(m, window, cx));
            cx.new(|_| MenuHost {
                menu: m,
                at: Point::new(px(at.0), px(at.1)),
            })
        });
        crate::shell::ui_tests::frame(cx, h);
        h
    }

    /// Every kind of row `shell::menu` makes, a submenu and a label too long for the menu.
    fn sample(m: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        m.item(menu::row(
            "Copy".into(),
            Some("copy"),
            Some("Ctrl+C"),
            false,
            |_, _| {},
        ))
        .item(menu::item("Rename".into(), None, |_, _| {}))
        .item(menu::off("Close to the right".into(), Some("x"), None))
        .item(menu::item(
            "A very long label that does not fit into the widest menu the kit allows \
                 and has to be cut off with an ellipsis"
                .into(),
            Some("table"),
            |_, _| {},
        ))
        .submenu_with_icon(
            Some(menu::slot(Some("folder"))),
            "Move to Space",
            window,
            cx,
            |s, _, _| s.item(menu::item("Work".into(), None, |_, _| {})),
        )
        .separator()
        .item(menu::head("Section".into()))
        .item(menu::danger("Delete".into(), Some("trash"), |_, _| {}))
    }

    /// The shared menu row: 32 px rows, a 224 px minimum width, labels on one x and centred,
    /// long labels cut off inside the menu.
    #[gpui_kit::test]
    fn menu_rows_are_32_px_and_menus_224_px_wide(cx: &mut TestAppContext) {
        let h = menu_host(cx, (40., 40.), Box::new(sample));
        in_window(cx, h, |w, _| {
            dump_to_file(w, "menu");
            assert_menu_geometry(w, "menu");
        });
    }

    /// A menu opened at the bottom-right corner stays inside the window.
    #[gpui_kit::test]
    fn menu_at_the_window_corner_is_clamped_inside(cx: &mut TestAppContext) {
        let h = menu_host(cx, (790., 590.), Box::new(sample));
        in_window(cx, h, |w, _| {
            let panel = bounds(w, "popup-menu");
            let win = Bounds::new(Default::default(), w.viewport_size());
            assert_inset(win, panel, 4.0 - 0.01, "menu in the window");
            assert_menu_geometry(w, "corner menu");
        });
    }

    /// The real tab right-click menu (the same builder every tab surface uses) has the same
    /// geometry: short labels, so the menu is exactly the minimum width.
    #[gpui_kit::test]
    fn tab_menu_rows_are_32_px(cx: &mut TestAppContext) {
        let (_, view) = locus(
            cx,
            1300.,
            vec![sqlite("d1", "demo", Env::Dev)],
            &["d1"],
            None,
        );
        let build = cx.update(|cx| {
            let l = view.read(cx);
            l.tab_context_menu(&l.space().focused_tab_id(), view.downgrade(), cx)
        });
        let h = menu_host(cx, (40., 40.), Box::new(build));
        in_window(cx, h, |w, _| {
            dump_to_file(w, "tab-menu");
            assert_menu_geometry(w, "tab menu");
            let width = f32::from(bounds(w, "popup-menu").size.width);
            assert!(
                (width - menu::MIN_W).abs() <= 0.5,
                "tab menu width {width} px, want {}",
                menu::MIN_W
            );
        });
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
}
