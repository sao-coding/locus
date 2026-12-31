//! Step 2: the chosen kind, the fields everyone needs, and the folded rows.

use super::pick::engine_chip;
use super::render::{enter_presses, pressable};
use super::*;
use crate::shell::seg::{SegItem, seg_fill};
use crate::ui::{btn, input, motion, toggle};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use std::rc::Rc;

/// Width of the label column and the gap after it.
const LABEL_W: f32 = 104.;
const LABEL_GAP: f32 = S5;
/// Appearance: icon cell box and the glyph inside it.
pub(super) const ICON_CELL: f32 = H_CONTROL;
const ICON_GLYPH: f32 = 14.;

/// A field with its label to the left.
pub(crate) fn row(cx: &App, label: String, control: impl IntoElement) -> Div {
    let t = crate::shell::theme::tokens(cx);
    h_flex()
        .flex_none()
        .w_full()
        .gap(px(LABEL_GAP))
        .items_start()
        .child(
            div()
                .w(px(LABEL_W))
                .flex_none()
                .min_h(px(H_CONTROL))
                .flex()
                .items_center()
                .text_size(text_rem(TX_SM))
                .text_color(t.tx3)
                .child(label),
        )
        .child(v_flex().flex_1().min_w_0().gap(px(S1)).child(control))
}

/// A small line under a field.
pub(crate) fn note(cx: &App, text: String) -> Div {
    div()
        .text_size(text_rem(TX_XS))
        .text_color(crate::shell::theme::tokens(cx).tx4)
        .whitespace_normal()
        .child(text)
}

/// "Pick one" segments that set a value of the form.
pub(crate) fn choices<T: Copy + PartialEq + 'static>(
    items: &[(&'static str, String, T)],
    current: T,
    set: impl Fn(&mut ConnForm, T, &mut Context<ConnForm>) + Copy + 'static,
    cx: &mut Context<ConnForm>,
) -> Vec<SegItem> {
    items
        .iter()
        .map(|(id, label, value)| {
            let value = *value;
            let l = cx.listener(move |this, _: &ClickEvent, _, cx| {
                set(this, value, cx);
                this.changed(cx);
            });
            SegItem::new(
                *id,
                label.clone(),
                current == value,
                Rc::new(move |e, w, cx| l(e, w, cx)),
            )
        })
        .collect()
}

impl ConnForm {
    pub(super) fn accent(&self) -> Hsla {
        self.color
            .as_deref()
            .and_then(parse_hex)
            .unwrap_or(hsla(0.6, 0.6, 0.5, 1.0))
    }

    /// The message under the field `bad`, if the last check found one.
    fn problem(&self, bad: Bad) -> Option<&str> {
        self.errors
            .iter()
            .find(|(b, _)| *b == bad)
            .map(|(_, m)| m.as_str())
    }

    fn error_line(&self, bad: Bad, cx: &App) -> Option<impl IntoElement> {
        let msg = self.problem(bad)?.to_string();
        Some(
            div()
                .id("conn-error")
                .text_size(text_rem(TX_XS))
                .text_color(crate::shell::theme::tokens(cx).red_text)
                .whitespace_normal()
                .child(msg)
                .test_support(),
        )
    }

    /// A text field, red while a message is shown under it.
    fn boxed(
        &self,
        state: &Entity<InputState>,
        id: &'static str,
        bad: Bad,
        cx: &App,
    ) -> input::Field {
        let red = crate::shell::theme::tokens(cx).red;
        input::field(state)
            .id(id)
            .when(self.problem(bad).is_some(), |f| f.border_color(red))
    }

    /// Where the connection goes, without the password.
    fn address(&self, cx: &App) -> String {
        let spec = engine::spec(self.kind);
        let v = |s: &Entity<InputState>| s.read(cx).value().trim().to_string();
        if spec.uses_file_path {
            let path = v(&self.path);
            return if path.is_empty() {
                t!("conn.no_file").into_owned()
            } else {
                path
            };
        }
        let redis = spec.database_field == DatabaseField::RedisIndex;
        let scheme = match spec.tls_url_scheme {
            Some(s) if self.tls != Tls::Disabled => s,
            _ => spec.url_schemes.first().copied().unwrap_or(spec.id),
        };
        let user = if self.windows_auth() {
            String::new()
        } else {
            v(&self.user)
        };
        let at = if user.is_empty() { "" } else { "@" };
        let db = v(if redis {
            &self.redis_index
        } else {
            &self.database
        });
        let slash = if db.is_empty() { "" } else { "/" };
        format!(
            "{scheme}://{user}{at}{}:{}{slash}{db}",
            v(&self.host),
            v(&self.port)
        )
    }

    pub(super) fn render_kind_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let spec = engine::spec(self.kind);
        h_flex()
            .id("conn-kind")
            .flex_none()
            .h(px(H_TAB))
            .px(px(S6))
            .gap(px(S4))
            .items_center()
            .border_b_1()
            .border_color(t.ln)
            .bg(t.hv)
            .child(engine_chip(spec, cx))
            .child(
                div()
                    .flex_none()
                    .font_semibold()
                    .text_color(t.tx1)
                    .child(spec.label),
            )
            .child(
                enter_presses().child(
                    btn::secondary("conn-change")
                        .compact()
                        .label(t!("conn.change").to_string())
                        .on_click(cx.listener(|this, _, window, cx| this.change_kind(window, cx))),
                ),
            )
            .child(
                h_flex().flex_1().min_w_0().justify_end().child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(text_rem(TX_TINY))
                        .text_color(t.tx3)
                        .child(self.address(cx)),
                ),
            )
            .test_support()
            .into_any_element()
    }

    /// The scrolling middle of step 2.
    pub(super) fn render_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let spec = engine::spec(self.kind);
        let mut body = v_flex()
            .id("conn-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.body_scroll)
            .px(px(S6))
            .py(px(S5))
            .gap(px(S4));
        if let Some(text) = self.note.clone() {
            body = body.child(
                div()
                    .id("conn-note")
                    .flex_none()
                    .ml(px(LABEL_W + LABEL_GAP))
                    .px(px(S4))
                    .py(px(S2))
                    .rounded(px(R_CONTROL))
                    .bg(t.acc.opacity(0.18))
                    .text_size(text_rem(TX_XS))
                    .text_color(t.tx1)
                    .whitespace_normal()
                    .child(text)
                    .test_support(),
            );
        }
        body = body
            .child(self.render_name(window, cx))
            .child(self.render_env(cx));
        if spec.uses_file_path {
            body = body.child(self.render_file(cx));
        } else {
            body = body.children(self.render_server(cx));
        }
        // How far each row is open: the one just shut closes while the new one opens.
        let folds = [Fold::Ssh, Fold::Tls, Fold::Mcp, Fold::Look];
        let shown = folds.map(|fold| {
            let supported = match fold {
                Fold::Ssh => spec.supports_ssh,
                Fold::Tls => spec.supports_tls,
                Fold::Mcp => spec.supports_mcp,
                Fold::Look => true,
            };
            let id = ("conn-fold-open", fold as usize);
            let v = motion::progress(id, self.fold == Some(fold), motion::NORMAL, window, cx);
            if supported { v } else { 0.0 }
        });
        body = body.child(self.render_folds(shown, window, cx));
        for (fold, v) in folds.into_iter().zip(shown) {
            if v <= 0.0 {
                continue;
            }
            let open = self.fold == Some(fold);
            let panel = match fold {
                Fold::Ssh => self.ssh.render(self.problem(Bad::Ssh), cx),
                Fold::Tls => self.render_tls(cx),
                Fold::Mcp => self.render_mcp(cx),
                Fold::Look => self.render_look(cx),
            };
            let panel = v_flex()
                .id(if open {
                    "conn-panel"
                } else {
                    "conn-panel-closing"
                })
                .flex_none()
                .ml(px(LABEL_W + LABEL_GAP))
                .p(px(S5))
                .gap(px(S4))
                .rounded(px(R_SURFACE))
                .bg(t.hv)
                .child(panel)
                .test_support();
            // The gap above the panel folds away with it.
            let height = self.fold_heights[fold as usize].clone();
            let panel = motion::unfold(v, height, div().pt(px(S4)).child(panel));
            body = body.child(div().flex_none().mt(px(-S4)).child(panel));
            // The panel is the last thing in the body: follow its end as it opens.
            if open && v < 1.0 {
                self.body_scroll.scroll_to_bottom();
            }
        }
        body.test_support().into_any_element()
    }

    /// The badge (which opens the Appearance row) and the name.
    fn render_name(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let name = self.name.read(cx).value().to_string();
        let name = if name.trim().is_empty() {
            t!("conn.preview_name").into_owned()
        } else {
            name
        };
        let badge = pressable("conn-badge", window, cx)
            .flex_none()
            .child(badge(
                &name,
                self.accent(),
                conn_icon(&self.icon),
                H_CONTROL - 2.,
            ))
            .tooltip(|w, cx| {
                crate::shell::style::Tip::new(t!("conn.page_appearance").to_string()).build(w, cx)
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_fold(Fold::Look, cx)))
            .test_support();
        row(
            cx,
            t!("conn.name").into_owned(),
            h_flex().gap(px(S4)).items_center().child(badge).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.boxed(&self.name, "conn-name", Bad::Name, cx)),
            ),
        )
        .map(|r| self.with_error(r, Bad::Name, cx))
    }

    /// `row` with the message of `bad` under its control.
    fn with_error(&self, row: Div, bad: Bad, cx: &App) -> Div {
        match self.error_line(bad, cx) {
            Some(line) => v_flex()
                .flex_none()
                .gap(px(S1))
                .child(row)
                .child(div().pl(px(LABEL_W + LABEL_GAP)).child(line)),
            None => row,
        }
    }

    fn render_file(&self, cx: &mut Context<Self>) -> Div {
        let file = row(
            cx,
            t!("sqlite.file").into_owned(),
            h_flex()
                .gap(px(S3))
                .items_center()
                .child(div().flex_1().min_w_0().child(self.boxed(
                    &self.path,
                    "conn-database",
                    Bad::File,
                    cx,
                )))
                .child(
                    enter_presses().child(
                        btn::secondary("sqlite-browse")
                            .icon(IconName::FolderOpen)
                            .label(t!("sqlite.browse").to_string())
                            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))),
                    ),
                )
                .child(
                    enter_presses().child(
                        btn::secondary("sqlite-new")
                            .icon(IconName::Plus)
                            .label(t!("sqlite.new_file").to_string())
                            .on_click(cx.listener(|this, _, window, cx| this.new_file(window, cx))),
                    ),
                ),
        );
        let read_only = row(
            cx,
            String::new(),
            v_flex()
                .gap(px(S1))
                .child(
                    enter_presses()
                        .h(px(H_CONTROL))
                        .flex()
                        .items_center()
                        .child(
                            toggle::checkbox("sqlite-ro")
                                .label(t!("sqlite.read_only").to_string())
                                .checked(self.read_only)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.read_only = *checked;
                                    this.changed(cx);
                                })),
                        ),
                )
                .child(note(cx, t!("sqlite.read_only_note").into_owned()))
                .child(note(cx, t!("sqlite.note").into_owned())),
        );
        v_flex()
            .flex_none()
            .gap(px(S4))
            .child(self.with_error(file, Bad::File, cx))
            .child(read_only)
    }

    /// Host and port, the login and the database.
    fn render_server(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let spec = engine::spec(self.kind);
        let mut rows = Vec::new();
        if spec.uses_host_port {
            let fields = h_flex()
                .gap(px(S4))
                .child(div().flex_1().min_w_0().child(self.boxed(
                    &self.host,
                    "conn-host",
                    Bad::Host,
                    cx,
                )))
                .child(div().w(px(96.)).flex_none().child(self.boxed(
                    &self.port,
                    "conn-port",
                    Bad::Port,
                    cx,
                )));
            let r = row(cx, t!("conn.host_port").into_owned(), fields);
            let r = self.with_error(r, Bad::Host, cx);
            rows.push(self.with_error(r, Bad::Port, cx).into_any_element());
        }
        let windows_auth = self.windows_auth();
        if spec.offers_windows_auth() {
            let items = choices(
                &[
                    ("conn-auth-sql", t!("conn.auth_sql").into_owned(), false),
                    (
                        "conn-auth-windows",
                        t!("conn.auth_windows").into_owned(),
                        true,
                    ),
                ],
                self.windows_auth,
                |this, v, _| this.windows_auth = v,
                cx,
            );
            let auth = row(cx, t!("conn.auth").into_owned(), seg_fill(items, cx));
            rows.push(auth.into_any_element());
        }
        if windows_auth {
            rows.push(
                row(
                    cx,
                    String::new(),
                    div()
                        .id("conn-auth-note")
                        .child(note(cx, t!("conn.auth_windows_note").into_owned()))
                        .test_support(),
                )
                .into_any_element(),
            );
        }
        if spec.has_user && !windows_auth {
            let hint = !spec.requires_user;
            let field = self.boxed(&self.user, "conn-user", Bad::User, cx);
            let r = row(
                cx,
                t!("conn.user").into_owned(),
                v_flex().gap(px(S1)).child(field).when(hint, |v| {
                    v.child(note(cx, t!("conn.optional").into_owned()))
                }),
            );
            rows.push(self.with_error(r, Bad::User, cx).into_any_element());
        }
        if spec.has_password && !windows_auth {
            let store = crate::connections::store_name();
            let text = if self.has_password {
                t!("conn.password_note_keep", store = store)
            } else {
                t!("conn.password_note", store = store)
            };
            rows.push(
                row(
                    cx,
                    t!("conn.password").into_owned(),
                    v_flex()
                        .gap(px(S1))
                        .child(
                            input::field(&self.password)
                                .id("conn-password")
                                .mask_toggle(),
                        )
                        .child(note(cx, text.into_owned())),
                )
                .into_any_element(),
            );
        }
        let (label, hint) = match spec.database_field {
            DatabaseField::Service => (t!("conn.service"), Some(t!("conn.service_hint"))),
            DatabaseField::PostgresDatabase => {
                (t!("conn.database"), Some(t!("conn.database_pg_hint")))
            }
            DatabaseField::RedisIndex => (t!("redis.db_index"), None),
            _ => (t!("conn.database"), Some(t!("conn.optional"))),
        };
        let field = if spec.database_field == DatabaseField::RedisIndex {
            self.boxed(&self.redis_index, "conn-database", Bad::RedisIndex, cx)
        } else {
            input::field(&self.database).id("conn-database")
        };
        let r = row(
            cx,
            label.into_owned(),
            v_flex()
                .gap(px(S1))
                .child(field)
                .when_some(hint, |v, hint| v.child(note(cx, hint.into_owned()))),
        );
        rows.push(self.with_error(r, Bad::RedisIndex, cx).into_any_element());
        if spec.supports_program_name {
            rows.push(
                row(
                    cx,
                    t!("conn.program").into_owned(),
                    v_flex()
                        .gap(px(S1))
                        .child(input::field(&self.program).id("conn-program"))
                        .child(note(cx, t!("conn.program_note").into_owned())),
                )
                .into_any_element(),
            );
        }
        rows
    }

    /// Environment: five segments; Production says what it does.
    fn render_env(&self, cx: &mut Context<Self>) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let mut items = choices(
            &[
                ("conn-env-0", t!("prod.env_local").into_owned(), Env::Local),
                ("conn-env-1", t!("prod.env_dev").into_owned(), Env::Dev),
                (
                    "conn-env-2",
                    t!("prod.env_staging").into_owned(),
                    Env::Staging,
                ),
                ("conn-env-3", t!("prod.env_team").into_owned(), Env::Team),
                ("conn-env-4", t!("prod.env_prod").into_owned(), Env::Prod),
            ],
            self.env,
            |this, v, _| this.env = v,
            cx,
        );
        if let Some(last) = items.pop() {
            items.push(last.danger());
        }
        let warning = (self.env == Env::Prod).then(|| {
            div()
                .id("env-hint")
                .text_size(text_rem(TX_XS))
                .text_color(t.red_text)
                .whitespace_normal()
                .child(t!("prod.env_note").to_string())
                .test_support()
        });
        row(
            cx,
            t!("prod.env").into_owned(),
            v_flex()
                .id("conn-env")
                .gap(px(S1))
                .child(seg_fill(items, cx))
                .children(warning)
                .test_support(),
        )
    }

    fn mcp_current(&self) -> McpAccess {
        self.mcp.unwrap_or(McpAccess::default_for(self.env))
    }

    fn mcp_label(&self, a: McpAccess) -> String {
        let label = crate::mcp::page::access_label(a);
        if a == McpAccess::default_for(self.env) {
            t!("mcp.default_mark", label = label).into_owned()
        } else {
            label
        }
    }

    /// What a folded row is set to.
    pub(super) fn fold_value(&self, fold: Fold, cx: &App) -> String {
        match fold {
            Fold::Ssh => {
                let host = self.ssh.host_text(cx);
                match (self.ssh.enabled, host.is_empty()) {
                    (false, _) => t!("conn.off").into_owned(),
                    (true, true) => t!("conn.on").into_owned(),
                    (true, false) => host,
                }
            }
            Fold::Tls => match self.tls {
                Tls::Required => t!("conn.tls_required"),
                Tls::Unverified => t!("conn.tls_unverified"),
                Tls::Disabled => t!("conn.off"),
            }
            .into_owned(),
            Fold::Mcp => self.mcp_label(self.mcp_current()),
            Fold::Look if self.icon.is_some() => t!("conn.icon").into_owned(),
            Fold::Look => t!("conn.icon_initials").into_owned(),
        }
    }

    /// The folded rows, two to a line, each with its current value.
    fn render_folds(&self, shown: [f32; 4], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let spec = engine::spec(self.kind);
        let mut folds = Vec::new();
        if spec.supports_ssh {
            folds.push((Fold::Ssh, "conn-fold-ssh", t!("ssh.page")));
        }
        if spec.supports_tls {
            folds.push((Fold::Tls, "conn-fold-tls", t!("conn.page_tls")));
        }
        if spec.supports_mcp {
            folds.push((Fold::Mcp, "conn-fold-mcp", t!("mcp.form_page")));
        }
        folds.push((Fold::Look, "conn-fold-look", t!("conn.page_appearance")));
        let mut grid = div()
            .id("conn-folds")
            .flex_none()
            .ml(px(LABEL_W + LABEL_GAP))
            .mt(px(S2))
            .grid()
            .grid_cols(2)
            .gap_x(px(S4))
            .gap_y(px(S2));
        for (fold, id, label) in folds {
            let value = self.fold_value(fold, cx);
            let open = self.fold == Some(fold);
            let dot = (fold == Fold::Look).then(|| {
                div()
                    .flex_none()
                    .size(px(S4))
                    .rounded_full()
                    .bg(self.accent())
            });
            grid = grid.child(
                pressable(id, window, cx)
                    .min_w_0()
                    .h(px(H_ROW))
                    .px(px(S4))
                    .gap(px(S4))
                    .border_color(t.ln)
                    .text_size(text_rem(TX_SM))
                    .when(open, |d| d.bg(t.on))
                    .when(!open, |d| d.hover(|s| s.bg(t.hv)))
                    .child(
                        motion::turning_chevron(
                            shown[fold as usize],
                            Icon::new(IconName::ChevronRight),
                            Icon::new(IconName::ChevronDown),
                            // The size of `.small()`.
                            px(14.),
                        )
                        .text_color(t.tx3),
                    )
                    .child(div().flex_none().child(label.into_owned()))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .justify_end()
                            .items_center()
                            .gap(px(S3))
                            .text_size(text_rem(TX_XS))
                            .text_color(t.tx3)
                            .children(dot)
                            .child(div().min_w_0().truncate().child(value)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_fold(fold, cx)))
                    .test_support(),
            );
        }
        div().flex_none().child(grid.test_support())
    }

    fn render_tls(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let spec = engine::spec(self.kind);
        let items = choices(
            &[
                (
                    "tls-required",
                    t!("conn.tls_required").into_owned(),
                    Tls::Required,
                ),
                (
                    "tls-unverified",
                    t!("conn.tls_unverified").into_owned(),
                    Tls::Unverified,
                ),
                ("tls-disabled", t!("conn.off").into_owned(), Tls::Disabled),
            ],
            self.tls,
            |this, v, _| {
                this.tls = v;
                this.tls_picked = true;
                // The warning can make the panel reach below the view.
                this.reveal_panel();
            },
            cx,
        );
        let warning = match self.tls {
            Tls::Required => None,
            Tls::Unverified => Some(t!("conn.tls_unverified_warning")),
            Tls::Disabled => Some(t!("conn.tls_warning")),
        };
        v_flex()
            .gap(px(S4))
            .child(seg_fill(items, cx))
            .child(match warning {
                None => note(cx, t!("conn.tls_required_note").into_owned()).into_any_element(),
                Some(text) => div()
                    .id("tls-warning")
                    .text_size(text_rem(TX_XS))
                    .text_color(t.red_text)
                    .whitespace_normal()
                    .child(text.to_string())
                    .test_support()
                    .into_any_element(),
            })
            .when(
                spec.supports_legacy_certificates && self.tls != Tls::Disabled,
                |v| {
                    v.child(
                        enter_presses().child(
                            toggle::checkbox("tls-legacy-certs")
                                .label(t!("conn.tls_legacy_certs").to_string())
                                .checked(self.allow_legacy_certs)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.allow_legacy_certs = *checked;
                                    this.changed(cx);
                                })),
                        ),
                    )
                    .child(note(cx, t!("conn.tls_legacy_certs_note").into_owned()))
                },
            )
            .when_some(spec.tls_note_key, |v, key| {
                v.child(note(cx, t!(key).into_owned()))
            })
            .into_any_element()
    }

    /// MCP access: Off / Read-only / Read-write, with the default of the
    /// environment marked, and what each means.
    fn render_mcp(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let cur = self.mcp_current();
        let items = choices(
            &[
                ("conn-mcp-0", self.mcp_label(McpAccess::Off), McpAccess::Off),
                (
                    "conn-mcp-1",
                    self.mcp_label(McpAccess::ReadOnly),
                    McpAccess::ReadOnly,
                ),
                (
                    "conn-mcp-2",
                    self.mcp_label(McpAccess::ReadWrite),
                    McpAccess::ReadWrite,
                ),
            ],
            cur,
            // Picking the default again keeps following the environment.
            |this, a, _| this.mcp = (a != McpAccess::default_for(this.env)).then_some(a),
            cx,
        );
        let desc = match (cur, self.env == Env::Prod) {
            (McpAccess::Off, _) => "mcp.form_off",
            (McpAccess::ReadOnly, _) => "mcp.form_ro",
            (McpAccess::ReadWrite, false) => "mcp.form_rw",
            (McpAccess::ReadWrite, true) => "mcp.form_rw_prod",
        };
        let warn = cur == McpAccess::ReadWrite && self.env == Env::Prod;
        v_flex()
            .gap(px(S3))
            .child(note(cx, t!("mcp.form_help").into_owned()))
            .child(seg_fill(items, cx))
            .child(
                div()
                    .text_size(text_rem(TX_XS))
                    .text_color(if warn { t.red_text } else { t.tx2 })
                    .whitespace_normal()
                    .child(t!(desc).into_owned()),
            )
            .into_any_element()
    }

    /// Accent colour and icon.
    fn render_look(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let accent = self.accent();
        let swatches = self.color_swatches(cx);
        let q = self.icon_search.read(cx).value().to_lowercase();
        let cell = |id: ElementId, selected: bool| {
            div()
                .id(id)
                .size(px(ICON_CELL))
                .rounded(px(R_CONTROL))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .border_1()
                .border_color(if selected {
                    accent
                } else {
                    gpui_kit::transparent_black()
                })
                .when(selected, |d| d.bg(theme.muted))
                .hover(|s| s.bg(theme.muted))
        };
        let mut icons = h_flex()
            .id("conn-icons")
            .gap(px(S2))
            .flex_wrap()
            .test_support();
        icons = icons.child(
            cell("conn-icon-none".into(), self.icon.is_none())
                .text_size(text_rem(TX_XS))
                .tooltip(|w, cx| {
                    crate::shell::style::Tip::new(t!("conn.icon_initials").to_string()).build(w, cx)
                })
                .child("Aa")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.icon = None;
                    cx.notify();
                }))
                .test_support(),
        );
        // The component icons, then the database engine logos; both keyed by name.
        let all = CONN_ICONS
            .iter()
            .map(|(k, i)| (*k, Icon::new(i.clone())))
            .chain(
                CONN_DB_ICONS
                    .iter()
                    .map(|k| (*k, crate::shell::icons::db_logo_icon(k))),
            );
        for (i, (key, icon)) in all
            .enumerate()
            .filter(|(_, (k, _))| q.is_empty() || k.contains(&q))
        {
            let k = key.to_string();
            icons = icons.child(
                cell(("conn-icon", i).into(), self.icon.as_deref() == Some(key))
                    .tooltip({
                        let k = k.clone();
                        move |w, cx| crate::shell::style::Tip::new(k.clone()).build(w, cx)
                    })
                    .child(icon.size(px(ICON_GLYPH)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.icon = Some(k.clone());
                        cx.notify();
                    }))
                    .test_support(),
            );
        }
        let label = |text: String| note(cx, text);
        v_flex()
            .gap(px(S4))
            .child(label(t!("conn.color").into_owned()))
            .child(swatches)
            .child(label(t!("conn.icon").into_owned()))
            .child(
                input::field(&self.icon_search)
                    .id("conn-icon-search")
                    .cleanable(true),
            )
            .child(icons)
            .into_any_element()
    }

    /// Colour swatches of the Appearance row and the custom colour picker.
    fn color_swatches(&self, cx: &mut Context<Self>) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let edge = super::color::swatch_edge(t.dark);
        let mut swatches = h_flex().gap(px(S2)).flex_wrap().items_center();
        for (i, hex) in CONN_COLORS.iter().enumerate() {
            let c = parse_hex(hex).unwrap();
            let selected = self
                .color
                .as_deref()
                .is_some_and(|cur| cur.eq_ignore_ascii_case(hex));
            let h = hex.to_string();
            swatches = swatches.child(
                div()
                    .id(("conn-color", i))
                    .size(px(H_CONTROL))
                    // Concentric with the swatch, 3 px in.
                    .rounded(px(R_TAG + 3.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .border_2()
                    .border_color(if selected { t.tx } else { hsla(0., 0., 0., 0.) })
                    .when(!selected, |d| d.hover(|s| s.border_color(t.ln2)))
                    .tooltip({
                        let tip = h.to_uppercase();
                        move |w, cx| crate::shell::style::Tip::new(tip.clone()).build(w, cx)
                    })
                    .child(
                        div()
                            .size(px(S7 - S1))
                            .rounded(px(R_TAG))
                            .bg(c)
                            .border_1()
                            .border_color(edge)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(selected, |d| {
                                d.child(
                                    crate::shell::icons::icon("check")
                                        .size(px(13.))
                                        .text_color(super::color::check_ink(c)),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.color = Some(h.clone());
                        this.palette.set_color(c, window, cx);
                        cx.notify();
                    }))
                    .test_support(),
            );
        }
        swatches
            .child(div().w(px(1.)).h(px(S6)).mx(px(S1)).bg(t.ln2))
            .child(self.render_custom_color_picker(cx))
    }
}
