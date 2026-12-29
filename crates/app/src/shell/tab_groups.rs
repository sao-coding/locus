//! Sidebar tab list grouped by connection: one foldable header per connection
//! (its colour, name, tab count and a "new query here" button), its tabs below.
use super::*;
use crate::shell::scale::pill;
use crate::shell::tab_motion::{Item, Line, Nest, Stand};
use crate::ui::motion;
use locus_core::connection::store::Env;

/// Colour dot in a group header and the line that runs down from it.
const GROUP_DOT: f32 = 8.0;
const GROUP_LINE: f32 = 2.0;
/// How far the tabs of a group are set in: their icons stand under the name in the header.
const GROUP_INDENT: f32 = GROUP_DOT + scale::S4;

/// Order of the connection groups: the Space's connections in their sidebar order, then
/// connections that are not (or no longer) in the Space in the order of `all` connections,
/// so that no group moves when tabs open or the list turns around. Tabs without a
/// connection (`""`) come last.
pub(crate) fn group_order<'a>(
    keys: &[String],
    space_conns: &'a [String],
    all: impl Iterator<Item = &'a String>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in space_conns.iter().chain(all) {
        if keys.contains(c) && !out.contains(c) {
            out.push(c.clone());
        }
    }
    for k in keys {
        if !k.is_empty() && !out.contains(k) {
            out.push(k.clone());
        }
    }
    if keys.iter().any(String::is_empty) {
        out.push(String::new());
    }
    out
}

/// The colour of a connection: a dot before its name.
pub(crate) fn conn_dot(color: Hsla) -> Div {
    div()
        .flex_none()
        .size(px(GROUP_DOT))
        .rounded_full()
        .bg(color)
}

/// The red "PROD" tag of a sidebar row.
pub(crate) fn prod_tag(cx: &App) -> impl IntoElement {
    env_tag(Env::Prod, cx).id("tab-prod").test_support()
}

/// The environment of a connection next to its name.
pub(crate) fn env_tag(env: Env, cx: &App) -> Div {
    let (bg, fg) = crate::shell::theme::env_colors(env, cx);
    crate::ui::menu::tag(env.badge(), bg, fg)
}

/// A menu row for a connection: its name and environment, as names alone can be the same.
pub(crate) fn conn_row(name: String, env: Env, cx: &App) -> crate::ui::menu::PopupMenuItem {
    let (bg, fg) = crate::shell::theme::env_colors(env, cx);
    crate::ui::menu::new(name).tag(env.badge(), bg, fg)
}

impl Locus {
    /// Are there tabs of two or more connections to tell apart?
    pub(crate) fn tabs_of_many_conns(&self, cx: &App) -> bool {
        let tabs = self.space().tabs.iter().map(|t| t.read(cx));
        let mut conns = tabs
            .filter(|t| !t.pinned)
            .filter_map(|t| t.conn_id.as_ref());
        conns.next().is_some_and(|first| conns.any(|c| c != first))
    }

    /// Whether the tab list has connection headers: with one connection they would only
    /// repeat its name.
    pub(crate) fn tabs_grouped(&self, cx: &App) -> bool {
        self.tabs_by_conn && self.tabs_of_many_conns(cx)
    }

    /// The connection a split group is listed under: that of its first tab in list order.
    pub(crate) fn split_conn(&self, panes: &[String], cx: &App) -> Option<String> {
        let mut tabs = self.space().tabs.iter().map(|t| t.read(cx));
        tabs.find(|t| panes.contains(&t.id))?.conn_id.clone()
    }

    /// The tabs of the active Space from top to bottom as the sidebar lists them, each with its
    /// connection group (`None` = in none: pinned, or no headers are shown). The panes of a split
    /// group stand together at the place of its first tab. Whatever means "next" or "below"
    /// uses this order, not the stored one.
    pub(crate) fn listed_tabs(&self, cx: &App) -> Vec<(Option<String>, Entity<QueryTab>)> {
        let s = self.space();
        let (pinned, rest): (Vec<_>, Vec<_>) =
            s.ordered(cx).into_iter().partition(|t| t.read(cx).pinned);
        let mut rows: Vec<(String, Vec<Entity<QueryTab>>)> = Vec::new();
        let mut done: Vec<&str> = Vec::new();
        for tab in rest {
            let key = tab.read(cx).conn_id.clone().unwrap_or_default();
            let Some(g) = s.groups.group_of(&tab.read(cx).id) else {
                rows.push((key, vec![tab]));
                continue;
            };
            if !done.contains(&g.id.as_str()) {
                done.push(&g.id);
                rows.push((key, g.panes.iter().filter_map(|p| s.tab(p, cx)).collect()));
            }
        }
        let mut out: Vec<_> = pinned.into_iter().map(|t| (None, t)).collect();
        if !self.tabs_grouped(cx) {
            out.extend(rows.into_iter().flat_map(|(_, v)| v).map(|t| (None, t)));
            return out;
        }
        let keys: Vec<String> = rows.iter().map(|(k, _)| k.clone()).collect();
        for key in group_order(&keys, &s.connections, self.conns.iter().map(|c| &c.id)) {
            for (_, tabs) in rows.iter().filter(|(k, _)| *k == key) {
                out.extend(tabs.iter().map(|t| (Some(key.clone()), t.clone())));
            }
        }
        out
    }

    /// The tab in front of the active Space and its connection group.
    pub(crate) fn front_tab(&self, cx: &App) -> (String, Option<String>) {
        let id = self.space().focused_tab_id();
        let group = self
            .listed_tabs(cx)
            .into_iter()
            .find(|(_, t)| t.read(cx).id == id)
            .and_then(|(g, _)| g);
        (id, group)
    }

    /// Opens the folded group of a tab that has just come to the front, however it got there
    /// (a table opened from the schema, the palette, another connection picked, ...). Folding
    /// the group of the tab already in front stays possible.
    pub(crate) fn unfold_new_front_tab(&mut self, cx: &mut Context<Self>) {
        let front = self.front_tab(cx);
        if self.space().seen_front.as_ref() == Some(&front) {
            return;
        }
        if let Some(g) = &front.1
            && self.folded_tab_groups.remove(g)
        {
            self.schedule_save(cx);
        }
        self.space_mut().seen_front = Some(front);
    }

    pub(crate) fn toggle_tabs_by_conn(&mut self, cx: &mut Context<Self>) {
        self.tabs_by_conn = !self.tabs_by_conn;
        self.schedule_save(cx);
        cx.notify();
    }

    pub(crate) fn toggle_tab_group(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.folded_tab_groups.remove(key) {
            self.folded_tab_groups.insert(key.to_string());
        }
        self.schedule_save(cx);
        cx.notify();
    }

    /// Whether the tabs of group `key` are listed. A search looks into folded groups too.
    pub(crate) fn tab_group_open(&self, key: &str) -> bool {
        !self.tab_search_text.trim().is_empty() || !self.folded_tab_groups.contains(key)
    }

    /// Colour of connection group `key`, grey for tabs without a connection.
    fn tab_group_color(&self, key: &str, cx: &App) -> Hsla {
        match self.conns.iter().find(|c| c.id == key) {
            Some(c) => self.conn_color(&c.id, cx),
            None => crate::shell::theme::tokens(cx).tx5,
        }
    }

    /// The rows of an open connection group: set in so that their icons stand under the name
    /// in the header, with a line down from the header's dot.
    pub(crate) fn tab_group_rows(&self, ix: usize, key: &str, items: Vec<Item>, cx: &App) -> Nest {
        let color = self.tab_group_color(key, cx).opacity(0.55);
        let wrap = move |rows: Vec<AnyElement>| {
            v_flex()
                .flex_none()
                .relative()
                .pl(px(GROUP_INDENT))
                .children(rows)
                .child(
                    div()
                        .id(("tab-group-line", ix))
                        .test_support()
                        .absolute()
                        .left(px(scale::S4 + (GROUP_DOT - GROUP_LINE) / 2.))
                        .top_0()
                        .bottom(px(scale::S2))
                        .w(px(GROUP_LINE))
                        .rounded(px(pill(GROUP_LINE)))
                        .bg(color),
                )
                .into_any_element()
        };
        Nest {
            id: SharedString::from(format!("conn:{key}")),
            fold: Some((self.tab_group_open(key), self.tab_group_time())),
            wrap: Box::new(wrap),
            items,
        }
    }

    /// How long a group takes to open or shut: a search opens all of them at once.
    fn tab_group_time(&self) -> Duration {
        if self.tab_search_text.trim().is_empty() {
            motion::NORMAL
        } else {
            Duration::ZERO
        }
    }

    /// Header of one connection group: colour dot, name, tab count, chevron and,
    /// on hover, "new query here". `key` is the connection id, `""` for no connection.
    pub(crate) fn render_tab_group_head(
        &self,
        ix: usize,
        key: &str,
        tabs: Vec<String>,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Line {
        let t = crate::shell::theme::tokens(cx);
        let conn = self.conns.iter().find(|c| c.id == key);
        let folded = !self.tab_group_open(key);
        // Folded, the header stands in for the tab in front.
        let front = folded
            && self
                .active_tab(cx)
                .read(cx)
                .conn_id
                .as_deref()
                .unwrap_or_default()
                == key;
        let dot = self.tab_group_color(key, cx);
        let name = conn.map_or_else(|| t!("sidebar.no_conn").into_owned(), |c| c.name.clone());
        let prod = conn.is_some_and(|c| c.env == locus_core::connection::store::Env::Prod);
        let group = SharedString::from(format!("tab-group-{ix}"));
        let k = key.to_string();
        let top = if ix == 0 { 0. } else { scale::S3 };
        let stand = Stand::Head {
            color: dot,
            name: name.clone().into(),
            count: n,
        };
        let turn = motion::eased(
            SharedString::from(format!("tab-group-turn-{key}")),
            !folded,
            self.tab_group_time(),
            |v| {
                motion::turning_chevron(
                    v,
                    crate::shell::icons::icon("chevron-right"),
                    crate::shell::icons::icon("caret-down"),
                    px(10.),
                )
            },
        );
        let el = h_flex()
            .id(("tab-group", ix))
            .test_support()
            .group(group.clone())
            .flex_none()
            .h(px(scale::H_COMPACT))
            .mt(px(top))
            .pl(px(scale::S4))
            .pr(px(scale::S2))
            .gap(px(scale::S4))
            .items_center()
            .rounded(px(scale::R_CONTROL))
            .text_size(scale::text_rem(scale::TX_SM))
            .text_color(if front { t.tx1 } else { t.tx3 })
            .cursor_pointer()
            .hover(|st| st.bg(t.hv).text_color(t.tx))
            .tooltip(tip(name.clone()))
            .child(conn_dot(dot).id(("tab-group-dot", ix)).test_support())
            .child(
                div()
                    .id(("tab-group-name", ix))
                    .test_support()
                    // Gives way first, but stays readable as a start of the name.
                    .min_w(px(scale::S7))
                    .flex_shrink(100.)
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .when(prod, |h| h.child(prod_tag(cx)))
            .child(div().flex_none().text_color(t.tx4).child(n.to_string()))
            // One item, at the right end: a narrow row has no room for gaps between them.
            .child(
                h_flex()
                    .ml_auto()
                    .min_w_0()
                    .when(conn.is_some(), |h| {
                        let c = k.clone();
                        h.child(
                            // Next to give way, at the narrowest width with a PROD tag.
                            div()
                                .w(px(scale::H_COMPACT))
                                .min_w_0()
                                .overflow_hidden()
                                .invisible()
                                .group_hover(group.clone(), |s| s.visible())
                                .child(
                                    btn::icon(
                                        ("tab-group-new", ix),
                                        crate::shell::icons::icon("plus"),
                                    )
                                    .compact()
                                    .tooltip(t!("shell.new_query_here").into_owned())
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.new_tab_on(Some(c.clone()), window, cx);
                                        },
                                    )),
                                ),
                        )
                    })
                    .child(
                        // As wide as the close button of a tab, so the two stand in one column.
                        h_flex()
                            .id(("tab-group-chevron", ix))
                            .test_support()
                            .flex_none()
                            .w(px(scale::H_COMPACT))
                            .justify_center()
                            .child(turn),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_tab_group(&k, cx)))
            .into_any_element();
        Line {
            key: SharedString::from(format!("head:{key}")),
            tabs,
            height: scale::H_COMPACT + top,
            stand,
            el,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::group_order;

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn space_order_first_then_others_then_none() {
        let keys = v(&["b", "", "y", "x", "a", "b"]);
        let all = v(&["x", "b", "y"]);
        assert_eq!(
            group_order(&keys, &v(&["a", "b", "c"]), all.iter()),
            v(&["a", "b", "x", "y", ""])
        );
    }

    #[test]
    fn no_tabs_no_groups() {
        assert!(group_order(&[], &v(&["a"]), [].into_iter()).is_empty());
    }
}
