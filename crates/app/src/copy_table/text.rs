//! The plan's warnings and "not copied" items in the user's words.
use super::*;
use locus_core::connection::store::DbKind;
use locus_core::data_io::table_copy::{CopyWarning, NotCopiedKind, WarningDetail as W};

fn engine(kind: DbKind) -> &'static str {
    locus_core::connection::engine::spec(kind).version_label
}

fn detail(d: &W) -> String {
    match d {
        W::NoDeclaredType
        | W::UnsupportedSourceType { .. }
        | W::UnrecognisedType { .. }
        | W::PostgresArrayToText { .. } => t!("tcopy.w_as_text"),
        W::PostgresMoneyToDecimal => t!("tcopy.w_money"),
        W::MysqlBitToBinary { .. } => t!("tcopy.w_bit"),
        W::MysqlEnumOrSetToText { .. } => t!("tcopy.w_enum"),
        W::MysqlTimestampSessionTz => t!("tcopy.w_session_tz"),
        W::DecimalClamped {
            engine: e,
            to_precision,
            to_scale,
            ..
        } => t!(
            "tcopy.w_decimal",
            engine = engine(*e),
            p = to_precision.to_string(),
            s = to_scale.to_string()
        ),
        W::UnconstrainedDecimal { target_type, .. } => {
            t!("tcopy.w_decimal_free", ty = target_type.clone())
        }
        W::SqliteBigIntUnsignedAsText
        | W::SqliteDecimalAsText
        | W::SqliteJsonAsText
        | W::SqliteUuidAsText => t!("tcopy.w_kept_as_text", engine = "SQLite"),
        W::UuidAsText { engine: e, .. } => t!("tcopy.w_kept_as_text", engine = engine(*e)),
        W::OracleNoStandaloneTime | W::OracleJsonAsClob => {
            t!("tcopy.w_kept_as_text", engine = "Oracle")
        }
        W::SqlServerJsonAsNvarcharMax => t!("tcopy.w_kept_as_text", engine = "SQL Server"),
        W::TimeTzOffsetDropped { .. } => t!("tcopy.w_time_offset"),
        W::TimePrecisionClamped { to, .. } | W::DateTimePrecisionClamped { to, .. } => {
            t!("tcopy.w_fraction", n = to.to_string())
        }
        W::DateTimeTzConvertedToUtc { .. } => t!("tcopy.w_to_utc"),
        W::DateTimeNaiveAssumedUtc { .. } => t!("tcopy.w_as_utc"),
        W::OracleDateIncludesTime => t!("tcopy.w_oracle_date"),
        W::OracleEmptyStringAsNull => t!("tcopy.w_empty_null"),
        W::RedisNotSqlTarget => t!("tcopy.w_as_text"),
        W::PrimaryKeyOmittedSubset => t!("tcopy.w_no_key"),
        W::PrimaryKeyLobUnsupported { .. } => t!("tcopy.w_key_type"),
        W::AppendNarrowing { target_type, .. } => {
            t!("tcopy.w_narrow", ty = target_type.clone())
        }
        W::AppendTargetNotNullUnmapped => t!("tcopy.w_required"),
        W::AppendTargetGenerated { .. } => t!("tcopy.w_generated"),
    }
    .into_owned()
}

/// One line per message, with the columns it is about.
pub(super) fn notes(warnings: &[CopyWarning]) -> Vec<(Vec<String>, String)> {
    let mut out: Vec<(Vec<String>, String)> = Vec::new();
    for w in warnings {
        let text = detail(&w.detail);
        let at = match out.iter().position(|(_, t)| *t == text) {
            Some(i) => i,
            None => {
                out.push((Vec::new(), text));
                out.len() - 1
            }
        };
        if let Some(c) = &w.column
            && !out[at].0.contains(c)
        {
            out[at].0.push(c.clone());
        }
    }
    out
}

/// "3 indexes, 2 defaults": what the source table has and the new one will not.
pub(super) fn not_copied(plan: &TableCopyPlan) -> Option<String> {
    let parts: Vec<String> = plan
        .not_copied
        .iter()
        .filter(|i| i.count > 0)
        .map(|i| {
            let n = i.count.to_string();
            match i.kind {
                NotCopiedKind::Defaults => t!("tcopy.n_defaults", n = n),
                NotCopiedKind::NonPrimaryIndexes => t!("tcopy.n_indexes", n = n),
                NotCopiedKind::ForeignKeys => t!("tcopy.n_fks", n = n),
                NotCopiedKind::Identity => t!("tcopy.n_identity"),
            }
            .into_owned()
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(&t!("tcopy.comma")))
}

/// 1234567 → "1,234,567".
pub(super) fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
