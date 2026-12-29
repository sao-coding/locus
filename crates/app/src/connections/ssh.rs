//! The "SSH" row of the connection form: use a jump host for this connection.
//! State and rendering live here so `form.rs` only holds one field and a tab.

use super::form::{ConnForm, choices, note, row};
use crate::shell::scale::*;
use crate::shell::seg::seg_fill_panel;
use crate::ui::{input, toggle};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use locus_core::connection::sshcfg::{SshAuth, SshConfig};
use locus_core::connection::store::SavedConnection;
use rust_i18n::t;

pub struct SshForm {
    pub enabled: bool,
    pub auth: SshAuth,
    host: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    key: Entity<InputState>,
    /// Password or key passphrase (masked).
    secret: Entity<InputState>,
    has_secret: bool,
}

impl SshForm {
    pub fn new(
        editing: Option<&SavedConnection>,
        window: &mut Window,
        cx: &mut Context<ConnForm>,
    ) -> Self {
        let s = editing.and_then(|c| c.ssh.as_ref());
        let mut input = |v: String| cx.new(|cx| InputState::new(window, cx).default_value(v));
        let host = input(s.map(|s| s.host.clone()).unwrap_or_default());
        let port = input(s.map(|s| s.port).unwrap_or(22).to_string());
        let user = input(s.map(|s| s.user.clone()).unwrap_or_default());
        let key = input(s.and_then(|s| s.key_path.clone()).unwrap_or_default());
        let secret = cx.new(|cx| InputState::new(window, cx).masked(true));
        let has_secret = editing.is_some_and(|c| {
            matches!(
                locus_core::connection::creds::read(&SshConfig::secret_id(&c.id)),
                Ok(Some(_))
            )
        });
        Self {
            enabled: s.is_some(),
            auth: s.map(|s| s.auth).unwrap_or_default(),
            host,
            port,
            user,
            key,
            secret,
            has_secret,
        }
    }

    /// `Ok(None)` = tunnel off. `Err` = message for the form.
    pub fn collect(&self, cx: &App) -> Result<Option<SshConfig>, String> {
        if !self.enabled {
            return Ok(None);
        }
        let v = |s: &Entity<InputState>| s.read(cx).value().trim().to_string();
        let host = v(&self.host);
        let port: u16 = v(&self.port)
            .parse()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| t!("ssh.err_port").into_owned())?;
        let user = v(&self.user);
        if host.is_empty() {
            return Err(t!("ssh.err_host").into_owned());
        }
        if user.is_empty() {
            return Err(t!("ssh.err_user").into_owned());
        }
        let key = v(&self.key);
        if self.auth == SshAuth::Key && key.is_empty() {
            return Err(t!("ssh.err_key").into_owned());
        }
        let secret = self.secret.read(cx).value().to_string();
        let secret = (self.auth != SshAuth::Agent && !secret.is_empty()).then_some(secret);
        Ok(Some(SshConfig {
            host,
            port,
            user,
            auth: self.auth,
            key_path: (self.auth == SshAuth::Key).then_some(key),
            secret,
        }))
    }

    /// The fields, for the form to watch.
    pub fn inputs(&self) -> [&Entity<InputState>; 5] {
        [&self.host, &self.port, &self.user, &self.key, &self.secret]
    }

    /// The jump host as typed, for the folded row.
    pub fn host_text(&self, cx: &App) -> String {
        self.host.read(cx).value().trim().to_string()
    }

    /// The panel of the folded SSH row; `error` is what `collect` last refused.
    pub fn render(&self, error: Option<&str>, cx: &mut Context<ConnForm>) -> AnyElement {
        let t = crate::shell::theme::tokens(cx);
        let secret_label = if self.auth == SshAuth::Key {
            t!("ssh.passphrase")
        } else {
            t!("ssh.password")
        };
        let mut v = v_flex().gap(px(S4)).child(
            div().key_context("ConnKey").child(
                toggle::checkbox("ssh-on")
                    .label(t!("ssh.enable").to_string())
                    .checked(self.enabled)
                    .on_change(cx.listener(|this, c: &bool, _, cx| {
                        this.ssh.enabled = *c;
                        this.reveal_panel();
                        cx.notify();
                    })),
            ),
        );
        if self.enabled {
            let auth = choices(
                &[
                    (
                        "ssh-pw",
                        t!("ssh.auth_password").into_owned(),
                        SshAuth::Password,
                    ),
                    ("ssh-key", t!("ssh.auth_key").into_owned(), SshAuth::Key),
                    (
                        "ssh-agent",
                        t!("ssh.auth_agent").into_owned(),
                        SshAuth::Agent,
                    ),
                ],
                self.auth,
                |this, v, _| this.ssh.auth = v,
                cx,
            );
            v = v
                .child(note(cx, t!("ssh.note").into_owned()))
                .child(row(
                    cx,
                    t!("ssh.host").into_owned(),
                    h_flex()
                        .gap(px(S4))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(input::field(&self.host).id("ssh-host")),
                        )
                        .child(
                            div()
                                .w(px(96.))
                                .flex_none()
                                .child(input::field(&self.port).id("ssh-port")),
                        ),
                ))
                .child(row(
                    cx,
                    t!("ssh.user").into_owned(),
                    input::field(&self.user).id("ssh-user"),
                ))
                .child(row(
                    cx,
                    t!("ssh.auth").into_owned(),
                    seg_fill_panel(auth, cx),
                ))
                .when(self.auth == SshAuth::Key, |v| {
                    v.child(row(
                        cx,
                        t!("ssh.key_file").into_owned(),
                        input::field(&self.key).id("ssh-key-file"),
                    ))
                })
                .when(self.auth != SshAuth::Agent, |v| {
                    let text = if self.has_secret {
                        t!("ssh.secret_keep")
                    } else {
                        t!("ssh.secret_store", store = crate::connections::store_name())
                    };
                    v.child(row(
                        cx,
                        secret_label.into_owned(),
                        v_flex()
                            .gap(px(S1))
                            .child(input::field(&self.secret).id("ssh-secret"))
                            .child(note(cx, text.into_owned())),
                    ))
                })
                .when(self.auth == SshAuth::Agent, |v| {
                    let text = if cfg!(windows) {
                        t!("ssh.agent_note")
                    } else {
                        t!("ssh.agent_note_linux")
                    };
                    v.child(note(cx, text.into_owned()))
                });
        }
        v.when_some(error.map(str::to_string), |v, error| {
            v.child(
                div()
                    .id("conn-error")
                    .text_size(text_rem(TX_XS))
                    .text_color(t.red_text)
                    .whitespace_normal()
                    .child(error)
                    .test_support(),
            )
        })
        .into_any_element()
    }
}
