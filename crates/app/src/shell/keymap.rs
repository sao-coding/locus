//! Keyboard shortcuts as GPUI actions: the `locus::*` actions, their default
//! bindings (table in `locus_core::util::keymap`), the user's `keymap.json`, and the
//! key text the palette and Settings show (read from the live keymap, so it
//! always matches what the keyboard does).
//!
//! Every shell action is handled on the shell's root element (key context
//! `Workspace`); actions bubble up to it from the focused element. The
//! results grid's keys are handled by the query tab (context `Grid`).
use super::*;
use km::edit::KeymapFile;
use locus_core::util::keymap as km;
use std::rc::Rc;

macro_rules! commands {
    ($($name:ident),* $(,)?) => {
        /// The shell's actions (`locus::Run`, ...).
        pub(crate) mod act {
            gpui_kit::actions!(locus, [
                $($name,)*
                /// Esc: cancel / close / leave the maximised pane, in `esc_step` order.
                Escape,
                Space1, Space2, Space3, Space4, Space5, Space6, Space7, Space8, Space9,
                GridCopy, GridCopyColumns, GridExtendUp, GridExtendDown, GridExtendLeft,
                GridExtendRight, GridEdit, GridDeleteRows, GridShowValue,
                /// Tab in the SQL editor: accept the highlighted completion (popup open) or indent.
                AcceptCompletion,
                /// Shift+Tab while a snippet is being filled in: the previous tab stop.
                PrevSnippetStop,
                /// Esc while a snippet is being filled in: leave snippet mode.
                ExitSnippet,
            ]);
        }

        impl Shortcut {
            /// The action that runs this command (for its key text).
            pub(crate) fn action(self) -> Box<dyn Action> {
                match self {
                    $(Shortcut::$name => Box::new(act::$name),)*
                    Shortcut::Space(i) => space_action(i),
                }
            }

            /// The name of its action, without `locus::`.
            pub(crate) fn name(self) -> &'static str {
                const SPACES: [&str; 9] = [
                    "Space1", "Space2", "Space3", "Space4", "Space5", "Space6", "Space7", "Space8",
                    "Space9",
                ];
                match self {
                    $(Shortcut::$name => stringify!($name),)*
                    Shortcut::Space(i) => SPACES[i.min(8)],
                }
            }
        }

        /// Every shell action's handler, on the root element.
        pub(crate) fn register(el: Div, cx: &mut Context<Locus>) -> Div {
            el
                $(.on_action(cx.listener(|this, _: &act::$name, w, cx| {
                    this.on_shortcut(Shortcut::$name, false, w, cx)
                })))*
                .on_action(cx.listener(|this, _: &act::Escape, w, cx| {
                    this.on_shortcut(Shortcut::Cancel, true, w, cx)
                }))
                .on_action(cx.listener(|this, _: &act::Space1, w, cx| this.on_shortcut(Shortcut::Space(0), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space2, w, cx| this.on_shortcut(Shortcut::Space(1), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space3, w, cx| this.on_shortcut(Shortcut::Space(2), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space4, w, cx| this.on_shortcut(Shortcut::Space(3), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space5, w, cx| this.on_shortcut(Shortcut::Space(4), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space6, w, cx| this.on_shortcut(Shortcut::Space(5), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space7, w, cx| this.on_shortcut(Shortcut::Space(6), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space8, w, cx| this.on_shortcut(Shortcut::Space(7), false, w, cx)))
                .on_action(cx.listener(|this, _: &act::Space9, w, cx| this.on_shortcut(Shortcut::Space(8), false, w, cx)))
        }

        /// Names of every action (for docs/keymap.md and the tests).
        #[cfg_attr(not(test), expect(dead_code, reason = "only the tests read it"))]
        pub(crate) const ACTION_NAMES: &[&str] = &[
            $(stringify!($name),)* "Escape",
            "Space1", "Space2", "Space3", "Space4", "Space5", "Space6", "Space7", "Space8", "Space9",
            "GridCopy", "GridCopyColumns", "GridExtendUp", "GridExtendDown", "GridExtendLeft",
            "GridExtendRight", "GridEdit", "GridDeleteRows", "GridShowValue", "AcceptCompletion",
            "PrevSnippetStop", "ExitSnippet",
        ];
    };
}

commands!(
    Run,
    RunStatement,
    RunScript,
    Cancel,
    NewTab,
    NewWindow,
    CloseTab,
    NextTab,
    PrevTab,
    NextSpace,
    OpenFile,
    Save,
    SaveAs,
    Palette,
    Settings,
    Export,
    ImportData,
    ImportDbeaver,
    PrevSpace,
    FindSpace,
    ToggleSidebar,
    IconSidebar,
    SwapSides,
    SplitRight,
    SplitLeft,
    SplitUp,
    SplitDown,
    ClosePane,
    NextPane,
    PrevPane,
    ToggleSchema,
    Format,
    Find,
    Replace,
    Explain,
    ExplainAnalyze,
    History,
    LockAllProd,
    OpenDiagram,
    BindFolder,
    UnbindFolder,
    ToggleZoom,
    NewSplit,
    Unsplit,
    TxCommit,
    TxRollback,
    TxMode,
    SaveQuery,
    OpenSaved,
    ShowVariables,
    ToggleGit,
    GitCommit,
    GitPull,
    GitPush,
    GitFetch,
    GitSwitchBranch,
    GitRefresh,
    RenameObject,
    OpenObject,
);

fn space_action(i: usize) -> Box<dyn Action> {
    match i {
        0 => Box::new(act::Space1),
        1 => Box::new(act::Space2),
        2 => Box::new(act::Space3),
        3 => Box::new(act::Space4),
        4 => Box::new(act::Space5),
        5 => Box::new(act::Space6),
        6 => Box::new(act::Space7),
        7 => Box::new(act::Space8),
        _ => Box::new(act::Space9),
    }
}

fn binding(
    keys: &str,
    action: Box<dyn Action>,
    context: Option<&str>,
    cx: &App,
) -> Result<KeyBinding, String> {
    let pred = match context {
        Some(c) => Some(Rc::new(
            KeyBindingContextPredicate::parse(c).map_err(|e| format!("context \"{c}\": {e}"))?,
        )),
        None => None,
    };
    KeyBinding::load(keys, action, pred, false, None, cx).map_err(|e| format!("\"{keys}\": {e}"))
}

/// The default bindings, built from `locus_core::util::keymap::default_bindings`.
pub(crate) fn defaults(cx: &App) -> Vec<KeyBinding> {
    km::default_bindings()
        .into_iter()
        .map(|(ctx, keys, name)| {
            let action = cx
                .build_action(&format!("locus::{name}"), None)
                .unwrap_or_else(|e| panic!("default action locus::{name}: {e}"));
            binding(&keys, action, Some(&ctx), cx)
                .unwrap_or_else(|e| panic!("default binding {keys}: {e}"))
        })
        .collect()
}

/// The user's bindings; `Err` for each entry that cannot be used.
/// A binding in context `Workspace` is mirrored like the defaults.
pub(crate) fn user(json: &str, cx: &App) -> (Vec<KeyBinding>, Vec<String>) {
    let (entries, mut errs) = km::parse_user(json);
    let mut out = Vec::new();
    for e in entries {
        let contexts: Vec<Option<String>> = match e.context.as_deref() {
            Some(km::WORKSPACE) => km::workspace_contexts().into_iter().map(Some).collect(),
            c => vec![c.map(str::to_string)],
        };
        // A default key given to another command: switched off first, or its first command
        // would still show it as its own.
        let shell = matches!(e.context.as_deref(), None | Some(km::WORKSPACE));
        let taken = shell && e.action.is_some() && km::edit::default_action(&e.keys).is_some();
        for ctx in contexts {
            if taken && let Ok(b) = binding(&e.keys, Box::new(NoAction {}), ctx.as_deref(), cx) {
                out.push(b);
            }
            let action: Box<dyn Action> = match &e.action {
                None => Box::new(NoAction {}),
                Some(name) => match cx.build_action(name, None) {
                    Ok(a) => a,
                    Err(err) => {
                        errs.push(format!("\"{}\": {err}", e.keys));
                        break;
                    }
                },
            };
            match binding(&e.keys, action, ctx.as_deref(), cx) {
                Ok(b) => out.push(b),
                Err(err) => {
                    errs.push(err);
                    break;
                }
            }
        }
    }
    (out, errs)
}

/// The shell's bindings: what the user's file says, and where they stand among the app's.
#[derive(Default)]
struct ShellKeys {
    file: KeymapFile,
    at: usize,
    len: usize,
}
impl Global for ShellKeys {}

/// Binds the defaults, then `<data dir>/keymap.json` if there is one. Call after
/// `gpui_kit::init` (at the same context depth, later bindings win). Returns the
/// problems with the user's file (logged here; the caller shows a toast).
pub(crate) fn init(cx: &mut App) -> Vec<String> {
    crate::connections::form::bind_keys(cx);
    apply(&read_file().unwrap_or_default(), cx)
}

/// The text of the user's file; empty when there is none.
fn read_file() -> std::io::Result<String> {
    // A test must not read or write the keys of whoever runs it.
    let path = locus_paths::keymap_file().filter(|_| !cfg!(test));
    match path.map(std::fs::read_to_string) {
        None => Ok(String::new()),
        Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Some(r) => r,
    }
}

fn write_file(text: &str) -> std::io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    let path = locus_paths::keymap_file()
        .ok_or_else(|| std::io::Error::other("there is no data folder"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    locus_settings::write_atomic(&path, text.as_bytes())
}

/// Binds the defaults and the user's `text` in place of what was bound before. The bindings
/// of gpui-kit and others stay where they were, as their order decides who wins.
fn apply(text: &str, cx: &mut App) -> Vec<String> {
    let mut all: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
    let (at, len) = cx
        .try_global::<ShellKeys>()
        .map_or((all.len(), 0), |k| (k.at, k.len));
    let mut ours = defaults(cx);
    let (own, errs) = match text.trim() {
        "" => Default::default(),
        text => user(text, cx),
    };
    ours.extend(own);
    let keys = ShellKeys {
        file: KeymapFile::parse(text).unwrap_or_default(),
        at,
        len: ours.len(),
    };
    all.splice(at..at + len, ours);
    cx.clear_key_bindings();
    cx.bind_keys(all);
    cx.set_global(keys);
    for e in &errs {
        log::warn!("keymap.json: {e}");
    }
    errs
}

/// The user's keys as last read.
pub(crate) fn file(cx: &App) -> KeymapFile {
    cx.try_global::<ShellKeys>()
        .map(|k| k.file.clone())
        .unwrap_or_default()
}

/// Changes the user's `keymap.json` and binds its keys at once. It is read again first: it may
/// have been edited by hand since. Returns the text it had, for "Undo"; `None` when it could
/// not be changed, which is said in a toast.
pub(crate) fn edit(cx: &mut App, change: impl FnOnce(&mut KeymapFile)) -> Option<String> {
    let old = read_file();
    #[cfg(test)]
    let old = old.map(|_| file(cx).text());
    let done = old.map_err(|e| e.to_string()).and_then(|old| {
        let mut f = KeymapFile::parse(&old)?;
        change(&mut f);
        let text = f.text();
        write_file(&text).map_err(|e| e.to_string())?;
        apply(&text, cx);
        Ok(old)
    });
    match done {
        Ok(old) => Some(old),
        Err(e) => {
            log::warn!("keymap.json could not be changed: {e}");
            crate::shell::toast::show(t!("keymap.not_changed", msg = e).into_owned(), cx);
            None
        }
    }
}

/// Whether `keys` already does something while typing or in a table, which a command would
/// take away: the text input's own keys (copy, undo, move by word, ...) and the grid's.
pub(crate) fn is_for_typing(keys: &str, cx: &App) -> bool {
    use km::edit::canon;
    if km::edit::default_action(keys).is_some() {
        return false;
    }
    let mut fixed = km::GRID_DEFAULTS.iter().chain(km::TREE_DEFAULTS);
    if fixed.any(|(k, _)| canon(k) == keys) {
        return true;
    }
    let (at, len) = cx
        .try_global::<ShellKeys>()
        .map_or((usize::MAX, 0), |k| (k.at, k.len));
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let mut others = keymap
        .bindings()
        .enumerate()
        .filter(|(i, _)| *i < at || *i >= at.saturating_add(len));
    others.any(|(_, b)| {
        b.predicate().is_some_and(|p| p.to_string() == "Input")
            && matches!(b.keystrokes(), [k] if canon(&stroke(k.modifiers(), k.key())) == keys)
    })
}

/// A keystroke as `keymap.json` writes it.
pub(crate) fn stroke(m: &Modifiers, key: &str) -> String {
    let on = |on: bool, s: &'static str| if on { s } else { "" };
    format!(
        "{}{}{}{}{key}",
        on(m.control, "ctrl-"),
        on(m.shift, "shift-"),
        on(m.alt, "alt-"),
        on(m.platform, "win-"),
    )
}

/// The text of a key of `keymap.json` ("ctrl-shift-k left" → "Ctrl+Shift+K ←").
pub(crate) fn keys_label(keys: &str) -> String {
    let label = |s: &str| {
        Keystroke::parse_with_os(s, OperatingSystem::Windows)
            .map_or_else(|_| s.to_string(), |k| keystroke_text(&k.modifiers, &k.key))
    };
    keys.split(' ').map(label).collect::<Vec<_>>().join(" ")
}

/// `text` and the key of `s` in brackets; just `text` while it has none.
pub(crate) fn with_key(text: impl AsRef<str>, s: Shortcut, cx: &App) -> String {
    format!("{}{}", text.as_ref(), in_brackets(&first_key(s, cx)))
}

/// The key of `s` for the right end of a menu row; `None` while it has none.
pub(crate) fn menu_key(s: Shortcut, cx: &App) -> Option<SharedString> {
    Some(first_key(s, cx))
        .filter(|k| !k.is_empty())
        .map(Into::into)
}

/// The key of `s` in brackets, for the middle of a sentence.
pub(crate) fn key_note(s: Shortcut, cx: &App) -> String {
    in_brackets(&first_key(s, cx))
}

pub(crate) fn in_brackets(keys: &str) -> String {
    if keys.is_empty() {
        String::new()
    } else if rust_i18n::locale().starts_with("zh") {
        format!("（{keys}）")
    } else {
        format!(" ({keys})")
    }
}

/// "Ctrl+Shift+K ←" for one binding.
fn binding_text(b: &KeyBinding) -> String {
    b.keystrokes()
        .iter()
        .map(|k| keystroke_text(k.modifiers(), k.key()))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn keystroke_text(m: &Modifiers, key: &str) -> String {
    let mut s = String::new();
    if m.control {
        s.push_str("Ctrl+");
    }
    if m.shift {
        s.push_str("Shift+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    let k = match key {
        "enter" => "Enter".to_string(),
        "escape" => "Esc".to_string(),
        "pagedown" => "PgDn".to_string(),
        "pageup" => "PgUp".to_string(),
        "tab" => "Tab".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "space" => "Space".to_string(),
        k => k.to_uppercase(),
    };
    s.push_str(&k);
    s
}

/// Every key of `actions` in the live keymap, highest precedence first, without
/// repeats ("Ctrl+K / Ctrl+Shift+P"); empty when unbound.
pub(crate) fn keys_text(actions: &[&dyn Action], cx: &App) -> String {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let mut out: Vec<String> = Vec::new();
    for a in actions {
        for b in keymap.bindings_for_action(*a).rev() {
            let t = binding_text(b);
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out.join(" / ")
}

/// The highest-precedence key of a command ("" when unbound).
pub(crate) fn first_key(s: Shortcut, cx: &App) -> String {
    let a = s.action();
    keys_text(&[a.as_ref()], cx)
        .split(" / ")
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The keys of Space `i` ("Ctrl+2 / Ctrl+Shift+2"), without the symbols Ctrl+Shift+digit
/// arrives as. Empty from the tenth on.
pub(crate) fn space_keys(i: usize, cx: &App) -> String {
    if i >= 9 {
        return String::new();
    }
    keys_text(&[space_action(i).as_ref()], cx)
        .split(" / ")
        .filter(|k| k.ends_with(|c: char| c.is_alphanumeric()))
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Key text of a palette command (Cancel also lists Esc).
pub(crate) fn command_keys(s: Shortcut, cx: &App) -> String {
    let a = s.action();
    if s == Shortcut::Cancel {
        keys_text(&[&act::Escape, a.as_ref()], cx)
    } else {
        keys_text(&[a.as_ref()], cx)
    }
}

#[cfg(test)]
mod tests;
