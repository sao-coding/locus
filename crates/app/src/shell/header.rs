//! Header of the main card (44 px): connection picker, the tab's title while the sidebar is
//! hidden, read / write and transaction controls, connection state, Run split button, the
//! chosen tools and the right-panel toggle. What does not fit its card folds away (`Fold`).
use super::*;
use crate::shell::tab_groups::conn_row;
use crate::ui::menu::Tick;
use locus_core::connection::store::Env;

/// How far the header is folded to fit its card. Each step keeps those before it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Fold {
    /// Everything, the Run key and the state's words.
    Full,
    /// No Run key, the state is its dot, the tools are behind "...".
    Narrow,
    /// The transaction mode moves into "..."; Commit and Rollback are icons.
    Menu,
    /// The read / write chip is its icon; Production's lock keeps its words until here.
    Icons,
    /// Run is its icon and the gaps close up.
    Tight,
}

/// Room kept spare: the texts' widths are estimates.
const SLACK: f32 = scale::S4;

/// The narrowest the connection picker gets.
fn picker_min(f: Fold) -> f32 {
    if f >= Fold::Tight { 104. } else { 112. }
}

/// Tools a full header shows before it folds anything.
const FULL_TOOLS: usize = 4;

/// What stands in the header, as widths of its texts and which parts there are.
#[derive(Default, Clone, Copy)]
pub(crate) struct HeadParts {
    pub toggle: bool,
    pub conn_name: f32,
    pub title: Option<f32>,
    pub chip: Option<f32>,
    /// The mode switch's label.
    pub tx_mode: Option<f32>,
    /// An open transaction: its pill and the Commit / Rollback labels.
    pub tx_open: Option<(f32, f32)>,
    pub state: Option<f32>,
    pub run: f32,
    pub run_key: f32,
    /// Run has a menu beside it (not Stop, not Refresh).
    pub split: bool,
    pub tools: usize,
    pub pop_out: bool,
    pub panel: bool,
}

impl HeadParts {
    /// The width the header needs when folded to `f`. The connection's name and the title
    /// count short: they are cut with an ellipsis.
    pub(crate) fn need(&self, f: Fold) -> f32 {
        const ICON: f32 = scale::H_CONTROL;
        let tight = f >= Fold::Tight;
        let labelled = |text: f32| text + 2. * scale::S5;
        let mut items: Vec<f32> = Vec::new();
        items.extend(self.toggle.then_some(ICON));
        // Badge, name and caret, never narrower than the picker gets.
        items.push(if tight {
            (70. + self.conn_name).min(picker_min(f))
        } else {
            (70. + self.conn_name.min(100.)).max(picker_min(f))
        });
        items.extend(
            self.title
                .map(|w| 36. + w.min(if tight { 0. } else { 80. })),
        );
        items.extend(self.chip.map(|w| {
            if f >= Fold::Icons {
                ICON
            } else {
                w + 12. + scale::S3 + 2. * scale::S4
            }
        }));
        items.extend(self.tx_mode.filter(|_| f < Fold::Menu).map(labelled));
        if let Some((pill, buttons)) = self.tx_open {
            let pair = if f >= Fold::Menu {
                2. * ICON
            } else {
                buttons + 4. * scale::S5
            };
            items.push(pill.min(if tight { 40. } else { 90. }) + pair + 2. * scale::S3);
        }
        items.extend(self.state.map(|w| {
            if f >= Fold::Narrow {
                scale::S6
            } else {
                w + 7. + scale::S3
            }
        }));
        // The spacer: nothing wide, but a gap.
        items.push(0.);
        let mut run = if tight {
            ICON
        } else {
            labelled(self.run + 14. + scale::S3)
        };
        if f == Fold::Full && self.run_key > 0. {
            run += self.run_key + scale::S3;
        }
        if self.split {
            run += 1. + ICON;
        }
        items.push(run);
        let tools = match f {
            Fold::Full => self.tools.min(FULL_TOOLS),
            _ if self.tools > 0 || (f >= Fold::Menu && self.tx_mode.is_some()) => 1,
            _ => 0,
        };
        items.extend(std::iter::repeat_n(ICON, tools));
        items.extend(self.pop_out.then_some(ICON));
        // The hairline before the panel buttons.
        items.push(5.);
        items.extend(self.panel.then_some(ICON));
        let gap = if tight { scale::S2 } else { scale::S4 };
        items.iter().sum::<f32>() + gap * (items.len() - 1) as f32 + 2. * scale::S4 + SLACK
    }

    /// The least folding that fits `w`, and how many places the tools have.
    pub(crate) fn fit(&self, w: f32) -> (Fold, usize) {
        let fold = [Fold::Full, Fold::Narrow, Fold::Menu, Fold::Icons]
            .into_iter()
            .find(|f| self.need(*f) <= w)
            .unwrap_or(Fold::Tight);
        if fold > Fold::Full {
            return (fold, 1);
        }
        // Room to spare: more of the chosen tools stand in the header.
        let spare = ((w - self.need(fold)) / (scale::H_CONTROL + scale::S4)).floor();
        let places = FULL_TOOLS.saturating_add(spare.max(0.) as usize);
        (fold, self.tools.min(places))
    }
}

/// About how wide `text` is drawn: enough to choose what fits, without measuring.
fn text_w(text: &str, size: f32, zoom: f32) -> f32 {
    let ems: f32 = text
        .chars()
        .map(|c| match c {
            // Chinese, Japanese and Korean take a whole em.
            '\u{2e80}'.. => 1.0,
            ' ' | '.' | ':' | 'i' | 'l' => 0.3,
            _ => 0.58,
        })
        .sum();
    ems * size * zoom
}

/// The bar at the top of the card, one for every kind of tab: the sidebar button at its left
/// end and the panel button at its right stand equally far from the edges.
pub(crate) fn header_bar() -> Stateful<Div> {
    h_flex()
        .id("card-header")
        .relative()
        .flex_none()
        .h(px(scale::H_TAB))
        .px(px(scale::S4))
        .gap(px(scale::S4))
        .items_center()
        .border_b_1()
}

impl Locus {
    pub(crate) fn render_card_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let tab = self.active_tab(cx);
        if let Some(page) = tab.read(cx).pageslot.kind {
            if matches!(
                page,
                locus_core::workspace::spaces::TabPage::Redis
                    | locus_core::workspace::spaces::TabPage::Activity
            ) {
                return self.render_redis_header(&tab, cx);
            }
            return self.render_page_header(page, cx);
        }
        if tab.read(cx).diagram.is_some() {
            return self.render_diagram_header(cx);
        }
        if tab.read(cx).structure.is_some() {
            return self.render_structure_header(cx);
        }
        let tr = tab.read(cx);
        // Stop only while rows are fetched or the server executes (`runview`); a
        // paused query offers Load more / Load all / Release in the result footer.
        let rv = tr.status.read(cx).view();
        let busy = rv.button != locus_core::query::runview::Button::Run || tr.ap.applying;
        let stopping = rv.button == locus_core::query::runview::Button::Stopping;
        let modified = tr.doc.modified;
        let title = tr.display_title(cx);
        let kind = tab_kind(tr);
        let is_diagram = tr.diagram.is_some();
        let is_table_view = tr.table_mode.is_some();
        let manual = tr.tx.shows_manual();
        let tx_open = (manual && tr.tx.open).then_some(tr.tx.statements);
        let conn = self.active_conn(cx).cloned();
        let col = self.space().accent(cx);
        let prod = conn.as_ref().is_some_and(|c| c.env == Env::Prod);
        // The title shows here only while the sidebar, which names the tab, is hidden.
        let show_title = !self.viewer && self.sidebar == SidebarMode::Hidden;

        // Run split button (Stop while a query runs or is paused).
        let can_run = conn.is_some() && !is_diagram;
        // Explain needs an engine with a plan statement (Oracle: hidden for now).
        let can_explain = can_run && self.explain_engine(cx).is_some();

        let conn_state = conn.as_ref().map(|c| self.conn_state(&c.id, cx));
        // A larger interface font needs the room sooner.
        let zoom = f32::from(cx.theme().font_size) / scale::TX_BASE;
        let size = |text: &str| text_w(text, scale::TX_BASE, zoom);
        let run_label = if busy {
            format!("{} Esc", t!("shell.stop"))
        } else if is_table_view {
            t!("tblv.refresh").into_owned()
        } else {
            t!("toolbar.run").into_owned()
        };
        let tools = toolbar::chosen(crate::settings::get(cx))
            .into_iter()
            .filter(|t| t.cmd != Shortcut::Explain || can_explain)
            .count();
        let parts = HeadParts {
            toggle: !self.viewer,
            conn_name: size(&conn.as_ref().map_or_else(
                || t!("toolbar.pick_connection").into_owned(),
                |c| short_label(&c.name, 28),
            )),
            title: show_title.then(|| size(&title)),
            chip: conn.as_ref().map(|c| size(&self.chip_text(c))),
            tx_mode: conn.as_ref().map(|_| {
                size(&if manual {
                    t!("txn.mode_manual")
                } else {
                    t!("txn.mode_auto")
                })
            }),
            tx_open: tx_open.zip(conn.as_ref()).map(|(n, c)| {
                let pill = t!("txn.pill_open", n = n.to_string(), conn = c.name.clone());
                (
                    size(&pill) + 28.,
                    size(&t!("txn.commit")) + size(&t!("txn.rollback")),
                )
            }),
            state: conn_state.as_ref().map(|(_, label)| size(label)),
            run: size(&run_label),
            run_key: if busy || is_table_view {
                0.
            } else {
                text_w(
                    &keymap::first_key(Shortcut::Run, cx),
                    scale::TX_XS,
                    zoom * 1.05,
                )
            },
            split: !busy && !is_table_view,
            tools,
            pop_out: self.can_pop_out(&tab, cx),
            panel: !self.viewer,
        };
        let (fold, room) = parts.fit(self.card_head_w.get());

        let picker = self.header_picker(conn.as_ref(), fold, cx);
        let title = show_title.then(|| self.header_title((title, kind, col, modified), cx));
        let chip = conn
            .as_ref()
            .map(|c| self.render_mode_chip(c, fold >= Fold::Icons, cx));
        // Folded away, the switch leaves no empty slot behind (it would cost a gap).
        let tx_controls = conn
            .as_ref()
            .filter(|_| fold < Fold::Menu || tx_open.is_some())
            .map(|c| self.render_tx_controls(&tab, c, fold >= Fold::Menu, cx));

        // Connection state: a dot, and its words where there is room.
        let state = conn_state.map(|(s, label)| {
            let short = fold >= Fold::Narrow;
            h_flex()
                .id("conn-state")
                .h(px(scale::H_CONTROL))
                .min_w_0()
                .overflow_hidden()
                .gap(px(scale::S3))
                .items_center()
                .text_color(t.tx3)
                .when(short, |d| {
                    d.flex_none()
                        .w(px(scale::S6))
                        .justify_center()
                        .tooltip(tip(label.clone()))
                })
                .when(!short, |d| d.flex_shrink(1.))
                .child(
                    div()
                        .flex_none()
                        .size(px(scale::S4 - 1.))
                        .rounded_full()
                        .bg(crate::shell::theme::state_color(s, cx)),
                )
                .when(!short, |d| {
                    d.child(bar_text(label, scale::TX_BASE, cx).min_w_0().truncate())
                })
                .test_support()
        });

        let run: AnyElement = if busy {
            self.header_stop_button(&tab, stopping, fold >= Fold::Tight, cx)
        } else if is_table_view {
            self.header_refresh_button(&tab, fold >= Fold::Tight, cx)
        } else {
            self.header_run_split(&tab, prod, (can_run, can_explain), fold, cx)
        };
        let tx_menu = (conn.is_some() && fold >= Fold::Menu).then_some(manual);

        let probe = self.card_head_w.clone();
        let me_id = cx.entity_id();
        header_bar()
            .when(fold >= Fold::Tight, |h| h.gap(px(scale::S2)))
            .border_color(if prod { t.red } else { t.ln })
            .child(
                // Width probe: what fits is chosen from the header's width.
                canvas(
                    move |bounds, window, cx| {
                        let w = f32::from(bounds.size.width);
                        let old = probe.replace(w);
                        if (old - w).abs() > 0.5 {
                            // A notify while drawing is lost: the bar would keep the old width.
                            window.defer(cx, move |_, cx| cx.notify(me_id));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when(!self.viewer, |h| h.child(self.sidebar_toggle(cx)))
            .child(picker)
            .children(title)
            .children(chip)
            .children(tx_controls)
            .children(state)
            .child(div().flex_1().min_w_0())
            .child(self.header_actions(run, &tab, can_explain, (fold, room, tx_menu), cx))
            .test_support()
            .into_any_element()
    }

    /// Engine badge and name of the tab's connection, with the menu of the Space's others.
    fn header_picker(
        &self,
        conn: Option<&SavedConnection>,
        fold: Fold,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let conn = conn.cloned();
        // Narrow: the name is cut with an ellipsis; the badge and caret stay.
        let min_w = picker_min(fold);

        // Connection picker: the Space's connections.
        let me = cx.entity().downgrade();
        let items: Vec<(String, String, Env)> = self
            .space()
            .connections
            .iter()
            .filter_map(|id| self.conns.iter().find(|c| &c.id == id))
            .map(|c| (c.id.clone(), c.name.clone(), c.env))
            .collect();
        let current = conn.as_ref().map(|c| c.id.clone());
        // The database is a setting of the connection: the tooltip names it and the
        // menu's last row edits it.
        let hint = t!("toolbar.pick_connection_hint").into_owned();
        let tooltip = match conn.as_ref() {
            // The full name too: the button shortens it.
            Some(c) => match c.database.as_deref() {
                Some(db) => format!("{}\n{}", c.name, t!("toolbar.db_named", name = db)),
                None => c.name.clone(),
            },
            None => hint,
        };
        let edit = conn.clone();
        // Connection picker: a full-height (28 px) target holding the engine
        // badge, the name and a caret, so the whole pill opens the menu.
        let picker = btn::ghost("conn-picker")
            .min_w(px(min_w))
            .flex_shrink(1.)
            .overflow_hidden()
            .dropdown_caret(true)
            .children(conn.as_ref().map(|c| self.conn_badge(c, cx)))
            .child(
                bar_text(
                    conn.as_ref()
                        .map(|c| short_label(&c.name, 28))
                        .unwrap_or_else(|| t!("toolbar.pick_connection").into_owned()),
                    scale::TX_BASE,
                    cx,
                )
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.tx1),
            )
            .tooltip(tooltip)
            .dropdown_menu(move |mut menu, _, cx| {
                if items.is_empty() {
                    menu = menu.item(crate::ui::menu::head(
                        t!("toolbar.no_space_connections").to_string(),
                    ));
                }
                for (id, name, env) in items.iter().cloned() {
                    let me = me.clone();
                    let checked = current.as_deref() == Some(id.as_str());
                    menu = menu.item(conn_row(name, env, cx).tick(checked).on_click(
                        move |_, window, cx| {
                            let _ = me
                                .update(cx, |this, cx| this.use_connection(id.clone(), window, cx));
                        },
                    ));
                }
                if let Some(c) = edit.clone() {
                    let me = me.clone();
                    menu = menu.separator().item(crate::ui::menu::item(
                        t!("sidebar.edit").into_owned(),
                        Some("pencil"),
                        move |window, cx| {
                            let c = c.clone();
                            let _ = me.update(cx, |this, cx| this.open_form(Some(c), window, cx));
                        },
                    ));
                }
                menu
            });

        // The menu's wrappers do not shrink by themselves. A long name is what gives way first.
        div()
            .min_w(px(min_w))
            .flex_shrink(8.)
            .overflow_hidden()
            .child(picker)
    }

    /// The tab's icon and title, with the unsaved marker.
    fn header_title(
        &self,
        (title, kind, col, modified): (String, crate::shell::theme::TabKind, Hsla, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        h_flex()
            .id("crumb-title")
            .h(px(scale::H_CONTROL))
            // Never narrower than chevron + icon: a clipped icon reads as a stray "[".
            .min_w(px(10. + 14. + scale::S3))
            .flex_shrink(20.)
            .overflow_hidden()
            .gap(px(scale::S3))
            .items_center()
            .tooltip(tip(if modified {
                format!("{title} · {}", t!("shell.unsaved"))
            } else {
                title.clone()
            }))
            .child(
                crate::shell::icons::icon("chevron-right")
                    .size(px(10.))
                    .text_color(t.tx4)
                    .flex_none(),
            )
            .child(kind_icon(kind).size(px(14.)).text_color(col).flex_none())
            .child(
                bar_text(title, scale::TX_BASE, cx)
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.tx1),
            )
            // Unsaved: just the dot; the words live in the tooltip.
            .when(modified, |c| {
                c.child(div().flex_none().size(px(7.)).rounded_full().bg(t.acc))
            })
            .test_support()
    }

    /// The red Stop button shown while a query runs.
    fn header_stop_button(
        &self,
        tab: &Entity<QueryTab>,
        stopping: bool,
        short: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let tab = tab.clone();
        btn::secondary("stop")
            .border_color(t.red)
            .text_color(t.red_text)
            .font_weight(FontWeight::SEMIBOLD)
            .tooltip(format!(
                "{}{}",
                t!("toolbar.cancel_hint"),
                keymap::in_brackets(&keymap::command_keys(Shortcut::Cancel, cx))
            ))
            .child(crate::shell::style::spinner(t.red_text))
            .when(!short, |b| {
                b.label(if stopping {
                    t!("runview.status_cancelling").into_owned()
                } else {
                    t!("shell.stop").into_owned()
                })
                .child(bar_mono("Esc", scale::TX_XS, cx).opacity(0.6))
            })
            .on_click(cx.listener(move |_, _, _, cx| tab.update(cx, |t, cx| t.cancel(cx))))
            .into_any_element()
    }

    /// Table view: reload the rows, in place of the editor's Run button.
    fn header_refresh_button(
        &self,
        tab: &Entity<QueryTab>,
        short: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = tab.clone();
        let icon = crate::shell::icons::icon("refresh");
        let button = if short {
            btn::icon("table-refresh", icon).primary()
        } else {
            btn::primary("table-refresh")
                .icon(icon)
                .label(t!("tblv.refresh").to_string())
        };
        button
            .tooltip(t!("tblv.refresh_tip").to_string())
            .on_click(cx.listener(move |_, _, window, cx| {
                tab.update(cx, |t, cx| t.apply_table_filter(window, cx))
            }))
            .into_any_element()
    }

    /// Run split button with its options menu.
    fn header_run_split(
        &self,
        tab: &Entity<QueryTab>,
        prod: bool,
        (can_run, can_explain): (bool, bool),
        fold: Fold,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let tab_a = tab.clone();
        let me = cx.entity().downgrade();
        let tab_m = tab.clone();
        let run_key = keymap::first_key(Shortcut::Run, cx);
        let caret = if prod {
            btn::icon("run-menu", crate::shell::icons::icon("caret-down")).text_color(t.red_text)
        } else {
            btn::icon("run-menu", crate::shell::icons::icon("caret-down")).primary()
        }
        .tooltip(t!("shell.run_options").to_string())
        .disabled(!can_run)
        .dropdown_menu(move |menu, _, cx| {
            let (m1, m2, t1, t2) = (me.clone(), me.clone(), tab_m.clone(), tab_m.clone());
            let (m3, m4) = (me.clone(), me.clone());
            menu.item(crate::ui::menu::row(
                t!("shell.run_all").to_string(),
                Some("play"),
                keymap::menu_key(Shortcut::Run, cx),
                false,
                move |window, cx| {
                    let _ = m1.update(cx, |this, cx| {
                        this.run_tab(t1.clone(), RunMode::All, None, window, cx)
                    });
                },
            ))
            .item(crate::ui::menu::row(
                t!("shell.run_current").to_string(),
                Some("script"),
                keymap::menu_key(Shortcut::RunStatement, cx),
                false,
                move |window, cx| {
                    let _ = m2.update(cx, |this, cx| {
                        this.run_tab(t2.clone(), RunMode::Current, None, window, cx)
                    });
                },
            ))
            .when(can_explain, |m| {
                m.separator()
                    .item(crate::ui::menu::row(
                        t!("explain.menu").to_string(),
                        Some("explain"),
                        keymap::menu_key(Shortcut::Explain, cx),
                        false,
                        move |window, cx| {
                            let _ = m3.update(cx, |this, cx| this.explain(false, window, cx));
                        },
                    ))
                    .item(crate::ui::menu::item(
                        t!("explain.menu_analyze").to_string(),
                        Some("explain"),
                        move |window, cx| {
                            let _ = m4.update(cx, |this, cx| this.explain(true, window, cx));
                        },
                    ))
            })
        });
        // Production: outlined, no accent fill (the mockup's `.run.prod`).
        let fg = if prod { t.red_text } else { t.acc_fg };
        h_flex()
            .id("run-split")
            .flex_none()
            .h(px(scale::H_CONTROL))
            .rounded(px(scale::R_CONTROL))
            .overflow_hidden()
            .when(!prod, |d| d.bg(t.acc))
            .when(prod, |d| d.border_1().border_color(t.red))
            .text_color(fg)
            .when(!can_run, |d| d.opacity(0.45))
            .child(
                h_flex()
                    .id("run")
                    .h_full()
                    .rounded_l(px(scale::inner(
                        scale::R_CONTROL,
                        if prod { 1. } else { 0. },
                    )))
                    .px(px(if fold >= Fold::Tight {
                        scale::S4 - 1.
                    } else {
                        scale::S5
                    }))
                    .gap(px(scale::S3))
                    .items_center()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(scale::text_rem(scale::TX_BASE))
                    .when(can_run, |d| {
                        d.cursor_pointer()
                            .hover(move |s| s.bg(if prod { t.hv } else { t.acc_hover }))
                            .active(move |s| s.bg(if prod { t.on } else { t.acc_active }))
                    })
                    .tooltip(tip(keymap::with_key(
                        t!("toolbar.run_hint"),
                        Shortcut::Run,
                        cx,
                    )))
                    .child(crate::shell::icons::icon("play").size(px(14.)))
                    .when(fold < Fold::Tight, |d| {
                        d.child(bar_text(t!("toolbar.run").into_owned(), scale::TX_BASE, cx))
                    })
                    .when(fold == Fold::Full && !run_key.is_empty(), |d| {
                        d.child(bar_mono(run_key, scale::TX_XS, cx).opacity(0.55))
                    })
                    .when(can_run, |d| {
                        d.on_click(cx.listener(move |this, _, window, cx| {
                            this.run_tab(tab_a.clone(), RunMode::All, None, window, cx)
                        }))
                    })
                    .test_support(),
            )
            .child(
                div()
                    .h_full()
                    .w(px(1.))
                    .bg(if prod { t.red } else { t.acc_fg.opacity(0.25) }),
            )
            .child(
                div()
                    .w(px(scale::H_CONTROL))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(caret),
            )
            .test_support()
            .into_any_element()
    }

    /// Run, the buttons of the user's choice (`toolbar`), and the right-panel toggle.
    fn header_actions(
        &self,
        run: AnyElement,
        tab: &Entity<QueryTab>,
        can_explain: bool,
        (fold, room, tx_menu): (Fold, usize, Option<bool>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        let tools = self.header_tools(can_explain, room, tx_menu, cx);
        let menu = Self::toolbar_menu(cx);
        h_flex()
            .id("head-actions")
            .flex_none()
            .gap(px(if fold >= Fold::Tight {
                scale::S2
            } else {
                scale::S4
            }))
            .items_center()
            .child(run)
            .children(tools)
            .child(div().flex_none().w(px(1.)).h(px(16.)).mx(px(2.)).bg(t.ln2))
            .when(self.can_pop_out(tab, cx), |h| {
                h.child(self.pop_out_button(cx))
            })
            .when(!self.viewer, |h| {
                h.child(
                    btn::icon("panel-toggle", crate::shell::icons::icon("panel-right"))
                        .selected(self.right_panel.is_some())
                        .tooltip(keymap::with_key(
                            t!("shell.right_panel"),
                            Shortcut::ToggleSchema,
                            cx,
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let p = if this.right_panel.is_some() {
                                None
                            } else {
                                Some(RightPanel::Schema)
                            };
                            this.set_right_panel(p, cx);
                        })),
                )
            })
            .context_menu(menu)
    }
}

/// `s` cut to `max` characters, ending in "…" when it was longer.
fn short_label(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::{Fold, HeadParts, short_label};

    fn busiest() -> HeadParts {
        HeadParts {
            toggle: true,
            conn_name: 90.,
            title: Some(60.),
            chip: Some(110.),
            tx_mode: Some(90.),
            tx_open: Some((220., 100.)),
            state: Some(120.),
            run: 28.,
            run_key: 70.,
            split: true,
            tools: 10,
            pop_out: true,
            panel: true,
        }
    }

    #[test]
    fn the_header_folds_in_order() {
        let p = busiest();
        let folds = [
            Fold::Full,
            Fold::Narrow,
            Fold::Menu,
            Fold::Icons,
            Fold::Tight,
        ];
        for pair in folds.windows(2) {
            assert!(p.need(pair[1]) < p.need(pair[0]), "{pair:?}");
        }
        for f in folds.iter().take(4) {
            assert_eq!(p.fit(p.need(*f)).0, *f);
        }
        assert_eq!(p.fit(0.).0, Fold::Tight);
    }

    #[test]
    fn a_wider_header_shows_more_of_the_chosen_tools() {
        let p = busiest();
        let full = p.need(Fold::Full);
        assert_eq!(p.fit(full), (Fold::Full, 4));
        assert_eq!(p.fit(full + 75.), (Fold::Full, 6));
        assert_eq!(p.fit(f32::MAX), (Fold::Full, 10));
        assert_eq!(p.fit(full - 1.), (Fold::Narrow, 1));
    }

    #[test]
    fn labels_are_shortened() {
        assert_eq!(short_label("blog", 24), "blog");
        assert_eq!(short_label("abcdef", 4), "abc…");
        assert_eq!(short_label("連線名稱很長很長", 5), "連線名稱…");
    }
}
