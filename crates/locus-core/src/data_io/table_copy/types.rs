//! Explicit cross-engine type mapping through a [`NeutralType`].
//!
//! Pure, no I/O. Every engine pair maps through [`parse_type`] (source engine
//! DDL spelling → neutral type) and [`emit_type`] (neutral type → target engine
//! DDL spelling). Unknown or lossy conversions always attach a warning; nothing
//! falls back silently.

use crate::connection::store::DbKind;
use crate::query::column_types::shorten_pg_type;

/// Kind of warning emitted while mapping a column or planning a table copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningKind {
    /// Source type could not be parsed; mapped to text as a fallback.
    UnknownTypeFallback,
    /// Target type cannot represent the full range, precision, scale, length,
    /// or semantics of the source type (for example `BIGINT UNSIGNED` or
    /// `DECIMAL` into SQLite, `TIMESTAMPTZ` into MySQL, or precision clamping).
    LossyType,
    /// Target engine (Oracle) stores empty strings (`''`) as `NULL`.
    OracleEmptyStringAsNull,
    /// Target primary key was omitted or may fail on unbounded LOB types.
    PrimaryKeyIssue,
    /// A source schema feature (default, index, foreign key, identity) is not
    /// copied in this version.
    NotCopied,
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
    pub warnings: Vec<(WarningKind, String)>,
}

/// Maps a source column type string directly to a target engine SQL type
/// through [`NeutralType`], collecting every warning along the way.
pub fn map_type(source_engine: DbKind, target_engine: DbKind, source_sql: &str) -> MappedType {
    let (neutral, mut warnings) = parse_type(source_engine, source_sql);
    let (target_sql, emit_warnings) = emit_type(target_engine, &neutral);
    warnings.extend(emit_warnings);
    // Oracle stores '' as NULL in all character columns (VARCHAR2, CHAR, NVARCHAR2, CLOB).
    if target_engine == DbKind::Oracle && is_oracle_empty_string_affected(&neutral) {
        warnings.push((
            WarningKind::OracleEmptyStringAsNull,
            "Oracle stores empty strings ('') as NULL".to_string(),
        ));
    }
    MappedType {
        neutral,
        target_sql,
        warnings,
    }
}

fn is_oracle_empty_string_affected(t: &NeutralType) -> bool {
    matches!(
        t,
        NeutralType::Text { .. }
            | NeutralType::Json
            | NeutralType::Uuid
            | NeutralType::Unknown { .. }
            | NeutralType::Time { .. }
    )
}

/// Splits `base(args) rest` into `(lowercased_base, Option<args>, lowercased_rest)`.
/// Preserves spaces inside `base` (e.g. `double precision`, `timestamp with time zone`).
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

fn unknown(raw: &str, reason: &str) -> (NeutralType, Vec<(WarningKind, String)>) {
    (
        NeutralType::Unknown {
            original: raw.trim().to_string(),
        },
        vec![(WarningKind::UnknownTypeFallback, reason.to_string())],
    )
}

/// Parses a column type spelling from `engine` into a [`NeutralType`] plus any
/// warnings about unknown or lossy interpretation.
pub fn parse_type(engine: DbKind, raw: &str) -> (NeutralType, Vec<(WarningKind, String)>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return unknown(
            trimmed,
            "source column has no declared type; mapped to text",
        );
    }
    match engine {
        DbKind::Mysql => parse_mysql(trimmed),
        DbKind::Postgres => parse_postgres(trimmed),
        DbKind::Sqlite => parse_sqlite(trimmed),
        DbKind::Oracle => parse_oracle(trimmed),
        DbKind::SqlServer => parse_sqlserver(trimmed),
        DbKind::Redis => unknown(
            trimmed,
            &format!("unsupported source engine type '{trimmed}'; mapped to text"),
        ),
    }
}

fn parse_mysql(raw: &str) -> (NeutralType, Vec<(WarningKind, String)>) {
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
            precision: parse_frac_prec(args.as_deref()),
            with_tz: false,
        },
        "datetime" => NeutralType::DateTime {
            precision: parse_frac_prec(args.as_deref()),
            with_tz: false,
        },
        "timestamp" => NeutralType::DateTime {
            precision: parse_frac_prec(args.as_deref()),
            with_tz: true,
        },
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
                        format!("MySQL {raw} mapped to binary({bytes})"),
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
                    format!(
                        "MySQL {} constraint is not preserved; mapped to text",
                        clean_base.to_ascii_uppercase()
                    ),
                )],
            );
        }
        _ => {
            return unknown(
                raw,
                &format!("unrecognised MySQL type '{raw}'; mapped to text"),
            );
        }
    };
    (ty, Vec::new())
}

fn parse_postgres(raw: &str) -> (NeutralType, Vec<(WarningKind, String)>) {
    let shortened = shorten_pg_type(raw);
    let lower = shortened.to_ascii_lowercase();
    if lower.ends_with("[]") {
        return unknown(
            raw,
            &format!("PostgreSQL array type '{raw}' has no portable target type; mapped to text"),
        );
    }
    let (base, args, rest) = split_type(&shortened);
    let full_base = if rest.is_empty() {
        base.as_str()
    } else {
        // e.g. timestamp(6) with time zone -> handled below
        base.as_str()
    };

    let ty = match full_base {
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
            precision: parse_frac_prec(args.as_deref()),
            with_tz: rest.contains("with time zone"),
        },
        "timetz" => NeutralType::Time {
            precision: parse_frac_prec(args.as_deref()),
            with_tz: true,
        },
        "timestamp" => NeutralType::DateTime {
            precision: parse_frac_prec(args.as_deref()),
            with_tz: rest.contains("with time zone"),
        },
        "timestamptz" => NeutralType::DateTime {
            precision: parse_frac_prec(args.as_deref()),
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
                    "PostgreSQL money formatting is locale-dependent; mapped to decimal(19,2)"
                        .to_string(),
                )],
            );
        }
        _ => {
            return unknown(
                raw,
                &format!("unrecognised PostgreSQL type '{raw}'; mapped to text"),
            );
        }
    };
    (ty, Vec::new())
}

fn parse_sqlite(raw: &str) -> (NeutralType, Vec<(WarningKind, String)>) {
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
                &format!("unrecognised SQLite type '{raw}'; mapped to text"),
            );
        }
    };
    (ty, Vec::new())
}

fn parse_oracle(raw: &str) -> (NeutralType, Vec<(WarningKind, String)>) {
    let (base, args, rest) = split_type(raw);
    let ty = match base.as_str() {
        "number" => {
            let (p, s) = parse_prec_scale(args.as_deref());
            match (p, s) {
                (Some(1), Some(0)) => NeutralType::Decimal {
                    precision: Some(1),
                    scale: Some(0),
                },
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
        // Oracle DATE always carries year..second!
        "date" => NeutralType::DateTime {
            precision: Some(0),
            with_tz: false,
        },
        "timestamp" => NeutralType::DateTime {
            precision: parse_frac_prec(args.as_deref()),
            with_tz: rest.contains("time zone"),
        },
        "timestamp with time zone" | "timestamp with local time zone" => NeutralType::DateTime {
            precision: parse_frac_prec(args.as_deref()),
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
                &format!("unrecognised Oracle type '{raw}'; mapped to text"),
            );
        }
    };
    (ty, Vec::new())
}

fn parse_sqlserver(raw: &str) -> (NeutralType, Vec<(WarningKind, String)>) {
    let (base, args, _) = split_type(raw);
    let ty = match base.as_str() {
        "bit" => NeutralType::Bool,
        // SQL Server TINYINT is unsigned 0..255!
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
            precision: parse_frac_prec(args.as_deref()),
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
            precision: parse_frac_prec(args.as_deref()),
            with_tz: false,
        },
        "datetimeoffset" => NeutralType::DateTime {
            precision: parse_frac_prec(args.as_deref()),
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
                &format!("unrecognised SQL Server type '{raw}'; mapped to text"),
            );
        }
    };
    (ty, Vec::new())
}

/// Emits the target-engine SQL DDL type string for a [`NeutralType`], plus any
/// warnings when the target cannot represent the type losslessly.
pub fn emit_type(engine: DbKind, ty: &NeutralType) -> (String, Vec<(WarningKind, String)>) {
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
                "Redis is not a SQL target; mapped to TEXT".to_string(),
            )],
        ),
    }
}

fn emit_mysql(ty: &NeutralType) -> (String, Vec<(WarningKind, String)>) {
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
                        format!("decimal({p},{s}) clamped to MySQL DECIMAL({cp},{cs})"),
                    ));
                }
                format!("DECIMAL({cp},{cs})")
            }
            (Some(p), None) => {
                let cp = (*p).clamp(1, 65);
                if cp != *p {
                    w.push((
                        WarningKind::LossyType,
                        format!("decimal({p}) clamped to MySQL DECIMAL({cp},0)"),
                    ));
                }
                format!("DECIMAL({cp},0)")
            }
            (None, _) => {
                w.push((
                    WarningKind::LossyType,
                    "unconstrained decimal mapped to MySQL DECIMAL(65,30); values exceeding precision or scale will fail or round"
                        .to_string(),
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
                    "MySQL TIME does not store time zone offsets; offset will be dropped"
                        .to_string(),
                ));
            }
            match precision {
                Some(p) if *p > 0 => {
                    let cp = (*p).min(6);
                    if cp != *p {
                        w.push((
                            WarningKind::LossyType,
                            format!("time({p}) precision clamped to MySQL TIME({cp})"),
                        ));
                    }
                    format!("TIME({cp})")
                }
                _ => "TIME".to_string(),
            }
        }
        NeutralType::DateTime { precision, with_tz } => {
            if *with_tz {
                w.push((
                    WarningKind::LossyType,
                    "MySQL DATETIME does not store time zone offsets; wall-clock time is kept without its offset"
                        .to_string(),
                ));
            }
            match precision {
                Some(p) if *p > 0 => {
                    let cp = (*p).min(6);
                    if cp != *p {
                        w.push((
                            WarningKind::LossyType,
                            format!("datetime({p}) precision clamped to MySQL DATETIME({cp})"),
                        ));
                    }
                    format!("DATETIME({cp})")
                }
                _ => "DATETIME".to_string(),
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
                "MySQL has no native UUID type; mapped to CHAR(36)".to_string(),
            ));
            "CHAR(36)".to_string()
        }
        NeutralType::Unknown { .. } => "LONGTEXT".to_string(),
    };
    (sql, w)
}

fn emit_postgres(ty: &NeutralType) -> (String, Vec<(WarningKind, String)>) {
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
            (Some(n), false) if *n <= 10_485_760 => format!("varchar({n})"),
            _ => "text".to_string(),
        },
        NeutralType::Date => "date".to_string(),
        NeutralType::Time { precision, with_tz } => {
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
                    format!("timestamp({p}) precision clamped to PostgreSQL maximum 6"),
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

fn emit_sqlite(ty: &NeutralType) -> (String, Vec<(WarningKind, String)>) {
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
                "SQLite INTEGER is signed 64-bit; BIGINT UNSIGNED is stored as TEXT to avoid overflow or float conversion"
                    .to_string(),
            ));
            "TEXT".to_string()
        }
        NeutralType::Decimal { .. } => {
            w.push((
                WarningKind::LossyType,
                "SQLite has no exact decimal type; stored as TEXT to preserve full precision"
                    .to_string(),
            ));
            "TEXT".to_string()
        }
        NeutralType::Float32 | NeutralType::Float64 => "REAL".to_string(),
        NeutralType::Text { .. } => "TEXT".to_string(),
        NeutralType::Date | NeutralType::Time { .. } | NeutralType::DateTime { .. } => {
            "TEXT".to_string()
        }
        NeutralType::Binary { .. } => "BLOB".to_string(),
        NeutralType::Json => {
            w.push((
                WarningKind::LossyType,
                "SQLite stores JSON as TEXT".to_string(),
            ));
            "TEXT".to_string()
        }
        NeutralType::Uuid => {
            w.push((
                WarningKind::LossyType,
                "SQLite stores UUID as TEXT".to_string(),
            ));
            "TEXT".to_string()
        }
        NeutralType::Unknown { .. } => "TEXT".to_string(),
    };
    (sql, w)
}

fn emit_oracle(ty: &NeutralType) -> (String, Vec<(WarningKind, String)>) {
    let mut w = Vec::new();
    let sql = match ty {
        NeutralType::Bool => "NUMBER(1)".to_string(),
        NeutralType::TinyInt { .. } => "NUMBER(3)".to_string(),
        NeutralType::SmallInt { .. } => "NUMBER(5)".to_string(),
        NeutralType::Int { .. } => "NUMBER(10)".to_string(),
        NeutralType::BigInt { unsigned: false } => "NUMBER(19)".to_string(),
        NeutralType::BigInt { unsigned: true } => "NUMBER(20)".to_string(),
        NeutralType::Decimal { precision, scale } => match (precision, scale) {
            (Some(p), Some(s)) => {
                let cp = (*p).clamp(1, 38);
                let cs = (*s).min(cp);
                if cp != *p || cs != *s {
                    w.push((
                        WarningKind::LossyType,
                        format!("decimal({p},{s}) clamped to Oracle NUMBER({cp},{cs})"),
                    ));
                }
                format!("NUMBER({cp},{cs})")
            }
            (Some(p), None) => {
                let cp = (*p).clamp(1, 38);
                if cp != *p {
                    w.push((
                        WarningKind::LossyType,
                        format!("decimal({p}) clamped to Oracle NUMBER({cp})"),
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
                "Oracle DATE always includes a time component (set to 00:00:00)".to_string(),
            ));
            "DATE".to_string()
        }
        NeutralType::Time { .. } => {
            w.push((
                WarningKind::LossyType,
                "Oracle has no standalone TIME type; mapped to VARCHAR2(32)".to_string(),
            ));
            "VARCHAR2(32)".to_string()
        }
        NeutralType::DateTime { precision, with_tz } => {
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
            w.push((
                WarningKind::LossyType,
                "JSON mapped to Oracle CLOB for broad version compatibility".to_string(),
            ));
            "CLOB".to_string()
        }
        NeutralType::Uuid => {
            w.push((
                WarningKind::LossyType,
                "Oracle has no native UUID type; mapped to VARCHAR2(36)".to_string(),
            ));
            "VARCHAR2(36)".to_string()
        }
        NeutralType::Unknown { .. } => "CLOB".to_string(),
    };
    (sql, w)
}

fn emit_sqlserver(ty: &NeutralType) -> (String, Vec<(WarningKind, String)>) {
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
                        format!("decimal({p},{s}) clamped to SQL Server DECIMAL({cp},{cs})"),
                    ));
                }
                format!("DECIMAL({cp},{cs})")
            }
            (Some(p), None) => {
                let cp = (*p).clamp(1, 38);
                if cp != *p {
                    w.push((
                        WarningKind::LossyType,
                        format!("decimal({p}) clamped to SQL Server DECIMAL({cp},0)"),
                    ));
                }
                format!("DECIMAL({cp},0)")
            }
            (None, _) => {
                w.push((
                    WarningKind::LossyType,
                    "unconstrained decimal mapped to SQL Server DECIMAL(38,10); values exceeding precision or scale will fail or round"
                        .to_string(),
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
                    "SQL Server TIME does not store time zone offsets; offset will be dropped"
                        .to_string(),
                ));
            }
            match precision {
                Some(p) => {
                    let cp = (*p).min(7);
                    if cp != *p {
                        w.push((
                            WarningKind::LossyType,
                            format!("time({p}) precision clamped to SQL Server TIME({cp})"),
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
                    format!("datetime({p}) precision clamped to SQL Server maximum 7"),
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
                "SQL Server stores JSON as NVARCHAR(MAX)".to_string(),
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
