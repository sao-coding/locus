use super::*;
use crate::ui::{capsule, input};
use locus_core::query::status::Phase;

/// A view tab of the strip: a name (or an icon) and, after a result's name, its row count.
/// No close button: results belong to the run.
fn strip_tab(
    id: impl Into<ElementId>,
    label: String,
    count: Option<String>,
    tip: Option<String>,
    width: Option<f32>,
    icon: Option<&'static str>,
    on: bool,
    cx: &App,
) -> Stateful<Div> {
    // An icon-only tab carries its name in the tooltip.
    let tip = if icon.is_some() {
        Some(label.clone())
    } else {
        tip
    };
    let name = match &count {
        Some(n) => format!("{label} {n}"),
        None => label.clone(),
    };
    capsule::tab(id, name, on, cx)
        .when_some(width, |d, w| {
            d.w(px(w)).min_w(px(2.0 * capsule::TAB_PAD + 24.))
        })
        .when_some(tip, |d, tip| {
            d.tooltip(move |w, cx| crate::shell::style::Tip::new(tip.clone()).build(w, cx))
        })
        .when_some(icon, |d, name| {
            d.child(crate::shell::icons::icon(name).size(px(14.)).flex_none())
        })
        .when(icon.is_none(), |d| {
            d.child(
                crate::shell::bar_text(label, TX_SM, cx)
                    .flex_shrink(1.)
                    .min_w_0()
                    .truncate(),
            )
        })
        .children(count.map(|n| capsule::badge(n, on, cx)))
}

/// Width of `s` at `size` in the interface font. A character the font lacks (CJK) is one em wide.
fn label_w(s: &str, size: f32, weight: FontWeight, cx: &App) -> f32 {
    use gpui_kit::component::ActiveTheme as _;
    let mut font = font(cx.theme().font_family.clone());
    font.weight = weight;
    let size = px(size * f32::from(cx.theme().font_size) / TX_BASE);
    let text = cx.text_system();
    let id = text.resolve_font(&font);
    let w: f32 = s
        .chars()
        .map(|c| match text.advance(id, size, c) {
            Ok(a) if (c as u32) < 0x2E80 => f32::from(a.width),
            _ => f32::from(size),
        })
        .sum();
    w.ceil() + 1.0
}

/// A tab of the strip, as data so it can be drawn inline or in the overflow menu.
#[derive(Clone, Copy)]
enum StripAct {
    Data,
    Result(usize),
    Plan,
    Messages,
    Stats,
}

/// Below this width the toolbar buttons show their icon only (tooltip carries the label).
const STRIP_COMPACT_W: f32 = 1000.0;
/// Below this width Query Plan, Messages and Statistics show an icon only. As the strip narrows the
/// order is: those icons, then the filter down to its minimum, then the buttons fold into one
/// "⋯" menu, and only then the result tabs give way (the active one never below its first
/// dozen characters).
const STRIP_ICONTABS_W: f32 = 834.0;
/// Below this width the toolbar buttons collapse into one "⋯" menu.
const STRIP_MENU_W: f32 = 596.0;
/// Narrowest the row filter gets.
const FILTER_MIN_W: f32 = 160.0;

/// One row of the all-results menu: the name, the row count right-aligned, a check on the open one.
fn overflow_row(label: String, count: Option<String>, on: bool) -> PopupMenuItem {
    crate::ui::menu::meta_row(label, count, on, |_, _| {})
}
impl QueryTab {
    /// The count after result `i`'s name. None while its rows are still coming in (it would
    /// jump with every batch) and in a table view (the pager has the table's total); `+` when
    /// there are more rows than were loaded.
    fn result_count(&self, i: usize, cx: &App) -> Option<String> {
        if self.table_mode.is_some() {
            return None;
        }
        let r = &self.out.results[i];
        let paused = self.status.read(cx).phase == Phase::Paused;
        let open = self.trace.open_stmt == Some(i);
        let loading = matches!(
            self.status.read(cx).phase,
            Phase::Connecting | Phase::Running | Phase::Cancelling
        );
        if open && loading {
            return None;
        }
        let more = if r.note.is_some() || (open && paused) {
            "+"
        } else {
            ""
        };
        Some(format!("{}{more}", fmt::count(r.rows)))
    }

    fn do_strip_act(&mut self, act: StripAct, cx: &mut Context<Self>) {
        match act {
            StripAct::Data => self.show_special(Special::Data, cx),
            StripAct::Result(i) => self.show_result(i, cx),
            StripAct::Plan => self.show_special(Special::Plan, cx),
            StripAct::Stats => self.show_special(Special::Stats, cx),
            StripAct::Messages => {
                self.ui.special = None;
                self.out.active = self.out.results.len();
                cx.notify();
            }
        }
    }

    /// The strip: tabs on the left, filter / copy / export / relations on the right.
    /// The result tabs share the left room (`locus_core::util::tabfit`); the right side keeps its size:
    /// narrower, the buttons lose their labels, then fold into a "⋯" menu.
    pub fn render_strip(
        &self,
        query_tables: Vec<(Option<String>, String)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let pane = self.pane();
        let width = self.ui.strip_w.get();
        let compact = width < STRIP_COMPACT_W;
        let menu = width < STRIP_MENU_W;
        let icon_tabs = width < STRIP_ICONTABS_W;
        let probe = self.ui.strip_w.clone();
        let me_id = cx.entity_id();
        let mut strip = h_flex()
            .id("result-tabs")
            .relative()
            .flex_none()
            .h(px(H_STRIP))
            .pl(px(S4))
            .pr(px(if menu { S3 } else { S5 }))
            .gap(px(S1))
            .items_center()
            .border_b_1()
            .border_color(t.ln)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let w = f32::from(bounds.size.width);
                        let old = probe.get();
                        let bucket = |w: f32| {
                            (
                                w >= STRIP_MENU_W,
                                w >= STRIP_ICONTABS_W,
                                w >= STRIP_COMPACT_W,
                            )
                        };
                        probe.set(w);
                        // Re-render only when a breakpoint is crossed.
                        if bucket(old) != bucket(w) {
                            cx.notify(me_id);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        strip = self.strip_tabs(strip, pane, icon_tabs, cx);
        strip = self.strip_tools(strip, pane, compact, menu, query_tables, cx);
        strip.test_support().into_any_element()
    }

    /// Left: the result tabs (each shrinks evenly down to 96 px, the rest sit behind a "+n"
    /// button). Right, never shrinking: Query Plan, Messages and Statistics.
    fn strip_tabs(
        &self,
        mut strip: Stateful<Div>,
        pane: Pane,
        icon_tabs: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = crate::shell::theme::tokens(cx);
        let mut tabs: Vec<(StripAct, String, Option<String>, bool)> = Vec::new();
        let mut tips: Vec<Option<String>> = Vec::new();
        if self.out.results.is_empty() {
            tabs.push((
                StripAct::Data,
                t!("rt.data").into_owned(),
                None,
                matches!(pane, Pane::NoData),
            ));
            tips.push(None);
        }
        let several = self.out.results.len() > 1;
        let names: Vec<Option<String>> = self.out.results.iter().map(|r| r.name.clone()).collect();
        let names = if several {
            locus_core::query::types::dedupe(&names)
        } else {
            names
        };
        for (i, r) in self.out.results.iter().enumerate() {
            let label = if !several {
                t!("rt.data").into_owned()
            } else if let Some(n) = names[i].clone() {
                n
            } else {
                t!("results.result_n", n = (i + 1).to_string()).into_owned()
            };
            let head = format!("{label} · {}", fmt::rows(r.rows));
            tips.push(Some(if r.tip.is_empty() {
                head
            } else {
                format!("{head}\n{}", r.tip)
            }));
            tabs.push((
                StripAct::Result(i),
                label,
                self.result_count(i, cx),
                matches!(pane, Pane::Data(x) if x == i),
            ));
        }
        let errors = self
            .out
            .messages
            .iter()
            .any(|m| matches!(m.kind, MsgKind::Error(..)));
        tabs.push((
            StripAct::Plan,
            t!("rt.plan").into_owned(),
            None,
            matches!(pane, Pane::Plan),
        ));
        tabs.push((
            StripAct::Messages,
            t!("rt.messages").into_owned(),
            None,
            matches!(pane, Pane::Messages),
        ));
        tabs.push((
            StripAct::Stats,
            t!("rt.stats").into_owned(),
            None,
            matches!(pane, Pane::Stats),
        ));
        tips.resize(tabs.len(), None);
        let n_left = tabs.len() - 3;
        let right_tabs = tabs.split_off(n_left);
        let right_tips = tips.split_off(n_left);
        let make_tab = |idx: usize,
                        act: StripAct,
                        label: String,
                        count: Option<String>,
                        tip: Option<String>,
                        width: Option<f32>,
                        on: bool,
                        cx: &mut Context<Self>| {
            let icon = (idx >= n_left && icon_tabs).then_some(match act {
                StripAct::Plan => "explain",
                StripAct::Messages => "message",
                _ => "bar-chart",
            });
            let mut el = strip_tab(("rtab", idx), label, count, tip, width, icon, on, cx);
            if matches!(act, StripAct::Messages) && errors {
                el = el.child(div().size(px(S3)).flex_none().rounded_full().bg(t.red));
            }
            el.on_click(cx.listener(move |this, _, _, cx| this.do_strip_act(act, cx)))
                .test_support()
        };
        // Natural width of a tab, which follows the interface font size: padding and label,
        // and the badge. The gap after it is counted with it.
        let zoom = f32::from(gpui_kit::component::ActiveTheme::theme(&**cx).font_size) / TX_BASE;
        let text_w = |s: &str| label_w(s, TX_SM, FontWeight::MEDIUM, cx);
        let pad = 2.0 * capsule::TAB_PAD + S1;
        let bare: Vec<f32> = tabs
            .iter()
            .map(|(_, label, ..)| pad + text_w(label))
            .collect();
        let natural: Vec<f32> = tabs
            .iter()
            .zip(&bare)
            .map(|((_, _, count, _), w)| {
                w + count.as_ref().map_or(0.0, |n| {
                    S3 + 2.0 * S2 + label_w(n, TX_TINY, FontWeight::SEMIBOLD, cx)
                })
            })
            .collect();
        let active_left = tabs.iter().position(|x| x.3);
        // The active tab never gets less than its first dozen characters.
        let min_of = |i: usize| {
            let head: String = tabs[i].1.chars().take(12).collect();
            pad + text_w(&head)
        };
        let active_min = active_left.map_or(0.0, min_of).min(220.0);
        let fit =
            locus_core::util::tabfit::fit(&natural, active_left, active_min, self.ui.tabs_w.get());
        let me = cx.entity().downgrade();
        let list = tabs.clone();
        let more = if n_left > 1 {
            locus_core::util::tabfit::OVERFLOW_W
        } else {
            0.0
        };
        // Asking for the active tab with its count, the filter shrinks before the count goes.
        let want = active_left.map_or(0.0, |i| natural[i].min(220.0)) + more;
        let mut left = h_flex()
            .id("rtabs")
            .relative()
            .flex_grow_1()
            .flex_shrink(1.)
            .flex_basis(px(want))
            .min_w(px(active_min + more))
            .h(px(H_CONTROL))
            .gap(px(S1))
            .items_center()
            .overflow_hidden()
            .child({
                let probe = self.ui.tabs_w.clone();
                let me_id = cx.entity_id();
                canvas(
                    move |bounds, _, cx| {
                        let w = f32::from(bounds.size.width);
                        if (probe.get() - w).abs() >= 1.0 {
                            probe.set(w);
                            cx.notify(me_id);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            });
        for (idx, w) in fit.visible.iter().copied() {
            let (act, label, count, on) = tabs[idx].clone();
            let tip = tips[idx].clone();
            // A tight tab drops its count before it cuts its name.
            let count = count.filter(|_| w + 0.5 >= natural[idx]);
            let w = if count.is_some() { w } else { w.min(bare[idx]) };
            // Cut names with a common start are cut in the middle so they stay apart.
            let cut = w + 0.5 < bare[idx]
                && tabs.iter().enumerate().any(|(j, o)| {
                    j != idx && locus_core::util::tabfit::shares_prefix(&label, &o.1)
                });
            let label = if cut {
                locus_core::util::tabfit::elide_middle(&label, (w - pad) / zoom)
            } else {
                label
            };
            left = left.child(make_tab(idx, act, label, count, tip, Some(w - S1), on, cx));
        }
        if fit.hidden > 0 {
            left = left.child(
                crate::shell::btn::ghost("tabs-more")
                    .compact()
                    .flex_none()
                    .icon(crate::shell::icons::icon("chevron-down"))
                    .label(format!("+{}", fit.hidden))
                    .tooltip(t!("results.all_results").to_string())
                    .dropdown_menu(move |mut menu, _, _| {
                        for (act, label, count, on) in list.clone() {
                            let me = me.clone();
                            menu = menu.item(overflow_row(label, count, on).on_click(
                                move |_, _, cx| {
                                    let _ = me.update(cx, |this, cx| this.do_strip_act(act, cx));
                                },
                            ));
                        }
                        menu
                    }),
            );
        }
        strip = strip.child(left);
        for (i, ((act, label, _, on), tip)) in right_tabs.into_iter().zip(right_tips).enumerate() {
            strip = strip.child(make_tab(n_left + i, act, label, None, tip, None, on, cx));
        }
        strip
    }

    /// Right side of the strip: read-only lock, filter field, relations, structure, copy and export.
    fn strip_tools(
        &self,
        mut strip: Stateful<Div>,
        pane: Pane,
        compact: bool,
        menu: bool,
        query_tables: Vec<(Option<String>, String)>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let has_data = matches!(pane, Pane::Data(_));
        let tool = |id: &'static str, icon: &str, label: String, tip: String| {
            if compact {
                crate::shell::btn::icon(id, crate::shell::icons::icon(icon))
                    .compact()
                    .tooltip(tip)
            } else {
                crate::shell::btn::ghost(id)
                    .compact()
                    .icon(crate::shell::icons::icon(icon))
                    .label(label)
                    .tooltip(tip)
            }
        };
        if has_data {
            strip = self.strip_filter(strip, cx);
        }
        let single_table = query_tables.clone();
        if menu {
            return self.strip_tools_menu(strip, has_data, query_tables, cx);
        }
        if let Some(tables) = (!query_tables.is_empty() && has_data).then_some(query_tables)
            && let Some(conn) = self.conn_id.clone()
        {
            strip = strip.child(
                tool(
                    "relations",
                    "schema",
                    t!("diagram.relations_button").to_string(),
                    t!("erv3.relations_query").to_string(),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(crate::query::tab::TabEvent::ShowQueryRelations {
                        conn_id: conn.clone(),
                        tables: tables.clone(),
                    })
                })),
            );
        }
        if has_data
            && let [(schema, table)] = single_table.as_slice()
            && let Some(conn) = self.conn_id.clone()
        {
            let (schema, table) = (schema.clone().unwrap_or_default(), table.clone());
            strip = strip.child(
                tool(
                    "structure",
                    "table",
                    t!("structure.button").to_string(),
                    t!("structure.button_hint").to_string(),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(crate::query::tab::TabEvent::ShowStructure {
                        conn_id: conn.clone(),
                        schema: schema.clone(),
                        table: table.clone(),
                    })
                })),
            );
        }
        if has_data {
            let me = cx.entity().downgrade();
            strip = strip.child(
                tool(
                    "copy-as",
                    "copy",
                    t!("copy.button").to_string(),
                    t!("copy.tooltip", cap = fmt::count(copyfmt::COPY_CAP as u64)).to_string(),
                )
                .dropdown_menu(move |mut menu, _, _| {
                    for (f, key) in [
                        (Format::Csv, "copy.csv"),
                        (Format::Json, "copy.json"),
                        (Format::Insert, "copy.insert"),
                        (Format::Markdown, "copy.markdown"),
                        (Format::Tsv, "exp2.copy_tsv"),
                        (Format::JsonLines, "exp2.copy_jsonl"),
                        (Format::Html, "exp2.copy_html"),
                    ] {
                        let me = me.clone();
                        menu = menu.item(crate::ui::menu::new(t!(key).to_string()).on_click(
                            move |_, window, cx| {
                                let _ = me.update(cx, |this, cx| this.copy_as(f, window, cx));
                            },
                        ));
                    }
                    menu
                }),
            );
            strip = strip.child(
                tool(
                    "export",
                    "download",
                    t!("export.button").to_string(),
                    crate::shell::keymap::with_key(
                        t!("export.tooltip"),
                        crate::shell::Shortcut::Export,
                        cx,
                    ),
                )
                .on_click(cx.listener(|this, _, window, cx| this.export_current(window, cx))),
            );
        }
        strip
    }

    /// The narrow strip: relations, structure, copy and export in one "⋯" menu.
    fn strip_tools_menu(
        &self,
        strip: Stateful<Div>,
        has_data: bool,
        query_tables: Vec<(Option<String>, String)>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !has_data {
            return strip;
        }
        let me = cx.entity().downgrade();
        let conn = self.conn_id.clone();
        let single = match query_tables.as_slice() {
            [(schema, table)] => Some((schema.clone().unwrap_or_default(), table.clone())),
            _ => None,
        };
        strip.child(
            crate::shell::btn::icon("tools-more", crate::shell::icons::icon("more"))
                .compact()
                .tooltip(t!("results.more_actions").to_string())
                .dropdown_menu(move |mut menu, _, _| {
                    if let Some(conn) = conn.clone() {
                        if !query_tables.is_empty() {
                            let (me, conn, tables) =
                                (me.clone(), conn.clone(), query_tables.clone());
                            menu = menu.item(
                                crate::ui::menu::new(t!("diagram.relations_button").to_string())
                                    .on_click(move |_, _, cx| {
                                        let _ = me.update(cx, |_, cx| {
                                            cx.emit(
                                                crate::query::tab::TabEvent::ShowQueryRelations {
                                                    conn_id: conn.clone(),
                                                    tables: tables.clone(),
                                                },
                                            )
                                        });
                                    }),
                            );
                        }
                        if let Some((schema, table)) = single.clone() {
                            let me = me.clone();
                            menu = menu.item(
                                crate::ui::menu::new(t!("structure.button").to_string()).on_click(
                                    move |_, _, cx| {
                                        let _ = me.update(cx, |_, cx| {
                                            cx.emit(crate::query::tab::TabEvent::ShowStructure {
                                                conn_id: conn.clone(),
                                                schema: schema.clone(),
                                                table: table.clone(),
                                            })
                                        });
                                    },
                                ),
                            );
                        }
                    }
                    menu = menu.separator();
                    for (f, key) in [
                        (Format::Csv, "copy.csv"),
                        (Format::Json, "copy.json"),
                        (Format::Insert, "copy.insert"),
                        (Format::Markdown, "copy.markdown"),
                        (Format::Tsv, "exp2.copy_tsv"),
                        (Format::JsonLines, "exp2.copy_jsonl"),
                        (Format::Html, "exp2.copy_html"),
                    ] {
                        let me = me.clone();
                        menu = menu.item(crate::ui::menu::new(t!(key).to_string()).on_click(
                            move |_, window, cx| {
                                let _ = me.update(cx, |this, cx| this.copy_as(f, window, cx));
                            },
                        ));
                    }
                    let me = me.clone();
                    menu.separator().item(
                        crate::ui::menu::new(t!("export.button").to_string()).on_click(
                            move |_, window, cx| {
                                let _ = me.update(cx, |this, cx| this.export_current(window, cx));
                            },
                        ),
                    )
                }),
        )
    }

    /// Read-only lock (reason in its tooltip) and the row filter field (`.flt`), the item that shrinks.
    fn strip_filter(&self, mut strip: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = crate::shell::theme::tokens(cx);
        // Read-only: a lock icon, the reason in its tooltip.
        if let Some((why, partly)) = self.current_table().and_then(|t| {
            let g = t.read(cx).delegate();
            g.read_only_reason.clone().map(|why| (why, g.editable()))
        }) {
            // A joined result can be editable and still have read-only columns.
            let tip = if partly {
                t!("edit.partly_read_only", why = why).to_string()
            } else {
                t!("edit.read_only", why = why).to_string()
            };
            strip = strip.child(
                div()
                    .id("read-only")
                    .flex_none()
                    .mr(px(S2))
                    .child(
                        crate::shell::icons::icon("lock")
                            .size(px(14.))
                            .text_color(t.tx3),
                    )
                    .tooltip(move |w, cx| crate::shell::style::Tip::new(tip.clone()).build(w, cx)),
            );
        }
        // A table view has its WHERE bar instead.
        if self.table_mode.is_some() {
            return strip;
        }
        // Filter field (`.flt`): the item that shrinks.
        strip = strip.child(
            h_flex()
                .id("row-filter")
                .flex_shrink(1000.)
                .h(px(H_COMPACT))
                .w(px(230.))
                .min_w(px(FILTER_MIN_W))
                .px(px(S4))
                .mr(px(S4))
                .gap(px(S3))
                .items_center()
                .rounded(px(R_CONTROL))
                .bg(t.on)
                .text_color(t.tx4)
                .child(
                    crate::shell::icons::icon("filter")
                        .size(px(13.))
                        .flex_none(),
                )
                .child(
                    div().flex_1().min_w_0().pl(px(S2)).child(
                        input::bare(&self.ui.filter_input)
                            .text_size(crate::shell::scale::text_rem(crate::shell::scale::TX_XS))
                            .cleanable(true),
                    ),
                ),
        );
        strip
    }
}
