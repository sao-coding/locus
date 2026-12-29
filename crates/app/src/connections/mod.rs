//! Saved connections: the add / edit dialog, the Space's connection list in
//! the sidebar, server version / round trip, the database-object tree.
pub mod compare;
pub mod dbeaver;
pub mod form;
pub mod list;
pub mod meta;
pub mod objects;
pub mod ops;
pub mod rename;
mod share;
pub mod ssh;
pub mod transfer;
mod tree_hooks;

/// What this system calls the place saved passwords live in, for the texts that name it.
pub(crate) fn store_name() -> std::borrow::Cow<'static, str> {
    if cfg!(windows) {
        rust_i18n::t!("conn.store_windows")
    } else {
        rust_i18n::t!("conn.store_linux")
    }
}

/// The message for a saved password that could not be read or written.
pub(crate) fn credential_error(e: &locus_core::connection::store::StoreError) -> String {
    rust_i18n::t!(
        "error.credential",
        store = store_name(),
        msg = e.to_string()
    )
    .into_owned()
}
