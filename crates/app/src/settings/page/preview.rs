//! What a setting does, shown under it: formatted SQL, the parameters a statement would ask
//! for, striped rows, and the protection that follows from the write settings.
use super::*;
use crate::shell::theme as th;

const FORMAT_SAMPLE: &str = "select id, name from customers where city = 'Taipei' and total > 0";
const PARAM_SAMPLE: &str =
    "SELECT * FROM orders\nWHERE id = :id AND region = @region\n  AND plan = $plan AND total > ?";

impl SettingsPage {
    /// SQL in the editor font.
    fn code(&self, id: &'static str, lines: Vec<AnyElement>, cx: &App) -> AnyElement {
        let t = th::tokens(cx);
        let d = div()
            .id(id)
            .w_full()
            .px(px(S5))
            .py(px(S4))
            .rounded(px(R_SURFACE))
            .bg(t.hv)
            .font_family(cx.theme().mono_font_family.clone())
            .text_size(cx.theme().mono_font_size)
            .line_height(relative(1.5))
            .text_color(t.tx)
            .children(lines);
        let d = if self.s.editor_ligatures() {
            d
        } else {
            th::no_ligatures(d)
        };
        d.test_support().into_any_element()
    }

    /// A statement as Format SQL leaves it.
    pub(super) fn format_preview(&self, cx: &App) -> AnyElement {
        let opts = locus_core::config_adapter::format_options(&self.s);
        let out = locus_core::query::types::format_sql(FORMAT_SAMPLE, &opts);
        // Leading spaces are the point here.
        let line = |l: &str| {
            div()
                .whitespace_nowrap()
                .overflow_hidden()
                .child(l.replace(' ', "\u{a0}"))
                .into_any_element()
        };
        let lines = out.trim_end().lines().map(line).collect();
        self.code("format-preview", lines, cx)
    }

    /// A statement with the parts Locus would ask for marked.
    pub(super) fn param_preview(&self, cx: &App) -> AnyElement {
        use locus_core::query::params;
        let t = th::tokens(cx);
        // MySQL: all four styles exist there and none is always on.
        let found = params::detect_with(
            PARAM_SAMPLE,
            locus_core::connection::store::DbKind::Mysql,
            &params::ParamOpts::from(&self.s),
        );
        let mark = HighlightStyle {
            background_color: Some(t.sel),
            color: Some(t.acc_text),
            ..Default::default()
        };
        let text = StyledText::new(PARAM_SAMPLE).with_highlights(
            found
                .iter()
                .map(|p| (p.range.clone(), mark))
                .collect::<Vec<_>>(),
        );
        let note = match found.len() {
            0 => t!("set.par_none"),
            n => t!("set.par_n", n = n.to_string()),
        };
        v_flex()
            .w_full()
            .gap(px(S3))
            .child(self.code("param-preview", vec![text.into_any_element()], cx))
            .child(
                div()
                    .text_size(text_rem(TX_SM))
                    .text_color(t.tx3)
                    .child(note.into_owned()),
            )
            .into_any_element()
    }

    /// A few result rows in the table font.
    pub(super) fn stripes_preview(&self, cx: &App) -> AnyElement {
        let t = th::tokens(cx);
        const ROWS: [[&str; 3]; 4] = [
            ["1001", "王小明", "12,850.00"],
            ["1002", "Alice Chen", "980.50"],
            ["1003", "林怡君", "0.08"],
            ["1004", "Oliver", "66,400.00"],
        ];
        let striped = self.s.grid_stripes();
        v_flex()
            .id("stripes-preview")
            .test_support()
            .w_full()
            .rounded(px(R_SURFACE))
            .border_1()
            .border_color(t.ln)
            .font_family(th::grid_font(cx))
            .text_size(px(th::grid_size(cx)))
            .children(ROWS.iter().enumerate().map(|(i, row)| {
                h_flex()
                    .h(px(th::grid_row_height(cx) - 4.))
                    .when(i > 0, |d| d.border_t_1().border_color(t.ln))
                    .when(striped && i % 2 == 1, |d| d.bg(t.grid_alt))
                    // The last row fills the frame's bottom corners.
                    .when(i + 1 == ROWS.len(), |d| {
                        d.rounded_b(px(inner(R_SURFACE, 1.)))
                    })
                    .children(
                        row.iter()
                            .map(|c| div().flex_1().min_w_0().px(px(S5)).truncate().child(*c)),
                    )
            }))
            .into_any_element()
    }

    /// What Locus does now on ordinary and on Production connections.
    pub(super) fn guard_table(&self, cx: &App) -> AnyElement {
        let t = th::tokens(cx);
        let s = &self.s;
        let idle = match s.tx_idle_minutes.unwrap_or(10) {
            0 => t!("set.gd_idle_0"),
            n => t!("set.gd_idle_n", n = n.to_string()),
        };
        let write = if s.confirm_nonprod() {
            t!("set.gd_ask")
        } else {
            t!("set.gd_run")
        };
        let tx = if s.prod_manual_tx() {
            t!("set.gd_manual")
        } else {
            t!("set.gd_auto")
        };
        let rows = [
            ["".into(), t!("set.gd_normal"), t!("set.gd_prod")],
            [t!("set.gd_open"), t!("set.gd_rw"), t!("set.gd_ro")],
            [t!("set.gd_write"), write, t!("set.gd_always")],
            [t!("set.gd_tx"), t!("set.gd_auto"), tx],
            [t!("set.gd_idle"), idle.clone(), idle],
        ];
        v_flex()
            .id("guard-table")
            .test_support()
            .w_full()
            .children(rows.into_iter().enumerate().map(|(i, row)| {
                h_flex()
                    .px(px(S6))
                    .py(px(S4))
                    .gap(px(S5))
                    .items_start()
                    .text_size(text_rem(TX_SM))
                    .when(i > 0, |d| d.border_t_1().border_color(t.ln))
                    .children(row.into_iter().enumerate().map(|(j, c)| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(if i == 0 || j == 0 { t.tx3 } else { t.tx })
                            .child(c.into_owned())
                    }))
            }))
            .into_any_element()
    }
}
