//! Settings › General › Files and logs: read-only display of the active configuration
//! (`settings.json`) and log (`locus.log`) file paths with copy and open-folder actions.
use super::*;
use std::path::{Path, PathBuf};

/// Search keywords matched regardless of the active interface language.
const CONFIG_KEYWORDS: &str = "config configuration settings settings.json path file folder directory data appdata portable \
     設定 設定檔 位置 路徑 資料夾 配置 配置文件 路径 文件夹 設定ファイル パス 場所";
const LOG_KEYWORDS: &str = "log logs logging locus.log locus.old.log crash.log path file folder directory data appdata portable \
     日誌 紀錄 記錄 位置 路徑 資料夾 日志 文件 路径 文件夹 ログ ファイル パス 場所";

/// Reveals `path` in the OS file manager when it exists; otherwise opens its parent
/// folder when that exists. Returns `false` if neither exists on disk yet.
fn reveal_or_open(path: &Path, cx: &mut App) -> bool {
    if path.exists() {
        cx.reveal_path(path);
        return true;
    }
    if let Some(dir) = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty() && d.is_dir())
    {
        cx.open_with_system(dir);
        return true;
    }
    false
}

fn mode_note_key(override_set: bool, portable: &locus_paths::Portable) -> Option<&'static str> {
    if override_set {
        Some("set.path_mode_override")
    } else if matches!(portable, locus_paths::Portable::On(_)) {
        Some("set.path_mode_portable")
    } else {
        None
    }
}

/// Full-width read-only monospace path box matching the snippet styling in Settings › MCP.
fn path_box(id: &'static str, text: String, available: bool, cx: &App) -> AnyElement {
    let t = crate::shell::theme::tokens(cx);
    div()
        .id(id)
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .px(px(S5))
        .py(px(S3))
        .rounded(px(R_SURFACE))
        .border_1()
        .border_color(t.ln)
        .bg(t.hv)
        .font_family(crate::shell::theme::ui_mono(cx))
        .text_size(text_rem(TX_MONO))
        .text_color(if available { t.tx2 } else { t.tx4 })
        .whitespace_normal()
        .child(text)
        .test_support()
        .into_any_element()
}

struct PathSpec {
    row_id: &'static str,
    box_id: &'static str,
    copy_id: &'static str,
    open_id: &'static str,
    label_key: &'static str,
    desc_key: &'static str,
    keywords: &'static str,
    path: Option<PathBuf>,
}

impl SettingsPage {
    /// Settings › General › Files and logs.
    pub(super) fn path_sections(&self, show: Show, cx: &mut Context<Self>) -> Vec<Section> {
        let items = [
            PathSpec {
                row_id: "path-config",
                box_id: "path-config-value",
                copy_id: "path-config-copy",
                open_id: "path-config-open",
                label_key: "set.path_config",
                desc_key: "set.d_path_config",
                keywords: CONFIG_KEYWORDS,
                path: locus_paths::settings_file(),
            },
            PathSpec {
                row_id: "path-log",
                box_id: "path-log-value",
                copy_id: "path-log-copy",
                open_id: "path-log-open",
                label_key: "set.path_log",
                desc_key: "set.d_path_log",
                keywords: LOG_KEYWORDS,
                path: locus_paths::log_file(),
            },
        ];
        self.build_path_sections(&items, show, cx)
    }

    fn build_path_sections(
        &self,
        items: &[PathSpec],
        show: Show,
        cx: &mut Context<Self>,
    ) -> Vec<Section> {
        let title = t!("set.s_files").into_owned();
        let cat = Self::cat_name(Cat::General);
        let note = mode_note_key(
            locus_paths::data_dir_override_is_set(),
            locus_paths::portable(),
        )
        .map(|k| t!(k).into_owned())
        .unwrap_or_default();
        let mut section = Section::new(title.clone()).note(note.clone());

        for item in items {
            let label = t!(item.label_key).into_owned();
            let desc = t!(item.desc_key).into_owned();
            let path_text = item
                .path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| t!("set.path_unavailable").into_owned());
            let hay = format!(
                "{label} {desc} {path_text} {title} {note} {cat} {}",
                item.keywords
            );
            if !show.has(&hay) {
                continue;
            }
            section
                .rows
                .push(self.path_row(item, label, desc, path_text, cx));
        }

        (!section.rows.is_empty())
            .then_some(section)
            .into_iter()
            .collect()
    }

    fn path_row(
        &self,
        item: &PathSpec,
        label: String,
        desc: String,
        path_text: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let available = item.path.is_some();
        let copy_text = path_text.clone();
        let open_path = item.path.clone();
        let actions = h_flex()
            .gap(px(S3))
            .items_center()
            .flex_wrap()
            .child(
                btn::secondary(item.copy_id)
                    .compact()
                    .icon(crate::shell::icons::icon("copy"))
                    .label(t!("set.path_copy").into_owned())
                    .disabled(!available)
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                        crate::shell::toast::show(t!("set.path_copied").into_owned(), cx);
                    }),
            )
            .child(
                btn::secondary(item.open_id)
                    .compact()
                    .icon(crate::shell::icons::icon("folder"))
                    .label(t!("set.path_open").into_owned())
                    .disabled(!available)
                    .on_click(move |_, _, cx| {
                        let Some(ref p) = open_path else { return };
                        if !reveal_or_open(p, cx) {
                            crate::shell::toast::show(t!("set.path_missing").into_owned(), cx);
                        }
                    }),
            );
        let row = Row::new(item.row_id, label)
            .desc(desc)
            .control(actions)
            .below(path_box(item.box_id, path_text, available, cx));
        self.draw(row, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;
    use std::prelude::v1::test;

    #[test]
    fn every_path_text_exists_in_all_languages() {
        const TEXT_KEYS: &[&str] = &[
            "set.s_files",
            "set.path_config",
            "set.d_path_config",
            "set.path_log",
            "set.d_path_log",
            "set.path_copy",
            "set.path_copied",
            "set.path_open",
            "set.path_unavailable",
            "set.path_missing",
            "set.path_mode_portable",
            "set.path_mode_override",
        ];
        for k in TEXT_KEYS {
            for l in locus_settings::LANGUAGES {
                assert_ne!(t!(*k, locale = l), *k, "{l} has no {k}");
            }
        }
    }

    #[test]
    fn mode_note_reflects_override_and_portable() {
        let off = locus_paths::Portable::Off;
        let on = locus_paths::Portable::On(PathBuf::from("data"));
        let unwritable = locus_paths::Portable::Unwritable(PathBuf::from("data"));
        assert_eq!(mode_note_key(false, &off), None);
        assert_eq!(mode_note_key(false, &unwritable), None);
        assert_eq!(mode_note_key(false, &on), Some("set.path_mode_portable"));
        assert_eq!(mode_note_key(true, &off), Some("set.path_mode_override"));
        assert_eq!(mode_note_key(true, &on), Some("set.path_mode_override"));
    }

    #[gpui_kit::test]
    fn general_page_lists_config_and_log_paths(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (page, vcx) = cx.add_window_view(SettingsPage::new);
        let count = |show: Show, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                page.update(cx, |p, cx| {
                    p.path_sections(show, cx)
                        .iter()
                        .map(|s| s.rows.len())
                        .sum::<usize>()
                })
            })
        };
        assert_eq!(count(Show::Page, vcx), 2);
        assert_eq!(count(Show::Changed, vcx), 0);
        for q in ["settings.json", "config", "設定檔"] {
            assert_eq!(count(Show::Search(q), vcx), 1, "{q:?}");
        }
        for q in ["locus.log", "日誌", "ログ"] {
            assert_eq!(count(Show::Search(q), vcx), 1, "{q:?}");
        }
        assert_eq!(count(Show::Search("zzz-nothing"), vcx), 0);
    }

    #[gpui_kit::test]
    fn missing_paths_render_without_panicking(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (page, vcx) = cx.add_window_view(SettingsPage::new);
        let items = [PathSpec {
            row_id: "path-none",
            box_id: "path-none-value",
            copy_id: "path-none-copy",
            open_id: "path-none-open",
            label_key: "set.path_config",
            desc_key: "set.d_path_config",
            keywords: CONFIG_KEYWORDS,
            path: None,
        }];
        let sections = vcx
            .update(|_, cx| page.update(cx, |p, cx| p.build_path_sections(&items, Show::Page, cx)));
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].rows.len(), 1);
    }
}
