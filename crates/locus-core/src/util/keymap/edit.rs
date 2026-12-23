//! Changes Settings › Shortcuts makes to `keymap.json`: only the shell's own keys (sections
//! with the context `Workspace` or none). Everything else in the file stays as it is.
use super::{WORKSPACE, workspace_defaults};
use serde_json::{Map, Value, json};

/// `keys` with its modifiers in one order and in lower case, so two ways to write a key
/// compare equal ("Shift-Ctrl-p" and "ctrl-shift-p").
pub fn canon(keys: &str) -> String {
    let stroke = |s: &str| {
        let mut rest = s;
        let mut on = [false; 4];
        const NAMES: [&[&str]; 4] = [
            &["ctrl-"],
            &["shift-"],
            &["alt-"],
            &["win-", "cmd-", "super-"],
        ];
        'next: loop {
            for (i, names) in NAMES.iter().enumerate() {
                for n in *names {
                    if let Some(head) = rest.get(..n.len())
                        && head.eq_ignore_ascii_case(n)
                        && rest.len() > n.len()
                    {
                        on[i] = true;
                        rest = &rest[n.len()..];
                        continue 'next;
                    }
                }
            }
            break;
        }
        // GPUI reads "P" as Shift+P.
        on[1] |= rest.len() == 1 && rest.as_bytes()[0].is_ascii_uppercase();
        let mods: String = NAMES
            .iter()
            .zip(on)
            .filter(|(_, on)| *on)
            .map(|(n, _)| n[0])
            .collect();
        mods + &rest.to_lowercase()
    };
    keys.split_whitespace()
        .map(stroke)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The default action (without `locus::`) of a key of the shell.
pub fn default_action(keys: &str) -> Option<String> {
    let keys = canon(keys);
    // The one bound last wins.
    let mut all = workspace_defaults().into_iter().rev();
    all.find(|(k, _)| canon(k) == keys).map(|(_, a)| a)
}

/// `keymap.json` as it is changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeymapFile(Vec<Value>);

/// Whether the shell's keys are in this section.
fn is_shell(section: &Value) -> bool {
    match section.get("context") {
        None | Some(Value::Null) => true,
        Some(c) => c == WORKSPACE,
    }
}

fn full(action: &str) -> String {
    format!("locus::{action}")
}

impl KeymapFile {
    /// `Err` when the text is no keymap; it must not be written over then.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        match serde_json::from_str(text) {
            Ok(Value::Array(v)) => Ok(Self(v)),
            Ok(_) => Err("expected an array of sections".into()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn text(&self) -> String {
        let mut s = serde_json::to_string_pretty(&self.0).unwrap_or_default();
        s.push('\n');
        s
    }

    /// The shell's entries: (key, action; `None` = the key does nothing).
    fn entries(&self) -> impl Iterator<Item = (&String, Option<&str>)> {
        let shell = self.0.iter().filter(|s| is_shell(s));
        shell
            .filter_map(|s| s.get("bindings")?.as_object())
            .flat_map(|b| b.iter().map(|(k, a)| (k, a.as_str())))
    }

    /// Drops the shell's entries that `gone` picks, and the sections left empty by it.
    fn remove(&mut self, gone: impl Fn(&str, Option<&str>) -> bool) {
        self.0.retain_mut(|s| {
            if !is_shell(s) {
                return true;
            }
            let Some(b) = s.get_mut("bindings").and_then(Value::as_object_mut) else {
                return true;
            };
            let before = b.len();
            b.retain(|k, a| !gone(k, a.as_str()));
            !b.is_empty() || before == 0
        });
    }

    fn insert(&mut self, keys: &str, action: Value) {
        let own = self.0.iter_mut().find(|s| {
            s.get("context").is_some_and(|c| c == WORKSPACE)
                && s.get("bindings").is_some_and(Value::is_object)
        });
        if let Some(b) = own.and_then(|s| s.get_mut("bindings")?.as_object_mut()) {
            b.insert(keys.into(), action);
            return;
        }
        let bindings: Map<String, Value> = [(keys.to_string(), action)].into_iter().collect();
        self.0
            .push(json!({ "context": WORKSPACE, "bindings": bindings }));
    }

    /// `keys` runs `action` (without `locus::`), whatever it did before.
    pub fn bind(&mut self, keys: &str, action: &str) {
        let keys = canon(keys);
        self.remove(|k, _| canon(k) == keys);
        if default_action(&keys).as_deref() != Some(action) {
            self.insert(&keys, full(action).into());
        }
    }

    /// `keys` does nothing.
    pub fn unbind(&mut self, keys: &str) {
        let keys = canon(keys);
        self.remove(|k, _| canon(k) == keys);
        if default_action(&keys).is_some() {
            self.insert(&keys, Value::Null);
        }
    }

    /// `action` gets its default keys back, and only those.
    pub fn reset(&mut self, action: &str) {
        let full = full(action);
        self.remove(|k, a| {
            a == Some(full.as_str()) || default_action(k).as_deref() == Some(action)
        });
    }

    /// The shell's keys are the defaults again.
    pub fn reset_all(&mut self) {
        self.remove(|_, _| true);
    }

    /// The keys of the shell in use: (key, action without `locus::`), in the order they are
    /// bound; the last one of an action is shown first.
    pub fn in_use(&self) -> Vec<(String, String)> {
        let own: Vec<_> = self.entries().map(|(k, a)| (canon(k), a)).collect();
        let defaults = workspace_defaults()
            .into_iter()
            .map(|(k, a)| (canon(&k), a))
            .filter(|(k, _)| own.iter().all(|(o, _)| o != k));
        let mut out: Vec<_> = defaults.collect();
        for (k, a) in &own {
            if let Some(a) = a.and_then(|a| a.strip_prefix("locus::")) {
                out.push((k.clone(), a.to_string()));
            }
        }
        out
    }

    /// Whether `action` has other keys than by default.
    pub fn is_changed(&self, action: &str) -> bool {
        let full = full(action);
        self.entries().any(|(k, a)| {
            let default = default_action(k);
            let mine = default.as_deref() == Some(action);
            (a == Some(full.as_str())) != mine
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> KeymapFile {
        KeymapFile::parse(text).unwrap()
    }

    #[test]
    fn keys_compare_however_they_are_written() {
        assert_eq!(canon("Shift-Ctrl-p"), "ctrl-shift-p");
        assert_eq!(canon("ctrl-P"), "ctrl-shift-p");
        assert_eq!(canon("ctrl-shift-k  left"), "ctrl-shift-k left");
        assert_eq!(canon("ctrl--"), "ctrl--");
        assert_eq!(canon("ctrl-\\"), "ctrl-\\");
        assert_eq!(canon("F5"), "f5");
        assert_eq!(canon("ctrl-é"), "ctrl-é");
    }

    #[test]
    fn a_new_key_is_added_and_a_default_one_is_not_written() {
        let mut f = KeymapFile::default();
        f.bind("f9", "Run");
        assert_eq!(
            f,
            file(r#"[{"context": "Workspace", "bindings": {"f9": "locus::Run"}}]"#)
        );
        assert!(f.is_changed("Run"));
        f.unbind("f9");
        assert_eq!(f, KeymapFile::default());
        f.bind("ctrl-enter", "Run");
        assert_eq!(f, KeymapFile::default());
    }

    #[test]
    fn taking_a_key_changes_both_commands() {
        let mut f = KeymapFile::default();
        f.bind("ctrl-e", "Run");
        assert!(f.is_changed("Run") && f.is_changed("Explain"));
        assert!(!f.is_changed("Find"));
        // Back to its first owner: nothing left to write.
        f.bind("ctrl-e", "Explain");
        assert_eq!(f, KeymapFile::default());
    }

    #[test]
    fn a_default_key_is_switched_off_with_null() {
        let mut f = KeymapFile::default();
        f.unbind("ctrl-enter");
        assert_eq!(
            f,
            file(r#"[{"context": "Workspace", "bindings": {"ctrl-enter": null}}]"#)
        );
        assert!(f.is_changed("Run"));
        f.reset("Run");
        assert_eq!(f, KeymapFile::default());
    }

    #[test]
    fn reset_gives_back_a_key_another_command_took() {
        let mut f = KeymapFile::default();
        f.bind("ctrl-e", "Run");
        f.bind("f9", "Run");
        f.reset("Explain");
        assert!(!f.is_changed("Explain"));
        assert!(f.is_changed("Run"), "keeps F9");
        f.reset("Run");
        assert_eq!(f, KeymapFile::default());
    }

    #[test]
    fn what_was_written_by_hand_stays() {
        let text = r#"[
            {"context": "Grid", "bindings": {"f5": "locus::Run"}},
            {"bindings": {"Shift-Ctrl-F9": "locus::Find"}},
            {"context": "Workspace", "note": "mine", "bindings": {"f8": "locus::Find"}}
        ]"#;
        let mut f = file(text);
        f.bind("ctrl-shift-f9", "Run");
        assert_eq!(
            f,
            file(
                r#"[
                {"context": "Grid", "bindings": {"f5": "locus::Run"}},
                {"context": "Workspace", "note": "mine",
                 "bindings": {"f8": "locus::Find", "ctrl-shift-f9": "locus::Run"}}
            ]"#
            )
        );
        f.reset_all();
        assert_eq!(
            f,
            file(r#"[{"context": "Grid", "bindings": {"f5": "locus::Run"}}]"#)
        );
    }

    #[test]
    fn the_keys_in_use_are_the_defaults_with_the_changes() {
        let mut f = KeymapFile::default();
        f.bind("f9", "Run");
        f.bind("ctrl-e", "Find");
        f.unbind("ctrl-enter");
        let of = |action: &str| -> Vec<String> {
            let all = f.in_use().into_iter();
            all.filter(|(_, a)| a == action).map(|(k, _)| k).collect()
        };
        assert_eq!(of("Run"), ["f5", "f9"]);
        assert_eq!(of("Find"), ["ctrl-f", "ctrl-e"]);
        assert!(of("Explain").is_empty());
    }

    #[test]
    fn a_broken_file_is_refused() {
        assert!(KeymapFile::parse("[{").is_err());
        assert!(KeymapFile::parse("{}").is_err());
        assert_eq!(KeymapFile::parse(" \n"), Ok(KeymapFile::default()));
        let mut f = KeymapFile::default();
        f.bind("f9", "Run");
        assert_eq!(file(&f.text()), f);
    }
}
