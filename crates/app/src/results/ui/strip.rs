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
// The strip stays inside its pane however narrow (the smallest window with both side panels,
// a split pane): below each width more of it moves into the "⋯" menu.
/// Query Plan, Messages and Statistics move there; the open one keeps its icon.
const STRIP_FOLD_W: f32 = 440.0;
/// The filter and the read-only lock too; the filter gets a row of its own when asked for.
const STRIP_NOFILTER_W: f32 = 300.0;
/// And the result tabs but the open one.
const STRIP_ONE_W: f32 = 200.0;
/// The filter's least in a folding strip.
const FILTER_TINY_W: f32 = 72.0;

/// One row of the all-results menu: the name, the row count right-aligned, a check on the open one.
fn overflow_row(label: String, count: Option<String>, on: bool) -> PopupMenuItem {
    crate::ui::menu::meta_row(label, count, on, |_, _| {})
}
impl QueryTab {
    /// What each result tab is called.
    fn result_labels(&self) -> Vec<String> {
        if self.out.results.len() <= 1 {
            return self
                .out
                .results
                .iter()
                .map(|_| t!("rt.data").into_owned())
                .collect();
        }
        let names: Vec<Option<String>> = self.out.results.iter().map(|r| r.name.clone()).collect();
        locus_core::query::types::dedupe(&names)
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                n.unwrap_or_else(|| t!("results.result_n", n = (i + 1).to_string()).into_owned())
            })
            .collect()
    }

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
                if !matches!(self.pane(), Pane::Messages) {
                    self.ui.switches += 1;
                }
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
        let probe = self.ui.strip_w.clone();
        let me_id = cx.entity_id();
        let mut strip = h_flex()
            .id("result-tabs")
            .relative()
            .flex_none()
            .w_full()
            .min_w_0()
            .overflow_hidden()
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
                            [
                                STRIP_ONE_W,
                                STRIP_NOFILTER_W,
                                STRIP_FOLD_W,
                                STRIP_MENU_W,
                                STRIP_ICONTABS_W,
                                STRIP_COMPACT_W,
                            ]
                            .map(|at| w >= at)
                        };
                        probe.set(w);
                        // Re-render only when a breakpoint is crossed.
                        if bucket(old) != bucket(w) || (w < STRIP_MENU_W && old != w) {
                            cx.notify(me_id);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        // One fill for all the tabs of the strip, the ones on the right included.
        let glide = capsule::Glide::new("result-on", R_CONTROL);
        strip = self.strip_tabs(strip, &glide, pane, width, cx);
        strip = self.strip_tools(strip, pane, compact, menu, query_tables, cx);
        // Folded away, the filter has a row under the strip while asked for or in use.
        let row = (width < STRIP_NOFILTER_W
            && matches!(pane, Pane::Data(_))
            && self.table_mode.is_none()
            && (self.ui.filter_row || !self.ui.filter_input.read(cx).value().is_empty()))
        .then(|| {
            h_flex()
                .flex_none()
                .min_w_0()
                .h(px(H_STRIP))
                .px(px(S4))
                .items_center()
                .border_b_1()
                .border_color(t.ln)
                .child(self.filter_field(cx).flex_1().min_w_0().test_support())
        });
        v_flex()
            .flex_none()
            .w_full()
            .min_w_0()
            .child(glide.row(strip.test_support()))
            .children(row)
            .into_any_element()
    }

    /// Left: the result tabs (each shrinks evenly down to 96 px, the rest sit behind a "+n"
    /// button). Right, never shrinking: Query Plan, Messages and Statistics.
    fn strip_tabs(
        &self,
        mut strip: Stateful<Div>,
        glide: &capsule::Glide,
        pane: Pane,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let icon_tabs = width < STRIP_ICONTABS_W;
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
        let labels = self.result_labels();
        for (i, r) in self.out.results.iter().enumerate() {
            let label = labels[i].clone();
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
            let el = el
                .on_click(cx.listener(move |this, _, _, cx| this.do_strip_act(act, cx)))
                .test_support();
            glide.tab(format!("rtab-{idx}"), on, el, cx)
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
        let want = active_left.map_or(0.0, |i| natural[i].min(220.0));
        // In a narrow strip the open tab gives up its name rather than leave the pane.
        let one = width < STRIP_ONE_W;
        let more = if one { 0.0 } else { more };
        let want = want + more;
        let active_min = if width < STRIP_MENU_W {
            active_min.min((width - self.strip_reserved(pane, width) - more).max(40.0))
        } else {
            active_min
        };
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
        let fit = if one {
            let i = active_left.unwrap_or(0).min(n_left - 1);
            let avail = self.ui.tabs_w.get();
            locus_core::util::tabfit::Fit {
                visible: vec![(i, natural[i].min(avail))],
                hidden: 0,
            }
        } else {
            fit
        };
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
            // Folded into the menu, but for the open one and Messages with an error to show.
            let keep = on || (errors && matches!(act, StripAct::Messages));
            if width < STRIP_FOLD_W && !keep {
                continue;
            }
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
        let width = self.ui.strip_w.get();
        if has_data && width >= STRIP_NOFILTER_W {
            strip = self.strip_filter(strip, width, cx);
        }
        let single_table = query_tables.clone();
        if menu {
            return self.strip_tools_menu(strip, pane, query_tables, cx);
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

    /// What the strip needs beside the result tabs when it is narrow.
    fn strip_reserved(&self, pane: Pane, width: f32) -> f32 {
        // Its padding and the "⋯" button.
        let mut used = S4 + S3 + H_COMPACT + S1;
        let icons = if width >= STRIP_FOLD_W {
            3.0
        } else if matches!(pane, Pane::Data(_) | Pane::NoData) {
            0.0
        } else {
            1.0
        };
        used += icons * (2.0 * capsule::TAB_PAD + 14.0 + S1);
        if matches!(pane, Pane::Data(_)) && width >= STRIP_NOFILTER_W {
            // The lock and the filter at its least.
            let least = if width < STRIP_FOLD_W {
                FILTER_TINY_W
            } else {
                FILTER_MIN_W
            };
            used += 14.0 + S2 + S1 + least + S4 + S1;
        }
        used
    }

    /// The narrow strip: relations, structure, copy and export in one "⋯" menu, and in a
    /// narrower one the tabs and the filter that no longer fit.
    fn strip_tools_menu(
        &self,
        strip: Stateful<Div>,
        pane: Pane,
        query_tables: Vec<(Option<String>, String)>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let has_data = matches!(pane, Pane::Data(_));
        let width = self.ui.strip_w.get();
        if !has_data && width >= STRIP_FOLD_W {
            return strip;
        }
        // The result tabs, when only the open one is in the strip.
        let results: Vec<(usize, String, Option<String>, bool)> = if width < STRIP_ONE_W {
            self.result_labels()
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    let on = matches!(pane, Pane::Data(x) if x == i);
                    (i, label, self.result_count(i, cx), on)
                })
                .collect()
        } else {
            Vec::new()
        };
        let views: Vec<(StripAct, String, bool)> = if width < STRIP_FOLD_W {
            vec![
                (
                    StripAct::Plan,
                    t!("rt.plan").into_owned(),
                    matches!(pane, Pane::Plan),
                ),
                (
                    StripAct::Messages,
                    t!("rt.messages").into_owned(),
                    matches!(pane, Pane::Messages),
                ),
                (
                    StripAct::Stats,
                    t!("rt.stats").into_owned(),
                    matches!(pane, Pane::Stats),
                ),
            ]
        } else {
            Vec::new()
        };
        let folded = has_data && width < STRIP_NOFILTER_W;
        let filter = (folded && self.table_mode.is_none()).then_some(self.ui.filter_row);
        let locked = folded.then(|| self.read_only(cx)).flatten();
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
                    for (i, label, count, on) in results.clone() {
                        let me = me.clone();
                        menu =
                            menu.item(overflow_row(label, count, on).on_click(move |_, _, cx| {
                                let _ = me.update(cx, |this, cx| this.show_result(i, cx));
                            }));
                    }
                    for (act, label, on) in views.clone() {
                        let me = me.clone();
                        menu = menu.item(crate::ui::menu::new(label).checked(on).on_click(
                            move |_, _, cx| {
                                let _ = me.update(cx, |this, cx| this.do_strip_act(act, cx));
                            },
                        ));
                    }
                    if !has_data {
                        return menu;
                    }
                    if !results.is_empty() || !views.is_empty() {
                        menu = menu.separator();
                    }
                    if let Some(open) = filter {
                        let me = me.clone();
                        menu = menu.item(
                            crate::ui::menu::new(t!("filter.rows").to_string())
                                .checked(open)
                                .on_click(move |_, w, cx| {
                                    let _ = me.update(cx, |this, cx| this.toggle_filter_row(w, cx));
                                }),
                        );
                    }
                    if let Some((why, _)) = locked.clone() {
                        menu = menu.item(crate::ui::menu::new(why).disabled(true));
                    }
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
                    if single.is_some() || !query_tables.is_empty() {
                        menu = menu.separator();
                    }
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

    /// Why the grid cannot be edited (or only partly).
    fn read_only(&self, cx: &App) -> Option<(String, bool)> {
        let g = self.current_table()?.read(cx).delegate();
        let (why, partly) = (g.read_only_reason.clone()?, g.editable());
        // A joined result can be editable and still have read-only columns.
        Some(if partly {
            (t!("edit.partly_read_only", why = why).to_string(), true)
        } else {
            (t!("edit.read_only", why = why).to_string(), false)
        })
    }

    /// Shows or puts away the filter's own row (a narrow strip); putting it away clears it.
    fn toggle_filter_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.ui.filter_row;
        self.ui.filter_row = open;
        self.ui.filter_input.update(cx, |input, cx| {
            if open {
                input.focus(window, cx);
            } else {
                input.set_value("", window, cx);
            }
        });
        if !open {
            self.filter_changed(cx);
        }
        cx.notify();
    }

    /// The filter field (`.flt`).
    fn filter_field(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = crate::shell::theme::tokens(cx);
        h_flex()
            .id("row-filter")
            .h(px(H_COMPACT))
            .px(px(S4))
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
            )
    }

    /// Read-only lock (reason in its tooltip) and the filter, the item that shrinks.
    fn strip_filter(
        &self,
        mut strip: Stateful<Div>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = crate::shell::theme::tokens(cx);
        // Read-only: a lock icon, the reason in its tooltip.
        if let Some((tip, _)) = self.read_only(cx) {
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
        let least = if width < STRIP_FOLD_W {
            FILTER_TINY_W
        } else {
            FILTER_MIN_W
        };
        strip.child(
            self.filter_field(cx)
                .flex_shrink(1000.)
                .w(px(230.))
                .min_w(px(least))
                .mr(px(S4))
                .test_support(),
        )
    }
}
