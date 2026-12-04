//! Table view: a table opened from the object tree shows its grid at full
//! height with a WHERE field, a sort and "SQL" (a query tab of the same SQL)
//! above it, in place of the editor. The editor keeps the SQL behind the view,
//! so Run, persistence and a restored tab see an ordinary query.

use super::*;
use crate::shell::icons::icon;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use locus_core::connection::store::DbKind;
use locus_core::query::table_view::TableView;

pub(crate) struct TableMode {
    pub view: TableView,
    kind: DbKind,
    pub filter: Entity<InputState>,
    /// A restored view: runs once, when it is first shown.
    pub run_on_show: bool,
    _sub: Subscription,
}

impl QueryTab {
    /// Turns this tab into the table view of `view`; the caller runs `table_sql`.
    pub(crate) fn enter_table_mode(
        &mut self,
        view: TableView,
        kind: DbKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filter = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(t!("tblv.where_ph").to_string());
            s.set_value(view.filter.clone(), window, cx);
            s
        });
        let sub = cx.subscribe_in(
            &filter,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.apply_table_filter(window, cx);
                }
            },
        );
        self.table_mode = Some(TableMode {
            view,
            kind,
            filter,
            run_on_show: false,
            _sub: sub,
        });
        self.sync_table_sql(window, cx);
    }

    /// The SQL behind the view, identifiers quoted for the engine.
    pub(crate) fn table_sql(&self) -> Option<String> {
        let m = self.table_mode.as_ref()?;
        let spec = locus_core::connection::engine::spec(m.kind);
        Some(m.view.sql(|s| spec.quote_identifier(s)))
    }

    /// The view to save with the tab, the WHERE field as typed so far.
    pub(crate) fn table_view_now(&self, cx: &App) -> Option<TableView> {
        let m = self.table_mode.as_ref()?;
        let mut v = m.view.clone();
        v.filter = m.filter.read(cx).value().to_string();
        Some(v)
    }

    /// The editor holds the view's SQL (not marked as an unsaved change).
    fn sync_table_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sql) = self.table_sql() else {
            return;
        };
        self.doc.baseline = sql.clone();
        let state = self.editor.read(cx).state.clone();
        state.update(cx, |s, cx| s.set_value(sql, window, cx));
    }

    /// Runs a restored view the first time it is rendered (lazy, once).
    pub(super) fn run_restored_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.table_mode.as_mut() else {
            return;
        };
        if !std::mem::take(&mut m.run_on_show) {
            return;
        }
        cx.defer_in(window, |this, window, cx| this.apply_table_filter(window, cx));
    }

    fn rerun_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_table_sql(window, cx);
        cx.emit(TabEvent::Changed);
        if let Some(sql) = self.table_sql() {
            cx.emit(TabEvent::RunSql(sql));
        }
        cx.notify();
    }

    pub(crate) fn apply_table_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.table_mode.as_mut() else {
            return;
        };
        m.view.filter = m.filter.read(cx).value().to_string();
        self.rerun_table(window, cx);
    }

    pub(crate) fn set_table_order(
        &mut self,
        order: Option<(String, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(m) = self.table_mode.as_mut() else {
            return;
        };
        if m.view.order == order {
            return;
        }
        m.view.order = order;
        // The WHERE field as typed goes with it, as Enter would.
        m.view.filter = m.filter.read(cx).value().to_string();
        self.rerun_table(window, cx);
    }

    fn open_table_sql(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.table_mode.as_mut() else {
            return;
        };
        m.view.filter = m.filter.read(cx).value().to_string();
        if let (Some(conn_id), Some(sql)) = (self.conn_id.clone(), self.table_sql()) {
            cx.emit(TabEvent::OpenTable { conn_id, sql });
        }
    }

    fn render_table_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(m) = self.table_mode.as_ref() else {
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        let me = cx.entity().downgrade();
        let cols: Vec<String> = self
            .current_table()
            .map(|t| {
                t.read(cx)
                    .delegate()
                    .rs
                    .columns()
                    .iter()
                    .map(|c| c.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let order = m.view.order.clone();
        let sort_label = match &order {
            Some((c, _)) => t!("tblv.sort_by", col = c).into_owned(),
            None => t!("tblv.sort").into_owned(),
        };
        let cur = order.clone();
        let sort = Button::new("tblv-sort")
            .ghost()
            .icon(icon("list-ordered"))
            .label(sort_label)
            .tooltip(t!("tblv.sort_tip").to_string())
            .dropdown_menu(move |mut menu, _, _| {
                let m = me.clone();
                menu = menu.item(
                    PopupMenuItem::new(t!("tblv.no_sort").to_string())
                        .checked(cur.is_none())
                        .on_click(move |_, w, cx| {
                            let _ = m.update(cx, |t, cx| t.set_table_order(None, w, cx));
                        }),
                );
                let desc = cur.as_ref().is_some_and(|(_, d)| *d);
                for c in cols.iter().cloned() {
                    let m = me.clone();
                    let checked = cur.as_ref().is_some_and(|(o, _)| *o == c);
                    menu = menu.item(PopupMenuItem::new(c.clone()).checked(checked).on_click(
                        move |_, w, cx| {
                            let o = Some((c.clone(), desc));
                            let _ = m.update(cx, |t, cx| t.set_table_order(o, w, cx));
                        },
                    ));
                }
                menu
            });
        let dir = order.as_ref().map(|(c, desc)| {
            let (c, desc) = (c.clone(), *desc);
            Button::new("tblv-dir")
                .ghost()
                .icon(icon(if desc { "chevron-down" } else { "chevron-up" }))
                .tooltip(
                    if desc {
                        t!("tblv.desc")
                    } else {
                        t!("tblv.asc")
                    }
                    .to_string(),
                )
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.set_table_order(Some((c.clone(), !desc)), w, cx)
                }))
        });
        h_flex()
            .id("table-bar")
            .flex_none()
            .gap(px(sc::S4))
            .px(px(sc::S4))
            .py(px(sc::S3))
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                icon("filter")
                    .size(px(14.))
                    .flex_none()
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .id("table-where")
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&m.filter)),
            )
            // The arrow sits right after the sort label: no gap and a compact button, never an
            // overlap (a negative margin made the two hit areas overlap).
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .child(div().id("tblv-sort-box").child(sort).test_support())
                    .children(dir.map(|d| div().id("tblv-dir-box").child(d.compact()).test_support())),
            )
            .child(
                Button::new("tblv-sql")
                    .ghost()
                    .icon(icon("query"))
                    .label(t!("tblv.sql").to_string())
                    .tooltip(t!("tblv.sql_tip").to_string())
                    .on_click(cx.listener(|t, _, _, cx| t.open_table_sql(cx))),
            )
            .test_support()
            .into_any_element()
    }

    /// The pane of a table view: the bar and the results at full height.
    pub(super) fn render_table_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let bar = self.render_table_bar(cx);
        let lower = self.render_results(cx);
        v_flex()
            .id("table-pane")
            .key_context("QueryTab")
            .size_full()
            .children(self.grid_menu.as_ref().map(|(m, pos, _)| {
                deferred(anchored().position(*pos).snap_to_window().child(m.clone()))
                    .with_priority(1)
            }))
            .child(bar)
            .child(
                div()
                    .id("table-results")
                    .flex_1()
                    .min_h_0()
                    .child(lower)
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }
}
