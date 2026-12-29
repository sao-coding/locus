//! "Copy connection string": a saved connection as a URL to hand to someone else, straight
//! to the clipboard. A toast says what the string does not carry; it never holds the string.
use crate::shell::*;
use locus_core::connection::engine;
use locus_core::connection::store::{Env, SavedConnection, to_url};

/// Whether "with password" makes sense for `c`.
pub(crate) fn can_have_password(c: &SavedConnection) -> bool {
    engine::spec(c.kind).has_password && !c.uses_windows_auth()
}

/// What a URL cannot carry of `c`, as text keys.
fn left_out(c: &SavedConnection) -> Vec<&'static str> {
    let spec = engine::spec(c.kind);
    [
        (spec.uses_file_path, "conn.share_file"),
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
    /// Puts the string on the clipboard. Nothing is copied when the password that was asked
    /// for is not saved or cannot be read.
    pub(crate) fn copy_connection_string(
        &mut self,
        id: &str,
        with_password: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = self.conns.iter().find(|c| c.id == id) else {
            return;
        };
        let password = if with_password {
            match self.store.password(id) {
                Ok(Some(p)) if !p.is_empty() => Some(p),
                Ok(_) => {
                    crate::shell::toast::show(t!("conn.share_no_password").into_owned(), cx);
                    return;
                }
                Err(e) => {
                    crate::shell::toast::show(crate::connections::credential_error(&e), cx);
                    return;
                }
            }
        } else {
            None
        };
        cx.write_to_clipboard(ClipboardItem::new_string(to_url(c, password.as_deref())));
        let mut said = if with_password {
            t!("conn.share_copied_password").into_owned()
        } else {
            t!("conn.share_copied").into_owned()
        };
        let missing = left_out(c);
        if !missing.is_empty() {
            let list = missing
                .iter()
                .map(|key| t!(*key).into_owned())
                .collect::<Vec<_>>()
                .join(&t!("conn.share_separator"));
            said.push_str(&t!("conn.share_left_out", list = list));
        }
        crate::shell::toast::show(said, cx);
    }
}
