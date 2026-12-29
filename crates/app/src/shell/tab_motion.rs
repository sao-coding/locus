//! The sidebar's tab list in motion: the row of a new tab opens, that of a closed one closes,
//! and a folded connection group opens and shuts. The rows are compared with those of the
//! frame before, so only what this list shows on screen ever moves: not at start-up, not on a
//! Space switch, not when several tabs change at once.
use super::*;
use crate::shell::theme::TabKind;
use crate::ui::motion;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

/// What is left to draw of a row that is gone: plain values, so the closed tab itself is
/// released at once.
#[derive(Clone)]
pub(crate) enum Stand {
    Tab {
        kind: TabKind,
        tint: Hsla,
        title: SharedString,
        focused: bool,
        /// A pane of a split is set in.
        indent: f32,
        /// The narrow (icon) sidebar.
        collapsed: bool,
    },
    Head {
        color: Hsla,
        name: SharedString,
        count: usize,
    },
}

/// One row of the list.
pub(crate) struct Line {
    pub(crate) key: SharedString,
    /// The tabs it stands for: it opens when all of them are new, closes when all are gone.
    pub(crate) tabs: Vec<String>,
    /// Its height with the margins it has.
    pub(crate) height: f32,
    pub(crate) stand: Stand,
    pub(crate) el: AnyElement,
}

pub(crate) enum Item {
    Line(Line),
    Nest(Nest),
}

/// Rows with a box of their own around them.
pub(crate) struct Nest {
    pub(crate) id: SharedString,
    /// A section that folds: whether it is open, and how long the change takes.
    pub(crate) fold: Option<(bool, Duration)>,
    pub(crate) wrap: Box<dyn FnOnce(Vec<AnyElement>) -> AnyElement>,
    pub(crate) items: Vec<Item>,
}

/// A row as it was drawn.
#[derive(Clone)]
struct Past {
    key: SharedString,
    nest: SharedString,
    tabs: Vec<String>,
    height: f32,
    stand: Stand,
}

#[derive(Clone)]
struct Ghost {
    past: Past,
    /// The row it closes under.
    after: Option<SharedString>,
    /// How far open it was.
    from: f32,
    start: Instant,
}

#[derive(Default)]
struct Seen {
    space: String,
    tabs: Vec<String>,
    /// The rows of the last frame from top to bottom, closing ones included.
    rows: Vec<Past>,
    opening: HashMap<SharedString, Instant>,
    closing: Vec<Ghost>,
}

#[derive(IntoElement)]
pub(crate) struct TabList {
    /// Where the memory of the last frame is kept.
    pub(crate) id: &'static str,
    pub(crate) space: String,
    /// Every tab of the Space, listed or not.
    pub(crate) tabs: Vec<String>,
    pub(crate) root: Nest,
}

/// The rows of `nest`, in order.
fn flatten(nest: &Nest, out: &mut Vec<Past>) {
    for item in &nest.items {
        match item {
            Item::Line(l) => out.push(Past {
                key: l.key.clone(),
                nest: nest.id.clone(),
                tabs: l.tabs.clone(),
                height: l.height,
                stand: l.stand.clone(),
            }),
            Item::Nest(n) => flatten(n, out),
        }
    }
}

fn nest_ids(nest: &Nest, out: &mut HashSet<SharedString>) {
    out.insert(nest.id.clone());
    for item in &nest.items {
        if let Item::Nest(n) = item {
            nest_ids(n, out);
        }
    }
}

impl Seen {
    /// Takes in this frame's rows: what is new starts to open, what is gone to close.
    fn update(
        &mut self,
        space: &str,
        tabs: Vec<String>,
        now_rows: Vec<Past>,
        still: bool,
        at: Instant,
    ) {
        let same_space = self.space == space;
        let added: HashSet<&String> = tabs.iter().filter(|t| !self.tabs.contains(t)).collect();
        let removed: HashSet<&String> = self.tabs.iter().filter(|t| !tabs.contains(t)).collect();
        if still || !same_space || added.len() > 1 || removed.len() > 1 {
            self.opening.clear();
            self.closing.clear();
        } else if !added.is_empty() || !removed.is_empty() {
            let old: HashSet<&SharedString> = self.rows.iter().map(|r| &r.key).collect();
            for row in &now_rows {
                if !old.contains(&row.key)
                    && !row.tabs.is_empty()
                    && row.tabs.iter().all(|t| added.contains(t))
                {
                    self.opening.insert(row.key.clone(), at);
                }
            }
            let mut here: HashSet<SharedString> = now_rows.iter().map(|r| r.key.clone()).collect();
            here.extend(self.closing.iter().map(|g| g.past.key.clone()));
            let mut above: Option<SharedString> = None;
            for row in &self.rows {
                if !here.contains(&row.key)
                    && !row.tabs.is_empty()
                    && row.tabs.iter().all(|t| removed.contains(t))
                {
                    let from = self.opening.get(&row.key).map_or(1.0, |start| {
                        let t = at.saturating_duration_since(*start).as_secs_f32()
                            / motion::NORMAL.as_secs_f32();
                        ease_out_quint()(t.min(1.0))
                    });
                    self.closing.push(Ghost {
                        past: row.clone(),
                        after: above.clone(),
                        from,
                        start: at,
                    });
                    here.insert(row.key.clone());
                }
                if here.contains(&row.key) {
                    above = Some(row.key.clone());
                }
            }
        }
        let live: HashSet<&SharedString> = now_rows.iter().map(|r| &r.key).collect();
        self.closing.retain(|g| !live.contains(&g.past.key));
        self.opening.retain(|key, _| live.contains(key));
        self.space = space.to_string();
        self.tabs = tabs;
        self.rows = now_rows;
    }
}

/// Draws the rows of one frame.
struct Draw {
    /// Closing rows with what is left of them (0 to 1).
    closing: Vec<(Ghost, f32)>,
    /// Opening rows with how far they are.
    opening: HashMap<SharedString, f32>,
    nests: HashSet<SharedString>,
    /// What was drawn, for the next frame.
    order: Vec<Past>,
}

impl Draw {
    /// The nest a closing row is drawn in: its own, if that is still there.
    fn home(&self, ghost: &Ghost) -> SharedString {
        if self.nests.contains(&ghost.past.nest) {
            ghost.past.nest.clone()
        } else {
            SharedString::default()
        }
    }

    /// The closing rows of `nest` that follow any of `keys`, and those that follow them.
    fn after(
        &mut self,
        nest: &SharedString,
        keys: &[SharedString],
        out: &mut Vec<AnyElement>,
        cx: &App,
    ) {
        let next: Vec<(Ghost, f32)> = self
            .closing
            .iter()
            .filter(|(g, _)| {
                self.home(g) == *nest && g.after.as_ref().is_some_and(|a| keys.contains(a))
            })
            .cloned()
            .collect();
        for (ghost, v) in next {
            let key = ghost.past.key.clone();
            out.push(part(ghost.past.stand.draw(cx), &ghost.past, v));
            self.order.push(ghost.past);
            self.after(nest, std::slice::from_ref(&key), out, cx);
        }
    }

    fn nest(
        &mut self,
        nest: Nest,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, Vec<SharedString>) {
        let mut all = Vec::new();
        flatten(&nest, &mut all);
        let keys: Vec<SharedString> = all.into_iter().map(|r| r.key).collect();
        let id = nest.id.clone();
        let mut out = Vec::new();
        // Closing rows with nothing of this nest above them.
        let first: Vec<(Ghost, f32)> = self
            .closing
            .iter()
            .filter(|(g, _)| {
                self.home(g) == id
                    && g.after.as_ref().is_none_or(|a| {
                        !keys.contains(a) && !self.closing.iter().any(|(o, _)| o.past.key == *a)
                    })
            })
            .cloned()
            .collect();
        for (ghost, v) in first {
            let key = ghost.past.key.clone();
            out.push(part(ghost.past.stand.draw(cx), &ghost.past, v));
            self.order.push(ghost.past);
            self.after(&id, std::slice::from_ref(&key), &mut out, cx);
        }
        for item in nest.items {
            let below = match item {
                Item::Line(line) => {
                    let past = Past {
                        key: line.key.clone(),
                        nest: id.clone(),
                        tabs: line.tabs,
                        height: line.height,
                        stand: line.stand,
                    };
                    out.push(match self.opening.get(&line.key) {
                        Some(v) => part(line.el, &past, *v),
                        None => line.el,
                    });
                    self.order.push(past);
                    vec![line.key]
                }
                Item::Nest(inner) => {
                    let fold = inner.fold;
                    let inner_id = inner.id.clone();
                    let v = fold.map_or(1.0, |(open, time)| {
                        let id = SharedString::from(format!("tab-nest-{inner_id}"));
                        motion::progress(id, open, time, window, cx)
                    });
                    let (el, keys) = self.nest(inner, window, cx);
                    if fold.is_none() {
                        out.push(el);
                    } else {
                        let id = SharedString::from(format!("tab-nest-height-{inner_id}"));
                        let height = window
                            .use_keyed_state(id, cx, |_, _| Rc::new(Cell::new(px(0.))))
                            .read(cx)
                            .clone();
                        if v > 0.0 {
                            out.push(motion::unfold(v, height, el).into_any_element());
                        }
                    }
                    keys
                }
            };
            self.after(&id, &below, &mut out, cx);
        }
        ((nest.wrap)(out), keys)
    }
}

/// A row `v` of the way open.
fn part(el: AnyElement, row: &Past, v: f32) -> AnyElement {
    let collapsed = matches!(
        row.stand,
        Stand::Tab {
            collapsed: true,
            ..
        }
    );
    div()
        .flex_none()
        .w_full()
        .h(px(row.height * v))
        // The narrow sidebar has a gap between its icons: it comes and goes with the row.
        .when(collapsed, |d| d.mb(px(-scale::S2 * (1.0 - v))))
        .overflow_hidden()
        .opacity(v)
        .child(
            v_flex()
                .flex_none()
                .h(px(row.height))
                .when(collapsed, |d| d.items_center())
                .child(el),
        )
        .into_any_element()
}

impl Stand {
    fn draw(&self, cx: &App) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        match self {
            Stand::Tab {
                kind,
                tint,
                title,
                focused,
                indent,
                collapsed,
            } => {
                let icon = kind_icon(*kind).size(px(14.)).text_color(*tint);
                if *collapsed {
                    return h_flex()
                        .flex_none()
                        .size(px(scale::H_ROW))
                        .justify_center()
                        .rounded(px(scale::R_CONTROL))
                        .when(*focused, |r| r.bg(t.tile_on))
                        .child(icon)
                        .into_any_element();
                }
                h_flex()
                    .flex_none()
                    .h(px(scale::H_ROW))
                    .ml(px(*indent))
                    .pl(px(scale::S4))
                    .gap(px(scale::S4))
                    .items_center()
                    .rounded(px(scale::R_CONTROL))
                    .when(*focused, |r| r.bg(t.on).border_1().border_color(t.hv))
                    .child(div().flex_none().child(icon))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(scale::text_rem(scale::TX_BASE))
                            .text_color(if *focused { t.tx1 } else { t.tx2 })
                            .when(*focused, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(title.clone()),
                    )
                    .into_any_element()
            }
            Stand::Head { color, name, count } => h_flex()
                .flex_none()
                .h(px(scale::H_COMPACT))
                .mt_auto()
                .pl(px(scale::S4))
                .gap(px(scale::S4))
                .items_center()
                .text_size(scale::text_rem(scale::TX_SM))
                .text_color(t.tx3)
                .child(crate::shell::tab_groups::conn_dot(*color))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(name.clone()),
                )
                .child(div().flex_none().text_color(t.tx4).child(count.to_string()))
                .into_any_element(),
        }
    }
}

impl RenderOnce for TabList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id, cx, |_, _| Seen::default());
        let still = crate::ui::theme::reduce_motion(cx);
        let now = motion::now(cx);
        let mut rows = Vec::new();
        flatten(&self.root, &mut rows);
        let mut nests = HashSet::new();
        nest_ids(&self.root, &mut nests);
        let (space, tabs) = (self.space, self.tabs);
        let (opening, closing) = state.update(cx, |seen, _| {
            seen.update(&space, tabs, rows, still, now);
            let done = |start: &Instant| now.saturating_duration_since(*start) >= motion::NORMAL;
            seen.opening.retain(|_, start| !done(start));
            seen.closing.retain(|g| !done(&g.start));
            (seen.opening.clone(), seen.closing.clone())
        });
        let mut draw = Draw {
            closing: closing
                .into_iter()
                .map(|g| {
                    let left = g.from * (1.0 - motion::since(g.start, motion::NORMAL, window, cx));
                    (g, left)
                })
                .collect(),
            opening: opening
                .into_iter()
                .map(|(key, start)| (key, motion::since(start, motion::NORMAL, window, cx)))
                .collect(),
            nests,
            order: Vec::new(),
        };
        let (el, _) = draw.nest(self.root, window, cx);
        state.update(cx, |seen, _| seen.rows = draw.order);
        el
    }
}
