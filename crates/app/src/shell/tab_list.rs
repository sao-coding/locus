//! Sidebar: tab rows, split-group row, the dragged-tab ghost.
use super::*;
use crate::shell::tab_groups::prod_tag;
use crate::shell::tab_motion::{Item, Line, Nest, Stand};
use crate::ui::{input, motion};

// Width of the dragged-tab ghost (matches the default sidebar row).
const W_TAB_GHOST: f32 = 232.0;

/// Left edge of the line beside the panes of a split: under the middle of the row's icon.
const SPLIT_LINE_X: f32 = scale::S4 + 6.;

/// Dragged tab row (reorder in the list).
#[derive(Clone)]
pub(crate) struct TabDrag {
    pub(crate) id: String,
    pub(crate) title: SharedString,
    /// Colour of its connection.
    pub(crate) marker: Hsla,
    pub(crate) conn_id: Option<String>,
    /// Pinned or in a split: dropped on any row it leaves that.
    pub(crate) free: bool,
    /// History, Settings, ...: never part of a split.
    pub(crate) page: bool,
    /// Where in the row it was picked up.
    pub(crate) grab: Point<Pixels>,
}

/// What dropping a tab on a row of the list does, by where on the row the pointer is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RowDrop {
    Before,
    After,
    Split,
}

impl RowDrop {
    /// `y` is the pointer's place in the row, 0 to 1. The edges move the tab there, the
    /// middle puts the two side by side; what is not possible leaves its room to the other.
    pub(crate) fn at(y: f32, moves: bool, splits: bool) -> Option<Self> {
        let edge = if splits { 0.3 } else { 0.5 };
        match (moves, splits) {
            (true, _) if y < edge => Some(Self::Before),
            (true, _) if y >= 1. - edge => Some(Self::After),
            (_, true) => Some(Self::Split),
            _ => None,
        }
    }
}

/// A row of the list that tabs can be dropped on.
struct DropRow {
    /// Names the row in `Locus::row_drop`.
    key: String,
    /// The tab the dropped one is put next to.
    tab: String,
    /// Tabs already in the split of this row; for a plain tab only itself.
    panes: Vec<String>,
    /// Connection group of the row (`None` = in none).
    group: Option<String>,
    can_move: bool,
    can_split: bool,
}

impl DropRow {
    fn at(&self, d: &TabDrag, y: f32) -> Option<RowDrop> {
        if d.id == self.tab && self.panes.len() < 2 {
            return None;
        }
        let member = self.panes.contains(&d.id);
        RowDrop::at(
            y,
            self.can_move && d.fits(self.group.as_deref()),
            self.can_split && !d.page && !member,
        )
    }
}

impl TabDrag {
    /// What follows the pointer, picked up at `grab` in the row.
    pub(crate) fn ghost(&self, grab: Point<Pixels>, _: &mut Window, cx: &mut App) -> Entity<Self> {
        let me = Self {
            grab,
            ..self.clone()
        };
        cx.new(|_| me)
    }

    /// Whether the tab can be put at a row of connection group `to` (`None` = the row is in
    /// none). A group is a connection: a tab dropped into another one would go back to its own.
    pub(crate) fn fits(&self, to: Option<&str>) -> bool {
        self.free || to.is_none_or(|to| to == self.conn_id.as_deref().unwrap_or_default())
    }
}

impl Render for TabDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let row = h_flex()
            .id("tab-ghost")
            .w(px(W_TAB_GHOST))
            .h(px(scale::H_ROW))
            .gap_2()
            .px(px(scale::S4))
            .rounded(px(scale::R_CONTROL))
            .items_center()
            .bg(t.pop)
            .border_1()
            .border_color(t.ln2)
            .shadow_lg()
            .opacity(0.95)
            .child(
                div()
                    .flex_none()
                    .size(px(8.))
                    .rounded_full()
                    .bg(self.marker),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(scale::text_rem(scale::TX_BASE))
                    .text_color(t.tx1)
                    .child(self.title.clone()),
            );
        // Below the pointer, so that the row under it and its hint can be seen; to its left
        // where the window would cut it off (the tabs can stand at the right edge).
        let room = window.viewport_size().width - window.mouse_position().x;
        let back = if room < px(W_TAB_GHOST + scale::S5) {
            px(W_TAB_GHOST + 2. * scale::S5)
        } else {
            px(0.)
        };
        div()
            .pl(self.grab.x + px(scale::S5))
            .pt(self.grab.y + px(scale::S6))
            .child(row.relative().left(-back).test_support())
    }
}

impl Locus {
    /// Put in the row of the tab in front: when asked to (the list has just turned around),
    /// scrolls the list so that the row is in view.
    fn reveal_marker(&self) -> impl IntoElement + use<> {
        let (scroll, reveal) = (self.tab_scroll.clone(), self.reveal_tab.clone());
        canvas(
            move |row, window, _| {
                if !reveal.replace(false) {
                    return;
                }
                let view = scroll.bounds();
                // The focused row has a border, which an absolute child does not cover.
                let row = row.dilate(px(1.));
                let by = if row.top() < view.top() {
                    view.top() - row.top()
                } else {
                    (view.bottom() - row.bottom()).min(px(0.))
                };
                if by != px(0.) {
                    let at = scroll.offset();
                    scroll.set_offset(point(at.x, at.y + by));
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// After the rows: a tab in front without a row (pinned, folded away) leaves nothing
    /// to scroll to later.
    pub(crate) fn reveal_done(&self) -> impl IntoElement + use<> {
        let reveal = self.reveal_tab.clone();
        canvas(move |_, _, _| reveal.set(false), |_, _, _, _| {}).absolute()
    }

    pub(crate) fn render_tab_row(
        &self,
        i: usize,
        tab: &Entity<QueryTab>,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> Line {
        let t = crate::shell::theme::tokens(cx);
        let theme = cx.theme().clone();
        let me = cx.entity().downgrade();
        let tr = tab.read(cx);
        let id = tr.id.clone();
        let title = tr.display_title(cx);
        let busy = tr.busy(cx);
        let dirty = tr.doc.modified;
        let kind = tab_kind(tr);
        let failed = tr.status.read(cx).phase == locus_core::query::status::Phase::Failed;
        let focused = self.space().focused_tab_id() == id;
        let conn = tr
            .conn_id
            .as_ref()
            .and_then(|c| self.conns.iter().find(|x| &x.id == c))
            .cloned();
        let marker = match &conn {
            Some(c) => self.conn_color(&c.id, cx),
            None => t.tx5,
        };
        let prod = conn
            .as_ref()
            .is_some_and(|c| c.env == locus_core::connection::store::Env::Prod);
        let col = self.space().accent(cx);
        let renaming = matches!(&self.renaming, Some((Rename::Tab(r), _, _)) if *r == id);
        let id2 = id.clone();
        let group = SharedString::from(format!("tab-row-{id}"));
        let mut row = h_flex()
            .id(SharedString::from(format!("tab-{id}")))
            .test_support()
            .group(group.clone())
            .relative()
            .flex_none()
            .rounded(px(scale::R_CONTROL))
            .mb(px(1.))
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if e.click_count() >= 2 {
                    this.start_rename(Rename::Tab(id2.clone()), window, cx);
                } else {
                    this.show_tab(&id2, window, cx);
                }
            }));
        let drag = TabDrag {
            id: id.clone(),
            title: title.clone().into(),
            marker,
            conn_id: tr.conn_id.clone(),
            free: tr.pinned,
            page: self.is_page(&id, cx),
            grab: Default::default(),
        };
        let grouped = self.tabs_grouped(cx);
        let to = (grouped && !tr.pinned).then(|| tr.conn_id.clone().unwrap_or_default());
        let drops = DropRow {
            key: id.clone(),
            tab: id.clone(),
            panes: vec![id.clone()],
            group: to,
            can_move: true,
            can_split: !drag.page,
        };
        row = self.droppable(row.on_drag(drag, TabDrag::ghost), drops, cx);
        row = row.when(focused, |r| r.child(self.reveal_marker()));
        // The glyph says what the tab is, its colour which connection it is on, unless the
        // header above and the line below it do.
        let under_head = grouped && !collapsed;
        let tint = match &conn {
            _ if under_head => t.tx3,
            Some(_) => marker,
            None if focused => col,
            None => kind.color(cx),
        };
        let icon = tab_icon(busy, failed, kind, tint, cx);
        let line = |el: AnyElement| Line {
            key: SharedString::from(id.clone()),
            tabs: vec![id.clone()],
            height: scale::H_ROW + if collapsed { 0. } else { 1. },
            stand: Stand::Tab {
                kind,
                tint,
                title: title.clone().into(),
                focused,
                indent: 0.,
                collapsed,
            },
            el,
        };
        if collapsed {
            let el = row
                .size(px(scale::H_ROW))
                .justify_center()
                .when(focused, |r| r.bg(t.tile_on))
                .hover(|s| s.bg(t.hv))
                .tooltip(tip(title.clone()))
                .child(icon)
                .when(dirty, |r| {
                    r.child(
                        div()
                            .absolute()
                            .top(px(5.))
                            .right(px(5.))
                            .size(px(5.))
                            .rounded_full()
                            .bg(t.acc),
                    )
                })
                .context_menu(self.tab_context_menu(&id, me, cx))
                .into_any_element();
            return line(el);
        }
        row = row.w_full();
        if !focused {
            row = row.hover(|s| s.bg(t.hv));
        }
        // One line in the row, so all rows are equally high; the rest is in the tooltip.
        let about = match &conn {
            Some(c) => match &c.database {
                Some(db) => format!("{title}\n{} · {db}", c.name),
                None => format!("{title}\n{}", c.name),
            },
            None => title.clone(),
        };
        let label = self.tab_label(&title, renaming, focused, cx);
        let close = self.tab_close_button(i, &id, dirty, focused, &group, cx);
        let _ = &theme;
        let row_el = row
            .h(px(scale::H_ROW))
            .when(!renaming, |r| r.tooltip(tip(about)))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(scale::S4))
                    .gap(px(scale::S4))
                    .items_center()
                    .child(
                        div()
                            .id(SharedString::from(format!("tab-icon-{id}")))
                            .test_support()
                            .flex_none()
                            .child(icon),
                    )
                    .child(div().flex_1().min_w_0().child(label)),
            )
            // The header above says it otherwise.
            .when(prod && !under_head, |r| r.child(prod_tag(cx)))
            .children(self.git_tab_marker(tab, cx))
            .child(close);
        let menu = self.tab_context_menu(&id, me, cx);
        // The focused row is filled; the focus moves from row to row in one glide.
        let focus_id = SharedString::from(format!("tab-focus-{id}"));
        let row_el = motion::eased(focus_id, focused, motion::SOFT, move |v| {
            row_el
                .when(v > 0.0, |r| {
                    r.bg(t.on.opacity(v))
                        .border_1()
                        .border_color(t.hv.opacity(v))
                })
                .context_menu(menu)
        });
        line(row_el.into_any_element())
    }

    /// Title (or the rename field).
    fn tab_label(&self, title: &str, renaming: bool, focused: bool, cx: &App) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        match (&self.renaming, renaming) {
            // Same height as the close button (H_COMPACT), so it fits the row with room to
            // spare. Radius and font match the buttons and the tab title; the row's `items_center` keeps it vertically centred.
            (Some((_, input, _)), true) => input::field(input)
                .compact()
                .id("tab-rename-input")
                .text_size(scale::text_rem(scale::TX_BASE))
                .w_full()
                .into_any_element(),
            _ => div()
                .text_size(scale::text_rem(scale::TX_BASE))
                .line_height(relative(1.4))
                .truncate()
                .text_color(if focused { t.tx1 } else { t.tx2 })
                .when(focused, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(title.to_string())
                .into_any_element(),
        }
    }

    /// Unsaved dot, which turns into the close button on hover.
    fn tab_close_button(
        &self,
        i: usize,
        id: &str,
        dirty: bool,
        focused: bool,
        group: &SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let close_id = id.to_string();
        let group = group.clone();
        div()
            .relative()
            .flex_none()
            .size(px(scale::H_COMPACT))
            .mr(px(scale::S2))
            .when(dirty, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(8.))
                        .top(px(8.))
                        .size(px(6.))
                        .rounded_full()
                        .bg(t.acc)
                        .group_hover(group.clone(), |s| s.invisible()),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(if focused && !dirty { 0.7 } else { 0.0 })
                    .group_hover(group, |s| s.opacity(1.0))
                    .child(
                        btn::icon(("close-tab", i), crate::shell::icons::icon("close"))
                            .compact()
                            .tooltip(keymap::with_key(t!("tab.close"), Shortcut::CloseTab, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(&close_id, window, cx);
                            })),
                    ),
            )
    }

    /// One sidebar row for a split group; expanded, with a sub-row per pane (drag one out to
    /// leave the split).
    pub(crate) fn render_split_group(&self, gid: &str, cx: &mut Context<Self>) -> Item {
        let t = crate::shell::theme::tokens(cx);
        let s = self.space();
        let Some(g) = s.groups.get(gid).cloned() else {
            // Not asked for: the caller has just found it.
            return Item::Nest(Nest {
                id: SharedString::default(),
                fold: None,
                wrap: Box::new(|_| div().into_any_element()),
                items: Vec::new(),
            });
        };
        let col = s.accent(cx);
        let cur = s.focused_tab_id();
        let on = g.panes.contains(&cur);
        let focus_id = if on {
            cur.clone()
        } else if g.panes.contains(&g.focus) {
            g.focus.clone()
        } else {
            g.panes[0].clone()
        };
        let name = s
            .tab(&focus_id, cx)
            .map(|x| x.read(cx).display_title(cx))
            .unwrap_or_default();
        let to = self
            .tabs_grouped(cx)
            .then(|| self.split_conn(&g.panes, cx).unwrap_or_default());
        // Unless the header above says it.
        let prod = self.group_has_prod(&g.panes, cx)
            && !to.as_ref().is_some_and(|c| {
                let mut conns = self.conns.iter();
                conns.any(|x| x.id == *c && x.env == locus_core::connection::store::Env::Prod)
            });
        let n = g.panes.len();
        // SP2: the group row shows that its focused pane is maximised.
        let zoomed = on && s.zoomed();
        let open = g.open;
        let me = cx.entity().downgrade();
        let gid_s = gid.to_string();
        let f1 = focus_id.clone();
        // Expanded, the row of the focused pane is the filled one.
        let filled = on && !open;
        // The list has the split at the place of the first of its tabs.
        let first = self
            .space()
            .tabs
            .iter()
            .map(|x| x.read(cx).id.clone())
            .find(|x| g.panes.contains(x))
            .unwrap_or_else(|| focus_id.clone());
        let drops = DropRow {
            key: gid.to_string(),
            tab: first,
            panes: g.panes.clone(),
            group: to.clone(),
            // Below an expanded row come its panes, not the next tab.
            can_move: !open,
            can_split: true,
        };
        let header = h_flex()
            .id(SharedString::from(format!("grp-{gid}")))
            .test_support()
            .relative()
            .flex_none()
            .w_full()
            .h(px(scale::H_ROW))
            .rounded(px(scale::R_CONTROL))
            .items_center()
            .cursor_pointer()
            .when(filled, |r| r.bg(t.on).border_1().border_color(t.hv))
            .when(!filled, |r| r.hover(|s| s.bg(t.hv)))
            .tooltip(tip(t!("split2.row_tip").into_owned()))
            .when(filled, |r| r.child(self.reveal_marker()))
            .on_click(cx.listener(move |this, _, window, cx| this.show_tab(&f1, window, cx)))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(scale::S4))
                    .gap(px(scale::S4))
                    .items_center()
                    .child(
                        crate::shell::icons::icon("panel-right")
                            .size(px(14.))
                            .text_color(if on { col } else { t.tx3 }),
                    )
                    .child(group_label(name, on, zoomed, n, cx)),
            )
            .when(prod, |r| r.child(prod_tag(cx)))
            .child(
                btn::icon(
                    SharedString::from(format!("grp-open-{gid}")),
                    crate::shell::icons::icon(if open { "caret-down" } else { "chevron-right" }),
                )
                .compact()
                .mr(px(scale::S2))
                .tooltip(
                    if open {
                        t!("split2.collapse")
                    } else {
                        t!("split2.expand")
                    }
                    .into_owned(),
                )
                .on_click({
                    let g = gid_s.clone();
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_group_open(&g, cx);
                    })
                }),
            );
        let header = self
            .droppable(header, drops, cx)
            .context_menu(Self::group_menu(me, gid_s, focus_id, open));
        let header = Line {
            key: SharedString::from(format!("split:{gid}")),
            tabs: g.panes.clone(),
            height: scale::H_ROW,
            stand: Stand::Tab {
                kind: crate::shell::theme::TabKind::Query,
                tint: t.tx3,
                title: SharedString::default(),
                focused: filled,
                indent: 0.,
                collapsed: false,
            },
            el: header.into_any_element(),
        };
        self.group_pane_rows(gid, header, &g.panes, (on, &cur, open), to, cx)
    }

    /// Does any pane of the group belong to a Production connection?
    fn group_has_prod(&self, panes: &[String], cx: &App) -> bool {
        let s = self.space();
        panes.iter().any(|p| {
            s.tab(p, cx)
                .and_then(|x| x.read(cx).conn_id.clone())
                .is_some_and(|c| {
                    self.conns
                        .iter()
                        .any(|x| x.id == c && x.env == locus_core::connection::store::Env::Prod)
                })
        })
    }

    /// Right-click menu of a split group row.
    fn group_menu(
        me: WeakEntity<Locus>,
        gid: String,
        focus_id: String,
        open: bool,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |menu: PopupMenu, _, _| {
            let act =
                |label: String,
                 icon: &'static str,
                 danger: bool,
                 f: Box<dyn Fn(&mut Locus, &mut Window, &mut Context<Locus>)>| {
                    let me = me.clone();
                    crate::ui::menu::row(label, Some(icon), None, danger, move |window, cx| {
                        let _ = me.update(cx, |this, cx| f(this, window, cx));
                    })
                };
            let (g1, g3, g4) = (gid.clone(), gid.clone(), gid.clone());
            let fid = focus_id.clone();
            menu.item(act(
                if open {
                    t!("split2.collapse")
                } else {
                    t!("split2.expand")
                }
                .into_owned(),
                "chevron-right",
                false,
                Box::new(move |this, _, cx| this.toggle_group_open(&g1, cx)),
            ))
            .item(act(
                t!("split2.menu_zoom").into_owned(),
                "maximize",
                false,
                Box::new(move |this, w, cx| {
                    this.show_tab(&fid, w, cx);
                    if !this.space().zoomed() {
                        this.toggle_zoom(cx);
                    }
                }),
            ))
            .separator()
            .item(act(
                t!("split2.dissolve").into_owned(),
                "restore",
                false,
                Box::new(move |this, w, cx| this.dissolve_group_ui(&g3, w, cx)),
            ))
            .item(act(
                t!("split2.close_group").into_owned(),
                "close",
                true,
                Box::new(move |this, w, cx| this.close_group(&g4, w, cx)),
            ))
        }
    }

    /// The group row with, when expanded, one sub-row per pane.
    fn group_pane_rows(
        &self,
        gid: &str,
        header: Line,
        panes: &[String],
        (on, cur, open): (bool, &String, bool),
        to: Option<String>,
        cx: &mut Context<Self>,
    ) -> Item {
        let t = crate::shell::theme::tokens(cx);
        let s = self.space();
        let col = s.accent(cx);
        let me = cx.entity().downgrade();
        let mut rows = vec![Item::Line(header)];
        let mut inside = Vec::new();
        // The connection of a pane is worth its room only where it is not plain already.
        let conn_of = |id: &String| s.tab(id, cx).and_then(|x| x.read(cx).conn_id.clone());
        let first_conn = panes.first().and_then(conn_of);
        let mixed = panes.iter().any(|p| conn_of(p) != first_conn);
        let same_as_head = to.is_some() && !mixed;
        if open {
            for (ix, id) in panes.iter().enumerate() {
                let Some(tab) = s.tab(id, cx) else { continue };
                let tr = tab.read(cx);
                let title = tr.display_title(cx);
                let stand_title = SharedString::from(title.clone());
                let focused = on && *cur == *id;
                let busy = tr.busy(cx);
                let failed = tr.status.read(cx).phase == locus_core::query::status::Phase::Failed;
                let kind = tab_kind(tr);
                let conn = tr
                    .conn_id
                    .as_ref()
                    .and_then(|c| self.conns.iter().find(|x| &x.id == c))
                    .cloned();
                let marker = conn
                    .as_ref()
                    .map(|c| self.conn_color(&c.id, cx))
                    .unwrap_or(t.tx5);
                let tint = match &conn {
                    _ if same_as_head => t.tx3,
                    Some(_) => marker,
                    None if focused => col,
                    None => kind.color(cx),
                };
                let drag = TabDrag {
                    id: id.clone(),
                    title: title.clone().into(),
                    marker,
                    conn_id: tr.conn_id.clone(),
                    free: true,
                    page: false,
                    grab: Default::default(),
                };
                let drops = DropRow {
                    key: id.clone(),
                    tab: id.clone(),
                    panes: panes.to_vec(),
                    group: to.clone(),
                    can_move: false,
                    can_split: true,
                };
                let group = SharedString::from(format!("seg-{id}"));
                let (i1, i2, i4) = (id.clone(), id.clone(), id.clone());
                let row = h_flex()
                    .id(("seg", ix))
                    .test_support()
                    .group(group.clone())
                    .relative()
                    .h(px(scale::H_ROW))
                    .mb(px(1.))
                    // Clear of the line.
                    .ml(px(scale::S6 + scale::S2))
                    .pl(px(scale::S4))
                    .pr(px(scale::S2))
                    .gap(px(scale::S4))
                    .items_center()
                    .rounded(px(scale::R_CONTROL))
                    .cursor_pointer()
                    .map(|r| {
                        if focused {
                            r.bg(t.on).border_1().border_color(t.hv)
                        } else {
                            r.hover(|st| st.bg(t.hv))
                        }
                    })
                    .tooltip(tip(format!("{title}\n{}", t!("split2.drag_out"))))
                    .when(focused, |r| r.child(self.reveal_marker()))
                    .on_drag(drag, TabDrag::ghost)
                    .child(
                        div()
                            .flex_none()
                            .child(tab_icon(busy, failed, kind, tint, cx)),
                    )
                    .child(
                        // The title comes first; the connection gets the room it leaves.
                        div()
                            .map(|d| match &conn {
                                Some(_) if mixed => d.flex_none().max_w(relative(0.6)),
                                _ => d.flex_1().min_w_0(),
                            })
                            .truncate()
                            .text_color(if focused { t.tx1 } else { t.tx2 })
                            .when(focused, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(title),
                    )
                    .children(conn.filter(|_| mixed).map(|c| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .text_size(scale::text_rem(scale::TX_SM))
                            .text_color(t.tx4)
                            .child(c.name)
                    }))
                    .child(
                        div()
                            .flex_none()
                            .opacity(if focused { 0.7 } else { 0.0 })
                            .group_hover(group, |s| s.opacity(1.0))
                            .child(
                                btn::icon(("seg-close", ix), crate::shell::icons::icon("close"))
                                    .compact()
                                    .tooltip(t!("pane.unsplit").into_owned())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.unsplit_tab(&i1, window, cx);
                                    })),
                            ),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.show_tab(&i2, window, cx)),
                    );
                let menu = self.tab_context_menu(&i4, me.clone(), cx);
                let el = self.droppable(row, drops, cx).context_menu(menu);
                inside.push(Item::Line(Line {
                    key: SharedString::from(id.clone()),
                    tabs: vec![id.clone()],
                    height: scale::H_ROW + 1.,
                    stand: Stand::Tab {
                        kind,
                        tint,
                        title: stand_title,
                        focused,
                        indent: scale::S6 + scale::S2,
                        collapsed: false,
                    },
                    el: el.into_any_element(),
                }));
            }
            let line = t.ln2;
            rows.push(Item::Nest(Nest {
                id: SharedString::from(format!("split-panes:{gid}")),
                fold: None,
                wrap: Box::new(move |rows| {
                    v_flex()
                        .relative()
                        .child(
                            // Ties the panes to the row above, from under its icon.
                            div()
                                .absolute()
                                .left(px(SPLIT_LINE_X))
                                .top_0()
                                .bottom(px(scale::S3))
                                .w(px(1.))
                                .bg(line),
                        )
                        .children(rows)
                        .into_any_element()
                }),
                items: inside,
            }));
        }
        Item::Nest(Nest {
            id: SharedString::from(format!("split-box:{gid}")),
            fold: None,
            wrap: Box::new(|rows| v_flex().mb(px(1.)).children(rows).into_any_element()),
            items: rows,
        })
    }

    /// Lets tabs be dropped on `row` and shows on it what the drop will do.
    fn droppable<E>(&self, row: E, to: DropRow, cx: &mut Context<Self>) -> E
    where
        E: InteractiveElement + ParentElement,
    {
        let hint = self
            .row_drop
            .as_ref()
            .filter(|(key, _)| *key == to.key && cx.has_active_drag())
            .map(|(_, at)| *at);
        let to = std::rc::Rc::new(to);
        let to2 = to.clone();
        row.on_drag_move::<TabDrag>(
            cx.listener(move |this, ev: &DragMoveEvent<TabDrag>, _, cx| {
                let (b, p) = (ev.bounds, ev.event.position);
                let mine = this
                    .row_drop
                    .as_ref()
                    .is_some_and(|(key, _)| *key == to.key);
                let at = b.contains(&p).then(|| {
                    let y = f32::from(p.y - b.origin.y) / f32::from(b.size.height).max(1.0);
                    to.at(ev.drag(cx), y)
                });
                let next = match at {
                    Some(at) => at.map(|at| (to.key.clone(), at)),
                    None if mine => None,
                    None => return,
                };
                if this.row_drop != next {
                    this.row_drop = next;
                    cx.notify();
                }
            }),
        )
        .on_drop(cx.listener(move |this, d: &TabDrag, window, cx| {
            if let Some((_, at)) = this.row_drop.take().filter(|(key, _)| *key == to2.key) {
                this.drop_on_row(&d.id, &to2, at, window, cx);
            }
            cx.notify();
        }))
        .children(hint.map(|at| drop_hint(at, cx)))
    }

    fn drop_on_row(
        &mut self,
        id: &str,
        to: &DropRow,
        at: RowDrop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match at {
            RowDrop::Split => self.split_with(id, &to.tab, window, cx),
            RowDrop::Before | RowDrop::After => {
                // A split is listed where the first of its tabs is, not counting the one that
                // is dragged out of it.
                let mut tabs = self.space().tabs.iter().map(|x| x.read(cx).id.clone());
                let Some(next) = tabs.find(|x| x != id && to.panes.contains(x)) else {
                    return;
                };
                if to.panes.iter().any(|p| p == id) {
                    self.space_mut().remove_from_group(id);
                }
                self.move_tab(id, &next, at == RowDrop::After, cx);
            }
        }
    }
}

/// Status icon of a tab row: spinner while busy, cross when failed, else its kind.
fn tab_icon(
    busy: bool,
    failed: bool,
    kind: crate::shell::theme::TabKind,
    tint: Hsla,
    cx: &App,
) -> AnyElement {
    let t = crate::shell::theme::tokens(cx);
    if busy {
        Icon::new(IconName::LoaderCircle)
            .size(px(14.))
            .text_color(t.acc)
            .into_any_element()
    } else if failed {
        Icon::new(IconName::CircleX)
            .size(px(14.))
            .text_color(t.red)
            .into_any_element()
    } else {
        kind_icon(kind)
            .size(px(14.))
            .text_color(tint)
            .into_any_element()
    }
}

/// Shown on a row while a tab is dragged over it: a straight line in the gap where the tab will
/// go, or the row marked as one to split with. Laid over the row, so its content does not move.
fn drop_hint(at: RowDrop, cx: &App) -> AnyElement {
    let color = cx.theme().primary;
    let over = div()
        .id("row-drop")
        .test_support()
        .absolute()
        .left_0()
        .right_0();
    match at {
        RowDrop::Before => over.top(px(-2.)).h(px(2.)).bg(color).into_any_element(),
        RowDrop::After => over.bottom(px(-2.)).h(px(2.)).bg(color).into_any_element(),
        RowDrop::Split => over
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .justify_end()
            .pr(px(scale::S2))
            .rounded(px(scale::R_CONTROL))
            .border_1()
            .border_color(color)
            .bg(color.opacity(0.16))
            .child(
                h_flex()
                    .h(px(scale::H_BADGE))
                    .px(px(scale::S3))
                    .gap(px(scale::S2))
                    .items_center()
                    .rounded(px(scale::R_TAG))
                    .bg(color)
                    .text_color(cx.theme().primary_foreground)
                    .text_size(scale::text_rem(scale::TX_XS))
                    .child(crate::shell::icons::icon("panel-right").size(px(12.)))
                    .child(t!("split2.drop_here").into_owned()),
            )
            .into_any_element(),
    }
}

/// Name with the number of further panes.
fn group_label(name: String, on: bool, zoomed: bool, n: usize, cx: &App) -> Div {
    let t = crate::shell::theme::tokens(cx);
    h_flex()
        .gap(px(scale::S3))
        .min_w_0()
        .text_size(scale::text_rem(scale::TX_BASE))
        .child(
            div()
                .truncate()
                .text_color(if on { t.tx1 } else { t.tx2 })
                .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(name),
        )
        .child(
            div()
                .flex_none()
                .px(px(scale::S2))
                .rounded(px(scale::R_TAG))
                .text_color(if zoomed { t.acc_text } else { t.tx4 })
                .when(zoomed, |d| d.bg(t.acc.opacity(0.16)))
                .child(format!("+{}", n - 1)),
        )
}
