//! The three screens of the dialog: setup, progress, result.
use super::text::{grouped, not_copied, notes};
use super::*;
use crate::connections::form::pressable;
use crate::shell::theme::{ChipSize, Tokens, ui_mono};
use crate::ui::{input, toggle};

/// Height of the setup screen; a lower window shrinks it and its lists scroll.
const SETUP_H: f32 = 520.;
/// What the dialog leaves free above and below itself.
const DIALOG_ROOM: f32 = 48.;
const NAV_W: f32 = 214.;
const TYPE_W: f32 = 136.;
const ARROW_W: f32 = 28.;
const MARK_W: f32 = 22.;
/// From this many tables on the list has a search field.
const SEARCH_FROM: usize = 10;

fn chip(t: &Target, cx: &App) -> AnyElement {
    let size = ChipSize {
        w: 20.,
        h: 18.,
        text: 10.,
    };
    t.badge.chip(size, cx)
}

fn note(text: impl Into<SharedString>, t: &Tokens) -> Div {
    div()
        .text_size(text_rem(TX_SM))
        .text_color(t.tx3)
        .child(text.into())
}

impl Render for CopyTables {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = crate::shell::windows::frame(window).size.height - px(DIALOG_ROOM);
        let root = v_flex().id("tcopy").w_full();
        match self.step {
            Step::Setup => root
                .h(room.min(px(SETUP_H)).max(px(200.)))
                .child(self.header(
                    t!("tcopy.title").into_owned(),
                    t!("tcopy.subtitle").into_owned(),
                    cx,
                ))
                .child(self.route(cx))
                .child(self.setup(window, cx))
                .child(self.setup_footer(cx)),
            Step::Running => root
                .child(self.header(t!("tcopy.running").into_owned(), self.route_text(), cx))
                .child(self.progress(cx))
                .child(self.running_footer(cx)),
            Step::Done => root
                .child(self.header(self.result_title(), self.route_text(), cx))
                .child(self.result(cx))
                .child(self.done_footer(cx)),
        }
        .test_support()
    }
}

impl CopyTables {
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        self.closed(cx);
    }

    fn header(&self, title: String, sub: String, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        h_flex()
            .id("tcopy-header")
            .flex_none()
            .h(px(H_TAB))
            .pl(px(S6))
            .pr(px(S4))
            .gap(px(S4))
            .items_center()
            .border_b_1()
            .border_color(t.ln)
            .child(
                div()
                    .flex_none()
                    .font_semibold()
                    .text_color(t.tx1)
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(text_rem(TX_XS))
                    .text_color(t.tx4)
                    .child(sub),
            )
            .child(
                btn::icon("tcopy-close", IconName::Close)
                    .accessibility_label(t!("tcopy.close").to_string())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .test_support()
    }

    fn route_text(&self) -> String {
        let to = self
            .target
            .and_then(|i| self.targets.get(i))
            .map(|t| t.conn.name.clone())
            .unwrap_or_default();
        format!("{} → {to}", self.source.conn.name)
    }

    /// From where to where.
    fn route(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let me = cx.entity().downgrade();
        let picked = self.target.and_then(|i| self.targets.get(i));
        let mut to = btn::secondary("tcopy-target").dropdown_caret(true);
        to = match picked {
            Some(p) => {
                let env = crate::shell::tab_groups::env_tag(p.conn.env, cx);
                to.accessibility_label(p.conn.name.clone())
                    .child(chip(p, cx))
                    .child(
                        div()
                            .min_w_0()
                            .line_height(gpui::relative(1.5))
                            .truncate()
                            .child(p.conn.name.clone()),
                    )
                    .child(env)
            }
            None => to.label(t!("tcopy.choose_target").to_string()),
        };
        let rows: Vec<_> = self
            .targets
            .iter()
            .map(|x| (x.conn.name.clone(), x.conn.env))
            .collect();
        let (pick, chosen) = (me.clone(), self.target);
        let to = to.dropdown_menu(move |mut menu, _, cx| {
            for (i, (name, env)) in rows.iter().enumerate() {
                let me = pick.clone();
                menu = menu.item(
                    crate::shell::tab_groups::conn_row(name.clone(), *env, cx)
                        .checked(chosen == Some(i))
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |m, cx| m.choose_target(i, cx));
                        }),
                );
            }
            menu.scrollable(rows.len() > 12).max_h(px(360.))
        });
        let schema = self
            .tgt_schema
            .clone()
            .filter(|_| self.schemas.len() > 1)
            .map(|now| {
                let schemas = self.schemas.clone();
                btn::ghost("tcopy-schema")
                    .label(now.clone())
                    .dropdown_caret(true)
                    .dropdown_menu(move |mut menu, _, _| {
                        for s in &schemas {
                            let (me, name) = (me.clone(), s.clone());
                            menu = menu.item(
                                crate::ui::menu::new(s.clone()).checked(*s == now).on_click(
                                    move |_, _, cx| {
                                        let name = name.clone();
                                        let _ = me.update(cx, |m, cx| m.choose_schema(name, cx));
                                    },
                                ),
                            );
                        }
                        menu.scrollable(schemas.len() > 12).max_h(px(360.))
                    })
            });
        h_flex()
            .id("tcopy-route")
            .flex_none()
            .h(px(H_TAB + S5))
            .px(px(S6))
            .gap(px(S5))
            .items_center()
            .border_b_1()
            .border_color(t.ln)
            .child(
                h_flex()
                    .id("tcopy-source")
                    .min_w_0()
                    .gap(px(S4))
                    .items_center()
                    .child(chip(&self.source, cx))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(self.source.conn.name.clone()),
                    )
                    .child(note(self.src_schema.clone(), &t).flex_none())
                    .test_support(),
            )
            .child(
                Icon::new(IconName::ArrowRight)
                    .size(px(14.))
                    .flex_none()
                    .text_color(t.tx3),
            )
            .child(to)
            .children(schema)
            .when(
                picked.is_some() && self.tgt.is_none() && self.err.is_none(),
                |d| d.child(crate::ui::spinner::spinner(t.tx3)),
            )
            .test_support()
    }

    fn setup(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(self.nav(window, cx))
            .child(self.detail(cx))
    }

    /// The tables of the source, with a checkbox each.
    fn nav(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let searching = !self.filter.read(cx).value().is_empty();
        let search = (searching || self.more || self.tables.len() >= SEARCH_FROM).then(|| {
            div()
                .flex_none()
                .px(px(S4))
                .pb(px(S3))
                .child(input::search(&self.filter).compact())
        });
        let rows: Vec<AnyElement> =
            self.tables
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let on = self.picked.contains(name);
                    let shown = *name == self.current;
                    let state = match self.plans.get(name) {
                        Some(Planned::Reading) if on => Some(crate::ui::spinner::spinner(t.tx4)),
                        Some(Planned::Failed(_)) if on => Some(
                            crate::shell::icons::icon("warn")
                                .size(px(14.))
                                .text_color(t.red_text)
                                .into_any_element(),
                        ),
                        Some(Planned::Ready(r)) if on && r.plan.mode == CopyMode::Append => Some(
                            note(t!("tcopy.append_short").to_string(), &t)
                                .text_size(text_rem(TX_XS))
                                .into_any_element(),
                        ),
                        _ => None,
                    };
                    let (pick, show) = (name.clone(), name.clone());
                    h_flex()
                        .id(("tcopy-row", i))
                        .flex_none()
                        .h(px(H_ROW))
                        .pl(px(S4))
                        .gap(px(S3))
                        .items_center()
                        .rounded(px(R_CONTROL))
                        .when(shown, |d| d.bg(t.on))
                        .when(!shown, |d| d.hover(|s| s.bg(t.hv)))
                        .child(
                            toggle::checkbox(("tcopy-pick", i))
                                .accessibility_label(name.clone())
                                .checked(on)
                                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                    this.pick(pick.clone(), *on, cx)
                                })),
                        )
                        .child(
                            pressable(("tcopy-show", i), window, cx)
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .pr(px(S4))
                                .gap(px(S3))
                                .text_size(text_rem(TX_SM))
                                .text_color(if shown {
                                    t.tx1
                                } else if on {
                                    t.tx
                                } else {
                                    t.tx3
                                })
                                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                                .children(state.map(|s| div().flex_none().child(s)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.show_table(show.clone(), cx)
                                })),
                        )
                        .test_support()
                        .into_any_element()
                })
                .collect();
        v_flex()
            .id("tcopy-nav")
            .w(px(NAV_W))
            .flex_none()
            .min_h_0()
            .border_r_1()
            .border_color(t.ln)
            .child(
                h_flex()
                    .flex_none()
                    .h(px(H_STRIP))
                    .px(px(S6))
                    .items_center()
                    .justify_between()
                    .text_size(text_rem(TX_XS))
                    .text_color(t.tx3)
                    .child(t!("tcopy.tables").to_string())
                    .child(t!("tcopy.picked", n = self.picked.len().to_string()).to_string()),
            )
            .children(search)
            .child(
                v_flex()
                    .id("tcopy-tables")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(S4))
                    .pb(px(S4))
                    .children(rows)
                    .when(self.more, |d| {
                        d.child(
                            note(t!("tcopy.more").to_string(), &t)
                                .p(px(S4))
                                .text_size(text_rem(TX_XS)),
                        )
                    })
                    .when(searching && self.tables.is_empty(), |d| {
                        d.child(note(t!("tcopy.none_found").to_string(), &t).p(px(S4)))
                    }),
            )
            .test_support()
    }

    /// How the shown table lands on the target.
    fn detail(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let pane = v_flex()
            .id("tcopy-detail")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .test_support();
        let message = |text: String, color: Hsla| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(S7))
                .text_center()
                .text_size(text_rem(TX_SM))
                .text_color(color)
                .child(text)
        };
        if let Some(e) = &self.err {
            return pane
                .child(message(e.clone(), t.red_text))
                .into_any_element();
        }
        if self.target.is_none() {
            return pane
                .child(message(t!("tcopy.choose_first").into_owned(), t.tx3))
                .into_any_element();
        }
        let ready = match self.plans.get(&self.current) {
            Some(Planned::Ready(r)) => r,
            Some(Planned::Failed(e)) => {
                return pane
                    .child(message(e.clone(), t.red_text))
                    .into_any_element();
            }
            _ => {
                return pane
                    .child(message(t!("tcopy.reading").into_owned(), t.tx3))
                    .into_any_element();
            }
        };
        let plan = &ready.plan;
        let append = plan.mode == CopyMode::Append;
        let sql = plan.create_table_sql.clone();
        let head = h_flex()
            .id("tcopy-table-head")
            .flex_none()
            .h(px(H_STRIP))
            .pl(px(S6))
            .pr(px(S4))
            .gap(px(S4))
            .items_center()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .text_color(t.tx1)
                    .child(plan.target.table.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(text_rem(TX_XS))
                    .text_color(if append { t.yel_text } else { t.tx3 })
                    .child(if append {
                        t!("tcopy.append").into_owned()
                    } else {
                        t!("tcopy.create").into_owned()
                    }),
            )
            .child(div().flex_1())
            .when(sql.is_some(), |d| {
                d.child(
                    btn::ghost("tcopy-sql")
                        .compact()
                        .label(if self.show_sql {
                            t!("tcopy.show_columns").to_string()
                        } else {
                            t!("tcopy.show_sql").to_string()
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_sql = !this.show_sql;
                            cx.notify();
                        })),
                )
            })
            .test_support();
        let mono = ui_mono(cx);
        if self.show_sql
            && let Some(sql) = sql
        {
            return pane
                .child(head)
                .child(
                    div()
                        .id("tcopy-sql-text")
                        .flex_1()
                        .min_h_0()
                        .overflow_scroll()
                        .px(px(S6))
                        .pb(px(S5))
                        .font_family(mono)
                        .text_size(text_rem(TX_MONO))
                        .child(crate::history::page::highlighted(sql.into(), t.dark))
                        .test_support(),
                )
                .into_any_element();
        }
        let notes = notes(&plan.warnings);
        let changes = |name: &str| {
            plan.warnings.iter().any(|w| {
                w.column.as_deref() == Some(name)
                    && w.kind != table_copy::WarningKind::OracleEmptyStringAsNull
            })
        };
        let ty = |text: String, color: Hsla| {
            div()
                .w(px(TYPE_W))
                .flex_none()
                .truncate()
                .font_family(mono.clone())
                .text_size(text_rem(TX_XS))
                .text_color(color)
                .child(text)
        };
        let columns = plan.columns.iter().enumerate().map(|(i, c)| {
            let warn = changes(&c.source_name) || changes(&c.target_name);
            h_flex()
                .id(("tcopy-col", i))
                .flex_none()
                .h(px(H_CONTROL))
                .items_center()
                .text_size(text_rem(TX_SM))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pr(px(S4))
                        .truncate()
                        .child(c.source_name.clone()),
                )
                .child(ty(c.source_type.clone(), t.tx3))
                .child(
                    div().w(px(ARROW_W)).flex_none().child(
                        Icon::new(IconName::ArrowRight)
                            .size(px(12.))
                            .text_color(t.tx4),
                    ),
                )
                .child(ty(
                    c.target_type.clone(),
                    if warn { t.yel_text } else { t.tx },
                ))
                .test_support()
        });
        let line = |left: AnyElement, text: String, color: Hsla| {
            h_flex()
                .flex_none()
                .items_start()
                .gap(px(S4))
                .text_size(text_rem(TX_SM))
                .child(div().w(px(104.)).flex_none().truncate().child(left))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(color)
                        .child(text),
                )
        };
        let left_out = not_copied(plan);
        let below = (!notes.is_empty() || left_out.is_some()).then(|| {
            v_flex()
                .id("tcopy-notes")
                .flex_none()
                .max_h(px(136.))
                .overflow_y_scroll()
                .mx(px(S6))
                .py(px(S5))
                .gap(px(S3))
                .border_t_1()
                .border_color(t.ln)
                .children(notes.into_iter().enumerate().map(|(i, (cols, text))| {
                    let all = cols.join(", ");
                    let short = match cols.as_slice() {
                        [] => String::new(),
                        [one] => one.clone(),
                        [first, rest @ ..] => format!("{first} +{}", rest.len()),
                    };
                    let left = div()
                        .id(("tcopy-note", i))
                        .truncate()
                        .text_color(t.yel_text)
                        .child(short)
                        .when(cols.len() > 1, |d| d.tooltip(crate::ui::tooltip::tip(all)));
                    line(left.into_any_element(), text, t.tx)
                }))
                .children(left_out.map(|text| {
                    let left = div()
                        .text_color(t.tx3)
                        .child(t!("tcopy.not_copied").to_string());
                    line(left.into_any_element(), text, t.tx3)
                }))
                .test_support()
        });
        pane.child(head)
            .child(
                v_flex()
                    .id("tcopy-columns")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(S6))
                    .children(columns),
            )
            .children(below)
            .into_any_element()
    }

    fn footer(&self, t: &Tokens) -> Stateful<Div> {
        h_flex()
            .id("tcopy-footer")
            .flex_none()
            .h(px(H_TAB + S2))
            .pl(px(S6))
            .pr(px(S4))
            .gap(px(S4))
            .items_center()
            .border_t_1()
            .border_color(t.ln)
    }

    fn setup_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let me = cx.entity().downgrade();
        let skip = self.skip_errors;
        let name = |skip: bool| {
            if skip {
                t!("tcopy.on_skip").to_string()
            } else {
                t!("tcopy.on_stop").to_string()
            }
        };
        let on_error = btn::ghost("tcopy-on-error")
            .label(name(skip))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for v in [false, true] {
                    let me = me.clone();
                    menu = menu.item(crate::ui::menu::new(name(v)).checked(v == skip).on_click(
                        move |_, _, cx| {
                            let _ = me.update(cx, |m, cx| {
                                m.skip_errors = v;
                                cx.notify();
                            });
                        },
                    ));
                }
                menu
            });
        let locked = self.target_locked(cx);
        let ready = self.ready().is_some();
        let go = if locked {
            btn::danger("tcopy-go")
                .icon(crate::shell::icons::icon("lock"))
                .label(t!("tcopy.unlock_go").to_string())
        } else {
            btn::primary("tcopy-go").label(match self.picked.len() {
                0 | 1 => t!("tcopy.go").to_string(),
                n => t!("tcopy.go_n", n = n.to_string()).to_string(),
            })
        };
        self.footer(&t)
            .child(note(t!("tcopy.on_error").to_string(), &t).flex_none())
            .child(on_error)
            .child(div().flex_1())
            .child(
                btn::ghost("tcopy-cancel")
                    .label(t!("common.cancel").to_string())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .child(
                go.disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| this.request(window, cx))),
            )
            .test_support()
    }

    /// One table of the run: a mark, its name and its rows.
    fn run_row(
        &self,
        i: usize,
        mark: AnyElement,
        rows: String,
        of: Option<u64>,
        dim: bool,
        t: &Tokens,
    ) -> AnyElement {
        let name = self.run[i].plan.target.table.clone();
        h_flex()
            .id(("tcopy-run", i))
            .flex_none()
            .h(px(H_ROW))
            .items_center()
            .when(dim, |d| d.text_color(t.tx3))
            .child(div().w(px(MARK_W)).flex_none().child(mark))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(S2))
                    .child(rows)
                    .when_some(of, |d, n| {
                        d.child(div().text_color(t.tx3).child(format!("/ ~{}", grouped(n))))
                    }),
            )
            .test_support()
            .into_any_element()
    }

    fn progress(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let at = self.live.at.min(self.run.len().saturating_sub(1));
        let now = self.live.counts.get(at).cloned().unwrap_or_default();
        let part = self
            .run
            .get(at)
            .and_then(|r| r.rows)
            .filter(|n| *n > 0)
            // An estimate: never shown as complete before it is.
            .map(|n| (now.rows_read as f32 / n as f32).min(0.99));
        let rows: Vec<AnyElement> = (0..self.run.len())
            .map(|i| {
                let done = self.live.counts.get(i).map_or(0, |c| c.rows_written);
                let est = self.run[i].rows;
                if i < at {
                    let mark = crate::shell::icons::icon("check")
                        .size(px(14.))
                        .text_color(t.grn_text);
                    self.run_row(i, mark.into_any_element(), grouped(done), None, false, &t)
                } else if i == at {
                    let mark = crate::ui::spinner::spinner(t.tx3);
                    self.run_row(i, mark, grouped(done), est, false, &t)
                } else {
                    let mark = div().into_any_element();
                    let rows = est.map(|n| format!("~{}", grouped(n))).unwrap_or_default();
                    self.run_row(i, mark, rows, None, true, &t)
                }
            })
            .collect();
        v_flex()
            .id("tcopy-progress")
            .px(px(S6))
            .py(px(S5))
            .child(
                h_flex()
                    .h(px(H_CONTROL))
                    .items_center()
                    .justify_between()
                    .text_size(text_rem(TX_SM))
                    .text_color(t.tx3)
                    .child(
                        t!(
                            "tcopy.nth",
                            i = (at + 1).to_string(),
                            n = self.run.len().to_string()
                        )
                        .to_string(),
                    )
                    .child(
                        t!("tcopy.rate", n = grouped(now.rows_per_sec.max(0.) as u64)).to_string(),
                    ),
            )
            .children(part.map(|v| {
                div()
                    .id("tcopy-bar")
                    .flex_none()
                    .h(px(6.))
                    .w_full()
                    .mb(px(S4))
                    .rounded(px(pill(6.)))
                    .bg(t.on)
                    .child(
                        div()
                            .h_full()
                            .w(relative(v))
                            .rounded(px(pill(6.)))
                            .bg(t.acc),
                    )
                    .test_support()
            }))
            .child(
                v_flex()
                    .id("tcopy-run-list")
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .test_support()
    }

    fn running_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        self.footer(&t)
            .child(
                note(t!("tcopy.stop_note").to_string(), &t)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child(
                btn::ghost("tcopy-stop")
                    .label(t!("tcopy.stop").to_string())
                    .loading(self.stopping)
                    .disabled(self.stopping)
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
            )
            .child(
                btn::secondary("tcopy-background")
                    .label(t!("tcopy.background").to_string())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .test_support()
    }

    pub(super) fn result_title(&self) -> String {
        match &self.report {
            Some(r) if r.cancelled => t!("tcopy.done_stopped"),
            Some(r) if r.ok() && r.total_skipped == 0 => t!("tcopy.done_ok"),
            Some(r) if r.ok() => t!("tcopy.done_skipped", n = grouped(r.total_skipped)),
            _ => t!("tcopy.done_failed"),
        }
        .into_owned()
    }

    /// What went wrong, as text to paste somewhere.
    fn report_text(&self) -> String {
        let mut out = format!("{}\n{}\n", self.result_title(), self.route_text());
        out.push_str(self.err.as_deref().unwrap_or_default());
        for r in self.report.iter().flat_map(|r| &r.tables) {
            out.push_str(&format!(
                "\n{}: {} / {}\n",
                r.target.table,
                grouped(r.rows_committed),
                grouped(r.rows_read)
            ));
            if let Some(f) = &r.fatal {
                out.push_str(&format!("{f}\n"));
            }
            for e in &r.errors {
                out.push_str(&format!("{}: {}\n", e.line, e.message));
            }
        }
        out
    }

    fn result(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let mut list = v_flex()
            .id("tcopy-result")
            .px(px(S6))
            .py(px(S5))
            .max_h(px(400.))
            .overflow_y_scroll();
        if let Some(e) = &self.err {
            list = list.child(
                div()
                    .whitespace_normal()
                    .text_color(t.red_text)
                    .child(e.clone()),
            );
        }
        let reports = self.report.as_ref().map_or(&[][..], |r| &r.tables);
        for i in 0..self.run.len() {
            let Some(r) = reports.get(i) else {
                let mark = div().into_any_element();
                list = list.child(self.run_row(
                    i,
                    mark,
                    t!("tcopy.not_started").into_owned(),
                    None,
                    true,
                    &t,
                ));
                continue;
            };
            let ok = r.ok() && r.rows_skipped == 0;
            let (icon, color) = if ok {
                ("check", t.grn_text)
            } else if r.ok() || r.cancelled {
                ("warn", t.yel_text)
            } else {
                ("warn", t.red_text)
            };
            let mark = crate::shell::icons::icon(icon)
                .size(px(14.))
                .text_color(color);
            list = list.child(self.run_row(
                i,
                mark.into_any_element(),
                grouped(r.rows_committed),
                None,
                false,
                &t,
            ));
            let mut lines: Vec<(String, Hsla)> = Vec::new();
            if let Some(f) = &r.fatal {
                lines.push((f.clone(), t.tx));
            }
            if r.rows_skipped > 0 {
                lines.push((
                    t!("tcopy.skipped", n = grouped(r.rows_skipped)).into_owned(),
                    t.tx,
                ));
                for e in r.errors.iter().take(3) {
                    lines.push((
                        t!(
                            "tcopy.row_error",
                            n = grouped(e.line),
                            msg = e.message.clone()
                        )
                        .into_owned(),
                        t.tx3,
                    ));
                }
            }
            if !r.ok() && r.rows_committed > 0 {
                lines.push((
                    t!("tcopy.left_there", n = grouped(r.rows_committed)).into_owned(),
                    t.tx3,
                ));
            } else if !r.ok() && r.table_created {
                lines.push((t!("tcopy.empty_left").into_owned(), t.tx3));
            }
            if !lines.is_empty() {
                list = list.child(
                    v_flex()
                        .flex_none()
                        .pl(px(MARK_W))
                        .pb(px(S4))
                        .gap(px(S2))
                        .text_size(text_rem(TX_SM))
                        .children(lines.into_iter().map(|(text, color)| {
                            div().whitespace_normal().text_color(color).child(text)
                        })),
                );
            }
        }
        list.test_support()
    }

    fn done_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::theme::tokens(cx);
        let clean = self
            .report
            .as_ref()
            .is_some_and(|r| r.ok() && r.total_skipped == 0);
        let wrote = self.report.as_ref().is_some_and(|r| r.total_committed > 0);
        self.footer(&t)
            .when(!clean, |d| {
                d.child(
                    btn::ghost("tcopy-report")
                        .icon(crate::shell::icons::icon("copy"))
                        .label(t!("tcopy.copy_report").to_string())
                        .ml(px(-S4))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(this.report_text()));
                            crate::shell::toast::show(t!("tcopy.report_copied").to_string(), cx);
                        })),
                )
            })
            .child(div().flex_1())
            .child(
                btn::ghost("tcopy-done")
                    .label(t!("tcopy.close").to_string())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .when(wrote, |d| {
                d.child(
                    btn::primary("tcopy-open")
                        .label(t!("tcopy.open_target").to_string())
                        .on_click(cx.listener(|this, _, window, cx| this.open_target(window, cx))),
                )
            })
            .test_support()
    }
}
