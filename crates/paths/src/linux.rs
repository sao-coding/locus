//! Linux: the XDG base folders.

use super::{documents_dir_from, env};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const APP_FOLDER: &str = "locus";

/// The folder applications keep their data in: `$XDG_DATA_HOME` or `~/.local/share`.
pub fn roaming_base() -> Option<PathBuf> {
    xdg_base(env("XDG_DATA_HOME"), home_dir(), ".local/share")
}

/// The folder for files that can be made again: `$XDG_CACHE_HOME` or `~/.cache`.
pub fn local_base() -> Option<PathBuf> {
    xdg_base(env("XDG_CACHE_HOME"), home_dir(), ".cache")
}

/// An XDG base folder: `value`, or `default` in the home folder. The specification says to
/// ignore a relative path.
fn xdg_base(value: Option<OsString>, home: Option<PathBuf>, default: &str) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.map(|h| h.join(default)))
}

/// The user's home folder.
pub fn home_dir() -> Option<PathBuf> {
    env("HOME").map(PathBuf::from)
}

/// The Documents folder, the starting folder of file dialogs. Its name follows the
/// desktop's language (`~/文件`), kept in `user-dirs.dirs`.
pub fn documents_dir() -> PathBuf {
    let home = home_dir();
    let named = xdg_base(env("XDG_CONFIG_HOME"), home.clone(), ".config")
        .and_then(|c| std::fs::read_to_string(c.join("user-dirs.dirs")).ok())
        .and_then(|text| documents_from_user_dirs(&text, home.as_deref()?));
    let dir = named.unwrap_or_else(|| documents_dir_from(home.clone()));
    if dir.is_dir() {
        dir
    } else {
        home.unwrap_or_default()
    }
}

/// `XDG_DOCUMENTS_DIR` of a `user-dirs.dirs` file: `"$HOME/..."` or an absolute path.
fn documents_from_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    let value = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("XDG_DOCUMENTS_DIR="))?
        .trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(PathBuf::from(value)).filter(|p| p.is_absolute()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    fn p(s: &str) -> Option<PathBuf> {
        Some(PathBuf::from(s))
    }

    #[test]
    fn xdg_folder_is_absolute_or_the_default() {
        let home = || p("/home/u");
        let base = |v: &str| xdg_base(os(v), home(), ".local/share");
        assert_eq!(base("/data"), p("/data"));
        assert_eq!(base("relative"), p("/home/u/.local/share"));
        assert_eq!(xdg_base(None, home(), ".cache"), p("/home/u/.cache"));
        assert_eq!(xdg_base(None, None, ".cache"), None);
    }

    #[test]
    fn documents_folder_follows_the_desktop_language() {
        let of = |t: &str| documents_from_user_dirs(t, Path::new("/home/u"));
        assert_eq!(
            of("# comment\nXDG_DOWNLOAD_DIR=\"$HOME/下載\"\nXDG_DOCUMENTS_DIR=\"$HOME/文件\"\n"),
            p("/home/u/文件")
        );
        assert_eq!(of("XDG_DOCUMENTS_DIR=\"/mnt/docs\""), p("/mnt/docs"));
        assert_eq!(of("XDG_DOCUMENTS_DIR=\"docs\""), None);
        assert_eq!(of(""), None);
    }
}
