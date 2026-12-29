//! Step 1: choose the source. A search field that also takes a connection URL,
//! categories on the left, and the kinds (from the engine table) and the
//! connections of other Spaces on the right.

use super::render::{enter_presses, pressable};
use super::*;
use crate::ui::{btn, input};
use gpui_kit::base::input::{MoveDown, MoveLeft, MoveRight, MoveUp, Paste};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use locus_core::connection::engine::{Category as EngineCategory, EngineSpec, search_rank};

/// Tiles in one row of the grid.
const COLUMNS: usize = 3;
const NAV_W: f32 = 152.;
/// Above this many kinds the list is split into "recently used" and the categories.
const ONE_GRID_MAX: usize = 9;

/// What the left column narrows the list to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Category {
    All,
    Kind(EngineCategory),
    Existing,
}

enum Item {
    Kind(&'static EngineSpec),
    Existing(SavedConnection),
    Url(Box<(SavedConnection, String)>),
}

/// A heading with what is under it: a grid of tiles or a list of rows.
struct Group {
    title: String,
    hint: Option<String>,
    grid: bool,
    items: Vec<Item>,
}

/// What the search text is.
enum Query {
    /// Nothing or a word to look for.
    Words(String),
    /// A connection URL the app understands.
    Url(Box<(SavedConnection, String)>),
    UnknownUrl,
}

fn read_query(text: &str) -> Query {
    let text = text.trim();
    match parse_url(text) {
        Some(url) => Query::Url(Box::new(url)),
        None if text.contains("://") => Query::UnknownUrl,
        None => Query::Words(text.to_string()),
    }
}

/// A URL without the parts that can carry a password, to show one that is not understood.
fn redacted(url: &str) -> String {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let rest = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    format!("{scheme}://{rest}")
}

/// Kinds with the recently used ones first, the others as the engine table has them.
fn recent_first(recent: &[DbKind]) -> Vec<&'static EngineSpec> {
    let used = recent.iter().map(|k| engine::spec(*k));
    let rest = engine::specs().iter().filter(|s| !recent.contains(&s.kind));
    used.chain(rest).collect()
}

/// The chip of an engine: its logo, or two letters for one without.
pub(super) fn engine_chip(spec: &EngineSpec, cx: &App) -> Div {
    let t = crate::shell::theme::tokens(cx);
    // Dark ink on the engine colours, not `acc_fg`: that follows the Space.
    let fg = if t.dark {
        gpui_kit::rgb(0x1a1410).into()
    } else {
        gpui_kit::white()
    };
    div()
        .size(px(H_COMPACT))
        .flex_none()
        .rounded(px(R_TAG))
        .flex()
        .items_center()
        .justify_center()
        .text_size(text_rem(TX_TINY))
        .font_semibold()
        .text_color(fg)
        .bg(crate::shell::theme::engine_color(
            spec.theme_color_index,
            cx,
        ))
        .child(crate::shell::icons::engine_mark(
            spec.kind,
            false,
            16.,
            spec.badge_label,
        ))
}

/// `text` with the part that matches the search marked.
fn marked(text: &str, term: &str, cx: &App) -> StyledText {
    let lower = text.to_lowercase();
    let term = term.to_lowercase();
    let range = (!term.is_empty() && lower.len() == text.len())
        .then(|| lower.find(&term))
        .flatten()
        .map(|i| i..i + term.len())
        .filter(|r| text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
    let style = HighlightStyle {
        color: Some(crate::shell::theme::tokens(cx).acc_text),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    StyledText::new(text.to_string()).with_highlights(range.map(|r| (r, style)))
}

impl ConnForm {
    pub(super) fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_string()
    }

    /// Other Spaces' connections; none while switching the kind of a filled form.
    fn offered(&self) -> &[SavedConnection] {
        if self.changing { &[] } else { &self.existing }
    }

    /// Everything the list shows now, in order.
    fn groups(&self, cx: &App) -> Vec<Group> {
        let group = |title: String, grid: bool, items: Vec<Item>| Group {
            title,
            hint: None,
            grid,
            items,
        };
        let existing = |list: Vec<SavedConnection>| Group {
            title: t!("conn.existing").into_owned(),
            hint: Some(t!("conn.existing_hint").into_owned()),
            grid: false,
            items: list.into_iter().map(Item::Existing).collect(),
        };
        let kinds = |specs: Vec<&'static EngineSpec>| specs.into_iter().map(Item::Kind).collect();
        let mut out = Vec::new();
        match read_query(&self.query(cx)) {
            Query::Url(url) => out.push(group(
                t!("conn.url_group").into_owned(),
                false,
                vec![Item::Url(url)],
            )),
            Query::UnknownUrl => {}
            Query::Words(term) if !term.is_empty() => {
                let mut specs: Vec<_> = recent_first(&self.recent)
                    .into_iter()
                    .filter_map(|s| search_rank(s.label, s.aliases, &term).map(|r| (r, s)))
                    .collect();
                specs.sort_by_key(|(r, _)| *r);
                out.push(group(
                    t!("conn.types").into_owned(),
                    true,
                    kinds(specs.into_iter().map(|(_, s)| s).collect()),
                ));
                let mut conns: Vec<_> = self
                    .offered()
                    .iter()
                    .filter_map(|c| search_rank(&c.name, &[&c.host], &term).map(|r| (r, c.clone())))
                    .collect();
                conns.sort_by_key(|(r, _)| *r);
                out.push(existing(conns.into_iter().map(|(_, c)| c).collect()));
            }
            Query::Words(_) => match self.category {
                Category::Existing => out.push(existing(self.offered().to_vec())),
                Category::Kind(cat) => out.push(group(
                    t!(cat.label_key()).into_owned(),
                    true,
                    kinds(
                        engine::specs()
                            .iter()
                            .filter(|s| s.category == cat)
                            .collect(),
                    ),
                )),
                Category::All if engine::specs().len() <= ONE_GRID_MAX => out.push(Group {
                    title: t!("conn.types").into_owned(),
                    hint: (!self.recent.is_empty()).then(|| t!("conn.recent_first").into_owned()),
                    grid: true,
                    items: kinds(recent_first(&self.recent)),
                }),
                Category::All => {
                    out.push(group(
                        t!("conn.recent").into_owned(),
                        true,
                        kinds(self.recent.iter().map(|k| engine::spec(*k)).collect()),
                    ));
                    for cat in EngineCategory::ALL {
                        let rest = engine::specs()
                            .iter()
                            .filter(|s| s.category == cat && !self.recent.contains(&s.kind))
                            .collect();
                        out.push(group(t!(cat.label_key()).into_owned(), true, kinds(rest)));
                    }
                }
            },
        }
        out.retain(|g| !g.items.is_empty());
        out
    }

    /// Goes on with the `n`th result.
    pub(super) fn activate(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let item = self.groups(cx).into_iter().flat_map(|g| g.items).nth(n);
        match item {
            Some(Item::Kind(spec)) => self.choose(spec.kind, window, cx),
            Some(Item::Existing(c)) => cx.emit(ConnFormEvent::UseExisting(c.id)),
            Some(Item::Url(_)) => {
                let text = self.query(cx);
                self.apply_url(&text, window, cx);
            }
            None => {}
        }
    }

    /// An arrow key in the search field: moves the highlight and takes the key, or
    /// leaves it to the text cursor.
    fn arrow(&mut self, dx: isize, dy: isize, cx: &mut Context<Self>) {
        let groups = self.groups(cx);
        let count: usize = groups.iter().map(|g| g.items.len()).sum();
        if count == 0 {
            return;
        }
        let text = self.query(cx);
        if dx != 0 && !text.is_empty() {
            // Left and right edit the text, except right from its end and back again.
            let at_end = self.search.read(cx).cursor() == self.search.read(cx).value().len();
            if !at_end || (dx < 0 && self.highlight == 0) {
                return;
            }
        }
        if !self.by_keys && text.is_empty() {
            // The first press shows where the highlight is.
            self.highlight = 0;
        } else {
            let in_grid = {
                let mut seen = 0;
                groups.iter().any(|g| {
                    seen += g.items.len();
                    g.grid && self.highlight < seen
                })
            };
            let step = if in_grid {
                dx + dy * COLUMNS as isize
            } else {
                dx + dy
            };
            self.highlight = self.highlight.saturating_add_signed(step).min(count - 1);
        }
        self.by_keys = true;
        // The list's children are a heading and then the rows, group by group.
        let (mut child, mut first) = (0, 0);
        for g in &groups {
            let per_row = if g.grid { COLUMNS } else { 1 };
            if self.highlight < first + g.items.len() {
                child += 1 + (self.highlight - first) / per_row;
                break;
            }
            first += g.items.len();
            child += 1 + g.items.len().div_ceil(per_row);
        }
        self.results_scroll.scroll_to_item(child);
        cx.stop_propagation();
        cx.notify();
    }

    /// A paste into the search field: a URL goes straight to the form, and its
    /// password never reaches the field.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            return;
        };
        let text = text.trim();
        let query = read_query(text);
        if matches!(query, Query::Words(_)) {
            return;
        }
        cx.stop_propagation();
        if !self.apply_url(text, window, cx) {
            let shown = redacted(text);
            self.highlight = 0;
            self.search
                .update(cx, |s, cx| s.set_value(shown, window, cx));
            cx.notify();
        }
    }

    pub(super) fn render_choose(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let search = div()
            .flex_none()
            .px(px(S6))
            .pt(px(S5))
            .pb(px(S4))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.arrow(0, -1, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.arrow(0, 1, cx)))
            .capture_action(cx.listener(|this, _: &MoveLeft, _, cx| this.arrow(-1, 0, cx)))
            .capture_action(cx.listener(|this, _: &MoveRight, _, cx| this.arrow(1, 0, cx)))
            .capture_action(cx.listener(|this, _: &Paste, window, cx| this.paste(window, cx)))
            .child(
                input::search(&self.search)
                    .id("conn-search")
                    .cleanable(true),
            )
            .into_any_element();
        let pane = h_flex()
            .id("conn-pane")
            .flex_1()
            .min_h_0()
            .w_full()
            .items_stretch()
            .child(self.render_nav(window, cx))
            .child(self.render_results(window, cx))
            .test_support()
            .into_any_element();
        [search, pane]
    }

    fn render_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let searching = !self.query(cx).is_empty();
        let entry = |id: &'static str,
                     label: String,
                     count: usize,
                     cat: Category,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            let on = !searching && self.category == cat;
            pressable(id, window, cx)
                .h(px(H_CONTROL))
                .flex_none()
                .px(px(S4))
                .gap(px(S4))
                .justify_between()
                .text_size(text_rem(TX_SM))
                .when(on, |d| d.bg(t.on).text_color(t.tx1).font_semibold())
                .when(!on, |d| d.text_color(t.tx2).hover(|s| s.bg(t.hv)))
                .child(div().min_w_0().truncate().child(label))
                .child(
                    div()
                        .text_size(text_rem(TX_XS))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(t.tx4)
                        .child(count.to_string()),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.category = cat;
                    this.results_scroll.scroll_to_item(0);
                    this.clear_search(window, cx);
                }))
                .test_support()
                .into_any_element()
        };
        let all = engine::specs().len();
        let mut nav = v_flex()
            .id("conn-nav")
            .w(px(NAV_W))
            .flex_none()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(t.ln)
            .px(px(S4))
            .pt(px(S2))
            .pb(px(S4))
            .gap(px(S1))
            .child(entry(
                "conn-cat-all",
                t!("conn.cat_all").into_owned(),
                all,
                Category::All,
                window,
                cx,
            ));
        const IDS: [&str; 6] = [
            "conn-cat-relational",
            "conn-cat-analytics",
            "conn-cat-keyvalue",
            "conn-cat-document",
            "conn-cat-file",
            "conn-cat-cloud",
        ];
        for (cat, id) in EngineCategory::ALL.into_iter().zip(IDS) {
            let n = engine::specs().iter().filter(|s| s.category == cat).count();
            if n > 0 {
                let label = t!(cat.label_key()).into_owned();
                nav = nav.child(entry(id, label, n, Category::Kind(cat), window, cx));
            }
        }
        if !self.offered().is_empty() {
            nav = nav.child(div().flex_1()).child(entry(
                "conn-cat-existing",
                t!("conn.existing").into_owned(),
                self.offered().len(),
                Category::Existing,
                window,
                cx,
            ));
        }
        nav.test_support().into_any_element()
    }

    fn render_results(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let text = self.query(cx);
        let groups = self.groups(cx);
        let mut list = v_flex()
            .id("conn-results")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.results_scroll)
            .pl(px(S5))
            .pr(px(S6))
            .pb(px(S5))
            .gap(px(S2));
        if groups.is_empty() {
            return list
                .child(self.render_nothing(&text, cx))
                .test_support()
                .into_any_element();
        }
        // The highlight shows once there is something to go on with.
        let shown = (self.by_keys || !text.is_empty()).then_some(self.highlight);
        let mut n = 0;
        for (g, group) in groups.into_iter().enumerate() {
            list = list.child(
                h_flex()
                    .id(("conn-group", g))
                    .flex_none()
                    .h(px(H_CONTROL))
                    .gap(px(S4))
                    .items_center()
                    .text_size(text_rem(TX_XS))
                    .text_color(t.tx3)
                    .child(group.title)
                    .when_some(group.hint, |d, hint| {
                        d.child(div().min_w_0().truncate().text_color(t.tx4).child(hint))
                    })
                    .test_support(),
            );
            let grid = group.grid;
            let mut cells = Vec::new();
            for item in group.items {
                let at = n;
                n += 1;
                let on = shown == Some(at);
                cells.push(self.render_item(item, at, on, grid, &text, window, cx));
            }
            if !grid {
                list = list.children(cells);
                continue;
            }
            let mut cells = cells.into_iter().peekable();
            while cells.peek().is_some() {
                let mut row = h_flex().flex_none().w_full().gap(px(S4)).pb(px(S2));
                for _ in 0..COLUMNS {
                    row = row.child(div().flex_1().min_w_0().children(cells.next()));
                }
                list = list.child(row);
            }
        }
        list.test_support().into_any_element()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one row of the results, drawn in place"
    )]
    fn render_item(
        &self,
        item: Item,
        at: usize,
        on: bool,
        tile: bool,
        term: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let spec_index = |kind: DbKind| {
            engine::specs()
                .iter()
                .position(|s| s.kind == kind)
                .unwrap_or_default()
        };
        let (id, chip, label, note, was): (ElementId, _, _, Option<AnyElement>, bool) = match &item
        {
            Item::Kind(spec) => (
                ("engine", spec_index(spec.kind)).into(),
                engine_chip(spec, cx),
                marked(spec.label, term, cx),
                None,
                self.changing && self.kind == spec.kind,
            ),
            Item::Existing(c) => {
                let spec = engine::spec(c.kind);
                let i = self.existing.iter().position(|x| x.id == c.id);
                (
                    ("existing", i.unwrap_or_default()).into(),
                    engine_chip(spec, cx),
                    marked(&c.name, term, cx),
                    Some(
                        h_flex()
                            .gap(px(S4))
                            .items_center()
                            .child(spec.version_label)
                            .child(crate::shell::tab_groups::env_tag(c.env, cx))
                            .into_any_element(),
                    ),
                    false,
                )
            }
            Item::Url(url) => {
                let (c, _) = url.as_ref();
                let spec = engine::spec(c.kind);
                // Never the URL itself: it may hold the password.
                let target = match (&c.database, spec.uses_file_path) {
                    (Some(db), true) => db.clone(),
                    (Some(db), false) => format!("{} / {db}", c.host),
                    (None, _) => c.host.clone(),
                };
                (
                    "conn-url-result".into(),
                    engine_chip(spec, cx),
                    StyledText::new(t!("conn.url_create", engine = spec.label).into_owned()),
                    Some(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(format!("{target}  ↵"))
                            .into_any_element(),
                    ),
                    false,
                )
            }
        };
        let url = matches!(item, Item::Url(_));
        pressable(id, window, cx)
            .w_full()
            .flex_none()
            .h(px(if tile { H_TAB } else { H_ROW }))
            .gap(px(S4))
            .px(px(S4))
            .text_size(text_rem(TX_SM))
            .when(tile, |d| d.border_color(t.ln))
            .when(was, |d| d.bg(t.on).border_color(t.ln2))
            .when(on || url, |d| {
                d.bg(t.acc.opacity(0.18))
                    .border_color(t.acc)
                    .text_color(t.tx1)
            })
            .when(!(on || url || was), |d| d.hover(|s| s.bg(t.hv)))
            .child(chip)
            .child(div().min_w_0().truncate().child(label))
            .when_some(note, |d, note| {
                d.child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .justify_end()
                        .text_size(text_rem(TX_XS))
                        .text_color(t.tx3)
                        .child(note),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| this.activate(at, window, cx)))
            .test_support()
            .into_any_element()
    }

    /// No result: a word nothing is called, or a URL the app does not understand.
    fn render_nothing(&self, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let (title, hint, button) = if matches!(read_query(text), Query::UnknownUrl) {
            let schemes = engine::specs()
                .iter()
                .filter_map(|s| s.url_schemes.first())
                .map(|s| format!("{s}://"))
                .collect::<Vec<_>>()
                .join(", ");
            (
                t!("conn.url_invalid").into_owned(),
                t!("conn.url_supported", schemes = schemes).into_owned(),
                t!("conn.clear").into_owned(),
            )
        } else {
            (
                t!("conn.none_found", query = text).into_owned(),
                t!("conn.none_hint").into_owned(),
                t!("conn.clear_search").into_owned(),
            )
        };
        v_flex()
            .id("conn-nothing")
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(S4))
            .text_center()
            .child(
                div()
                    .max_w_full()
                    .font_semibold()
                    .text_color(t.tx1)
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_size(text_rem(TX_XS))
                    .text_color(t.tx4)
                    .child(hint),
            )
            .child(
                enter_presses().child(
                    btn::secondary("conn-clear")
                        .label(button)
                        .on_click(cx.listener(|this, _, window, cx| this.clear_search(window, cx))),
                ),
            )
            .test_support()
            .into_any_element()
    }
}

#[cfg(test)]
mod unit {
    use super::redacted;

    #[::core::prelude::v1::test]
    fn an_unknown_url_is_shown_without_its_password() {
        assert_eq!(
            redacted("mongodb://bob:s@cret@host/db?password=x"),
            "mongodb://host/db"
        );
        assert_eq!(redacted("ftp://host"), "ftp://host");
    }
}
