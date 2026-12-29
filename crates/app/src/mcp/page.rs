//! Settings › MCP: on/off, status, port, URL, token, ready-to-copy client
//! snippets and the per-connection access summary.
use super::{Mcp, Status};
use crate::settings::page::{Cat, Row, Section, SettingsPage, SettingsPageEvent, Show};
use crate::shell::scale::*;
use crate::shell::*;
use crate::ui::input;
use locus_core::connection::store::McpAccess;

/// Monospace chip used for the URL, the token and the snippets.
fn mono_chip(text: String, cx: &App) -> Div {
    let t = crate::shell::theme::tokens(cx);
    // Same height as the buttons beside it (`H_CONTROL` = 28 px).
    div()
        .h(px(H_CONTROL))
        .flex()
        .items_center()
        .px(px(S4))
        .rounded(px(R_CONTROL))
        .bg(t.hv)
        .font_family(crate::shell::theme::ui_mono(cx))
        .text_size(text_rem(TX_MONO))
        .text_color(t.tx2)
        .child(text)
}

fn copy_button(id: &'static str, text: String, enabled: bool) -> btn::Btn {
    btn::secondary(id)
        .label(t!("mcp.copy").into_owned())
        .disabled(!enabled)
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            crate::shell::toast::show(t!("mcp.copied").into_owned(), cx);
        })
}

pub(crate) fn access_label(a: McpAccess) -> String {
    match a {
        McpAccess::Off => t!("mcp.access_off"),
        McpAccess::ReadOnly => t!("mcp.access_ro"),
        McpAccess::ReadWrite => t!("mcp.access_rw"),
    }
    .into_owned()
}

impl SettingsPage {
    /// Settings › MCP: the server, how to set up a client, and what each connection allows.
    pub(crate) fn mcp_sections(&self, show: Show, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(m) = super::entity(cx) else {
            return Vec::new();
        };
        let t = crate::shell::theme::tokens(cx);
        let (status, token, conns) = {
            let m = m.read(cx);
            (m.status.clone(), m.token.clone(), m.conns())
        };
        let port = Mcp::port(cx);
        let url = Mcp::url_for(port);
        let have_token = !token.is_empty();
        let cat = t!("sp.cat_mcp").into_owned();
        let on = crate::settings::get(cx).mcp_enabled;
        // The rest is of no use with the server off; the search still finds it.
        let off = (!on).then(|| t!("set.needs", name = t!("mcp.enable")).into_owned());
        let used = on || show != Show::Page;
        let mut server = Section::new(t!("set.s_server"));
        let mut clients = Section::new(t!("set.s_clients"));
        let mut rows = self.setting_rows(Cat::Mcp, show, cx);

        // Status line.
        let l = t!("mcp.status").into_owned();
        if show.has(&format!("{l} {cat}")) {
            let (dot, text, color) = match &status {
                Status::Listening(u) => (
                    t.grn,
                    t!("mcp.listening", url = u.clone()).into_owned(),
                    t.tx2,
                ),
                Status::Off => (t.idle, t!("mcp.off").into_owned(), t.tx3),
                Status::Failed(e) => (
                    t.red,
                    t!("mcp.failed", msg = e.clone()).into_owned(),
                    t.red_text,
                ),
            };
            let ctl = h_flex()
                .gap(px(S3))
                .items_center()
                .child(div().size(px(7.)).rounded_full().bg(dot))
                .child(div().text_color(color).child(text))
                .into_any_element();
            rows.push(self.draw(Row::new("mcp-status", l).control(ctl), cx));
        }

        // URL.
        let l = t!("mcp.url").into_owned();
        if used && show.has(&format!("{l} {url} {cat}")) {
            let ctl = h_flex()
                .gap(px(S3))
                .items_center()
                .child(mono_chip(url.clone(), cx))
                .child(copy_button("mcp-copy-url", url.clone(), true))
                .into_any_element();
            let row = Row::new("mcp-url", l)
                .child(show == Show::Page)
                .why(off.clone())
                .control(ctl);
            rows.push(self.draw(row, cx));
        }

        // Token.
        let (l, d) = (
            t!("mcp.token").into_owned(),
            t!("mcp.token_note", store = crate::connections::store_name()).into_owned(),
        );
        if used && show.has(&format!("{l} {d} {cat}")) {
            let shown = if have_token {
                super::mask(&token)
            } else {
                t!("mcp.token_none").into_owned()
            };
            let me = super::entity(cx);
            let ctl = h_flex()
                .gap(px(S3))
                .items_center()
                .child(mono_chip(shown, cx))
                .child(copy_button("mcp-copy-token", token.clone(), have_token))
                .child(
                    btn::secondary("mcp-regen")
                        .label(t!("mcp.regenerate").into_owned())
                        .disabled(!have_token)
                        .on_click(move |_, _, cx| {
                            if let Some(m) = &me {
                                m.update(cx, |m, cx| m.regenerate_token(cx));
                            }
                        }),
                )
                .into_any_element();
            let row = Row::new("mcp-token", l)
                .desc(d)
                .child(show == Show::Page)
                .why(off.clone())
                .control(ctl);
            rows.push(self.draw(row, cx));
        }

        // Snippets: shown with the masked token, copied with the real one.
        let tok_or = |real: bool| {
            if !have_token {
                "<token>".to_string()
            } else if real {
                token.clone()
            } else {
                super::mask(&token)
            }
        };
        for (i, (label, shown, copied)) in [
            (
                t!("mcp.snippet_claude").into_owned(),
                super::claude_command(&url, &tok_or(false)),
                super::claude_command(&url, &tok_or(true)),
            ),
            (
                t!("mcp.snippet_json").into_owned(),
                super::client_json(&url, &tok_or(false)),
                super::client_json(&url, &tok_or(true)),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if !(used && show.has(&format!("{label} {cat}"))) {
                continue;
            }
            let id: &'static str = if i == 0 {
                "mcp-copy-claude"
            } else {
                "mcp-copy-json"
            };
            let code = div()
                .w_full()
                .px(px(S5))
                .py(px(S4))
                .rounded(px(R_SURFACE))
                .border_1()
                .border_color(t.ln)
                .bg(t.hv)
                .font_family(crate::shell::theme::ui_mono(cx))
                .text_size(text_rem(TX_MONO))
                .text_color(t.tx2)
                .whitespace_normal()
                .children(shown.lines().map(|l| {
                    div().child(if l.is_empty() {
                        " ".to_string()
                    } else {
                        l.to_string()
                    })
                }));
            let row = Row::new(format!("mcp-snip-{i}"), label)
                .why(off.clone())
                .control(copy_button(id, copied, have_token))
                .below(code);
            clients.rows.push(self.draw(row, cx));
        }

        // Per-connection access.
        let l = t!("mcp.access_title").into_owned();
        let d = t!("mcp.access_note").into_owned();
        let mut access = Section::new(l.clone()).note(d.clone());
        let hay = format!(
            "{l} {d} {cat} {}",
            conns
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        );
        if show.has(&hay) {
            let sql_conns: Vec<_> = conns
                .iter()
                .filter(|c| locus_core::connection::engine::spec(c.kind).supports_mcp)
                .collect();
            if sql_conns.is_empty() {
                access.rows.push(
                    div()
                        .p(px(S6))
                        .text_color(t.tx3)
                        .child(t!("mcp.no_conns").into_owned())
                        .into_any_element(),
                );
            }
            for (i, c) in sql_conns.into_iter().enumerate() {
                let (ebg, efg) = crate::shell::theme::env_colors(c.env, cx);
                let a = c.mcp_access();
                let acolor = match a {
                    McpAccess::Off => t.tx4,
                    McpAccess::ReadOnly => t.tx2,
                    McpAccess::ReadWrite => {
                        if c.env == locus_core::connection::store::Env::Prod {
                            t.red_text
                        } else {
                            t.tx2
                        }
                    }
                };
                let id = c.id.clone();
                access.rows.push(
                    h_flex()
                        .id(("mcp-acc", i))
                        .h(px(H_ROW + 8.))
                        .px(px(S6))
                        .gap(px(S5))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(t.tx)
                                .child(c.name.clone()),
                        )
                        .child(
                            div().flex_none().w(px(52.)).flex().justify_center().child(
                                div()
                                    .px(px(S3))
                                    .py(px(1.))
                                    .rounded(px(R_TAG))
                                    .bg(ebg)
                                    .text_color(efg)
                                    .text_size(text_rem(TX_XS))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(c.env.badge()),
                            ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(px(110.))
                                .text_color(acolor)
                                .child(access_label(a)),
                        )
                        .child(
                            btn::ghost(("mcp-edit", i))
                                .label(t!("mcp.edit").into_owned())
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(SettingsPageEvent::EditConnection(id.clone()))
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
        server.rows.append(&mut rows);
        [server, clients, access]
            .into_iter()
            .filter(|s| !s.rows.is_empty())
            .collect()
    }

    /// The port box and "Apply".
    pub(crate) fn mcp_port_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let apply = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.apply_mcp_port(window, cx);
        });
        h_flex()
            .gap(px(S3))
            .items_center()
            .child(
                div()
                    .w(px(96.))
                    .child(input::field(&self.mcp_port).id("mcp-port")),
            )
            .child(
                btn::secondary("mcp-port-apply")
                    .label(t!("mcp.apply").into_owned())
                    .on_click(apply),
            )
            .into_any_element()
    }

    /// Port box → settings (1024..=65535); the server restarts on the new port.
    pub(crate) fn apply_mcp_port(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.mcp_port.read(cx).value().trim().to_string();
        match text.parse::<u16>() {
            Ok(p) if p >= 1024 => {
                crate::settings::update(cx, |s| {
                    s.mcp_port = (p != locus_settings::MCP_DEFAULT_PORT).then_some(p)
                });
                self.reload_settings(cx);
                cx.emit(SettingsPageEvent::Changed);
            }
            _ => crate::shell::toast::show(t!("mcp.port_bad").into_owned(), cx),
        }
        cx.notify();
    }
}
