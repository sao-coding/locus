//! Card header and footer of a diagram tab (Strata v3 `erHeader` / `erFoot`).
//!
//! Header, left to right: breadcrumb (connection, schema, title, scope) | scope
//! (depth, whole schema, hidden tables) | zoom (− % + fit) | layout and view
//! (auto arrange, reload, JOIN path, View menu, minimap) | export | right panel.
//! Every control is 28 px high; groups are split by a hairline. Below
//! `HEAD_COMPACT_W` the labelled tools keep only their icon (the tooltip
//! carries the label); below `HEAD_NARROW_W` the breadcrumb keeps only the
//! engine badge and the title (the title's tooltip has the full path). Below
//! `HEAD_FOLD_W` the layout, view and export tools go into a "..." menu, and below
//! `HEAD_TINY_W` so do zoom in and out, so nothing sticks out of a narrow card.
//!
//! Footer: connection state, version, counts and a hint.
use crate::shell::scale::*;
use crate::shell::*;
use crate::ui::menu::Tick;
use er_diagram::{Density, Depth, EdgeStyle};

/// Below this header width the labelled tools show their icon only.
const HEAD_COMPACT_W: f32 = 1080.0;
/// Below this header width the breadcrumb drops the connection name, schema
/// and scope text.
const HEAD_NARROW_W: f32 = 860.0;
/// Below this one the layout, view and export tools are behind "...".
const HEAD_FOLD_W: f32 = 700.0;
/// Below this one only fitting stays of the zoom tools.
const HEAD_TINY_W: f32 = 540.0;

#[derive(Clone, Copy, PartialEq)]
struct Bucket {
    compact: bool,
    narrow: bool,
    fold: bool,
    tiny: bool,
}

/// Which side of each breakpoint a header width is on.
fn head_bucket(w: f32) -> Bucket {
    Bucket {
        compact: w < HEAD_COMPACT_W,
        narrow: w < HEAD_NARROW_W,
        fold: w < HEAD_FOLD_W,
        tiny: w < HEAD_TINY_W,
    }
}

/// A ghost 28 px toolbar button: icon and label, or the icon alone (label in
/// the tooltip) when `compact`.
fn tool_button(id: &'static str, icon: &'static str, label: String, compact: bool) -> btn::Btn {
    if compact {
        btn::icon(id, crate::shell::icons::icon(icon)).tooltip(label)
    } else {
        btn::ghost(id)
            .icon(crate::shell::icons::icon(icon))
            .label(label.clone())
            .tooltip(label)
    }
}

/// A run of tools that belong together.
fn group() -> Div {
    h_flex().flex_none().gap(px(S2)).items_center()
}

impl Locus {
    pub(crate) fn render_diagram_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let tab = self.active_tab(cx);
        let conn = self.active_conn(cx).cloned();
        let bucket = head_bucket(self.card_head_w.get());
        let crumb = self.diagram_crumb(&tab, conn.as_ref(), bucket.narrow, cx);
        let tools = self.diagram_tools(&tab, bucket, cx);
        let prod = conn
            .as_ref()
            .is_some_and(|c| c.env == locus_core::connection::store::Env::Prod);
        let probe = self.card_head_w.clone();
        let me_id = cx.entity_id();
        crate::shell::header::header_bar()
            .border_color(if prod { t.red } else { t.ln })
            .child(
                // Width probe: re-render only when a breakpoint is crossed.
                canvas(
                    move |bounds, window, cx| {
                        let w = f32::from(bounds.size.width);
                        let old = probe.replace(w);
                        if head_bucket(old) != head_bucket(w) {
                            // A notify while drawing is lost.
                            window.defer(cx, move |_, cx| cx.notify(me_id));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(self.sidebar_toggle(cx))
            .child(crumb)
            .child(tools)
            .test_support()
            .into_any_element()
    }

    /// Breadcrumb: connection, schema, then the diagram's title and scope.
    /// Everything truncates instead of overlapping; the scope text gives way
    /// first, the title last (its tooltip carries the full path). When
    /// `narrow`, only the engine badge and the title are shown.
    fn diagram_crumb(
        &self,
        tab: &Entity<QueryTab>,
        conn: Option<&SavedConnection>,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let tr = tab.read(cx);
        let col = self.space().accent(cx);
        let chevron = || {
            crate::shell::icons::icon("chevron-right")
                .size(px(10.))
                .flex_none()
                .text_color(t.tx5)
        };
        let schema = tr.diagram.as_ref().map(|d| d.1.clone()).unwrap_or_default();
        let title = tr.display_title(cx);
        let scope = tr.diagram_scope_text(cx);
        let mut crumb = h_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap(px(S3))
            .h(px(H_CONTROL))
            .items_center();
        let full_path = match conn {
            Some(c) => format!("{} › {schema} › {title} · {scope}", c.name),
            None => format!("{schema} › {title} · {scope}"),
        };
        if let Some(c) = conn {
            crumb = crumb.child(self.conn_badge(c, cx));
            if !narrow {
                crumb = crumb
                    .child(
                        bar_text(c.name.clone(), TX_BASE, cx)
                            .min_w(px(40.))
                            .flex_shrink(2.)
                            .truncate()
                            .text_color(t.tx3),
                    )
                    .child(chevron());
            }
        }
        if !narrow {
            crumb = crumb
                .child(
                    bar_text(schema, TX_BASE, cx)
                        .min_w(px(32.))
                        .flex_shrink(2.)
                        .truncate()
                        .text_color(t.tx3),
                )
                .child(chevron());
        }
        // A page window has the name in its title bar.
        if self.page_window {
            return crumb.when(!narrow, |c| {
                c.child(
                    bar_text(scope, TX_SM, cx)
                        .min_w_0()
                        .truncate()
                        .text_color(t.tx3),
                )
            });
        }
        crumb
            .child(
                h_flex()
                    .id("er-crumb-title")
                    .min_w(px(64.))
                    .flex_shrink(1.)
                    .overflow_hidden()
                    .gap(px(S3))
                    .items_center()
                    .tooltip(tip(full_path))
                    .child(
                        kind_icon(tab_kind(tr))
                            .size(px(14.))
                            .flex_none()
                            .text_color(col),
                    )
                    .child(
                        bar_text(title, TX_MD, cx)
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.tx1),
                    )
                    .test_support(),
            )
            .when(!narrow, |c| {
                c.child(
                    bar_text(scope, TX_SM, cx)
                        .min_w_0()
                        .flex_shrink(10.)
                        .truncate()
                        .text_color(t.tx3),
                )
            })
    }

    /// The tool groups, split by hairlines, and the right-panel toggle.
    fn diagram_tools(
        &self,
        tab: &Entity<QueryTab>,
        bucket: Bucket,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Bucket {
            compact,
            fold,
            tiny,
            ..
        } = bucket;
        let t = crate::shell::theme::tokens(cx);
        let sep = || div().flex_none().w(px(1.)).h(px(16.)).bg(t.on);
        let mut tools = h_flex()
            .id("er-tools")
            .flex_none()
            .gap(px(S3))
            .items_center();
        if let Some(scope) = self.diagram_scope_group(tab, compact, cx) {
            tools = tools.child(scope).child(sep());
        }
        tools = tools
            .child(self.diagram_zoom_group(tab, tiny, cx))
            .child(sep())
            .when(!fold, |h| {
                h.child(self.diagram_view_group(tab, compact, cx))
                    .child(sep())
                    .child(self.diagram_export_button(tab, compact, cx))
            })
            .when(fold, |h| h.child(self.diagram_more_button(tab, tiny)))
            .child(sep())
            .when_some(self.window_button(tab, cx), |h, b| h.child(b).child(sep()))
            .when(!self.page_window, |h| {
                h.child(
                    btn::icon("panel-toggle", crate::shell::icons::icon("panel-right"))
                        .selected(self.right_panel.is_some())
                        .tooltip(crate::shell::keymap::with_key(
                            t!("shell.right_panel"),
                            crate::shell::Shortcut::ToggleSchema,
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
            });
        tools.test_support().into_any_element()
    }

    /// Export: Mermaid, DDL where the driver can, PNG / SVG of the diagram
    /// (of the selected tables when some are).
    fn diagram_export_button(
        &self,
        tab: &Entity<QueryTab>,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (supports_ddl, loaded) = {
            let tr = tab.read(cx);
            (tr.diagram_supports_ddl(), tr.dgm.view.is_some())
        };
        let weak = tab.downgrade();
        tool_button(
            "er-export",
            "download",
            t!("erv3.export").to_string(),
            compact,
        )
        .disabled(!loaded)
        .dropdown_menu(move |menu, _, _| export_items(menu, &weak, supports_ddl))
    }

    /// What a narrow header has no room for: arrange, reload, JOIN path, the view's
    /// choices, export and (when `tiny`) zoom in and out.
    fn diagram_more_button(&self, tab: &Entity<QueryTab>, tiny: bool) -> impl IntoElement + use<> {
        let weak = tab.downgrade();
        btn::icon("er-more", crate::shell::icons::icon("more"))
            .tooltip(t!("tools.more").into_owned())
            .dropdown_menu(move |mut menu, _, cx| {
                let Some(tab) = weak.upgrade() else {
                    return menu;
                };
                let view = ViewState::read(&tab, cx);
                let supports_ddl = tab.read(cx).diagram_supports_ddl();
                let act = |menu: PopupMenu,
                           label: String,
                           f: fn(&mut QueryTab, &mut Context<QueryTab>)| {
                    let weak = weak.clone();
                    menu.item(crate::ui::menu::new(label).on_click(move |_, _, cx| {
                        let _ = weak.update(cx, f);
                    }))
                };
                if tiny {
                    menu = act(menu, t!("erv3.zoom_in").into_owned(), |t, cx| {
                        t.diagram_zoom(1, cx)
                    });
                    menu = act(menu, t!("erv3.zoom_out").into_owned(), |t, cx| {
                        t.diagram_zoom(-1, cx)
                    });
                    menu = menu.separator();
                }
                menu = act(menu, t!("erv3.arrange").into_owned(), |t, cx| {
                    t.diagram_auto_arrange(cx)
                });
                menu = act(menu, t!("erv3.reload_tip").into_owned(), |t, cx| {
                    t.reload_diagram(cx)
                });
                if let Some(view) = view {
                    menu = act(menu, t!("erv3.join_path_tip").into_owned(), |t, cx| {
                        t.diagram_join_path(cx)
                    });
                    let w = weak.clone();
                    menu = menu.item(
                        crate::ui::menu::new(t!("erv3.minimap").into_owned())
                            .tick(view.minimap)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |t, cx| t.diagram_toggle_minimap(cx));
                            }),
                    );
                    menu = view_items(menu.separator(), &weak, view);
                }
                export_items(menu.separator(), &weak, supports_ddl)
            })
    }

    /// Depth menu (centred diagrams only), "show whole schema" and "show
    /// hidden"; `None` when none of them applies.
    fn diagram_scope_group(
        &self,
        tab: &Entity<QueryTab>,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let tr = tab.read(cx);
        let depth = tr.diagram_depth(cx);
        let whole = matches!(tr.diagram_scope(cx), er_diagram::Scope::All);
        let has_hidden = tr.diagram_has_hidden(cx);
        if depth.is_none() && whole && !has_hidden {
            return None;
        }
        let mut g = group();
        // Depth (centred diagrams only): the current value stays visible.
        if let Some(d) = depth {
            let weak = tab.downgrade();
            g = g.child(
                btn::ghost("er-depth")
                    .label(depth_label(d))
                    .dropdown_caret(true)
                    .tooltip(t!("erv3.depth_hint").to_string())
                    .dropdown_menu(move |mut menu, _, _| {
                        for opt in [Depth::Hops(1), Depth::Hops(2), Depth::All] {
                            let weak = weak.clone();
                            menu = menu.item(
                                crate::ui::menu::new(depth_label(opt))
                                    .tick(d == opt)
                                    .on_click(move |_, _, cx| {
                                        let _ =
                                            weak.update(cx, |t, cx| t.diagram_set_depth(opt, cx));
                                    }),
                            );
                        }
                        menu
                    }),
            );
        }
        if !whole {
            let tab = tab.clone();
            g = g.child(
                tool_button(
                    "er-whole",
                    "schema",
                    t!("erv3.show_whole").to_string(),
                    compact,
                )
                .on_click(move |_, _, cx| tab.update(cx, |t, cx| t.diagram_show_whole(cx))),
            );
        }
        if has_hidden {
            let tab = tab.clone();
            g = g.child(
                tool_button(
                    "er-unhide",
                    "eye",
                    t!("erv3.show_hidden").to_string(),
                    compact,
                )
                .on_click(move |_, _, cx| tab.update(cx, |t, cx| t.diagram_show_hidden(cx))),
            );
        }
        Some(g)
    }

    /// Zoom: − 100 % + and fit, bound to the view's zoom.
    fn diagram_zoom_group(
        &self,
        tab: &Entity<QueryTab>,
        tiny: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let zoom = tab.read(cx).diagram_zoom_pct(cx);
        let (t_out, t_in, t_fit) = (tab.clone(), tab.clone(), tab.clone());
        let fit = btn::icon("er-fit", crate::shell::icons::icon("maximize"))
            .tooltip(t!("t2.diagram_fit_tip").into_owned())
            .on_click(move |_, _, cx| t_fit.update(cx, |t, cx| t.diagram_fit(cx)));
        if tiny {
            return group().child(fit);
        }
        group()
            .child(
                btn::icon("er-zoom-out", crate::shell::icons::icon("minus"))
                    .tooltip(t!("erv3.zoom_out").into_owned())
                    .on_click(move |_, _, cx| t_out.update(cx, |t, cx| t.diagram_zoom(-1, cx))),
            )
            .child(
                h_flex()
                    .flex_none()
                    .w(px(44.))
                    .h(px(H_CONTROL))
                    .items_center()
                    .justify_center()
                    .text_color(t.tx2)
                    .child(bar_mono(
                        zoom.map(|z| format!("{z}%")).unwrap_or_else(|| "—".into()),
                        TX_XS,
                        cx,
                    )),
            )
            .child(
                btn::icon("er-zoom-in", crate::shell::icons::icon("plus"))
                    .tooltip(t!("erv3.zoom_in").into_owned())
                    .on_click(move |_, _, cx| t_in.update(cx, |t, cx| t.diagram_zoom(1, cx))),
            )
            .child(fit)
    }

    /// Auto arrange, reload, JOIN path, the View menu (card detail, line
    /// style, inferred relations, colour groups) and the minimap.
    fn diagram_view_group(
        &self,
        tab: &Entity<QueryTab>,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let (t_auto, t_reload) = (tab.clone(), tab.clone());
        let mut g = group()
            .child(
                btn::icon("er-arrange", crate::shell::icons::icon("workflow"))
                    .tooltip(t!("erv3.arrange").into_owned())
                    .on_click(move |_, _, cx| {
                        t_auto.update(cx, |t, cx| t.diagram_auto_arrange(cx))
                    }),
            )
            .child(
                btn::icon("er-reload", crate::shell::icons::icon("refresh"))
                    .tooltip(t!("erv3.reload_tip").into_owned())
                    .on_click(move |_, _, cx| t_reload.update(cx, |t, cx| t.reload_diagram(cx))),
            );
        let Some(view) = ViewState::read(tab, cx) else {
            return g;
        };
        let weak = tab.downgrade();
        let t_mm = tab.clone();
        let t_join = tab.clone();
        g = g
            .child(
                btn::icon("er-join-path", crate::shell::icons::icon("link"))
                    .tooltip(t!("erv3.join_path_tip").into_owned())
                    .on_click(move |_, _, cx| t_join.update(cx, |t, cx| t.diagram_join_path(cx))),
            )
            .child(
                tool_button("er-view", "layers", t!("erv3.view").to_string(), compact)
                    .dropdown_menu(move |menu, _, _| view_items(menu, &weak, view)),
            )
            .child(
                btn::icon("er-minimap", crate::shell::icons::icon("map"))
                    .selected(view.minimap)
                    .tooltip(t!("erv3.minimap").into_owned())
                    .on_click(move |_, _, cx| {
                        t_mm.update(cx, |t, cx| t.diagram_toggle_minimap(cx))
                    }),
            );
        g
    }

    /// Status bar of a diagram tab: state, version | tables and keys, hint | Space.
    pub(crate) fn render_diagram_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let tab = self.active_tab(cx);
        let tr = tab.read(cx);
        let conn = self.active_conn(cx).cloned();
        let s = self.space();
        let left = match &conn {
            Some(c) => {
                let (st, label) = self.conn_state(&c.id, cx);
                h_flex()
                    .gap(px(S6))
                    .items_center()
                    .child(
                        h_flex()
                            .gap(px(S3))
                            .items_center()
                            .text_color(t.tx2)
                            .child(
                                div()
                                    .size(px(7.))
                                    .rounded_full()
                                    .bg(crate::shell::theme::state_color(st, cx)),
                            )
                            .child(label),
                    )
                    .children(self.conn_version(&c.id))
            }
            None => h_flex().child("—"),
        };
        let counts = match tr.diagram_counts(cx) {
            Some((n, fk)) => t!("erv3.counts", n = n.to_string(), fk = fk.to_string()).into_owned(),
            None => String::new(),
        };
        h_flex()
            .id("status-bar")
            .flex_none()
            .h(px(H_BAR))
            .rounded_b(px(inner(R_SURFACE, 1.)))
            .px(px(S5))
            .gap(px(S6))
            .items_center()
            .border_t_1()
            .border_color(t.ln)
            .bg(t.foot)
            .text_size(text_rem(TX_XS))
            .text_color(t.tx3)
            .whitespace_nowrap()
            .overflow_hidden()
            .child(left)
            .child(div().flex_1())
            .child(counts)
            .children(
                tr.diagram_insights(cx)
                    .map(|i| i.2)
                    .filter(|n| *n > 0)
                    .map(|n| {
                        div()
                            .flex_none()
                            .text_color(t.yel_text)
                            .child(t!("erv3.fk_no_index_n", n = n.to_string()).into_owned())
                    }),
            )
            .child(
                div().min_w_0().truncate().text_color(t.tx4).child(
                    t!(
                        "erv3.hint",
                        find = crate::shell::keymap::key_note(crate::shell::Shortcut::Find, cx)
                    )
                    .into_owned(),
                ),
            )
            // A page window shows no Space.
            .children((!self.page_window).then(|| {
                h_flex()
                    .gap(px(S3))
                    .items_center()
                    .child(div().size(px(6.)).rounded_full().bg(s.accent(cx)))
                    .child(s.name.clone())
            }))
            .into_any_element()
    }
}

/// What the diagram shows now, for the View menu.
#[derive(Clone, Copy)]
struct ViewState {
    density: Density,
    style: EdgeStyle,
    inferred: bool,
    groups: bool,
    minimap: bool,
}

impl ViewState {
    /// None until the diagram is loaded.
    fn read(tab: &Entity<QueryTab>, cx: &App) -> Option<Self> {
        let tr = tab.read(cx);
        let density = tr.diagram_density(cx)?;
        let (inferred, groups, _) = tr.diagram_insights(cx).unwrap_or_default();
        Some(Self {
            density,
            style: tr.diagram_edge_style(cx).unwrap_or_default(),
            inferred,
            groups,
            minimap: tr.diagram_minimap(cx),
        })
    }
}

/// Card detail, line style, inferred relations and colour groups.
fn view_items(mut menu: PopupMenu, weak: &WeakEntity<QueryTab>, view: ViewState) -> PopupMenu {
    menu = menu.item(crate::ui::menu::head(t!("erv3.density").to_string()));
    for opt in [Density::Full, Density::Keys, Density::Header] {
        let weak = weak.clone();
        menu = menu.item(
            crate::ui::menu::new(density_label(opt))
                .tick(view.density == opt)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |t, cx| t.diagram_set_density(opt, cx));
                }),
        );
    }
    menu = menu
        .separator()
        .item(crate::ui::menu::head(t!("erv3.edge_style").to_string()));
    for opt in [EdgeStyle::Smooth, EdgeStyle::Bezier] {
        let weak = weak.clone();
        menu = menu.item(
            crate::ui::menu::new(edge_label(opt))
                .tick(view.style == opt)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |t, cx| t.diagram_set_edge_style(opt, cx));
                }),
        );
    }
    let (w1, w2) = (weak.clone(), weak.clone());
    menu.separator()
        .item(
            crate::ui::menu::new(t!("erv3.show_inferred").to_string())
                .tick(view.inferred)
                .on_click(move |_, _, cx| {
                    let _ = w1.update(cx, |t, cx| t.diagram_toggle_inferred(cx));
                }),
        )
        .item(
            crate::ui::menu::new(t!("erv3.color_groups").to_string())
                .tick(view.groups)
                .on_click(move |_, _, cx| {
                    let _ = w2.update(cx, |t, cx| t.diagram_toggle_groups(cx));
                }),
        )
}

/// Mermaid, DDL where the driver can, PNG and SVG.
fn export_items(mut menu: PopupMenu, weak: &WeakEntity<QueryTab>, supports_ddl: bool) -> PopupMenu {
    let w1 = weak.clone();
    menu = menu.item(
        crate::ui::menu::new(t!("erv3.copy_mermaid").to_string()).on_click(move |_, window, cx| {
            let _ = w1.update(cx, |t, cx| t.copy_mermaid(window, cx));
        }),
    );
    if supports_ddl {
        let w2 = weak.clone();
        menu = menu.item(
            crate::ui::menu::new(t!("erv3.copy_ddl").to_string()).on_click(move |_, window, cx| {
                let _ = w2.update(cx, |t, cx| t.copy_ddl(window, cx));
            }),
        );
    }
    let (w3, w4) = (weak.clone(), weak.clone());
    menu.separator()
        .item(
            crate::ui::menu::new(t!("erv3.save_png").to_string()).on_click(move |_, window, cx| {
                let _ = w3.update(cx, |t, cx| t.export_diagram_image(true, window, cx));
            }),
        )
        .item(
            crate::ui::menu::new(t!("erv3.save_svg").to_string()).on_click(move |_, window, cx| {
                let _ = w4.update(cx, |t, cx| t.export_diagram_image(false, window, cx));
            }),
        )
}

fn depth_label(d: Depth) -> String {
    match d {
        Depth::Hops(1) => t!("erv3.depth_1").into_owned(),
        Depth::Hops(n) => t!("erv3.depth_n", n = n.to_string()).into_owned(),
        Depth::All => t!("erv3.depth_all").into_owned(),
    }
}

fn density_label(d: Density) -> String {
    match d {
        Density::Full => t!("erv3.density_full").into_owned(),
        Density::Keys => t!("erv3.density_keys").into_owned(),
        Density::Header => t!("erv3.density_header").into_owned(),
    }
}

fn edge_label(s: EdgeStyle) -> String {
    match s {
        EdgeStyle::Smooth => t!("erv3.edge_smooth").into_owned(),
        EdgeStyle::Bezier => t!("erv3.edge_curved").into_owned(),
    }
}
