//! The card of a linked row: a click on the link of a cell shows the row it points to beside
//! the cell, one line per column, and the result stays where it is. Keys in the card lead on
//! to the next row in the same card.
//!
//! The card lives in `ResultGrid::editing` like the popup of a multi-line value, so everything
//! that ends an edit (sort, filter, Esc, a new result) closes it too.
use super::nav::{Place, RowRef};
use super::*;
use crate::shell::scale as sc;
use crate::shell::{bar_text, btn, icons};
use crate::ui::input;
use gpui_kit::component::scroll::ScrollableElement as _;
use locus_core::connection::db::{
    DbError, Driver as _, ErrorKind, ForeignKey, Outcome, QueryEvent, QueryOptions,
};
use locus_core::connection::driver::DriverHandle;
use locus_core::grid::fknav::{self, KeyPart};
use locus_core::grid::peek::{Field, Line, WIDE, lines};
use locus_core::util::copyfmt::{Dialect, Value, is_numeric_type};
use std::cell::Cell as StdCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const CARD_W: f32 = 380.;
const NAME_W: f32 = 136.;
/// Height of a column with a one-line value.
pub(super) const LINE_H: f32 = sc::H_CONTROL;
/// Lines before the card scrolls.
const MAX_LINES: f32 = 9.;
/// A longer value can be unfolded.
const LONG: usize = 26;
/// How much of an unfolded value is laid out; the value viewer shows all of it.
const UNFOLD_CHARS: usize = 1500;
/// Most "referencing rows" entries in the card.
const MAX_REFS: usize = 12;

type Keys = Arc<Vec<ForeignKey>>;

enum State {
    Loading,
    Ready(ResultSet),
    /// The row is not there (any more).
    Gone,
    Failed(String),
}

/// One row the user went to.
struct Page {
    to: RowRef,
    state: State,
}

pub(super) struct PeekCard {
    table: WeakEntity<TableState<ResultGrid>>,
    driver: Arc<DriverHandle>,
    dialect: Dialect,
    /// Foreign keys by schema (whole-schema drivers).
    keys: HashMap<String, Keys>,
    /// Foreign keys by `(schema, table)` (per-table drivers such as Oracle).
    table_keys: HashMap<(String, String), Keys>,
    /// Per table (`schema`, `table`): its columns in the result the card was opened from.
    used: Vec<(String, String, Vec<String>)>,
    pages: Vec<Page>,
    search: Entity<InputState>,
    lines: Vec<Line>,
    /// Columns whose long value is unfolded.
    unfolded: HashSet<usize>,
    list: ListState,
    load: Option<Task<()>>,
    _sub: Subscription,
}

fn value_of(cell: Cell<'_>) -> Value {
    match cell {
        Cell::Null => Value::Null,
        Cell::Text(s) => Value::Text(s.to_string()),
        Cell::Bytes(b) => Value::Hex(hex(b, usize::MAX).trim_start_matches("0x").to_string()),
    }
}

/// The first row of `sql`; no rows = an empty result set.
async fn first_row(
    driver: Arc<DriverHandle>,
    dialect: Dialect,
    sql: String,
) -> Result<ResultSet, DbError> {
    let mut h = driver.query(fknav::first_row_sql(dialect, &sql), QueryOptions::default());
    let mut rs = ResultSet::new(Vec::new());
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Columns(c) => rs = ResultSet::new(c),
            QueryEvent::Batch(b) => {
                rs.push(b);
                if rs.rows() > 0 {
                    // Dropping the handle ends the query.
                    return Ok(rs);
                }
            }
            QueryEvent::Finished(Outcome::Failed(e)) => return Err(e),
            QueryEvent::Finished(_) => return Ok(rs),
            _ => {}
        }
    }
    Err(DbError::new(ErrorKind::Internal, "driver closed"))
}

impl PeekCard {
    fn page(&self) -> &Page {
        self.pages.last().expect("the card has a page")
    }

    fn row(&self) -> Option<&ResultSet> {
        match &self.page().state {
            State::Ready(rs) => Some(rs),
            _ => None,
        }
    }

    fn page_keys(&self) -> Keys {
        let to = &self.page().to;
        self.table_keys
            .get(&(to.schema.clone(), to.table.clone()))
            .or_else(|| self.keys.get(&to.schema))
            .cloned()
            .unwrap_or_default()
    }

    /// Shows `to` on top of the pages before it.
    fn go(&mut self, to: RowRef, window: &mut Window, cx: &mut Context<Self>) {
        let (sql, schema, table) = (to.sql.clone(), to.schema.clone(), to.table.clone());
        self.pages.push(Page {
            to,
            state: State::Loading,
        });
        self.turned(window, cx);
        let driver = self.driver.clone();
        let dialect = self.dialect;
        let have_keys = self
            .table_keys
            .contains_key(&(schema.clone(), table.clone()))
            || self.keys.contains_key(&schema);
        let (keys_fut, per_table) = if have_keys {
            (None, false)
        } else if let Some(cat) = driver.catalog() {
            match cat.table_foreign_keys(&schema, &table) {
                Some(fut) => (Some(fut), true),
                None => (Some(cat.foreign_keys(&schema)), false),
            }
        } else {
            (None, false)
        };
        self.load = Some(cx.spawn(async move |this, cx| {
            let res = first_row(driver, dialect, sql).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this.pages.last_mut() {
                    p.state = match res {
                        Ok(rs) if rs.rows() > 0 => State::Ready(rs),
                        Ok(_) => State::Gone,
                        Err(e) => State::Failed(e.message),
                    };
                }
                this.relist(cx);
            });
            // The links come later for a table or schema whose keys are not known yet.
            if let Some(keys_fut) = keys_fut
                && let Ok(keys) = keys_fut.await
            {
                let _ = this.update(cx, |this, cx| {
                    if per_table {
                        this.table_keys.insert((schema, table), Arc::new(keys));
                    } else {
                        this.keys.insert(schema, Arc::new(keys));
                    }
                    this.relist(cx);
                });
            }
        }));
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pages.len() > 1 {
            self.load = None;
            self.pages.pop();
            self.turned(window, cx);
        }
    }

    /// Another page is in front.
    fn turned(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unfolded.clear();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.relist(cx);
    }

    fn relist(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value().to_string();
        let nulls = crate::settings::get(cx).linked_row_nulls;
        let keys = self.page_keys();
        let new = self.row().map_or_else(Vec::new, |rs| {
            let to = &self.page().to;
            let names: Vec<String> = rs.columns().iter().map(|c| c.name.clone()).collect();
            let used = self
                .used
                .iter()
                .find(|(s, t, _)| *s == to.schema && *t == to.table);
            // Bytes are found by their hex digits, as they are shown.
            let texts: Vec<Option<String>> = (0..names.len())
                .map(|c| match rs.cell(0, c) {
                    Cell::Bytes(b) => Some(hex(b, 16)),
                    cell => cell_string(cell),
                })
                .collect();
            let fields: Vec<Field> = names
                .iter()
                .zip(&texts)
                .enumerate()
                .map(|(c, (name, text))| Field {
                    name,
                    text: text.as_deref(),
                    first: to.parts.iter().any(|p| p.column.eq_ignore_ascii_case(name))
                        || used.is_some_and(|(_, _, u)| u.contains(name))
                        || !fknav::outgoing(&keys, &to.table, &names, c).is_empty(),
                })
                .collect();
            lines(&fields, &search, nulls)
        });
        self.lines = new;
        self.list.reset(self.lines.len());
        cx.notify();
    }

    /// The rows `link` leads to by the values of this row; `None` when one of them is NULL.
    fn follow(
        &self,
        link: &fknav::Link,
        names: &[String],
        schema: &str,
        table: &str,
    ) -> Option<RowRef> {
        let rs = self.row()?;
        let parts = link
            .indexes
            .iter()
            .zip(names)
            .map(|(&c, name)| {
                let value = value_of(rs.cell(0, c));
                (value != Value::Null).then(|| KeyPart {
                    column: name.clone(),
                    value,
                    numeric: is_numeric_type(&rs.columns()[c].type_name),
                    type_name: rs.columns()[c].type_name.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let quote = |s: &str| self.driver.quote_identifier(s);
        Some(RowRef::new(self.dialect, &quote, schema, table, parts))
    }

    /// The row that column `c` points to.
    fn link(&self, c: usize) -> Option<RowRef> {
        let names = self.names();
        let keys = self.page_keys();
        let l = fknav::outgoing(&keys, &self.page().to.table, &names, c)
            .into_iter()
            .next()?;
        self.follow(&l, &l.fk.ref_columns, &l.fk.ref_schema, &l.fk.ref_table)
    }

    /// Rows of other tables that point to this one: the label and where they are.
    fn refs(&self) -> Vec<(String, RowRef)> {
        let (names, keys, to) = (self.names(), self.page_keys(), &self.page().to);
        let mut seen = HashSet::new();
        (0..names.len())
            .flat_map(|c| fknav::incoming(&keys, &to.schema, &to.table, &names, c))
            .filter(|l| seen.insert((l.fk.table.clone(), l.fk.name.clone())))
            .filter_map(|l| {
                let label = t!(
                    "fk.show_ref",
                    table = l.fk.table.clone(),
                    cols = l.fk.columns.join(", ")
                );
                let rows = self.follow(&l, &l.fk.columns, &to.schema, &l.fk.table)?;
                Some((label.into_owned(), rows))
            })
            .take(MAX_REFS)
            .collect()
    }

    fn names(&self) -> Vec<String> {
        self.row().map_or_else(Vec::new, |rs| {
            rs.columns().iter().map(|c| c.name.clone()).collect()
        })
    }

    /// Opens `to` elsewhere and closes the card.
    fn leave(&self, to: RowRef, place: Place, cx: &mut Context<Self>) {
        let _ = self.table.update(cx, |t, cx| {
            t.delegate_mut().close_peek(cx);
            t.delegate().up(GridUp::Open(to, place), cx);
        });
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        let to = &self.page().to;
        let key: Vec<String> = to
            .parts
            .iter()
            .map(|p| match &p.value {
                Value::Text(s) => format!("{} = {}", p.column, short(s)),
                Value::Hex(h) => format!("{} = 0x{}", p.column, short(h)),
                Value::Null => format!("{} = NULL", p.column),
            })
            .collect();
        let place = |id: &'static str, icon: &str, tip: String, place: Place| {
            btn::icon(id, icons::icon(icon))
                .compact()
                .tooltip(tip)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.leave(this.page().to.clone(), place, cx);
                }))
        };
        h_flex()
            .id("pk-header")
            .test_support()
            .flex_none()
            .h(px(sc::H_STRIP))
            .pl(px(if self.pages.len() > 1 { sc::S3 } else { sc::S5 }))
            .pr(px(sc::S3))
            .gap(px(sc::S1))
            .items_center()
            .border_b_1()
            .border_color(t.ln)
            .when(self.pages.len() > 1, |d| {
                d.child(
                    btn::icon("pk-back", icons::icon("arrow-left"))
                        .compact()
                        .tooltip(t!("fk.back").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(sc::S3))
                    .items_center()
                    .overflow_hidden()
                    .child(
                        bar_text(to.table.clone(), sc::TX_SM, cx)
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.tx1),
                    )
                    .child(
                        bar_text(key.join(", "), sc::TX_XS, cx)
                            .min_w_0()
                            .truncate()
                            .text_color(t.tx3),
                    ),
            )
            .child(place(
                "pk-split",
                "columns-2",
                t!("fk.beside").into_owned(),
                Place::Split,
            ))
            .child(place(
                "pk-window",
                "external-link",
                t!("fk.window").into_owned(),
                Place::Window,
            ))
            .child(place(
                "pk-tab",
                "plus",
                t!("fk.tab").into_owned(),
                Place::Tab,
            ))
            .child(
                btn::icon("pk-close", icons::icon("close"))
                    .compact()
                    .tooltip(t!("fk.close").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| {
                        let _ = this.table.update(cx, |t, cx| {
                            t.delegate_mut().close_peek(cx);
                            t.focus_handle(cx).focus(window, cx);
                        });
                    })),
            )
    }

    fn line(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let head = |key: &str| {
            h_flex()
                .h(px(LINE_H))
                .px(px(sc::S5))
                .items_center()
                .child(bar_text(t!(key).into_owned(), sc::TX_XS, cx).text_color(t.tx4))
                .into_any_element()
        };
        let c = match self.lines.get(i) {
            Some(Line::KeyHead) => return head("fk.keys"),
            Some(Line::OtherHead) => return head("fk.others"),
            Some(Line::Column(c)) => *c,
            None => return div().into_any_element(),
        };
        let Some((rs, meta)) = self.row().and_then(|rs| Some((rs, rs.columns().get(c)?))) else {
            return div().into_any_element();
        };
        let cell = rs.cell(0, c);
        let long = matches!(cell, Cell::Text(s)
            if valuepop::has_break(s) || s.chars().nth(LONG).is_some());
        let unfolded = long && self.unfolded.contains(&c);
        let value = match (cell, cell_display(cell)) {
            (Cell::Text(s), _) if unfolded => {
                let cut = s.char_indices().nth(UNFOLD_CHARS).map(|(i, _)| i);
                v_flex()
                    .gap(px(sc::S2))
                    .child(
                        div()
                            .text_size(sc::text_rem(sc::TX_SM))
                            .whitespace_normal()
                            .child(match cut {
                                Some(i) => format!("{}…", &s[..i]),
                                None => s.to_string(),
                            }),
                    )
                    .when(cut.is_some(), |d| {
                        d.child(
                            btn::ghost(("pk-whole", c))
                                .compact()
                                .label(t!("fk.whole").into_owned())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.view_whole(c, window, cx);
                                })),
                        )
                    })
                    .into_any_element()
            }
            (_, Display::Null) => null_badge(cx),
            (_, Display::Text(s)) => bar_text(s, sc::TX_SM, cx).truncate().into_any_element(),
            (_, Display::Binary(h, n)) => bar_text(
                format!(
                    "{h} · {}",
                    t!("grid.bytes", n = locus_core::util::fmt::count(n as u64))
                ),
                sc::TX_SM,
                cx,
            )
            .truncate()
            .into_any_element(),
        };
        let link = self.link(c);
        h_flex()
            .id(("pk-line", c))
            .test_support()
            .group("pk-line")
            .w_full()
            .min_h(px(LINE_H))
            .pl(px(sc::S5))
            .pr(px(sc::S5))
            .gap(px(sc::S4))
            .map(|d| {
                if unfolded {
                    d.items_start().py(px((LINE_H - sc::H_BADGE) / 2.))
                } else {
                    d.items_center()
                }
            })
            .hover(|d| d.bg(t.hv))
            .child(
                bar_text(meta.name.clone(), sc::TX_SM, cx)
                    .w(px(NAME_W))
                    .flex_none()
                    .truncate()
                    .text_color(t.tx3),
            )
            .child(
                div()
                    .id(("pk-value", c))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(t.tx1)
                    .child(value)
                    .when(long, |d| {
                        d.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.unfolded.remove(&c) {
                                    this.unfolded.insert(c);
                                }
                                this.list.remeasure_items(i..i + 1);
                                cx.notify();
                            }))
                    }),
            )
            .when(!matches!(cell, Cell::Null), |d| {
                d.child(
                    div()
                        .flex_none()
                        .invisible()
                        .group_hover("pk-line", |s| s.visible())
                        .child(
                            btn::icon(("pk-copy", c), icons::icon("copy"))
                                .compact()
                                .tooltip(t!("fk.copy").into_owned())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let text = this.row().and_then(|rs| cell_string(rs.cell(0, c)));
                                    if let Some(text) = text {
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                        crate::shell::toast::show(
                                            t!("cellpop.copied").to_string(),
                                            cx,
                                        );
                                    }
                                })),
                        ),
                )
            })
            .when_some(link, |d, to| {
                d.child(
                    btn::icon(("pk-link", c), icons::icon("link"))
                        .compact()
                        .tooltip(t!("fk.open_hint").into_owned())
                        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                            if ev.modifiers().secondary(cx) {
                                this.leave(to.clone(), Place::Tab, cx);
                            } else {
                                this.go(to.clone(), window, cx);
                            }
                        })),
                )
            })
            .into_any_element()
    }

    fn view_whole(&self, c: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((rs, meta)) = self.row().and_then(|rs| Some((rs, rs.columns().get(c)?))) else {
            return;
        };
        crate::viewer::open(
            crate::viewer::ViewerInput {
                title: t!("viewer.title", column = meta.name.clone()).into_owned(),
                is_null: false,
                bytes: None,
                text: cell_string(rs.cell(0, c)).unwrap_or_default(),
                type_name: meta.type_name.clone(),
            },
            window,
            cx,
        );
    }

    fn footer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = crate::shell::theme::tokens(cx);
        let rs = self.row()?;
        let all = rs.columns().len();
        let nulls = (0..all)
            .filter(|&c| matches!(rs.cell(0, c), Cell::Null))
            .count();
        let searching = !self.search.read(cx).value().trim().is_empty();
        let show = crate::settings::get(cx).linked_row_nulls;
        let toggle = (all > WIDE && nulls > 0 && !searching).then(|| {
            let label = if show {
                t!("fk.nulls_hide", n = nulls)
            } else {
                t!("fk.nulls_show", n = nulls)
            };
            btn::ghost("pk-nulls")
                .compact()
                .label(label.into_owned())
                .on_click(cx.listener(move |this, _, _, cx| {
                    crate::settings::update(cx, |s| s.linked_row_nulls = !show);
                    this.relist(cx);
                }))
        });
        let refs = self.refs();
        if toggle.is_none() && refs.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .id("pk-footer")
                .test_support()
                .flex_none()
                .max_h(px(4. * sc::H_COMPACT + 2. * sc::S2))
                .overflow_y_scroll()
                .items_start()
                .px(px(sc::S2))
                .py(px(sc::S2))
                .border_t_1()
                .border_color(t.ln)
                .children(toggle)
                .children(refs.into_iter().enumerate().map(|(i, (label, to))| {
                    btn::ghost(("pk-refs", i)).compact().label(label).on_click(
                        cx.listener(move |this, _, _, cx| this.leave(to.clone(), Place::Split, cx)),
                    )
                }))
                .into_any_element(),
        )
    }
}

impl Render for PeekCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let note = |text: String, color: Hsla| {
            div()
                .id("pk-note")
                .test_support()
                .px(px(sc::S5))
                .py(px(sc::S4))
                .text_size(sc::text_rem(sc::TX_SM))
                .text_color(color)
                .whitespace_normal()
                .child(text)
                .into_any_element()
        };
        let body = match &self.page().state {
            State::Loading => note(t!("fk.loading").into_owned(), t.tx3),
            State::Gone => note(t!("fk.gone").into_owned(), t.tx3),
            State::Failed(e) => note(e.clone(), t.red_text),
            State::Ready(_) if self.lines.is_empty() => note(t!("fk.no_match").into_owned(), t.tx3),
            State::Ready(_) => {
                let zoom = f32::from(cx.theme().font_size) / sc::TX_BASE;
                // Room for an unfolded value, whatever the number of columns.
                let n = if self.unfolded.is_empty() {
                    (self.lines.len() as f32).min(MAX_LINES)
                } else {
                    MAX_LINES
                };
                let me = cx.entity().downgrade();
                div()
                    .id("pk-list")
                    .test_support()
                    .relative()
                    .h(px(n * LINE_H * zoom.max(1.)))
                    .my(px(sc::S2))
                    .child(
                        list(self.list.clone(), move |i, _, cx| {
                            me.update(cx, |this, cx| this.line(i, cx))
                                .unwrap_or_else(|_| div().into_any_element())
                        })
                        .size_full(),
                    )
                    .vertical_scrollbar(&self.list)
                    .into_any_element()
            }
        };
        let all = self.row().map_or(0, |rs| rs.columns().len());
        let shown = self
            .lines
            .iter()
            .filter(|l| matches!(l, Line::Column(_)))
            .count();
        v_flex()
            .w(px(CARD_W))
            .child(self.header(cx))
            .when(all > WIDE, |d| {
                d.child(
                    h_flex()
                        .id("pk-search")
                        .test_support()
                        .flex_none()
                        .px(px(sc::S5))
                        .pt(px(sc::S4))
                        .gap(px(sc::S4))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(input::search(&self.search).compact().id("pk-search-field")),
                        )
                        .child(
                            bar_text(
                                t!("fk.count", shown = shown, all = all).into_owned(),
                                sc::TX_XS,
                                cx,
                            )
                            .flex_none()
                            .text_color(t.tx3),
                        ),
                )
            })
            .child(body)
            .children(self.footer(cx))
    }
}

impl ResultGrid {
    /// The cell whose linked row is shown.
    pub(super) fn peek_cell(&self) -> Option<(usize, usize)> {
        self.editing
            .as_ref()
            .filter(|e| matches!(e.input, EditInput::Peek(_)))
            .map(|e| (e.r, e.c))
    }

    /// Where the link of cell (`r`, `c`) is on screen, when its card is open.
    pub(super) fn peek_link(&self, r: usize, c: usize) -> Option<Rc<StdCell<Bounds<Pixels>>>> {
        (self.peek_cell() == Some((r, c))).then(|| self.editing.as_ref().map(|e| e.icon.clone()))?
    }

    pub(super) fn close_peek(&mut self, cx: &mut Context<TableState<Self>>) {
        if self.peek_cell().is_some() {
            self.editing = None;
            cx.notify();
        }
    }

    /// The link of cell (`r`, `c`) was clicked: its card, or none when it was open.
    pub(super) fn toggle_peek(
        &mut self,
        r: usize,
        c: usize,
        to: RowRef,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        if self.peek_cell() == Some((r, c)) {
            self.close_peek(cx);
        } else {
            self.open_peek(r, c, to, window, cx);
        }
    }

    /// Shows the row `to` in a card at cell (`r`, `c`).
    pub(super) fn open_peek(
        &mut self,
        r: usize,
        c: usize,
        to: RowRef,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let Some(driver) = self.driver.clone() else {
            return self.up(GridUp::Open(to, Place::Tab), cx);
        };
        // An edit in another cell ends first.
        if self.editing.is_some() {
            self.commit_edit(cx);
        }
        let mut keys = HashMap::new();
        let mut table_keys = HashMap::new();
        for f in &self.fk {
            if f.fks.is_empty() {
                continue;
            }
            if f.per_table {
                table_keys.insert((f.schema.clone(), f.table.clone()), Arc::new(f.fks.clone()));
            } else {
                keys.insert(f.schema.clone(), Arc::new(f.fks.clone()));
            }
        }
        let used = self
            .fk
            .iter()
            .map(|f| {
                let cols = f.cols.iter().filter(|n| !n.is_empty()).cloned().collect();
                (f.schema.clone(), f.table.clone(), cols)
            })
            .collect();
        let table = cx.entity().downgrade();
        let card = cx.new(|cx| {
            let search =
                cx.new(|cx| InputState::new(window, cx).placeholder(t!("fk.search").to_string()));
            let sub = cx.subscribe(&search, |this: &mut PeekCard, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.relist(cx);
                }
            });
            let mut card = PeekCard {
                table,
                dialect: crate::results::ui::dialect_of(Some(&driver)),
                driver,
                keys,
                table_keys,
                used,
                pages: Vec::new(),
                search,
                lines: Vec::new(),
                unfolded: HashSet::new(),
                list: ListState::new(0, ListAlignment::Top, px(4. * LINE_H)),
                load: None,
                _sub: sub,
            };
            card.go(to, window, cx);
            card
        });
        self.editing = Some(CellEdit {
            r,
            c,
            input: EditInput::Peek(card),
            initial: String::new(),
            width: CARD_W,
            icon: Rc::default(),
            _sub: None,
        });
        // Esc closes the card while the grid has the focus.
        let grid = cx.entity();
        window.defer(cx, move |window, cx| {
            grid.read(cx).focus_handle(cx).focus(window, cx);
        });
        cx.notify();
    }

    /// The card at cell (`r`, `c`) when it is open: right below the cell, from its right end
    /// on, moved to where the window has room.
    pub(super) fn peek_card(
        &self,
        r: usize,
        c: usize,
        cx: &mut Context<TableState<Self>>,
    ) -> Option<AnyElement> {
        let edit = self.editing.as_ref().filter(|e| e.r == r && e.c == c)?;
        let EditInput::Peek(card) = &edit.input else {
            return None;
        };
        let theme = cx.theme();
        let icon = edit.icon.clone();
        let card = div()
            .id("linked-row")
            .test_support()
            .occlude()
            .overflow_hidden()
            .mt(px(sc::S1))
            .rounded(px(sc::R_SURFACE))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(move |t, ev: &MouseDownEvent, _, cx| {
                // A click on the link is the link's own toggle.
                if !icon.get().contains(&ev.position) {
                    t.delegate_mut().close_peek(cx);
                }
            }))
            .child(card.clone());
        Some(
            div()
                .absolute()
                .right_0()
                .bottom_0()
                .size_0()
                .child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(sc::S4))
                            .child(card),
                    )
                    .with_priority(1),
                )
                .into_any_element(),
        )
    }
}
