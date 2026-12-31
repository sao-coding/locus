//! Explicit cross-engine type mapping through a [`NeutralType`].
//!
//! Pure, no I/O. Every engine pair maps through [`parse_type`] (source engine
//! DDL spelling → neutral type) and [`emit_type`] (neutral type → target engine
//! DDL spelling). Unknown or lossy conversions always attach structured
//! warnings; nothing falls back silently.

use crate::connection::store::DbKind;
use crate::query::column_types::shorten_pg_type;
use std::fmt;

/// Kind of warning emitted while mapping a column or planning a table copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningKind {
    /// Source type could not be parsed; mapped to text as a fallback.
    UnknownTypeFallback,
    /// Target type cannot represent the full range, precision, scale, length,
    /// or semantics of the source type.
    LossyType,
    /// Target engine (Oracle) stores empty strings and empty binary values as `NULL`.
    OracleEmptyStringAsNull,
    /// Target primary key was omitted or may fail on unbounded LOB types.
    PrimaryKeyIssue,
    /// Append mode warning (narrowing, unmapped NOT NULL target, or
    /// generated/identity target column).
    AppendIssue,
}

/// Reason why appending a source type into an existing target column may lose
/// data or fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NarrowingReason {
    IntegerRange,
    DecimalPrecision,
    DecimalScale,
    FloatPrecision,
    TextLength,
    BinaryLength,
    TimeZoneDropped,
    FractionalPrecision,
    IncompatibleCategory,
}

/// Structured, UI-translatable detail for a [`super::CopyWarning`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WarningDetail {
    NoDeclaredType,
    UnsupportedSourceType {
        source_type: String,
    },
    UnrecognisedType {
        engine: DbKind,
        source_type: String,
    },
    PostgresArrayToText {
        source_type: String,
    },
    PostgresMoneyToDecimal,
    MysqlBitToBinary {
        source_type: String,
        bytes: u32,
    },
    MysqlEnumOrSetToText {
        kind: String,
    },
    /// MySQL `TIMESTAMP` is rendered in the source session time zone without
    /// an explicit offset on the wire.
    MysqlTimestampSessionTz,
    DecimalClamped {
        engine: DbKind,
        from_precision: u16,
        from_scale: u16,
        to_precision: u16,
        to_scale: u16,
    },
    UnconstrainedDecimal {
        engine: DbKind,
        target_type: String,
    },
    SqliteBigIntUnsignedAsText,
    SqliteDecimalAsText,
    SqliteJsonAsText,
    SqliteUuidAsText,
    TimeTzOffsetDropped {
        engine: DbKind,
    },
    TimePrecisionClamped {
        engine: DbKind,
        from: u8,
        to: u8,
    },
    /// Source timestamp with time zone is converted to UTC before dropping the
    /// offset for a target column/engine without time zone support.
    DateTimeTzConvertedToUtc {
        engine: DbKind,
    },
    /// Source timestamp without time zone is treated as UTC (`+00:00`) when
    /// written into a target column with time zone support.
    DateTimeNaiveAssumedUtc {
        engine: DbKind,
    },
    DateTimePrecisionClamped {
        engine: DbKind,
        from: u8,
        to: u8,
    },
    UuidAsText {
        engine: DbKind,
        target_type: String,
    },
    OracleDateIncludesTime,
    OracleNoStandaloneTime,
    OracleJsonAsClob,
    OracleEmptyStringAsNull,
    SqlServerJsonAsNvarcharMax,
    RedisNotSqlTarget,
    PrimaryKeyOmittedSubset,
    PrimaryKeyLobUnsupported {
        engine: DbKind,
        target_type: String,
    },
    AppendNarrowing {
        source_type: String,
        target_type: String,
        reason: NarrowingReason,
    },
    AppendTargetNotNullUnmapped,
    AppendTargetGenerated {
        is_identity: bool,
        is_generated: bool,
    },
}

impl fmt::Display for WarningDetail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDeclaredType => write!(f, "source column has no declared type; mapped to text"),
            Self::UnsupportedSourceType { source_type } => {
                write!(
                    f,
                    "unsupported source engine type '{source_type}'; mapped to text"
                )
            }
            Self::UnrecognisedType {
                engine,
                source_type,
            } => {
                write!(
                    f,
                    "unrecognised {engine:?} type '{source_type}'; mapped to text"
                )
            }
            Self::PostgresArrayToText { source_type } => write!(
                f,
                "PostgreSQL array type '{source_type}' has no portable target type; mapped to text"
            ),
            Self::PostgresMoneyToDecimal => write!(
                f,
                "PostgreSQL money formatting is locale-dependent; mapped to decimal(19,2)"
            ),
            Self::MysqlBitToBinary { source_type, bytes } => {
                write!(f, "MySQL {source_type} mapped to binary({bytes})")
            }
            Self::MysqlEnumOrSetToText { kind } => {
                write!(
                    f,
                    "MySQL {kind} constraint is not preserved; mapped to text"
                )
            }
            Self::MysqlTimestampSessionTz => write!(
                f,
                "MySQL TIMESTAMP values are rendered in the source session time zone without an explicit offset"
            ),
            Self::DecimalClamped {
                engine,
                from_precision,
                from_scale,
                to_precision,
                to_scale,
            } => write!(
                f,
                "decimal({from_precision},{from_scale}) clamped to {engine:?} DECIMAL({to_precision},{to_scale})"
            ),
            Self::UnconstrainedDecimal {
                engine,
                target_type,
            } => write!(
                f,
                "unconstrained decimal mapped to {engine:?} {target_type}; values exceeding precision or scale will fail or round"
            ),
            Self::SqliteBigIntUnsignedAsText => write!(
                f,
                "SQLite INTEGER is signed 64-bit; BIGINT UNSIGNED is stored as TEXT to avoid overflow or float conversion"
            ),
            Self::SqliteDecimalAsText => write!(
                f,
                "SQLite has no exact decimal type; stored as TEXT to preserve full precision"
            ),
            Self::SqliteJsonAsText => write!(f, "SQLite stores JSON as TEXT"),
            Self::SqliteUuidAsText => write!(f, "SQLite stores UUID as TEXT"),
            Self::TimeTzOffsetDropped { engine } => write!(
                f,
                "{engine:?} TIME does not store time zone offsets; wall-clock time is kept without shifting and offset is dropped"
            ),
            Self::TimePrecisionClamped { engine, from, to } => {
                write!(
                    f,
                    "time({from}) precision clamped to {engine:?} TIME({to}); extra fractional digits are truncated"
                )
            }
            Self::DateTimeTzConvertedToUtc { engine } => write!(
                f,
                "{engine:?} target column does not store time zone offsets; values are converted to UTC and stored without an offset"
            ),
            Self::DateTimeNaiveAssumedUtc { engine } => write!(
                f,
                "{engine:?} target column stores time zone offsets; source values without a time zone are treated as UTC (+00:00)"
            ),
            Self::DateTimePrecisionClamped { engine, from, to } => write!(
                f,
                "datetime({from}) precision clamped to {engine:?} maximum {to}; extra fractional digits are truncated"
            ),
            Self::UuidAsText {
                engine,
                target_type,
            } => write!(
                f,
                "{engine:?} has no native UUID type; mapped to {target_type}"
            ),
            Self::OracleDateIncludesTime => write!(
                f,
                "Oracle DATE always includes a time component (set to 00:00:00)"
            ),
            Self::OracleNoStandaloneTime => {
                write!(
                    f,
                    "Oracle has no standalone TIME type; mapped to VARCHAR2(32)"
                )
            }
            Self::OracleJsonAsClob => write!(
                f,
                "JSON mapped to Oracle CLOB for broad version compatibility"
            ),
            Self::OracleEmptyStringAsNull => {
                write!(f, "Oracle stores empty values as NULL")
            }
            Self::SqlServerJsonAsNvarcharMax => {
                write!(f, "SQL Server stores JSON as NVARCHAR(MAX)")
            }
            Self::RedisNotSqlTarget => {
                write!(f, "Redis is not a SQL target; mapped to TEXT")
            }
            Self::PrimaryKeyOmittedSubset => write!(
                f,
                "primary key omitted because the selected column subset does not include all key columns"
            ),
            Self::PrimaryKeyLobUnsupported {
                engine,
                target_type,
            } => write!(
                f,
                "column maps to '{target_type}', which cannot be used directly in a primary key on {engine:?}"
            ),
            Self::AppendNarrowing {
                source_type,
                target_type,
                reason,
            } => {
                if *reason == NarrowingReason::FractionalPrecision {
                    write!(
                        f,
                        "narrowing conversion from '{source_type}' to '{target_type}' ({reason:?}); extra fractional digits are truncated"
                    )
                } else {
                    write!(
                        f,
                        "narrowing conversion from '{source_type}' to '{target_type}' ({reason:?})"
                    )
                }
            }
            Self::AppendTargetNotNullUnmapped => write!(
                f,
                "target NOT NULL column has no default and receives no value from source"
            ),
            Self::AppendTargetGenerated {
                is_identity,
                is_generated,
            } => match (*is_identity, *is_generated) {
                (true, true) => write!(
                    f,
                    "target column is identity and generated; explicit inserts may fail"
                ),
                (true, false) => write!(
                    f,
                    "target column is identity / auto-increment; explicit inserts may fail"
                ),
                _ => write!(f, "target column is generated; explicit inserts may fail"),
            },
        }
    }
}

/// Engine-neutral column type covering integers (signed/unsigned), exact
/// decimals, floats, booleans, text with optional length, date/time with or
/// without time zone, binary, JSON, UUID, and unknown fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NeutralType {
    Bool,
    TinyInt {
        unsigned: bool,
    },
    SmallInt {
        unsigned: bool,
    },
    Int {
        unsigned: bool,
    },
    BigInt {
        unsigned: bool,
    },
    /// Exact fixed-point decimal. `None` precision means unconstrained (e.g.
    /// PostgreSQL `numeric` or Oracle `NUMBER`).
    Decimal {
        precision: Option<u16>,
        scale: Option<u16>,
    },
    Float32,
    Float64,
    /// Character text with optional maximum character length (`None` = CLOB /
    /// MAX / unbounded `TEXT`). `fixed` preserves `CHAR` vs `VARCHAR`.
    Text {
        max_len: Option<u32>,
        fixed: bool,
    },
    Date,
    Time {
        precision: Option<u8>,
        with_tz: bool,
    },
    DateTime {
        precision: Option<u8>,
        with_tz: bool,
    },
    /// Raw byte sequence with optional maximum byte length (`None` = BLOB /
    /// `bytea` / `VARBINARY(MAX)`). `fixed` preserves `BINARY` vs `VARBINARY`.
    Binary {
        max_len: Option<u32>,
        fixed: bool,
    },
    Json,
    Uuid,
    /// Unrecognised source type; mapped to text on every target with a warning.
    Unknown {
        original: String,
    },
}

/// Result of mapping a single source column type to a target engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappedType {
    pub neutral: NeutralType,
    pub target_sql: String,
    pub warnings: Vec<(WarningKind, WarningDetail)>,
}

/// Maps a source column type string directly to a target engine SQL type
/// through [`NeutralType`], collecting every structured warning along the way.
pub fn map_type(source_engine: DbKind, target_engine: DbKind, source_sql: &str) -> MappedType {
    let (neutral, mut warnings) = parse_type(source_engine, source_sql);
    let (target_sql, emit_warnings) = emit_type(target_engine, &neutral);
    warnings.extend(emit_warnings);
    if target_engine == DbKind::Oracle && is_oracle_empty_string_affected(&neutral) {
        warnings.push((
            WarningKind::OracleEmptyStringAsNull,
            WarningDetail::OracleEmptyStringAsNull,
        ));
    }
    MappedType {
        neutral,
        target_sql,
        warnings,
    }
}

pub(crate) fn is_oracle_empty_string_affected(t: &NeutralType) -> bool {
    matches!(
        t,
        NeutralType::Text { .. } | NeutralType::Unknown { .. } | NeutralType::Binary { .. }
    )
}

/// Detects narrowing conversions when appending `src` into an existing target
/// column `dst`.
pub(crate) fn narrowing_warnings(
    source_type: &str,
    target_type: &str,
    target_engine: DbKind,
    src: &NeutralType,
    dst: &NeutralType,
) -> Vec<(WarningKind, WarningDetail)> {
    let mut out = Vec::new();
    let push = |out: &mut Vec<(WarningKind, WarningDetail)>, reason: NarrowingReason| {
        out.push((
            WarningKind::AppendIssue,
            WarningDetail::AppendNarrowing {
                source_type: source_type.to_string(),
                target_type: target_type.to_string(),
                reason,
            },
        ));
    };

    match (src, dst) {
        (
            NeutralType::DateTime { with_tz: true, .. },
            NeutralType::DateTime { with_tz: false, .. },
        ) => {
            out.push((
                WarningKind::LossyType,
                WarningDetail::DateTimeTzConvertedToUtc {
                    engine: target_engine,
                },
            ));
        }
        (
            NeutralType::DateTime { with_tz: false, .. },
            NeutralType::DateTime { with_tz: true, .. },
        ) => {
            out.push((
                WarningKind::LossyType,
                WarningDetail::DateTimeNaiveAssumedUtc {
                    engine: target_engine,
                },
            ));
        }
        (NeutralType::Time { with_tz: true, .. }, NeutralType::Time { with_tz: false, .. }) => {
            out.push((
                WarningKind::LossyType,
                WarningDetail::TimeTzOffsetDropped {
                    engine: target_engine,
                },
            ));
        }
        _ => {}
    }

    match (src, dst) {
        (
            NeutralType::TinyInt { .. }
            | NeutralType::SmallInt { .. }
            | NeutralType::Int { .. }
            | NeutralType::BigInt { .. },
            NeutralType::TinyInt { .. }
            | NeutralType::SmallInt { .. }
            | NeutralType::Int { .. }
            | NeutralType::BigInt { .. },
        ) => {
            let (smin, smax) = int_range(src);
            let (dmin, dmax) = int_range(dst);
            if smin < dmin || smax > dmax {
                push(&mut out, NarrowingReason::IntegerRange);
            }
        }
        (
            NeutralType::TinyInt { .. }
            | NeutralType::SmallInt { .. }
            | NeutralType::Int { .. }
            | NeutralType::BigInt { .. },
            NeutralType::Decimal {
                precision: Some(p),
                scale,
            },
        ) => {
            let (min, max) = int_range(src);
            let digits = min.unsigned_abs().max(max).to_string().len();
            if digits > usize::from(p.saturating_sub(scale.unwrap_or(0))) {
                push(&mut out, NarrowingReason::IntegerRange);
            }
        }
        (
            NeutralType::Decimal {
                precision: sp,
                scale: ss,
            },
            NeutralType::Decimal {
                precision: dp,
                scale: ds,
            },
        ) => {
            let si = sp.zip(*ss).map(|(p, s)| p.saturating_sub(s));
            let di = dp.zip(*ds).map(|(p, s)| p.saturating_sub(s));
            match (si, di) {
                (None, Some(_)) => push(&mut out, NarrowingReason::DecimalPrecision),
                (Some(a), Some(b)) if a > b => push(&mut out, NarrowingReason::DecimalPrecision),
                _ => {}
            }
            match (ss, ds) {
                (None, Some(_)) => push(&mut out, NarrowingReason::DecimalScale),
                (Some(a), Some(b)) if a > b => push(&mut out, NarrowingReason::DecimalScale),
                _ => {}
            }
        }
        (NeutralType::Float64, NeutralType::Float32) => {
            push(&mut out, NarrowingReason::FloatPrecision);
        }
        (NeutralType::Text { max_len: sl, .. }, NeutralType::Text { max_len: dl, .. }) => {
            match (sl, dl) {
                (None, Some(_)) => push(&mut out, NarrowingReason::TextLength),
                (Some(a), Some(b)) if a > b => push(&mut out, NarrowingReason::TextLength),
                _ => {}
            }
        }
        (NeutralType::Binary { max_len: sl, .. }, NeutralType::Binary { max_len: dl, .. }) => {
            match (sl, dl) {
                (None, Some(_)) => push(&mut out, NarrowingReason::BinaryLength),
                (Some(a), Some(b)) if a > b => push(&mut out, NarrowingReason::BinaryLength),
                _ => {}
            }
        }
        (
            NeutralType::DateTime { precision: sp, .. },
            NeutralType::DateTime { precision: dp, .. },
        )
        | (NeutralType::Time { precision: sp, .. }, NeutralType::Time { precision: dp, .. }) => {
            if let (Some(a), Some(b)) = (sp, dp)
                && a > b
            {
                push(&mut out, NarrowingReason::FractionalPrecision);
            }
        }
        (a, b) if a != b && !same_safe_category(a, b) => {
            // Avoid double-warning when SQLite/Oracle/MySQL use text for JSON/UUID/Decimal/Time.
            let benign_text_store = matches!(
                (a, b),
                (
                    NeutralType::Json | NeutralType::Uuid | NeutralType::Time { .. },
                    NeutralType::Text { .. }
                ) | (
                    NeutralType::Decimal { .. } | NeutralType::BigInt { unsigned: true },
                    NeutralType::Text { .. }
                ) if target_engine == DbKind::Sqlite
            ) || matches!(
                (a, b),
                (NeutralType::Json | NeutralType::Uuid | NeutralType::Time { .. }, NeutralType::Text { .. })
                    if target_engine == DbKind::Oracle
            ) || matches!(
                (a, b),
                (NeutralType::Uuid, NeutralType::Text { max_len: Some(n), .. }) if *n >= 36
            ) || matches!(
                (a, b),
                (NeutralType::Json, NeutralType::Text { max_len: None, .. })
            ) || matches!(
                (a, b),
                (NeutralType::DateTime { .. } | NeutralType::Date, NeutralType::Text { .. })
                    if target_engine == DbKind::Sqlite
            );
            if !benign_text_store {
                push(&mut out, NarrowingReason::IncompatibleCategory);
            }
        }
        _ => {}
    }
    out
}

fn int_range(t: &NeutralType) -> (i128, u128) {
    match t {
        NeutralType::TinyInt { unsigned: false } => (i8::MIN as i128, i8::MAX as u128),
        NeutralType::TinyInt { unsigned: true } => (0, u8::MAX as u128),
        NeutralType::SmallInt { unsigned: false } => (i16::MIN as i128, i16::MAX as u128),
        NeutralType::SmallInt { unsigned: true } => (0, u16::MAX as u128),
        NeutralType::Int { unsigned: false } => (i32::MIN as i128, i32::MAX as u128),
        NeutralType::Int { unsigned: true } => (0, u32::MAX as u128),
        NeutralType::BigInt { unsigned: false } => (i64::MIN as i128, i64::MAX as u128),
        NeutralType::BigInt { unsigned: true } => (0, u64::MAX as u128),
        _ => (0, 0),
    }
}

fn same_safe_category(a: &NeutralType, b: &NeutralType) -> bool {
    matches!(
        (a, b),
        (
            NeutralType::TinyInt { .. }
                | NeutralType::SmallInt { .. }
                | NeutralType::Int { .. }
                | NeutralType::BigInt { .. },
            NeutralType::Decimal {
                precision: None,
                ..
            }
        ) | (NeutralType::Date, NeutralType::DateTime { .. })
            | (
                NeutralType::Bool,
                NeutralType::TinyInt { .. }
                    | NeutralType::SmallInt { .. }
                    | NeutralType::Int { .. }
                    | NeutralType::BigInt { .. }
                    | NeutralType::Decimal {
                        precision: Some(1..),
                        ..
                    }
            )
            | (NeutralType::Float32, NeutralType::Float64)
            | (NeutralType::Text { .. }, NeutralType::Text { .. })
            | (NeutralType::Binary { .. }, NeutralType::Binary { .. })
            | (NeutralType::DateTime { .. }, NeutralType::DateTime { .. })
            | (NeutralType::Time { .. }, NeutralType::Time { .. })
    )
}

/// Splits `base(args) rest` into `(lowercased_base, Option<args>, lowercased_rest)`.
fn split_type(raw: &str) -> (String, Option<String>, String) {
    let trimmed = raw.trim();
    if let Some(open) = trimmed.find('(')
        && let Some(rel_close) = trimmed[open + 1..].find(')')
    {
        let close = open + 1 + rel_close;
        let base = collapse_ws(&trimmed[..open]).to_ascii_lowercase();
        let args = trimmed[open + 1..close].trim().to_string();
        let rest = collapse_ws(&trimmed[close + 1..]).to_ascii_lowercase();
        (base, Some(args), rest)
    } else {
        (
            collapse_ws(trimmed).to_ascii_lowercase(),
            None,
            String::new(),
        )
    }
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

fn parse_len(args: Option<&str>) -> Option<u32> {
    let a = args?.trim();
    if a.eq_ignore_ascii_case("max") {
        return None;
    }
    let first = a.split(',').next()?.trim();
    let num = first.split_whitespace().next()?;
    num.parse::<u32>().ok()
}

fn parse_prec_scale(args: Option<&str>) -> (Option<u16>, Option<u16>) {
    let Some(a) = args.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    let mut it = a.split(',');
    let p_raw = it.next().map(str::trim).unwrap_or("");
    let s_raw = it.next().map(str::trim);
    let p = if p_raw == "*" || p_raw.is_empty() {
        None
    } else {
        p_raw.parse::<u16>().ok()
    };
    let s = s_raw.and_then(|v| {
        if v.is_empty() {
            None
        } else {
            v.parse::<u16>().ok()
        }
    });
    match (p, s) {
        (Some(p), None) => (Some(p), Some(0)),
        (p, s) => (p, s),
    }
}

fn parse_frac_prec(args: Option<&str>) -> Option<u8> {
    args?.trim().parse::<u8>().ok()
}

fn unknown(raw: &str, detail: WarningDetail) -> (NeutralType, Vec<(WarningKind, WarningDetail)>) {
    (
        NeutralType::Unknown {
            original: raw.trim().to_string(),
        },
        vec![(WarningKind::UnknownTypeFallback, detail)],
    )
}

/// Parses a column type spelling from `engine` into a [`NeutralType`] plus any
/// structured warnings about unknown or lossy interpretation.
pub fn parse_type(engine: DbKind, raw: &str) -> (NeutralType, Vec<(WarningKind, WarningDetail)>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return unknown(trimmed, WarningDetail::NoDeclaredType);
    }
    match engine {
        DbKind::Mysql => parse_mysql(trimmed),
        DbKind::Postgres => parse_postgres(trimmed),
        DbKind::Sqlite => parse_sqlite(trimmed),
        DbKind::Oracle => parse_oracle(trimmed),
        DbKind::SqlServer => parse_sqlserver(trimmed),
        DbKind::Redis => unknown(
            trimmed,
            WarningDetail::UnsupportedSourceType {
                source_type: trimmed.to_string(),
            },
        ),
    }
}

fn parse_mysql(raw: &str) -> (NeutralType, Vec<(WarningKind, WarningDetail)>) {
    let (base, args, rest) = split_type(raw);
    let unsigned = base.contains("unsigned") || rest.contains("unsigned");
    let clean_base = base
        .replace("unsigned", "")
        .replace("zerofill", "")
        .replace("signed", "");
    let clean_base = collapse_ws(&clean_base);

    let ty = match clean_base.as_str() {
        "bool" | "boolean" => NeutralType::Bool,
        "tinyint" if !unsigned && args.as_deref() == Some("1") => NeutralType::Bool,
        "tinyint" => NeutralType::TinyInt { unsigned },
        "smallint" => NeutralType::SmallInt { unsigned },
        "mediumint" | "int" | "integer" => NeutralType::Int { unsigned },
        "bigint" => NeutralType::BigInt { unsigned },
        "decimal" | "dec" | "numeric" | "fixed" => {
            let (p, s) = parse_prec_scale(args.as_deref());
            NeutralType::Decimal {
                precision: p,
                scale: s,
            }
        }
        "float" => {
            if let Some(p) = parse_len(args.as_deref())
                && p > 24
            {
                NeutralType::Float64
            } else {
                NeutralType::Float32
            }
        }
        "double" | "double precision" | "real" => NeutralType::Float64,
        "char" | "national char" | "nchar" => NeutralType::Text {
            max_len: parse_len(args.as_deref()).or(Some(1)),
            fixed: true,
        },
        "varchar" | "national varchar" | "nvarchar" => NeutralType::Text {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "tinytext" => NeutralType::Text {
            max_len: Some(255),
            fixed: false,
        },
        "text" => NeutralType::Text {
            max_len: Some(65_535),
            fixed: false,
        },
        "mediumtext" => NeutralType::Text {
            max_len: Some(16_777_215),
            fixed: false,
        },
        "longtext" => NeutralType::Text {
            max_len: None,
            fixed: false,
        },
        "date" => NeutralType::Date,
        "time" => NeutralType::Time {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(0)),
            with_tz: false,
        },
        "datetime" => NeutralType::DateTime {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(0)),
            with_tz: false,
        },
        "timestamp" => {
            // MySQL renders TIMESTAMP in the session time zone without an offset.
            return (
                NeutralType::DateTime {
                    precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(0)),
                    with_tz: false,
                },
                vec![(
                    WarningKind::LossyType,
                    WarningDetail::MysqlTimestampSessionTz,
                )],
            );
        }
        "year" => NeutralType::SmallInt { unsigned: true },
        "binary" => NeutralType::Binary {
            max_len: parse_len(args.as_deref()).or(Some(1)),
            fixed: true,
        },
        "varbinary" => NeutralType::Binary {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "tinyblob" => NeutralType::Binary {
            max_len: Some(255),
            fixed: false,
        },
        "blob" => NeutralType::Binary {
            max_len: Some(65_535),
            fixed: false,
        },
        "mediumblob" => NeutralType::Binary {
            max_len: Some(16_777_215),
            fixed: false,
        },
        "longblob" => NeutralType::Binary {
            max_len: None,
            fixed: false,
        },
        "bit" => {
            if args.as_deref() == Some("1") || args.is_none() {
                NeutralType::Bool
            } else {
                let bits = parse_len(args.as_deref()).unwrap_or(64);
                let bytes = bits.div_ceil(8);
                return (
                    NeutralType::Binary {
                        max_len: Some(bytes),
                        fixed: false,
                    },
                    vec![(
                        WarningKind::LossyType,
                        WarningDetail::MysqlBitToBinary {
                            source_type: raw.to_string(),
                            bytes,
                        },
                    )],
                );
            }
        }
        "json" => NeutralType::Json,
        "enum" | "set" => {
            return (
                NeutralType::Text {
                    max_len: None,
                    fixed: false,
                },
                vec![(
                    WarningKind::LossyType,
                    WarningDetail::MysqlEnumOrSetToText {
                        kind: clean_base.to_ascii_uppercase(),
                    },
                )],
            );
        }
        _ => {
            return unknown(
                raw,
                WarningDetail::UnrecognisedType {
                    engine: DbKind::Mysql,
                    source_type: raw.to_string(),
                },
            );
        }
    };
    (ty, Vec::new())
}

fn parse_postgres(raw: &str) -> (NeutralType, Vec<(WarningKind, WarningDetail)>) {
    let shortened = shorten_pg_type(raw);
    let lower = shortened.to_ascii_lowercase();
    if lower.ends_with("[]") {
        return unknown(
            raw,
            WarningDetail::PostgresArrayToText {
                source_type: raw.to_string(),
            },
        );
    }
    let (base, args, rest) = split_type(&shortened);

    let ty = match base.as_str() {
        "bool" | "boolean" => NeutralType::Bool,
        "smallint" | "int2" | "smallserial" | "serial2" => {
            NeutralType::SmallInt { unsigned: false }
        }
        "integer" | "int" | "int4" | "serial" | "serial4" => NeutralType::Int { unsigned: false },
        "bigint" | "int8" | "bigserial" | "serial8" => NeutralType::BigInt { unsigned: false },
        "numeric" | "decimal" => {
            let (p, s) = parse_prec_scale(args.as_deref());
            NeutralType::Decimal {
                precision: p,
                scale: s,
            }
        }
        "real" | "float4" => NeutralType::Float32,
        "double precision" | "float8" => NeutralType::Float64,
        "float" => match parse_len(args.as_deref()) {
            Some(p) if p <= 24 => NeutralType::Float32,
            _ => NeutralType::Float64,
        },
        "char" | "character" => NeutralType::Text {
            max_len: parse_len(args.as_deref()).or(Some(1)),
            fixed: true,
        },
        "varchar" | "character varying" => NeutralType::Text {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "text" | "citext" => NeutralType::Text {
            max_len: None,
            fixed: false,
        },
        "date" => NeutralType::Date,
        "time" => NeutralType::Time {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(6)),
            with_tz: rest.contains("with time zone"),
        },
        "timetz" => NeutralType::Time {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(6)),
            with_tz: true,
        },
        "timestamp" => NeutralType::DateTime {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(6)),
            with_tz: rest.contains("with time zone"),
        },
        "timestamptz" => NeutralType::DateTime {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(6)),
            with_tz: true,
        },
        "bytea" => NeutralType::Binary {
            max_len: None,
            fixed: false,
        },
        "json" | "jsonb" => NeutralType::Json,
        "uuid" => NeutralType::Uuid,
        "money" => {
            return (
                NeutralType::Decimal {
                    precision: Some(19),
                    scale: Some(2),
                },
                vec![(
                    WarningKind::LossyType,
                    WarningDetail::PostgresMoneyToDecimal,
                )],
            );
        }
        _ => {
            return unknown(
                raw,
                WarningDetail::UnrecognisedType {
                    engine: DbKind::Postgres,
                    source_type: raw.to_string(),
                },
            );
        }
    };
    (ty, Vec::new())
}

fn parse_sqlite(raw: &str) -> (NeutralType, Vec<(WarningKind, WarningDetail)>) {
    let (base, args, rest) = split_type(raw);
    let unsigned = base.contains("unsigned") || rest.contains("unsigned");
    let clean = collapse_ws(&base.replace("unsigned", ""));
    let ty = match clean.as_str() {
        "bool" | "boolean" => NeutralType::Bool,
        "tinyint" if !unsigned && args.as_deref() == Some("1") => NeutralType::Bool,
        "tinyint" => NeutralType::TinyInt { unsigned },
        "smallint" | "int2" => NeutralType::SmallInt { unsigned },
        "int" | "integer" | "mediumint" | "int4" => NeutralType::BigInt { unsigned: false },
        "bigint" | "int8" => NeutralType::BigInt { unsigned },
        "decimal" | "numeric" => {
            let (p, s) = parse_prec_scale(args.as_deref());
            NeutralType::Decimal {
                precision: p,
                scale: s,
            }
        }
        "float" => NeutralType::Float32,
        "real" | "double" | "double precision" => NeutralType::Float64,
        "char" | "nchar" => NeutralType::Text {
            max_len: parse_len(args.as_deref()).or(Some(1)),
            fixed: true,
        },
        "varchar" | "nvarchar" | "varying character" | "native character" => NeutralType::Text {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "text" | "clob" => NeutralType::Text {
            max_len: None,
            fixed: false,
        },
        "date" => NeutralType::Date,
        "time" => NeutralType::Time {
            precision: None,
            with_tz: false,
        },
        "datetime" | "timestamp" => NeutralType::DateTime {
            precision: None,
            with_tz: rest.contains("with time zone"),
        },
        "timestamptz" => NeutralType::DateTime {
            precision: None,
            with_tz: true,
        },
        "blob" => NeutralType::Binary {
            max_len: None,
            fixed: false,
        },
        "json" | "jsonb" => NeutralType::Json,
        "uuid" => NeutralType::Uuid,
        _ => {
            return unknown(
                raw,
                WarningDetail::UnrecognisedType {
                    engine: DbKind::Sqlite,
                    source_type: raw.to_string(),
                },
            );
        }
    };
    (ty, Vec::new())
}

fn parse_oracle(raw: &str) -> (NeutralType, Vec<(WarningKind, WarningDetail)>) {
    let (base, args, rest) = split_type(raw);
    let ty = match base.as_str() {
        "number" => {
            let (p, s) = parse_prec_scale(args.as_deref());
            match (p, s) {
                (Some(p), s) => NeutralType::Decimal {
                    precision: Some(p),
                    scale: s.or(Some(0)),
                },
                (None, Some(0)) => NeutralType::Decimal {
                    precision: None,
                    scale: Some(0),
                },
                (None, _) => NeutralType::Decimal {
                    precision: None,
                    scale: None,
                },
            }
        }
        "integer" | "int" | "smallint" => NeutralType::Decimal {
            precision: Some(38),
            scale: Some(0),
        },
        "binary_float" => NeutralType::Float32,
        "binary_double" => NeutralType::Float64,
        "float" => match parse_len(args.as_deref()) {
            Some(p) if p <= 24 => NeutralType::Float32,
            _ => NeutralType::Float64,
        },
        "char" | "nchar" => NeutralType::Text {
            max_len: parse_len(args.as_deref()).or(Some(1)),
            fixed: true,
        },
        "varchar2" | "nvarchar2" | "varchar" => NeutralType::Text {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "clob" | "nclob" | "long" => NeutralType::Text {
            max_len: None,
            fixed: false,
        },
        // Oracle DATE always carries year..second.
        "date" => NeutralType::DateTime {
            precision: Some(0),
            with_tz: false,
        },
        "timestamp" => NeutralType::DateTime {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(6)),
            with_tz: rest.contains("time zone"),
        },
        "timestamp with time zone" | "timestamp with local time zone" => NeutralType::DateTime {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(6)),
            with_tz: true,
        },
        "raw" => NeutralType::Binary {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "blob" | "long raw" => NeutralType::Binary {
            max_len: None,
            fixed: false,
        },
        "json" => NeutralType::Json,
        "boolean" => NeutralType::Bool,
        _ => {
            return unknown(
                raw,
                WarningDetail::UnrecognisedType {
                    engine: DbKind::Oracle,
                    source_type: raw.to_string(),
                },
            );
        }
    };
    (ty, Vec::new())
}

fn parse_sqlserver(raw: &str) -> (NeutralType, Vec<(WarningKind, WarningDetail)>) {
    let (base, args, _) = split_type(raw);
    let ty = match base.as_str() {
        "bit" => NeutralType::Bool,
        // SQL Server TINYINT is unsigned 0..255.
        "tinyint" => NeutralType::TinyInt { unsigned: true },
        "smallint" => NeutralType::SmallInt { unsigned: false },
        "int" => NeutralType::Int { unsigned: false },
        "bigint" => NeutralType::BigInt { unsigned: false },
        "decimal" | "numeric" => {
            let (p, s) = parse_prec_scale(args.as_deref());
            NeutralType::Decimal {
                precision: p,
                scale: s,
            }
        }
        "money" => NeutralType::Decimal {
            precision: Some(19),
            scale: Some(4),
        },
        "smallmoney" => NeutralType::Decimal {
            precision: Some(10),
            scale: Some(4),
        },
        "real" => NeutralType::Float32,
        "float" => match parse_len(args.as_deref()) {
            Some(p) if p <= 24 => NeutralType::Float32,
            _ => NeutralType::Float64,
        },
        "char" | "nchar" => NeutralType::Text {
            max_len: parse_len(args.as_deref()).or(Some(1)),
            fixed: true,
        },
        "varchar" | "nvarchar" | "text" | "ntext" => NeutralType::Text {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "date" => NeutralType::Date,
        "time" => NeutralType::Time {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(7)),
            with_tz: false,
        },
        "datetime" => NeutralType::DateTime {
            precision: Some(3),
            with_tz: false,
        },
        "smalldatetime" => NeutralType::DateTime {
            precision: Some(0),
            with_tz: false,
        },
        "datetime2" => NeutralType::DateTime {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(7)),
            with_tz: false,
        },
        "datetimeoffset" => NeutralType::DateTime {
            precision: Some(parse_frac_prec(args.as_deref()).unwrap_or(7)),
            with_tz: true,
        },
        "binary" => NeutralType::Binary {
            max_len: parse_len(args.as_deref()).or(Some(1)),
            fixed: true,
        },
        "varbinary" | "image" => NeutralType::Binary {
            max_len: parse_len(args.as_deref()),
            fixed: false,
        },
        "uniqueidentifier" => NeutralType::Uuid,
        _ => {
            return unknown(
                raw,
                WarningDetail::UnrecognisedType {
                    engine: DbKind::SqlServer,
                    source_type: raw.to_string(),
                },
            );
        }
    };
    (ty, Vec::new())
}

/// Emits the target-engine SQL DDL type string for a [`NeutralType`], plus any
/// structured warnings when the target cannot represent the type losslessly.
pub fn emit_type(engine: DbKind, ty: &NeutralType) -> (String, Vec<(WarningKind, WarningDetail)>) {
    match engine {
        DbKind::Mysql => emit_mysql(ty),
        DbKind::Postgres => emit_postgres(ty),
        DbKind::Sqlite => emit_sqlite(ty),
        DbKind::Oracle => emit_oracle(ty),
        DbKind::SqlServer => emit_sqlserver(ty),
        DbKind::Redis => (
            "TEXT".to_string(),
            vec![(
                WarningKind::UnknownTypeFallback,
                WarningDetail::RedisNotSqlTarget,
            )],
        ),
    }
}

fn emit_mysql(ty: &NeutralType) -> (String, Vec<(WarningKind, WarningDetail)>) {
    let mut w = Vec::new();
    let sql = match ty {
        NeutralType::Bool => "TINYINT(1)".to_string(),
        NeutralType::TinyInt { unsigned: false } => "TINYINT".to_string(),
        NeutralType::TinyInt { unsigned: true } => "TINYINT UNSIGNED".to_string(),
        NeutralType::SmallInt { unsigned: false } => "SMALLINT".to_string(),
        NeutralType::SmallInt { unsigned: true } => "SMALLINT UNSIGNED".to_string(),
        NeutralType::Int { unsigned: false } => "INT".to_string(),
        NeutralType::Int { unsigned: true } => "INT UNSIGNED".to_string(),
        NeutralType::BigInt { unsigned: false } => "BIGINT".to_string(),
        NeutralType::BigInt { unsigned: true } => "BIGINT UNSIGNED".to_string(),
        NeutralType::Decimal { precision, scale } => match (precision, scale) {
            (Some(p), Some(s)) => {
                let cp = (*p).clamp(1, 65);
                let cs = (*s).min(cp).min(30);
                if cp != *p || cs != *s {
                    w.push((
                        WarningKind::LossyType,
                        WarningDetail::DecimalClamped {
                            engine: DbKind::Mysql,
                            from_precision: *p,
                            from_scale: *s,
                            to_precision: cp,
                            to_scale: cs,
                        },
                    ));
                }
                format!("DECIMAL({cp},{cs})")
            }
            (Some(p), None) => {
                let cp = (*p).clamp(1, 65);
                if cp != *p {
                    w.push((
                        WarningKind::LossyType,
                        WarningDetail::DecimalClamped {
                            engine: DbKind::Mysql,
                            from_precision: *p,
                            from_scale: 0,
                            to_precision: cp,
                            to_scale: 0,
                        },
                    ));
                }
                format!("DECIMAL({cp},0)")
            }
            (None, _) => {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::UnconstrainedDecimal {
                        engine: DbKind::Mysql,
                        target_type: "DECIMAL(65,30)".to_string(),
                    },
                ));
                "DECIMAL(65,30)".to_string()
            }
        },
        NeutralType::Float32 => "FLOAT".to_string(),
        NeutralType::Float64 => "DOUBLE".to_string(),
        NeutralType::Text { max_len, fixed } => match (max_len, fixed) {
            (Some(n), true) if *n <= 255 => format!("CHAR({n})"),
            (Some(n), false) if *n <= 16_383 => format!("VARCHAR({n})"),
            (Some(n), _) if *n <= 65_535 => "TEXT".to_string(),
            (Some(n), _) if *n <= 16_777_215 => "MEDIUMTEXT".to_string(),
            _ => "LONGTEXT".to_string(),
        },
        NeutralType::Date => "DATE".to_string(),
        NeutralType::Time { precision, with_tz } => {
            if *with_tz {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::TimeTzOffsetDropped {
                        engine: DbKind::Mysql,
                    },
                ));
            }
            match precision {
                Some(0) => "TIME".to_string(),
                Some(p) => {
                    let cp = (*p).min(6);
                    if cp != *p {
                        w.push((
                            WarningKind::LossyType,
                            WarningDetail::TimePrecisionClamped {
                                engine: DbKind::Mysql,
                                from: *p,
                                to: cp,
                            },
                        ));
                    }
                    format!("TIME({cp})")
                }
                None => "TIME(6)".to_string(),
            }
        }
        NeutralType::DateTime { precision, with_tz } => {
            if *with_tz {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::DateTimeTzConvertedToUtc {
                        engine: DbKind::Mysql,
                    },
                ));
            }
            match precision {
                Some(0) => "DATETIME".to_string(),
                Some(p) => {
                    let cp = (*p).min(6);
                    if cp != *p {
                        w.push((
                            WarningKind::LossyType,
                            WarningDetail::DateTimePrecisionClamped {
                                engine: DbKind::Mysql,
                                from: *p,
                                to: cp,
                            },
                        ));
                    }
                    format!("DATETIME({cp})")
                }
                None => "DATETIME(6)".to_string(),
            }
        }
        NeutralType::Binary { max_len, fixed } => match (max_len, fixed) {
            (Some(n), true) if *n <= 255 => format!("BINARY({n})"),
            (Some(n), false) if *n <= 65_535 => format!("VARBINARY({n})"),
            (Some(n), _) if *n <= 16_777_215 => "MEDIUMBLOB".to_string(),
            _ => "LONGBLOB".to_string(),
        },
        NeutralType::Json => "JSON".to_string(),
        NeutralType::Uuid => {
            w.push((
                WarningKind::LossyType,
                WarningDetail::UuidAsText {
                    engine: DbKind::Mysql,
                    target_type: "CHAR(36)".to_string(),
                },
            ));
            "CHAR(36)".to_string()
        }
        NeutralType::Unknown { .. } => "LONGTEXT".to_string(),
    };
    (sql, w)
}

fn emit_postgres(ty: &NeutralType) -> (String, Vec<(WarningKind, WarningDetail)>) {
    let mut w = Vec::new();
    let sql = match ty {
        NeutralType::Bool => "boolean".to_string(),
        NeutralType::TinyInt { .. } => "smallint".to_string(),
        NeutralType::SmallInt { unsigned: false } => "smallint".to_string(),
        NeutralType::SmallInt { unsigned: true } => "integer".to_string(),
        NeutralType::Int { unsigned: false } => "integer".to_string(),
        NeutralType::Int { unsigned: true } => "bigint".to_string(),
        NeutralType::BigInt { unsigned: false } => "bigint".to_string(),
        NeutralType::BigInt { unsigned: true } => "numeric(20,0)".to_string(),
        NeutralType::Decimal { precision, scale } => match (precision, scale) {
            (Some(p), Some(s)) if *p > 0 => format!("numeric({p},{})", (*s).min(*p)),
            (Some(p), None) if *p > 0 => format!("numeric({p},0)"),
            _ => "numeric".to_string(),
        },
        NeutralType::Float32 => "real".to_string(),
        NeutralType::Float64 => "double precision".to_string(),
        NeutralType::Text { max_len, fixed } => match (max_len, fixed) {
            (Some(n), true) if *n <= 10_485_760 => format!("char({n})"),
            // The byte limit of MySQL TEXT, not a length somebody chose.
            (Some(65_535), false) => "text".to_string(),
            (Some(n), false) if *n <= 10_485_760 => format!("varchar({n})"),
            _ => "text".to_string(),
        },
        NeutralType::Date => "date".to_string(),
        NeutralType::Time { precision, with_tz } => {
            if let Some(p) = precision
                && *p > 6
            {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::TimePrecisionClamped {
                        engine: DbKind::Postgres,
                        from: *p,
                        to: 6,
                    },
                ));
            }
            let p = precision
                .map(|v| format!("({})", v.min(6)))
                .unwrap_or_default();
            if *with_tz {
                format!("time{p} with time zone")
            } else {
                format!("time{p}")
            }
        }
        NeutralType::DateTime { precision, with_tz } => {
            if let Some(p) = precision
                && *p > 6
            {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::DateTimePrecisionClamped {
                        engine: DbKind::Postgres,
                        from: *p,
                        to: 6,
                    },
                ));
            }
            let p = precision
                .map(|v| format!("({})", v.min(6)))
                .unwrap_or_default();
            if *with_tz {
                format!("timestamptz{p}")
            } else {
                format!("timestamp{p}")
            }
        }
        NeutralType::Binary { .. } => "bytea".to_string(),
        // Use `json` rather than `jsonb` to preserve key order, whitespace, and exact text.
        NeutralType::Json => "json".to_string(),
        NeutralType::Uuid => "uuid".to_string(),
        NeutralType::Unknown { .. } => "text".to_string(),
    };
    (sql, w)
}

fn emit_sqlite(ty: &NeutralType) -> (String, Vec<(WarningKind, WarningDetail)>) {
    let mut w = Vec::new();
    let sql = match ty {
        NeutralType::Bool => "INTEGER".to_string(),
        NeutralType::TinyInt { .. }
        | NeutralType::SmallInt { .. }
        | NeutralType::Int { .. }
        | NeutralType::BigInt { unsigned: false } => "INTEGER".to_string(),
        NeutralType::BigInt { unsigned: true } => {
            w.push((
                WarningKind::LossyType,
                WarningDetail::SqliteBigIntUnsignedAsText,
            ));
            "TEXT".to_string()
        }
        NeutralType::Decimal { .. } => {
            w.push((WarningKind::LossyType, WarningDetail::SqliteDecimalAsText));
            "TEXT".to_string()
        }
        NeutralType::Float32 | NeutralType::Float64 => "REAL".to_string(),
        NeutralType::Text { .. } => "TEXT".to_string(),
        NeutralType::Date | NeutralType::Time { .. } | NeutralType::DateTime { .. } => {
            "TEXT".to_string()
        }
        NeutralType::Binary { .. } => "BLOB".to_string(),
        NeutralType::Json => {
            w.push((WarningKind::LossyType, WarningDetail::SqliteJsonAsText));
            "TEXT".to_string()
        }
        NeutralType::Uuid => {
            w.push((WarningKind::LossyType, WarningDetail::SqliteUuidAsText));
            "TEXT".to_string()
        }
        NeutralType::Unknown { .. } => "TEXT".to_string(),
    };
    (sql, w)
}

fn emit_oracle(ty: &NeutralType) -> (String, Vec<(WarningKind, WarningDetail)>) {
    let mut w = Vec::new();
    let sql = match ty {
        NeutralType::Bool => "NUMBER(1)".to_string(),
        NeutralType::TinyInt { .. } => "NUMBER(3)".to_string(),
        NeutralType::SmallInt { .. } => "NUMBER(5)".to_string(),
        NeutralType::Int { .. } => "NUMBER(10)".to_string(),
        NeutralType::BigInt { unsigned: false } => "NUMBER(19)".to_string(),
        NeutralType::BigInt { unsigned: true } => "NUMBER(20)".to_string(),
        NeutralType::Decimal { precision, scale } => match (precision, scale) {
            // A fixed scale would leave too few digits before the decimal point and
            // refuse large values; plain NUMBER rounds the last digits instead.
            (Some(p), Some(s)) if *p > 38 && *s > 0 => {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::UnconstrainedDecimal {
                        engine: DbKind::Oracle,
                        target_type: "NUMBER".to_string(),
                    },
                ));
                "NUMBER".to_string()
            }
            (Some(p), Some(s)) => {
                let cp = (*p).clamp(1, 38);
                let cs = (*s).min(cp);
                if cp != *p || cs != *s {
                    w.push((
                        WarningKind::LossyType,
                        WarningDetail::DecimalClamped {
                            engine: DbKind::Oracle,
                            from_precision: *p,
                            from_scale: *s,
                            to_precision: cp,
                            to_scale: cs,
                        },
                    ));
                }
                format!("NUMBER({cp},{cs})")
            }
            (Some(p), None) => {
                let cp = (*p).clamp(1, 38);
                if cp != *p {
                    w.push((
                        WarningKind::LossyType,
                        WarningDetail::DecimalClamped {
                            engine: DbKind::Oracle,
                            from_precision: *p,
                            from_scale: 0,
                            to_precision: cp,
                            to_scale: 0,
                        },
                    ));
                }
                format!("NUMBER({cp})")
            }
            (None, Some(0)) => "NUMBER(*,0)".to_string(),
            (None, _) => "NUMBER".to_string(),
        },
        NeutralType::Float32 => "BINARY_FLOAT".to_string(),
        NeutralType::Float64 => "BINARY_DOUBLE".to_string(),
        NeutralType::Text { max_len, fixed } => match (max_len, fixed) {
            (Some(n), true) if *n <= 2000 => format!("CHAR({n} CHAR)"),
            (Some(n), false) if *n <= 4000 => format!("VARCHAR2({n} CHAR)"),
            _ => "CLOB".to_string(),
        },
        NeutralType::Date => {
            w.push((
                WarningKind::LossyType,
                WarningDetail::OracleDateIncludesTime,
            ));
            "DATE".to_string()
        }
        NeutralType::Time { .. } => {
            w.push((
                WarningKind::LossyType,
                WarningDetail::OracleNoStandaloneTime,
            ));
            "VARCHAR2(32)".to_string()
        }
        NeutralType::DateTime { precision, with_tz } => {
            if let Some(p) = precision
                && *p > 9
            {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::DateTimePrecisionClamped {
                        engine: DbKind::Oracle,
                        from: *p,
                        to: 9,
                    },
                ));
            }
            let p = precision
                .map(|v| format!("({})", v.min(9)))
                .unwrap_or_default();
            if *with_tz {
                format!("TIMESTAMP{p} WITH TIME ZONE")
            } else {
                format!("TIMESTAMP{p}")
            }
        }
        NeutralType::Binary { max_len, .. } => match max_len {
            Some(n) if *n <= 2000 => format!("RAW({n})"),
            _ => "BLOB".to_string(),
        },
        NeutralType::Json => {
            w.push((WarningKind::LossyType, WarningDetail::OracleJsonAsClob));
            "CLOB".to_string()
        }
        NeutralType::Uuid => {
            w.push((
                WarningKind::LossyType,
                WarningDetail::UuidAsText {
                    engine: DbKind::Oracle,
                    target_type: "VARCHAR2(36)".to_string(),
                },
            ));
            "VARCHAR2(36)".to_string()
        }
        NeutralType::Unknown { .. } => "CLOB".to_string(),
    };
    (sql, w)
}

fn emit_sqlserver(ty: &NeutralType) -> (String, Vec<(WarningKind, WarningDetail)>) {
    let mut w = Vec::new();
    let sql = match ty {
        NeutralType::Bool => "BIT".to_string(),
        NeutralType::TinyInt { unsigned: true } => "TINYINT".to_string(),
        NeutralType::TinyInt { unsigned: false } => "SMALLINT".to_string(),
        NeutralType::SmallInt { unsigned: false } => "SMALLINT".to_string(),
        NeutralType::SmallInt { unsigned: true } => "INT".to_string(),
        NeutralType::Int { unsigned: false } => "INT".to_string(),
        NeutralType::Int { unsigned: true } => "BIGINT".to_string(),
        NeutralType::BigInt { unsigned: false } => "BIGINT".to_string(),
        NeutralType::BigInt { unsigned: true } => "DECIMAL(20,0)".to_string(),
        NeutralType::Decimal { precision, scale } => match (precision, scale) {
            (Some(p), Some(s)) => {
                let cp = (*p).clamp(1, 38);
                let cs = (*s).min(cp);
                if cp != *p || cs != *s {
                    w.push((
                        WarningKind::LossyType,
                        WarningDetail::DecimalClamped {
                            engine: DbKind::SqlServer,
                            from_precision: *p,
                            from_scale: *s,
                            to_precision: cp,
                            to_scale: cs,
                        },
                    ));
                }
                format!("DECIMAL({cp},{cs})")
            }
            (Some(p), None) => {
                let cp = (*p).clamp(1, 38);
                if cp != *p {
                    w.push((
                        WarningKind::LossyType,
                        WarningDetail::DecimalClamped {
                            engine: DbKind::SqlServer,
                            from_precision: *p,
                            from_scale: 0,
                            to_precision: cp,
                            to_scale: 0,
                        },
                    ));
                }
                format!("DECIMAL({cp},0)")
            }
            (None, _) => {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::UnconstrainedDecimal {
                        engine: DbKind::SqlServer,
                        target_type: "DECIMAL(38,10)".to_string(),
                    },
                ));
                "DECIMAL(38,10)".to_string()
            }
        },
        NeutralType::Float32 => "REAL".to_string(),
        NeutralType::Float64 => "FLOAT".to_string(),
        NeutralType::Text { max_len, fixed } => match (max_len, fixed) {
            (Some(n), true) if *n <= 4000 => format!("NCHAR({n})"),
            (Some(n), false) if *n <= 4000 => format!("NVARCHAR({n})"),
            _ => "NVARCHAR(MAX)".to_string(),
        },
        NeutralType::Date => "DATE".to_string(),
        NeutralType::Time { precision, with_tz } => {
            if *with_tz {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::TimeTzOffsetDropped {
                        engine: DbKind::SqlServer,
                    },
                ));
            }
            match precision {
                Some(p) => {
                    let cp = (*p).min(7);
                    if cp != *p {
                        w.push((
                            WarningKind::LossyType,
                            WarningDetail::TimePrecisionClamped {
                                engine: DbKind::SqlServer,
                                from: *p,
                                to: cp,
                            },
                        ));
                    }
                    format!("TIME({cp})")
                }
                None => "TIME".to_string(),
            }
        }
        NeutralType::DateTime { precision, with_tz } => {
            if let Some(p) = precision
                && *p > 7
            {
                w.push((
                    WarningKind::LossyType,
                    WarningDetail::DateTimePrecisionClamped {
                        engine: DbKind::SqlServer,
                        from: *p,
                        to: 7,
                    },
                ));
            }
            let p = precision
                .map(|v| format!("({})", v.min(7)))
                .unwrap_or_default();
            if *with_tz {
                format!("DATETIMEOFFSET{p}")
            } else {
                format!("DATETIME2{p}")
            }
        }
        NeutralType::Binary { max_len, fixed } => match (max_len, fixed) {
            (Some(n), true) if *n <= 8000 => format!("BINARY({n})"),
            (Some(n), false) if *n <= 8000 => format!("VARBINARY({n})"),
            _ => "VARBINARY(MAX)".to_string(),
        },
        NeutralType::Json => {
            w.push((
                WarningKind::LossyType,
                WarningDetail::SqlServerJsonAsNvarcharMax,
            ));
            "NVARCHAR(MAX)".to_string()
        }
        NeutralType::Uuid => "UNIQUEIDENTIFIER".to_string(),
        NeutralType::Unknown { .. } => "NVARCHAR(MAX)".to_string(),
    };
    (sql, w)
}

/// Returns `true` when `target_sql` is an unbounded LOB type that cannot be
/// used directly in a primary key on MySQL, Oracle, or SQL Server.
pub(crate) fn is_unbounded_lob_for_pk(engine: DbKind, target_sql: &str) -> bool {
    let u = target_sql.to_ascii_uppercase();
    match engine {
        DbKind::Mysql => matches!(
            u.as_str(),
            "TEXT" | "MEDIUMTEXT" | "LONGTEXT" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" | "JSON"
        ),
        DbKind::Oracle => matches!(u.as_str(), "CLOB" | "NCLOB" | "BLOB" | "LONG" | "LONG RAW"),
        DbKind::SqlServer => u.ends_with("(MAX)"),
        DbKind::Postgres | DbKind::Sqlite | DbKind::Redis => false,
    }
}
