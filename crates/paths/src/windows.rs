//! Windows: AppData and the user profile.

use super::{documents_dir_from, env};
use std::path::PathBuf;

pub const APP_FOLDER: &str = "Locus";

/// The folder applications keep their data in: `%APPDATA%`.
pub fn roaming_base() -> Option<PathBuf> {
    env("APPDATA").map(PathBuf::from)
}

/// The folder for data of this machine only: `%LOCALAPPDATA%`.
pub fn local_base() -> Option<PathBuf> {
    env("LOCALAPPDATA").map(PathBuf::from)
}

/// The user's home folder.
pub fn home_dir() -> Option<PathBuf> {
    env("USERPROFILE").map(PathBuf::from)
}

/// The Documents folder, the starting folder of file dialogs; empty when unknown, so
/// the dialog picks its own.
pub fn documents_dir() -> PathBuf {
    documents_dir_from(home_dir())
}
