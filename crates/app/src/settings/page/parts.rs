//! What a settings page is made of: [`Row`] "label / description / control" with what may
//! hang under it, and [`Section`], a titled box of rows.
use super::*;

/// Narrowest text column of a setting row before its control moves below it.
const ROW_TEXT_W: f32 = 180.0;

/// Which settings are listed.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Show<'a> {
    /// The open category.
    Page,
    /// Those matching the search text, of every category.
    Search(&'a str),
    /// Those that differ from their defaults.
    Changed,
}

impl Show<'_> {
    /// Whether what `hay` describes and is no setting (a link, a list entry) is listed.
    pub(crate) fn has(self, hay: &str) -> bool {
        match self {
            Show::Page => true,
            Show::Search(q) => matches_query(hay, q),
            Show::Changed => false,
        }
    }
}

/// Rows of one box, under their title.
pub(crate) struct Section {
    pub title: String,
    /// Small text after the title.
    pub note: String,
    pub rows: Vec<AnyElement>,
    /// Drawn without the box (the About hero).
    pub bare: bool,
    /// Buttons below the box.
    pub foot: Option<AnyElement>,
}

impl Section {
    pub(crate) fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            note: String::new(),
            rows: Vec::new(),
            bare: false,
            foot: None,
        }
    }

    pub(crate) fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    pub(super) fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Things found in it, for the search count.
    pub(super) fn len(&self) -> usize {
        self.rows.len() + usize::from(self.foot.is_some())
    }
}

/// One setting or fact.
pub(crate) struct Row {
    id: SharedString,
    label: String,
    desc: String,
    /// Shown behind the (i) button.
    more: String,
    /// The setting it changes: its mark, "Reset" and (i) state.
    ctl: Option<Ctl>,
    /// The command whose keys it lists, and whether they are not the default ones.
    keys: Option<(Shortcut, bool)>,
    /// Belongs to the setting above it.
    child: bool,
    /// Lower: lists of short facts (shortcuts).
    tight: bool,
    /// Yellow: why the setting has no effect now.
    why: Option<String>,
    /// Grey remarks under the control.
    notes: Vec<String>,
    control: Option<AnyElement>,
    /// Full width, under the text: pictures, previews, code.
    below: Vec<AnyElement>,
}

impl Row {
    pub(crate) fn new(id: impl Into<SharedString>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            desc: String::new(),
            more: String::new(),
            ctl: None,
            keys: None,
            child: false,
            tight: false,
            why: None,
            notes: Vec::new(),
            control: None,
            below: Vec::new(),
        }
    }

    pub(crate) fn desc(mut self, text: impl Into<String>) -> Self {
        self.desc = text.into();
        self
    }

    pub(super) fn more(mut self, text: impl Into<String>) -> Self {
        self.more = text.into();
        self
    }

    pub(super) fn ctl(mut self, ctl: Ctl) -> Self {
        self.ctl = Some(ctl);
        self
    }

    pub(super) fn keys(mut self, cmd: Shortcut, changed: bool) -> Self {
        self.keys = Some((cmd, changed));
        self
    }

    pub(crate) fn child(mut self, child: bool) -> Self {
        self.child = child;
        self
    }

    pub(super) fn tight(mut self) -> Self {
        self.tight = true;
        self
    }

    pub(crate) fn why(mut self, why: Option<String>) -> Self {
        self.why = why;
        self
    }

    pub(super) fn notes(mut self, notes: impl IntoIterator<Item = String>) -> Self {
        self.notes.extend(notes);
        self
    }

    pub(crate) fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    pub(crate) fn below(mut self, below: impl IntoElement) -> Self {
        self.below.push(below.into_any_element());
        self
    }
}

/// Byte ranges of the words of `query` in `text`, in order and not overlapping. Case is
/// ignored for ASCII only, which keeps every offset in place.
fn found(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let low = text.to_ascii_lowercase();
    let mut at: Vec<_> = query
        .to_ascii_lowercase()
        .split_whitespace()
        .flat_map(|w| {
            low.match_indices(w)
                .map(|(i, m)| i..i + m.len())
                .collect::<Vec<_>>()
        })
        .collect();
    at.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for r in at {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

impl SettingsPage {
    /// `text` with what the search found in it marked.
    pub(super) fn marked(&self, text: String, cx: &App) -> StyledText {
        let t = crate::shell::theme::tokens(cx);
        let mark = HighlightStyle {
            background_color: Some(t.acc.opacity(0.25)),
            ..Default::default()
        };
        let at: Vec<_> = found(&text, self.query.trim())
            .into_iter()
            .map(|r| (r, mark))
            .collect();
        StyledText::new(text).with_highlights(at)
    }

    /// A row as it is drawn; its box adds the line above it.
    pub(crate) fn draw(&self, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let ctl = row.ctl;
        let changed = ctl.is_some_and(|c| self.differs(c, cx));
        let new_keys = row.keys.filter(|k| k.1).map(|k| k.0);
        let opened = ctl.is_some_and(|c| self.more.contains(&c));
        let small = |text: AnyElement, color: Hsla| {
            div()
                .w_full()
                .text_size(text_rem(TX_SM))
                .line_height(relative(1.45))
                .text_color(color)
                .whitespace_normal()
                .child(text)
        };
        let head = h_flex()
            .relative()
            .min_h(px(H_COMPACT))
            .gap(px(S2))
            .items_center()
            .flex_wrap()
            .children((changed || new_keys.is_some()).then(|| {
                div()
                    .absolute()
                    .left(px(-11.))
                    .top(relative(0.5))
                    .mt(px(-3.))
                    .size(px(6.))
                    .rounded_full()
                    .bg(t.acc)
            }))
            .child(
                div()
                    .id(SharedString::from(format!("{}-label", row.id)))
                    .min_w_0()
                    .text_color(t.tx)
                    .child(self.marked(row.label, cx))
                    .test_support(),
            )
            .children(ctl.filter(|_| !row.more.is_empty()).map(|c| {
                btn::icon(
                    SharedString::from(format!("more-{c:?}")),
                    crate::shell::icons::icon("info"),
                )
                .compact()
                .selected(opened)
                .tooltip(t!("set.more").into_owned())
                .on_click(cx.listener(move |this, _, _, cx| {
                    match this.more.iter().position(|m| *m == c) {
                        Some(i) => {
                            this.more.remove(i);
                        }
                        None => this.more.push(c),
                    }
                    cx.notify();
                }))
            }))
            .children(ctl.filter(|_| changed).map(|c| {
                btn::ghost(SharedString::from(format!("reset-{c:?}")))
                    .compact()
                    .icon(crate::shell::icons::icon("undo"))
                    .label(t!("set.reset").into_owned())
                    .tooltip(t!("set.reset_to", v = self.default_text(c, cx)).into_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.reset(vec![c], vec![], window, cx);
                    }))
            }))
            .children(new_keys.map(|cmd| {
                btn::ghost(SharedString::from(format!("reset-key-{}", cmd.name())))
                    .compact()
                    .icon(crate::shell::icons::icon("undo"))
                    .label(t!("set.reset").into_owned())
                    .tooltip(Self::default_keys_text(cmd))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.reset(vec![], vec![cmd], window, cx);
                    }))
            }));
        let line = h_flex()
            // The control moves below the text when the text would get too narrow to read.
            .flex_wrap()
            .gap_x(px(S7))
            .gap_y(px(S3))
            .items_center()
            .child(
                v_flex()
                    .flex_grow_1()
                    // A lone name needs no more than its own width.
                    .when(!row.tight, |d| d.flex_basis(px(ROW_TEXT_W)))
                    .min_w_0()
                    .child(head)
                    .children(
                        (!row.desc.is_empty())
                            .then(|| small(self.marked(row.desc, cx).into_any_element(), t.tx3)),
                    ),
            )
            .children(row.control.map(|c| {
                div()
                    .flex_none()
                    .max_w_full()
                    .when(row.tight, |d| d.ml_auto())
                    .child(c)
            }));
        let id = row.id.clone();
        v_flex()
            .id(row.id)
            .w_full()
            .px(px(S6))
            .py(px(if row.tight { S3 } else { S5 }))
            .when(row.child, |d| d.pl(px(S6 + S7)))
            .gap(px(S4))
            .child(line)
            .children(row.below)
            .children(row.why.map(|w| {
                small(w.into_any_element(), t.yel_text)
                    .id(SharedString::from(format!("{id}-why")))
                    .test_support()
            }))
            .children(
                row.notes
                    .into_iter()
                    .map(|n| small(n.into_any_element(), t.tx3)),
            )
            .children(opened.then(|| {
                small(row.more.into_any_element(), t.tx2)
                    .id(SharedString::from(format!("{id}-more")))
                    .px(px(S5))
                    .py(px(S4))
                    .rounded(px(R_SURFACE))
                    .bg(t.hv)
                    .test_support()
            }))
            .test_support()
            .into_any_element()
    }

    /// A section with its title, or in a list of several categories where it is from.
    pub(super) fn draw_section(
        &self,
        cat: Cat,
        n: usize,
        s: Section,
        crumbs: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let head = if crumbs {
            let sep = || {
                crate::shell::icons::icon("chevron-right")
                    .size(px(10.))
                    .text_color(t.tx4)
            };
            Some(
                h_flex()
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("crumb-{cat:?}-{n}")))
                            .role(Role::Link)
                            .gap(px(S2))
                            .items_center()
                            .cursor_pointer()
                            .text_size(text_rem(TX_SM))
                            .text_color(t.tx3)
                            .hover(|d| d.text_color(t.tx1))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.show_cat(cat, window, cx);
                            }))
                            .child(Self::cat_name(cat))
                            .child(sep())
                            .when(!s.title.is_empty(), |d| {
                                d.child(s.title.clone()).child(sep())
                            })
                            .test_support(),
                    )
                    .into_any_element(),
            )
        } else {
            (!s.title.is_empty()).then(|| {
                h_flex()
                    .gap(px(S4))
                    .items_baseline()
                    .flex_wrap()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.tx1)
                            .child(s.title.clone()),
                    )
                    .children((!s.note.is_empty()).then(|| {
                        div()
                            .min_w_0()
                            .text_size(text_rem(TX_SM))
                            .text_color(t.tx3)
                            .child(s.note.clone())
                    }))
                    .into_any_element()
            })
        };
        let body = (!s.rows.is_empty()).then(|| {
            let rows = v_flex().id(SharedString::from(format!("box-{cat:?}-{n}")));
            if s.bare {
                rows.children(s.rows)
            } else {
                rows.rounded(px(R_SURFACE))
                    .border_1()
                    .border_color(t.ln)
                    .children(s.rows.into_iter().enumerate().map(|(i, r)| {
                        div()
                            .w_full()
                            .when(i > 0, |d| d.border_t_1().border_color(t.ln))
                            .child(r)
                    }))
            }
            .w_full()
            .test_support()
        });
        v_flex()
            .w_full()
            .gap(px(S4))
            .children(head)
            .children(body)
            .children(s.foot.map(|f| div().pt(px(S2)).child(f)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::found;
    use std::prelude::v1::test;

    #[test]
    fn the_found_words_are_marked_once_each_and_in_order() {
        assert_eq!(found("Row limit of new tabs", "TABS row"), [0..3, 17..21]);
        assert_eq!(found("aaa", "aa a").first(), Some(&(0..3)));
        assert_eq!(found("新分頁位置", "分頁").first(), Some(&(3..9)));
        // Not marked, but no broken offsets either: the lower case is a byte longer.
        assert!(found("İstanbul x", "i̇").is_empty());
        assert!(found("anything", " ").is_empty());
    }
}
