//! Settings › Shortcuts: every command with its keys. A click on a key and then another key
//! replaces it, "+" adds one; both are bound at once and kept in `keymap.json`.
use super::*;
use crate::shell::keymap::{self, keys_label};
use crate::shell::shortcuts::{command_name, commands, name_of};
use locus_core::util::keymap as km;
use locus_core::util::keymap::edit::canon;

/// The keyboard is read for a new key of `cmd`.
pub(super) struct Recording {
    cmd: Shortcut,
    /// The key that is replaced; `None` = one more.
    old: Option<String>,
    heard: Heard,
    _keys: Subscription,
}

#[derive(Clone, Debug, PartialEq)]
enum Heard {
    Nothing,
    /// It cannot be used: why.
    Refused(String),
    /// Another command has it: its name.
    Taken(String, String),
}

/// What pressing `keys` for `cmd` comes to; `Nothing` = it is free.
fn judge(m: &Modifiers, keys: &str, cmd: &str, used: &[(String, String)], cx: &App) -> Heard {
    let key = keys_label(keys);
    let last = keys.rsplit('-').next().unwrap_or_default();
    let function = last.len() > 1 && last.starts_with('f') && last[1..].parse::<u8>().is_ok();
    if m.platform {
        return Heard::Refused(t!("set.k_win").into_owned());
    }
    if !m.control && !m.alt && !function {
        return Heard::Refused(t!("set.k_plain", key = key).into_owned());
    }
    if keys == "alt-f4" || keymap::is_for_typing(keys, cx) {
        return Heard::Refused(t!("set.k_typing", key = key).into_owned());
    }
    let start = format!("{keys} ");
    if let Some((k, a)) = used.iter().find(|(k, _)| k.starts_with(&start)) {
        let (key, name) = (keys_label(k), name_of(a));
        return Heard::Refused(t!("set.k_start", key = key, name = name).into_owned());
    }
    match used.iter().rev().find(|(k, _)| k == keys) {
        Some((_, a)) if a != cmd => Heard::Taken(keys.into(), name_of(a)),
        _ => Heard::Nothing,
    }
}

impl SettingsPage {
    /// The commands with other keys than by default.
    pub(super) fn changed_keys(&self, cx: &App) -> Vec<Shortcut> {
        let file = keymap::file(cx);
        let all = commands().map(|(c, _)| c);
        all.filter(|c| file.is_changed(c.name())).collect()
    }

    /// Listens for a key for `cmd`, instead of `old` if there is one.
    pub(super) fn record_key(
        &mut self,
        cmd: Shortcut,
        old: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let me = cx.entity().downgrade();
        let here = window.window_handle();
        // Before the key does what it is bound to now.
        let keys = cx.intercept_keystrokes(move |ev, window, cx| {
            if window.window_handle() == here
                && let Ok(true) = me.update(cx, |p, cx| p.heard_key(&ev.keystroke, window, cx))
            {
                cx.stop_propagation();
            }
        });
        self.recording = Some(Recording {
            cmd,
            old,
            heard: Heard::Nothing,
            _keys: keys,
        });
        self.record_focus.focus(window, cx);
        cx.notify();
    }

    /// Returns false when the key is not for us.
    fn heard_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.record_focus.contains_focused(window, cx);
        let Some(rec) = &mut self.recording else {
            return false;
        };
        if !here {
            self.stop_recording(cx);
            return false;
        }
        let plain = k.modifiers == Modifiers::default();
        if plain && k.key == "escape" {
            self.stop_recording(cx);
            self.focus.focus(window, cx);
            return true;
        }
        if let Heard::Taken(keys, _) = &rec.heard
            && plain
            && k.key == "enter"
        {
            let keys = keys.clone();
            self.take_key(keys, window, cx);
            return true;
        }
        let keys = canon(&keymap::stroke(&k.modifiers, &k.key));
        let used = keymap::file(cx).in_use();
        rec.heard = judge(&k.modifiers, &keys, rec.cmd.name(), &used, cx);
        if rec.heard == Heard::Nothing {
            self.take_key(keys, window, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            cx.notify();
        }
    }

    /// Binds `keys` to the command that is listened for.
    fn take_key(&mut self, keys: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rec) = self.recording.take() else {
            return;
        };
        keymap::edit(cx, |f| {
            if let Some(old) = rec.old.filter(|o| *o != keys) {
                f.unbind(&old);
            }
            f.bind(&keys, rec.cmd.name());
        });
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Every command and its keys.
    pub(super) fn shortcut_sections(&self, show: Show, cx: &mut Context<Self>) -> Vec<Section> {
        let cat = Self::cat_name(Cat::Shortcuts);
        let file = keymap::file(cx);
        let used = file.in_use();
        let mut out: Vec<(&str, Section)> = Vec::new();
        let mut add = |group: &'static str, row: AnyElement| {
            match out.iter_mut().find(|(g, _)| *g == group) {
                Some((_, s)) => s.rows.push(row),
                None => {
                    let mut s = Section::new(t!(group).into_owned());
                    s.rows.push(row);
                    out.push((group, s));
                }
            };
        };
        for (cmd, group) in commands() {
            let label = command_name(cmd);
            // Shown first is what is bound last.
            let mine = used.iter().rev().filter(|(_, a)| a == cmd.name());
            let keys: Vec<String> = mine.map(|(k, _)| k.clone()).collect();
            let fixed = match cmd {
                Shortcut::Cancel => Some("escape"),
                Shortcut::RenameObject => Some(km::TREE_DEFAULTS[0].0),
                _ => None,
            };
            let texts: Vec<String> = fixed
                .into_iter()
                .chain(keys.iter().map(String::as_str))
                .map(keys_label)
                .collect();
            let changed = file.is_changed(cmd.name());
            let listed = match show {
                Show::Changed => changed,
                _ => show.has(&format!("{label} {} {} {cat}", texts.join(" "), t!(group))),
            };
            if !listed {
                continue;
            }
            let rec = self.recording.as_ref().filter(|r| r.cmd == cmd);
            let mut chips = h_flex()
                .gap(px(S2))
                .items_center()
                .flex_wrap()
                .justify_end();
            chips = chips.children(fixed.map(|k| self.key_text(keys_label(k), cx)));
            for k in keys {
                let on = rec.is_some_and(|r| r.old.as_ref() == Some(&k));
                chips = chips.child(self.key_chip(cmd, k, on, cx));
            }
            let name = cmd.name();
            chips = chips.child(
                btn::icon(
                    SharedString::from(format!("key-add-{name}")),
                    crate::shell::icons::icon("plus"),
                )
                .compact()
                .selected(rec.is_some_and(|r| r.old.is_none()))
                .tooltip(t!("set.k_add").into_owned())
                .on_click(
                    cx.listener(move |this, _, window, cx| this.record_key(cmd, None, window, cx)),
                ),
            );
            let mut row = Row::new(format!("key-{name}"), label)
                .tight()
                .keys(cmd, changed)
                .control(chips);
            if let Some(rec) = rec {
                row = row.below(self.listening(rec, cx));
            }
            let row = self.draw(row, cx);
            add(group, row);
        }
        // Keys that stay as they are.
        for (group, label, keys) in [
            ("set.k_edit", "sp.k_copy", keys_label("ctrl-c")),
            (
                "set.k_spaces",
                "sp.k_space",
                "Ctrl+1…9 / Ctrl+Shift+1…9".into(),
            ),
        ] {
            let label = t!(label).into_owned();
            if show.has(&format!("{label} {keys} {} {cat}", t!(group))) {
                let text = self.key_text(keys, cx);
                let row = Row::new(label.clone(), label).tight().control(text);
                let row = self.draw(row, cx);
                add(group, row);
            }
        }
        out.into_iter().map(|(_, s)| s).collect()
    }

    /// A key that cannot be changed.
    fn key_text(&self, text: String, cx: &App) -> Div {
        let t = crate::shell::theme::tokens(cx);
        div()
            .flex_none()
            .px(px(S4))
            .py(px(S1))
            .font_family(crate::shell::theme::ui_mono(cx))
            .text_size(text_rem(TX_MONO))
            .text_color(t.tx3)
            .child(text)
    }

    /// A key of `cmd`: a click changes it, the cross takes it away.
    fn key_chip(&self, cmd: Shortcut, keys: String, on: bool, cx: &mut Context<Self>) -> Div {
        let t = crate::shell::theme::tokens(cx);
        let text = keys_label(&keys);
        let id = format!("{}-{keys}", cmd.name());
        let (k1, k2) = (keys.clone(), keys);
        h_flex()
            .flex_none()
            .h(px(H_COMPACT))
            .items_center()
            .rounded(px(R_CONTROL))
            .bg(if on { t.on } else { t.hv })
            .child(
                h_flex()
                    .id(SharedString::from(format!("key-chip-{id}")))
                    .h_full()
                    .pl(px(S4))
                    .pr(px(S2))
                    .items_center()
                    .cursor_pointer()
                    .font_family(crate::shell::theme::ui_mono(cx))
                    .text_size(text_rem(TX_MONO))
                    .text_color(t.tx2)
                    .hover(|s| s.text_color(t.tx1))
                    .tooltip(tip(t!("set.k_change").into_owned()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.record_key(cmd, Some(k1.clone()), window, cx)
                    }))
                    .child(text.clone())
                    .test_support(),
            )
            .child(
                div()
                    .id(SharedString::from(format!("key-cut-{id}")))
                    .h_full()
                    .w(px(S6 + S2))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(t.tx4)
                    .hover(|s| s.text_color(t.tx1))
                    .tooltip(tip(t!("set.k_remove", key = text).into_owned()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.stop_recording(cx);
                        keymap::edit(cx, |f| f.unbind(&k2));
                        cx.notify();
                    }))
                    .child(crate::shell::icons::icon("x").size(px(10.)))
                    .test_support(),
            )
    }

    /// Under the row while the keyboard is read: what to do, or what is wrong with the key.
    fn listening(&self, rec: &Recording, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = crate::shell::theme::tokens(cx);
        let (text, color) = match &rec.heard {
            Heard::Nothing => (t!("set.k_press").into_owned(), t.tx2),
            Heard::Refused(why) => (why.clone(), t.yel_text),
            Heard::Taken(keys, name) => (
                t!("set.k_taken", key = keys_label(keys), name = name).into_owned(),
                t.yel_text,
            ),
        };
        let take = match &rec.heard {
            Heard::Taken(keys, _) => Some(keys.clone()),
            _ => None,
        };
        h_flex()
            .id("key-listening")
            .track_focus(&self.record_focus)
            .w_full()
            .px(px(S5))
            .py(px(S3))
            .gap(px(S3))
            .items_center()
            .flex_wrap()
            .rounded(px(R_CONTROL))
            .border_1()
            .border_color(t.acc)
            .child(
                div()
                    .flex_1()
                    // The two buttons go below a long question instead of squeezing it.
                    .min_w(px(240.))
                    .whitespace_normal()
                    .text_color(color)
                    .child(text),
            )
            .child(
                h_flex()
                    .flex_none()
                    .ml_auto()
                    .gap(px(S3))
                    .children(take.map(|keys| {
                        btn::primary("key-take")
                            .compact()
                            .label(t!("set.k_take").into_owned())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.take_key(keys.clone(), window, cx)
                            }))
                    }))
                    .child(
                        btn::ghost("key-cancel")
                            .compact()
                            .label(t!("set.k_cancel").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| this.stop_recording(cx))),
                    ),
            )
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;
    // `super::*` brings GPUI's `test` macro.
    use std::prelude::v1::test;

    fn heard(keys: &str, cmd: &str, cx: &App) -> Heard {
        let k = Keystroke::parse_with_os(keys, OperatingSystem::Windows).unwrap();
        let used = keymap::file(cx).in_use();
        judge(&k.modifiers, keys, cmd, &used, cx)
    }

    #[gpui_kit::test]
    fn a_key_is_free_taken_or_refused(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            keymap::init(cx);
            for free in ["f9", "shift-f9", "alt-x", "ctrl-shift-y", "ctrl-enter"] {
                assert_eq!(heard(free, "Run", cx), Heard::Nothing, "{free}");
            }
            assert_eq!(
                heard("ctrl-e", "Run", cx),
                Heard::Taken("ctrl-e".into(), command_name(Shortcut::Explain))
            );
            // Typing, the clipboard, the grid's own, the start of Ctrl+Shift+K ←, the system's.
            for no in [
                "a",
                "shift-a",
                "enter",
                "delete",
                "ctrl-c",
                "ctrl-v",
                "ctrl-z",
                "ctrl-a",
                "f2",
                "ctrl-shift-k",
                "alt-f4",
                "win-e",
            ] {
                let h = heard(no, "Run", cx);
                assert!(matches!(h, Heard::Refused(_)), "{no}: {h:?}");
            }
        });
    }
}
