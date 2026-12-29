//! "Copy connection string…": a saved connection as a URL to hand to someone else. The
//! password is never kept or drawn here: it is read when Copy is pressed, straight into
//! the clipboard.
use crate::shell::scale::*;
use crate::shell::*;
use locus_core::connection::engine;
use locus_core::connection::store::{Env, SavedConnection, masked_url, to_url};
use std::{cell::Cell, rc::Rc};

/// What a URL cannot carry of `c`, as text keys.
fn left_out(c: &SavedConnection) -> Vec<&'static str> {
    let spec = engine::spec(c.kind);
    [
        // Pasted elsewhere it would be a Development connection, without the write lock.
        (c.env == Env::Prod, "conn.share_env"),
        (spec.supports_ssh && c.ssh.is_some(), "conn.share_ssh"),
        (
            spec.supports_legacy_certificates && c.allow_legacy_certs,
            "conn.share_legacy_certs",
        ),
        (
            spec.supports_program_name && c.program.as_ref().is_some_and(|p| !p.is_empty()),
            "conn.share_program",
        ),
        (c.refuses_writes(), "conn.share_read_only"),
    ]
    .into_iter()
    .filter_map(|(applies, key)| applies.then_some(key))
    .collect()
}

impl Locus {
    pub(crate) fn open_share_connection(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = self.conns.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        let spec = engine::spec(c.kind);
        // Only whether there is a password: the value is dropped here.
        let (has_password, why_not) = if c.uses_windows_auth() {
            (false, Some(t!("conn.share_windows").into_owned()))
        } else if !spec.has_password {
            (false, None)
        } else {
            match self.store.password(&id) {
                Ok(p) if p.as_ref().is_some_and(|p| !p.is_empty()) => (true, None),
                Ok(_) => (false, Some(t!("conn.share_no_password").into_owned())),
                Err(e) => (false, Some(crate::connections::credential_error(&e))),
            }
        };
        let mut notes: Vec<String> = Vec::new();
        if spec.uses_file_path {
            notes.push(t!("conn.share_file").into_owned());
        }
        let missing = left_out(&c);
        if !missing.is_empty() {
            let list = missing
                .iter()
                .map(|key| t!(*key).into_owned())
                .collect::<Vec<_>>()
                .join(&t!("conn.share_separator"));
            notes.push(t!("conn.share_left_out", list = list).into_owned());
        }
        let include = Rc::new(Cell::new(false));
        let me = cx.entity().downgrade();
        window.open_pop_dialog(cx, move |dialog, _, cx| {
            let t = crate::shell::theme::tokens(cx);
            let included = include.get();
            let url = if included {
                masked_url(&c)
            } else {
                to_url(&c, None)
            };
            let line = |id: &'static str, text: String| {
                div()
                    .id(id)
                    .text_size(text_rem(TX_SM))
                    .text_color(t.tx2)
                    .child(bar_text(text, TX_SM, cx).min_w_0().whitespace_normal())
                    .test_support()
            };
            let copy = {
                let (me, id, include) = (me.clone(), c.id.clone(), include.clone());
                move |window: &mut Window, cx: &mut App| {
                    let done = me
                        .update(cx, |this, cx| {
                            this.copy_connection_string(&id, include.get(), cx)
                        })
                        .unwrap_or(true);
                    if done {
                        window.close_dialog(cx);
                    }
                }
            };
            let ok = copy.clone();
            let mut body = v_flex().gap(px(S5)).child(
                div()
                    .id("share-url")
                    .max_h(px(150.))
                    .overflow_y_scroll()
                    .px(px(S5))
                    .py(px(S4))
                    .rounded(px(R_SURFACE))
                    .border_1()
                    .border_color(t.ln)
                    .bg(t.hv)
                    .text_size(text_rem(TX_MONO))
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(bar_text(url, TX_MONO, cx).min_w_0().whitespace_normal())
                    .test_support(),
            );
            if has_password {
                let include = include.clone();
                let mut choice = v_flex().gap(px(S2)).child(
                    // Enter on the box ticks it and does not copy.
                    div().key_context("ConnKey").flex().child(
                        crate::ui::toggle::checkbox("share-password")
                            .label(t!("conn.share_include").into_owned())
                            .checked(included)
                            .on_change(move |on, _, cx| {
                                include.set(*on);
                                cx.refresh_windows();
                            }),
                    ),
                );
                if included {
                    let color = if c.env == Env::Prod {
                        t.red_text
                    } else {
                        t.yel_text
                    };
                    choice = choice.child(
                        line("share-warning", t!("conn.share_warning").into_owned())
                            .text_color(color),
                    );
                }
                body = body.child(choice);
            }
            if let Some(why) = &why_not {
                body = body.child(line("share-why", why.clone()));
            }
            for (i, note) in notes.iter().enumerate() {
                let id = ["share-note", "share-note-2"][i.min(1)];
                body = body.child(line(id, note.clone()));
            }
            dialog
                .title(t!("conn.share_title", name = c.name.clone()).to_string())
                .w(px(W_DLG_M))
                .on_ok(move |_, window, cx| {
                    ok(window, cx);
                    false
                })
                .child(
                    body.child(
                        h_flex()
                            .key_context("ConnKey")
                            .gap(px(S4))
                            .items_center()
                            .child(div().flex_1())
                            .child(
                                btn::secondary("share-cancel")
                                    .label(t!("common.cancel").to_string())
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                btn::primary("share-copy")
                                    .label(t!("conn.share_copy").to_string())
                                    .on_click(move |_, window, cx| copy(window, cx)),
                            ),
                    ),
                )
        });
    }

    /// Puts the string on the clipboard. `false` when the password that was asked for
    /// could not be read: nothing is copied then.
    fn copy_connection_string(&mut self, id: &str, include: bool, cx: &mut App) -> bool {
        let Some(c) = self.conns.iter().find(|c| c.id == id) else {
            return true;
        };
        let password = if include {
            match self.store.password(id) {
                Ok(Some(p)) => Some(p),
                Ok(None) => {
                    crate::shell::toast::show(t!("conn.share_no_password").into_owned(), cx);
                    return false;
                }
                Err(e) => {
                    crate::shell::toast::show(crate::connections::credential_error(&e), cx);
                    return false;
                }
            }
        } else {
            None
        };
        cx.write_to_clipboard(ClipboardItem::new_string(to_url(c, password.as_deref())));
        crate::shell::toast::show(t!("conn.share_copied").into_owned(), cx);
        true
    }
}
