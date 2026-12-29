//! What Settings holds: the categories, the settings with their texts, and for each setting
//! its value, its default and what it depends on.
use super::fonts::Place;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cat {
    General,
    Appearance,
    /// Font and size of the editor, the result grid and the interface (`fonts`).
    Fonts,
    /// The buttons beside Run (`tools`).
    Toolbar,
    /// Every command and its keys (`keys`).
    Shortcuts,
    Editor,
    Queries,
    /// "Writes and transactions".
    Production,
    /// Every Space, each opening its popover (`manage`).
    Spaces,
    /// Every saved connection, each opening its dialog (`manage`).
    Connections,
    Git,
    /// The built-in MCP server (`crate::mcp::page`).
    Mcp,
    /// Logo, name, version, licence and updates.
    About,
}

/// (category, name, icon, group), in the order of the list on the left.
pub(crate) const CATS: &[(Cat, &str, &str, &str)] = &[
    (Cat::General, "sp.cat_general", "gear", "set.g_personal"),
    (
        Cat::Appearance,
        "sp.cat_appearance",
        "sun",
        "set.g_personal",
    ),
    (Cat::Fonts, "font.cat", "case-sensitive", "set.g_personal"),
    (Cat::Toolbar, "tools.cat", "shapes", "set.g_personal"),
    (Cat::Shortcuts, "sp.cat_shortcuts", "zap", "set.g_personal"),
    (Cat::Editor, "sp.cat_editor", "query", "set.g_query"),
    (Cat::Queries, "sp.cat_queries", "table", "set.g_query"),
    (Cat::Production, "sp.cat_production", "lock", "set.g_query"),
    (Cat::Spaces, "sp.cat_spaces", "layers", "set.g_sources"),
    (
        Cat::Connections,
        "sp.cat_connections",
        "database",
        "set.g_sources",
    ),
    (Cat::Git, "git.set_cat", "git-branch", "set.g_sources"),
    (Cat::Mcp, "sp.cat_mcp", "link", "set.g_sources"),
    (Cat::About, "sp.cat_about", "info", ""),
];

/// What a setting changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ctl {
    Language,
    NewTabPos,
    Theme,
    Material,
    Translucency,
    SpaceTint,
    TabsSide,
    Motion,
    GridStripes,
    FontFamily(Place),
    FontSize(Place),
    Ligatures,
    Toolbar,
    FormatCase,
    FormatIndent,
    ParamEnabled,
    ParamColon,
    ParamAt,
    ParamDollar,
    ParamAnon,
    RowLimit,
    RowsCap,
    Count,
    PageIdle,
    AutoPlan,
    ConfirmNonprod,
    ProdManualTx,
    TxIdle,
    GitPath,
    GitPull,
    GitAutoFetch,
    GitSecretScan,
    Mcp,
    McpPort,
    UpdateCheck,
    UpdateDownload,
    UpdateBeta,
}

/// One setting on its page. Texts are locale keys.
pub(super) struct Def {
    pub cat: Cat,
    /// Title of its section; empty = none.
    pub sec: &'static str,
    pub label: &'static str,
    /// The line under the label; empty = none.
    pub desc: &'static str,
    /// Longer explanation behind the (i) button; empty = none.
    pub more: &'static str,
    /// Words the search also finds it by, whatever the language.
    pub words: &'static str,
    pub ctl: Ctl,
}

const fn d(
    cat: Cat,
    sec: &'static str,
    ctl: Ctl,
    label: &'static str,
    desc: &'static str,
    words: &'static str,
) -> Def {
    Def {
        cat,
        sec,
        label,
        desc,
        more: "",
        words,
        ctl,
    }
}

impl Def {
    const fn more(mut self, key: &'static str) -> Self {
        self.more = key;
        self
    }
}

/// Only Windows has an animation setting that Locus follows.
const MOTION_MORE: &str = if cfg!(windows) { "set.m_motion" } else { "" };

/// Every setting. A page shows its settings in this order, one section per `sec`.
#[rustfmt::skip]
pub(super) const DEFS: &[Def] = &[
    d(Cat::General, "", Ctl::Language, "lang.label", "sp.d_language", "language locale"),
    d(Cat::General, "set.s_tabs", Ctl::NewTabPos, "sp.new_tab_pos", "sp.d_new_tab_pos", "tab pinned").more("set.m_new_tab_pos"),

    d(Cat::Appearance, "", Ctl::Theme, "settings.theme", "", "theme dark light mode"),
    d(Cat::Appearance, "set.s_layout", Ctl::TabsSide, "set.sides", "set.d_sides", "swap sides sidebar left right layout panel schema tabs 左右"),
    d(Cat::Appearance, "set.s_window", Ctl::Material, "settings.material", "sp.d_material", "acrylic mica glass blur frosted 毛玻璃 壓克力 亚克力"),
    d(Cat::Appearance, "set.s_window", Ctl::Translucency, "t0.translucency", "t3.d_translucency", "transparency glass 毛玻璃"),
    d(Cat::Appearance, "set.s_window", Ctl::SpaceTint, "shell.space_tint", "shell.space_tint_note", "color colour tint"),
    d(Cat::Appearance, "set.s_motion", Ctl::Motion, "settings.motion", "sp.d_motion", "motion animation reduce").more(MOTION_MORE),
    d(Cat::Appearance, "set.s_grid", Ctl::GridStripes, "settings.stripes", "sp.d_stripes", "zebra stripes 斑馬紋 斑马纹"),

    d(Cat::Fonts, "font.editor_name", Ctl::FontFamily(Place::Editor), "font.family", "font.editor_desc", "font monospace 字體"),
    d(Cat::Fonts, "font.editor_name", Ctl::FontSize(Place::Editor), "font.size", "font.editor_size_desc", "font size 字體 字型大小"),
    d(Cat::Fonts, "font.editor_name", Ctl::Ligatures, "font.ligatures", "font.ligatures_desc", "font ligatures"),
    d(Cat::Fonts, "font.grid_name", Ctl::FontFamily(Place::Grid), "font.family", "font.grid_desc", "font 字體"),
    d(Cat::Fonts, "font.grid_name", Ctl::FontSize(Place::Grid), "font.size", "font.grid_size_desc", "font size 字體 字型大小"),
    d(Cat::Fonts, "font.ui_name", Ctl::FontFamily(Place::Ui), "font.family", "font.ui_desc", "font 字體"),
    d(Cat::Fonts, "font.ui_name", Ctl::FontSize(Place::Ui), "font.size", "", "font size 字體 字型大小"),

    d(Cat::Toolbar, "", Ctl::Toolbar, "tools.label", "tools.desc", "toolbar buttons customize 按鈕 按钮"),

    d(Cat::Editor, "set.s_format", Ctl::FormatCase, "format.setting_keywords", "sp.d_fmt_case", "format upper case"),
    d(Cat::Editor, "set.s_format", Ctl::FormatIndent, "format.setting_indent", "sp.d_fmt_indent", "format indent"),
    d(Cat::Editor, "set.s_params", Ctl::ParamEnabled, "sp.param_enabled", "sp.d_param_enabled", "parameter variable 變數 变量"),
    d(Cat::Editor, "set.s_params", Ctl::ParamColon, "sp.param_colon", "sp.d_param_colon", "parameter"),
    d(Cat::Editor, "set.s_params", Ctl::ParamAt, "sp.param_at", "sp.d_param_at", "parameter").more("set.m_param_at"),
    d(Cat::Editor, "set.s_params", Ctl::ParamDollar, "sp.param_dollar", "sp.d_param_dollar", "parameter").more("set.m_param_dollar"),
    d(Cat::Editor, "set.s_params", Ctl::ParamAnon, "sp.param_anon", "sp.d_param_anon", "parameter").more("set.m_param_anon"),

    d(Cat::Queries, "set.s_rows", Ctl::RowLimit, "settings.row_limit", "settings.row_limit_note", "limit"),
    d(Cat::Queries, "set.s_rows", Ctl::RowsCap, "settings.rows_cap", "sp.d_cap", "memory cap"),
    d(Cat::Queries, "set.s_paging", Ctl::Count, "settings.count", "sp.d_count", "count total"),
    d(Cat::Queries, "set.s_paging", Ctl::PageIdle, "settings.page_idle", "sp.d_idle", "cursor idle"),
    d(Cat::Queries, "set.s_plan", Ctl::AutoPlan, "settings.auto_plan", "sp.d_auto_plan", "explain plan").more("set.m_auto_plan"),

    d(Cat::Production, "set.s_confirm", Ctl::ConfirmNonprod, "prod.setting_confirm", "prod.setting_note", "write confirm 正式"),
    d(Cat::Production, "set.s_tx", Ctl::ProdManualTx, "txn.setting_prod_manual", "txn.setting_prod_manual_note", "transaction commit rollback 正式"),
    d(Cat::Production, "set.s_tx", Ctl::TxIdle, "txn.setting_idle", "txn.setting_idle_note", "transaction idle timeout"),

    d(Cat::Git, "set.s_git_exe", Ctl::GitPath, "git.set_path", "git.set_path_note", "git.exe path"),
    d(Cat::Git, "set.s_git_sync", Ctl::GitPull, "git.set_pull", "git.set_pull_note", "git pull rebase merge"),
    d(Cat::Git, "set.s_git_sync", Ctl::GitAutoFetch, "git.set_fetch", "git.set_fetch_note", "git fetch"),
    d(Cat::Git, "set.s_git_commit", Ctl::GitSecretScan, "git.set_scan", "git.set_scan_note", "git secret commit password"),

    d(Cat::Mcp, "set.s_server", Ctl::Mcp, "mcp.enable", "mcp.enable_note", "mcp ai claude cursor"),
    d(Cat::Mcp, "set.s_server", Ctl::McpPort, "mcp.port", "mcp.port_note", "mcp port"),

    d(Cat::About, "set.s_updates", Ctl::UpdateCheck, "upd.auto", "upd.auto_note", "update"),
    d(Cat::About, "set.s_updates", Ctl::UpdateDownload, "upd.auto_download", "upd.auto_download_note", "update download"),
    d(Cat::About, "set.s_updates", Ctl::UpdateBeta, "upd.beta", "upd.beta_note", "update beta rc"),
];

pub(super) fn def(ctl: Ctl) -> Option<&'static Def> {
    DEFS.iter().find(|x| x.ctl == ctl)
}

/// Copies `from`'s value of `field`s to `to`.
macro_rules! copy {
    ($from:ident, $to:ident, $($f:ident),+) => {{ $($to.$f = $from.$f.clone();)+ }};
}

impl Ctl {
    /// On/off settings, drawn as a switch (their `choices` are [on, off]).
    pub(super) fn is_toggle(self) -> bool {
        matches!(
            self,
            Ctl::Motion
                | Ctl::Ligatures
                | Ctl::GridStripes
                | Ctl::Count
                | Ctl::AutoPlan
                | Ctl::ConfirmNonprod
                | Ctl::ProdManualTx
                | Ctl::UpdateCheck
                | Ctl::UpdateDownload
                | Ctl::UpdateBeta
                | Ctl::ParamEnabled
                | Ctl::ParamColon
                | Ctl::ParamAt
                | Ctl::ParamDollar
                | Ctl::ParamAnon
                | Ctl::GitSecretScan
                | Ctl::Mcp
        )
    }

    /// Settings chosen by picture, the pictures below the text.
    pub(super) fn is_picture(self) -> bool {
        matches!(
            self,
            Ctl::Theme | Ctl::Material | Ctl::SpaceTint | Ctl::NewTabPos
        )
    }

    /// Whether this copy of Locus on this system has the setting at all.
    pub(super) fn available(self, cx: &App) -> bool {
        match self {
            Ctl::Material => crate::shell::glass::materials().len() > 1,
            Ctl::Mcp | Ctl::McpPort => crate::mcp::entity(cx).is_some(),
            Ctl::UpdateCheck => crate::update::entity(cx).is_some(),
            // Scoop updates its own copy: no automatic download, no test versions.
            Ctl::UpdateDownload | Ctl::UpdateBeta => {
                crate::update::entity(cx).is_some_and(|u| u.read(cx).can_install())
            }
            _ => true,
        }
    }

    /// The setting this one needs to have any effect.
    pub(super) fn parent(self) -> Option<Ctl> {
        match self {
            Ctl::Translucency => Some(Ctl::Material),
            Ctl::ParamColon | Ctl::ParamAt | Ctl::ParamDollar | Ctl::ParamAnon => {
                Some(Ctl::ParamEnabled)
            }
            Ctl::McpPort => Some(Ctl::Mcp),
            _ => None,
        }
    }

    /// Whether `parent` lets it have an effect.
    pub(super) fn has_effect(self, s: &Settings) -> bool {
        match self.parent() {
            Some(Ctl::Material) => {
                use crate::shell::glass;
                glass::pick(s.material.as_deref(), glass::materials()) != "opaque"
            }
            Some(Ctl::ParamEnabled) => s.param_enabled.unwrap_or(true),
            Some(Ctl::Mcp) => s.mcp_enabled,
            _ => true,
        }
    }

    /// The value in use, so an unset field and its default spelled out are the same.
    pub(super) fn value(self, s: &Settings) -> String {
        let params = locus_core::query::params::ParamOpts::from(s);
        let format = locus_core::config_adapter::format_options(s);
        match self {
            Ctl::Language => s
                .language
                .as_deref()
                .map_or_else(locus_settings::system_language, locus_settings::normalize)
                .into(),
            Ctl::NewTabPos => s.new_tabs_on_top().to_string(),
            Ctl::Theme => match s.theme.as_deref() {
                Some(t @ ("light" | "dark")) => t.into(),
                _ => "system".into(),
            },
            Ctl::Material => {
                crate::shell::glass::pick(s.material.as_deref(), crate::shell::glass::materials())
                    .into()
            }
            Ctl::Translucency => s.translucency_value().to_string(),
            Ctl::SpaceTint => s.space_tint().to_string(),
            Ctl::TabsSide => s.tabs_right.to_string(),
            Ctl::Motion => (!s.reduce_motion).to_string(),
            Ctl::GridStripes => s.grid_stripes().to_string(),
            Ctl::FontFamily(p) => p.family(s).unwrap_or_default().into(),
            // Another interface size moves the two that follow it: that alone is no change
            // of theirs.
            Ctl::FontSize(Place::Ui) => s.ui_font_size().to_string(),
            Ctl::FontSize(p) => match p.size(s) {
                (v, true, _) => v.to_string(),
                _ => String::new(),
            },
            Ctl::Ligatures => s.editor_ligatures().to_string(),
            Ctl::Toolbar => {
                let on = crate::shell::toolbar::chosen(s);
                on.iter().map(|t| t.name).collect::<Vec<_>>().join(" ")
            }
            Ctl::FormatCase => format.uppercase_keywords.to_string(),
            Ctl::FormatIndent => format.indent.to_string(),
            Ctl::ParamEnabled => params.enabled.to_string(),
            Ctl::ParamColon => params.colon.to_string(),
            Ctl::ParamAt => params.at.to_string(),
            Ctl::ParamDollar => params.dollar.to_string(),
            Ctl::ParamAnon => params.anon.to_string(),
            Ctl::RowLimit => format!("{:?}", s.default_limit()),
            Ctl::RowsCap => s.rows_cap().to_string(),
            Ctl::Count => (!s.no_count).to_string(),
            Ctl::PageIdle => s.page_idle().as_secs().to_string(),
            Ctl::AutoPlan => (!s.no_auto_plan).to_string(),
            Ctl::ConfirmNonprod => s.confirm_nonprod().to_string(),
            Ctl::ProdManualTx => s.prod_manual_tx().to_string(),
            Ctl::TxIdle => s.tx_idle_minutes.unwrap_or(10).to_string(),
            Ctl::GitPath => s.git_path(),
            Ctl::GitPull => s.git_pull(),
            Ctl::GitAutoFetch => s.git_auto_fetch_minutes().to_string(),
            Ctl::GitSecretScan => s.git_secret_scan().to_string(),
            Ctl::Mcp => s.mcp_enabled.to_string(),
            Ctl::McpPort => s
                .mcp_port
                .unwrap_or(locus_settings::MCP_DEFAULT_PORT)
                .to_string(),
            Ctl::UpdateCheck => s.update_check().to_string(),
            Ctl::UpdateDownload => s.update_download().to_string(),
            Ctl::UpdateBeta => s
                .update_beta(locus_core::update::update::current_is_prerelease())
                .to_string(),
        }
    }

    pub(super) fn is_changed(self, s: &Settings) -> bool {
        self.value(s) != self.value(&Settings::default())
    }

    /// Gives `to` the value `from` has. With the default settings as `from` that is a reset.
    pub(super) fn copy(self, from: &Settings, to: &mut Settings) {
        match self {
            Ctl::Language => copy!(from, to, language),
            Ctl::NewTabPos => copy!(from, to, new_tab_position),
            Ctl::Theme => copy!(from, to, theme),
            Ctl::Material => copy!(from, to, material),
            Ctl::Translucency => copy!(from, to, translucency),
            Ctl::SpaceTint => copy!(from, to, space_tint),
            Ctl::TabsSide => copy!(from, to, tabs_right),
            Ctl::Motion => copy!(from, to, reduce_motion),
            Ctl::GridStripes => copy!(from, to, grid_stripes),
            Ctl::FontFamily(Place::Editor) => copy!(from, to, editor_font),
            Ctl::FontFamily(Place::Grid) => copy!(from, to, grid_font),
            Ctl::FontFamily(Place::Ui) => copy!(from, to, ui_font),
            Ctl::FontSize(Place::Editor) => copy!(from, to, editor_font_size),
            Ctl::FontSize(Place::Grid) => copy!(from, to, grid_font_size),
            Ctl::FontSize(Place::Ui) => copy!(from, to, font_size),
            Ctl::Ligatures => copy!(from, to, editor_ligatures),
            Ctl::Toolbar => copy!(from, to, toolbar),
            Ctl::FormatCase => copy!(from, to, format_uppercase),
            Ctl::FormatIndent => copy!(from, to, format_indent),
            Ctl::ParamEnabled => copy!(from, to, param_enabled),
            Ctl::ParamColon => copy!(from, to, param_colon),
            Ctl::ParamAt => copy!(from, to, param_at),
            Ctl::ParamDollar => copy!(from, to, param_dollar),
            Ctl::ParamAnon => copy!(from, to, param_anon),
            Ctl::RowLimit => copy!(from, to, row_limit),
            Ctl::RowsCap => copy!(from, to, max_rows),
            Ctl::Count => copy!(from, to, no_count),
            Ctl::PageIdle => copy!(from, to, page_idle_minutes),
            Ctl::AutoPlan => copy!(from, to, no_auto_plan),
            Ctl::ConfirmNonprod => copy!(from, to, confirm_nonprod_writes),
            Ctl::ProdManualTx => copy!(from, to, prod_manual_tx),
            Ctl::TxIdle => copy!(from, to, tx_idle_minutes),
            Ctl::Mcp => copy!(from, to, mcp_enabled),
            Ctl::McpPort => copy!(from, to, mcp_port),
            Ctl::UpdateCheck => copy!(from, to, update_check),
            Ctl::UpdateDownload => copy!(from, to, update_download),
            Ctl::UpdateBeta => copy!(from, to, update_beta),
            Ctl::GitPath | Ctl::GitPull | Ctl::GitAutoFetch | Ctl::GitSecretScan => {
                let from = from.git.clone().unwrap_or_default();
                let mut git = to.git.take().unwrap_or_default();
                match self {
                    Ctl::GitPath => copy!(from, git, path),
                    Ctl::GitPull => copy!(from, git, pull),
                    Ctl::GitAutoFetch => copy!(from, git, auto_fetch_minutes),
                    _ => copy!(from, git, secret_scan),
                }
                to.git = (git != Default::default()).then_some(git);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    /// Settings with another value for everything the page can change.
    fn all_changed() -> Settings {
        let other = if locus_settings::system_language() == "ja" {
            "en"
        } else {
            "ja"
        };
        let mut s = Settings {
            language: Some(other.into()),
            new_tab_position: Some("top".into()),
            theme: Some("dark".into()),
            material: Some("opaque".into()),
            translucency: Some(0.2),
            space_tint: Some(2.0),
            tabs_right: true,
            reduce_motion: true,
            grid_stripes: Some(false),
            editor_ligatures: Some(true),
            toolbar: Some(vec!["OpenSaved".into()]),
            format_uppercase: Some(false),
            format_indent: Some(2),
            param_enabled: Some(false),
            param_colon: Some(false),
            param_at: Some(true),
            param_dollar: Some(true),
            param_anon: Some(false),
            row_limit: Some(0),
            max_rows: Some(0),
            no_count: true,
            page_idle_minutes: Some(30),
            no_auto_plan: true,
            confirm_nonprod_writes: Some(!Settings::default().confirm_nonprod()),
            prod_manual_tx: Some(false),
            tx_idle_minutes: Some(0),
            git: Some(locus_settings::GitSettings {
                path: Some("git2".into()),
                pull: Some("merge".into()),
                auto_fetch_minutes: Some(5),
                secret_scan: Some(false),
            }),
            mcp_enabled: true,
            mcp_port: Some(9000),
            update_check: Some(false),
            update_download: Some(false),
            update_beta: Some(!locus_core::update::update::current_is_prerelease()),
            ..Default::default()
        };
        for p in fonts::PLACES {
            p.set_family(&mut s, Some("X".into()));
            p.set_size(&mut s, Some(15.0));
        }
        s
    }

    #[test]
    fn every_setting_can_be_changed_reset_and_put_back() {
        let (default, changed) = (Settings::default(), all_changed());
        for x in DEFS {
            // Older Windows has one material only.
            if x.ctl == Ctl::Material && crate::shell::glass::materials().len() < 2 {
                continue;
            }
            assert!(!x.ctl.is_changed(&default), "{:?} by default", x.ctl);
            assert!(x.ctl.is_changed(&changed), "{:?} changed", x.ctl);
            let mut s = changed.clone();
            x.ctl.copy(&default, &mut s);
            assert!(!x.ctl.is_changed(&s), "{:?} reset", x.ctl);
            for other in DEFS.iter().filter(|o| o.ctl != x.ctl) {
                assert_eq!(
                    other.ctl.value(&s),
                    other.ctl.value(&changed),
                    "resetting {:?} touches {:?}",
                    x.ctl,
                    other.ctl
                );
            }
            x.ctl.copy(&changed, &mut s);
            assert_eq!(x.ctl.value(&s), x.ctl.value(&changed), "{:?} undone", x.ctl);
        }
    }

    #[test]
    fn a_page_keeps_the_settings_of_a_section_together() {
        let mut seen: Vec<(Cat, &str)> = Vec::new();
        for x in DEFS {
            if seen.last() != Some(&(x.cat, x.sec)) {
                assert!(!seen.contains(&(x.cat, x.sec)), "{:?} {}", x.cat, x.sec);
                seen.push((x.cat, x.sec));
            }
            assert_eq!(DEFS.iter().filter(|o| o.ctl == x.ctl).count(), 1);
            if let Some(p) = x.ctl.parent() {
                let at = |c| DEFS.iter().position(|o| o.ctl == c);
                assert!(at(p) < at(x.ctl), "{:?} above {:?}", p, x.ctl);
            }
        }
    }

    #[test]
    fn every_text_exists() {
        let keys = DEFS
            .iter()
            .flat_map(|x| [x.sec, x.label, x.desc, x.more])
            .chain(CATS.iter().flat_map(|c| [c.1, c.3]));
        for k in keys.filter(|k| !k.is_empty()) {
            for l in locus_settings::LANGUAGES {
                assert_ne!(t!(k, locale = l), k, "{l} has no {k}");
            }
        }
    }

    #[test]
    fn about_is_last_and_in_no_group() {
        let last = CATS.last().expect("categories");
        assert_eq!((last.0, last.3), (Cat::About, ""));
        for c in CATS {
            assert_eq!(CATS.iter().filter(|o| o.0 == c.0).count(), 1);
        }
    }
}
