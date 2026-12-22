//! Reusable filterable data-type picker (`Input` + caret `Popover` `List`)
//! with PostgreSQL user-defined types (enums & domains) loaded asynchronously.

use crate::shell::scale::*;
use crate::shell::*;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::IndexPath;
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::popover::Popover;
use locus_core::connection::db::{Cell, Driver as _, Outcome, QueryEvent, QueryOptions};
use locus_core::connection::driver::DriverHandle;
use locus_core::query::column_types;
use locus_core::util::copyfmt::Dialect;
use std::cell::Cell as StdCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PickerEntry {
    pub(crate) label: String,
    pub(crate) is_udt: bool,
}

pub(crate) struct PickerListDelegate {
    all: Vec<PickerEntry>,
    filtered: Vec<PickerEntry>,
    pub(crate) query: String,
    selected_index: Option<IndexPath>,
    current_value: String,
    item_id: &'static str,
    empty_key: &'static str,
    udt_tag_key: &'static str,
}

impl PickerListDelegate {
    pub(crate) fn new(
        items: impl IntoIterator<Item = impl Into<String>>,
        current_value: String,
        item_id: &'static str,
        empty_key: &'static str,
    ) -> Self {
        let all: Vec<PickerEntry> = items
            .into_iter()
            .map(|s| PickerEntry {
                label: s.into(),
                is_udt: false,
            })
            .collect();
        let filtered = all.clone();
        Self {
            all,
            filtered,
            query: String::new(),
            selected_index: None,
            current_value,
            item_id,
            empty_key,
            udt_tag_key: "structure.udt_tag",
        }
    }

    pub(crate) fn set_user_types(&mut self, udts: Vec<String>) {
        self.all.retain(|e| !e.is_udt);
        for u in udts {
            if !self.all.iter().any(|e| e.label == u) {
                self.all.push(PickerEntry {
                    label: u,
                    is_udt: true,
                });
            }
        }
        self.apply_filter();
    }

    pub(crate) fn set_current_value(&mut self, value: String) {
        self.current_value = value;
    }

    fn apply_filter(&mut self) {
        if self.query.is_empty() {
            self.filtered = self.all.clone();
        } else {
            let q = &self.query;
            self.filtered = self
                .all
                .iter()
                .filter(|e| e.label.to_ascii_lowercase().contains(q))
                .cloned()
                .collect();
        }
    }

    pub(crate) fn item(&self, ix: IndexPath) -> Option<&PickerEntry> {
        self.filtered.get(ix.row)
    }

    fn position_of_value(&self, value: &str) -> Option<IndexPath> {
        let needle = value.trim();
        if needle.is_empty() {
            return None;
        }
        self.filtered
            .iter()
            .position(|e| e.label.eq_ignore_ascii_case(needle))
            .map(|row| IndexPath::default().row(row))
    }
}

impl ListDelegate for PickerListDelegate {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.query = query.trim().to_ascii_lowercase();
        self.apply_filter();
        Task::ready(())
    }

    fn items_count(&self, section: usize, _cx: &App) -> usize {
        if section == 0 {
            self.filtered.len()
        } else {
            0
        }
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let entry = self.filtered.get(ix.row)?;
        let is_current = entry.label.eq_ignore_ascii_case(self.current_value.trim());
        let t = crate::shell::theme::tokens(cx);
        let mono = cx.theme().mono_font_family.clone();
        let tag_color = t.tx3;
        let tag_key = self.udt_tag_key;
        Some(
            ListItem::new((self.item_id, ix.row))
                .accessibility_label(entry.label.clone())
                .check_icon(IconName::Check)
                .confirmed(is_current)
                .rounded(px(R_SM))
                .py(px(S2))
                .px(px(S4))
                .child(
                    div()
                        .font_family(mono)
                        .text_size(px(TX_SM))
                        .truncate()
                        .child(entry.label.clone()),
                )
                .when(entry.is_udt, |item| {
                    item.suffix(move |_, _| {
                        div()
                            .text_size(px(TX_XS))
                            .text_color(tag_color)
                            .child(t!(tag_key).to_string())
                    })
                }),
        )
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        div()
            .w_full()
            .py(px(S6))
            .px(px(S4))
            .text_size(px(TX_SM))
            .text_color(t.tx3)
            .text_center()
            .child(t!(self.empty_key).to_string())
            .into_any_element()
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) {
        self.selected_index = ix;
    }
}

pub(crate) fn sync_picker_list(
    list: &Entity<ListState<PickerListDelegate>>,
    current: &str,
    window: &mut Window,
    cx: &mut App,
) {
    list.update(cx, |list, cx| {
        list.delegate_mut().set_current_value(current.to_string());
        if !list.delegate().query.is_empty() {
            list.set_query("", window, cx);
        }
        let match_ix = list
            .delegate()
            .position_of_value(current)
            .or_else(|| (!list.delegate().filtered.is_empty()).then(IndexPath::default));
        list.set_selected_index(match_ix, window, cx);
        if let Some(ix) = match_ix {
            list.scroll_to_item(ix, ScrollStrategy::Center, window, cx);
        }
    });
}

fn cell_text(cell: Cell<'_>) -> Option<std::borrow::Cow<'_, str>> {
    match cell {
        Cell::Null => None,
        Cell::Text(s) => Some(std::borrow::Cow::Borrowed(s)),
        Cell::Bytes(b) => Some(String::from_utf8_lossy(b)),
    }
}

/// Queries PostgreSQL user-defined enum/domain types once (best effort).
pub(crate) async fn fetch_pg_user_types(driver: &DriverHandle) -> Vec<String> {
    let mut h = driver.query(
        column_types::pg_user_types_sql().to_string(),
        QueryOptions::default(),
    );
    let mut out = Vec::new();
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Batch(b) => {
                if b.columns() < 2 {
                    continue;
                }
                for row in 0..b.rows() {
                    let (Some(schema), Some(name)) =
                        (cell_text(b.cell(row, 0)), cell_text(b.cell(row, 1)))
                    else {
                        continue;
                    };
                    let formatted = column_types::format_pg_user_type(
                        schema.as_ref(),
                        name.as_ref(),
                        &|n| driver.quote_identifier(n),
                    );
                    if !out.contains(&formatted) {
                        out.push(formatted);
                    }
                }
            }
            QueryEvent::Finished(Outcome::Failed(_))
            | QueryEvent::Finished(Outcome::Cancelled) => return Vec::new(),
            QueryEvent::Finished(Outcome::Done { .. }) => break,
            _ => {}
        }
    }
    out
}

/// State of a reusable editable SQL type picker (`Input` + caret `Popover` `List`).
pub(crate) struct TypePickerState {
    pub(crate) input: Entity<InputState>,
    pub(crate) list: Entity<ListState<PickerListDelegate>>,
    pub(crate) pop_open: Rc<StdCell<bool>>,
    pub(crate) picker_w: Rc<StdCell<Pixels>>,
    pub(crate) _list_sub: Rc<Subscription>,
}

impl TypePickerState {
    pub(crate) fn new(
        dialect: Dialect,
        initial: &str,
        cached_udts: Option<&[String]>,
        item_id: &'static str,
        empty_key: &'static str,
        on_pick: Option<Rc<dyn Fn(&str, &mut Window, &mut App)>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let initial_owned = initial.to_string();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial_owned.clone()));
        let list = cx.new(|cx| {
            let mut del = PickerListDelegate::new(
                column_types::common_types(dialect).iter().copied(),
                initial_owned,
                item_id,
                empty_key,
            );
            if let Some(udts) = cached_udts {
                del.set_user_types(udts.to_vec());
            }
            ListState::new(del, window, cx).searchable(true)
        });
        let pop_open = Rc::new(StdCell::new(false));
        let picker_w = Rc::new(StdCell::new(px(220.)));
        let _list_sub = Rc::new(window.subscribe(&list, cx, {
            let input = input.clone();
            let pop_open = pop_open.clone();
            let on_pick = on_pick.clone();
            move |list, ev: &ListEvent, window, cx| {
                if let ListEvent::Confirm(ix) = ev {
                    let chosen = list
                        .read(cx)
                        .delegate()
                        .item(*ix)
                        .map(|e| e.label.clone());
                    if let Some(ty) = chosen {
                        input.update(cx, |s, cx| s.set_value(ty.clone(), window, cx));
                        pop_open.set(false);
                        input.read(cx).focus_handle(cx).focus(window, cx);
                        if let Some(cb) = &on_pick {
                            cb(&ty, window, cx);
                        }
                        cx.refresh_windows();
                    }
                }
            }
        }));
        Self {
            input,
            list,
            pop_open,
            picker_w,
            _list_sub,
        }
    }

    pub(crate) fn value(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub(crate) fn is_menu_open(&self) -> bool {
        self.pop_open.get()
    }

    pub(crate) fn close_menu(&self, window: &mut Window, cx: &mut App) {
        if self.pop_open.replace(false) {
            self.input.read(cx).focus_handle(cx).focus(window, cx);
            cx.refresh_windows();
        }
    }
}

pub(crate) struct TypePickerIds {
    pub(crate) root: &'static str,
    pub(crate) input: &'static str,
    pub(crate) pop: &'static str,
    pub(crate) drop: &'static str,
    pub(crate) menu: &'static str,
}

/// Renders an editable `Input` alongside a filterable caret `Popover` `List`.
pub(crate) fn render_type_picker(
    ids: TypePickerIds,
    state: &TypePickerState,
    compact: bool,
    tooltip: String,
    search_placeholder: String,
    cx: &App,
) -> AnyElement {
    let picker_w = state.picker_w.clone();
    let pop_open = state.pop_open.clone();
    let input = state.input.clone();
    let list = state.list.clone();

    let input_el = if compact {
        Styled::h(Input::new(&state.input), px(H_COMPACT))
            .id(ids.input)
            .px(px(S3))
            .py_0()
            .rounded(px(R_SM))
            .text_size(px(TX_SM))
    } else {
        Input::new(&state.input).id(ids.input).px(px(S5))
    };

    h_flex()
        .id(ids.root)
        .test_support()
        .w_full()
        .gap(px(S1))
        .items_center()
        .on_prepaint(move |bounds, _, _| picker_w.set(bounds.size.width))
        .child(div().flex_1().min_w_0().child(input_el))
        .child(
            Popover::new(ids.pop)
                .anchor(Anchor::TopRight)
                .offset(px(S1))
                .appearance(false)
                .open(state.pop_open.get())
                .track_focus(&list.focus_handle(cx))
                .on_open_change({
                    let pop_open = pop_open.clone();
                    let list = list.clone();
                    let input = input.clone();
                    move |next, window, cx| {
                        pop_open.set(*next);
                        if *next {
                            let cur = input.read(cx).value().to_string();
                            sync_picker_list(&list, &cur, window, cx);
                        }
                        cx.refresh_windows();
                    }
                })
                .trigger(
                    btn::icon(ids.drop, crate::shell::icons::icon("caret-down"))
                        .secondary()
                        .when(compact, |b| b.compact())
                        .when(!state.pop_open.get(), |b| b.tooltip(tooltip.clone()))
                        .accessibility_label(tooltip),
                )
                .content({
                    let list = list.clone();
                    let w = state.picker_w.get().max(px(220.));
                    move |_, _, cx| {
                        v_flex()
                            .id(ids.menu)
                            .test_support()
                            .w(w)
                            .popover_style(cx)
                            .child(
                                List::new(&list)
                                    .search_placeholder(search_placeholder.clone())
                                    .max_h(px(240.))
                                    .paddings(Edges::all(px(S2))),
                            )
                    }
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    use locus_core::connection::db::{
        BatchBuilder, ColumnMeta, DbError, ErrorKind, QueryControl, channel, finished,
    };
    use locus_core::connection::store::DbKind;
    use std::sync::Arc;

    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("tokio runtime")
            .block_on(fut)
    }

    struct NoopCtrl;
    impl QueryControl for NoopCtrl {
        fn cancel(&self) {}
    }

    enum StubReply {
        Rows(Vec<(&'static [u8], &'static [u8])>),
        Fail(&'static str),
    }

    struct StubDriver {
        reply: StubReply,
    }

    impl locus_core::connection::db::Driver for StubDriver {
        fn kind(&self) -> &'static str {
            "postgres"
        }

        fn quote_identifier(&self, name: &str) -> String {
            format!("\"{}\"", name.replace('"', "\"\""))
        }

        fn query(&self, _: String, _: QueryOptions) -> locus_core::connection::db::QueryHandle {
            match &self.reply {
                StubReply::Fail(msg) => finished(Outcome::Failed(DbError::new(
                    ErrorKind::Query,
                    (*msg).to_string(),
                ))),
                StubReply::Rows(rows) => {
                    let (sink, handle) = channel(8, Arc::new(NoopCtrl));
                    let cols = vec![
                        ColumnMeta {
                            name: "nspname".into(),
                            type_name: "name".into(),
                            nullable: Some(false),
                            origin: None,
                        },
                        ColumnMeta {
                            name: "typname".into(),
                            type_name: "name".into(),
                            nullable: Some(false),
                            origin: None,
                        },
                    ];
                    let mut b = BatchBuilder::new(2);
                    for (schema, name) in rows {
                        b.push(Some(schema));
                        b.push(Some(name));
                        b.end_row();
                    }
                    let count = rows.len() as u64;
                    let batch = b.finish();
                    std::thread::spawn(move || {
                        let _ = sink.blocking_send(QueryEvent::Started { session_id: 1 });
                        let _ = sink.blocking_send(QueryEvent::Columns(cols));
                        let _ = sink.blocking_send(QueryEvent::Batch(batch));
                        let _ = sink.blocking_send(QueryEvent::Finished(Outcome::Done {
                            rows: count,
                        }));
                    })
                    .join()
                    .unwrap();
                    handle
                }
            }
        }

        fn kill_session(&self, _: u64) -> locus_core::connection::db::QueryHandle {
            finished(Outcome::Done { rows: 0 })
        }
    }

    #[test]
    fn fetch_pg_user_types_qualifies_non_public_schemas_quotes_reserved_and_decodes_bytes() {
        let driver = DriverHandle::from_driver(
            DbKind::Postgres,
            StubDriver {
                reply: StubReply::Rows(vec![
                    (b"public", b"mood"),
                    (b"public", b"user"),
                    (b"public", b"MyEnum"),
                    (b"sales", b"mood"),
                    (b"billing", b"currency"),
                    (b"public", b"raw\xfftype"),
                ]),
            },
        );
        let got = block_on(fetch_pg_user_types(&driver));
        assert_eq!(
            got,
            vec![
                "mood",
                r#""user""#,
                r#""MyEnum""#,
                r#""sales"."mood""#,
                r#""billing"."currency""#,
                "\"raw\u{FFFD}type\"",
            ]
        );
    }

    #[test]
    fn fetch_pg_user_types_returns_empty_on_query_error() {
        let driver = DriverHandle::from_driver(
            DbKind::Postgres,
            StubDriver {
                reply: StubReply::Fail("permission denied"),
            },
        );
        let got = block_on(fetch_pg_user_types(&driver));
        assert!(got.is_empty());
    }
}
