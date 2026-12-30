//! SQL generation and lossless cell-to-parameter conversion for table copy.
//!
//! Reuses [`crate::data_io::import::sqlgen`] for identifier quoting, qualified
//! table names, and per-statement parameter limits. Adds `NOT NULL`,
//! `PRIMARY KEY`, binary `Param::Bytes`, and Oracle fractional-second / time-zone
//! timestamp placeholders.

use super::types::NeutralType;
use crate::connection::store::DbKind;
use crate::data_io::import::sqlgen::{qualified, quote_ident, rows_per_statement};
use db_core::{Cell, Param};

/// Builds the streaming `SELECT` statement for the source table.
pub fn select_sql(
    engine: DbKind,
    schema: Option<&str>,
    table: &str,
    columns: &[String],
    where_clause: Option<&str>,
) -> String {
    let cols = columns
        .iter()
        .map(|c| quote_ident(engine, c))
        .collect::<Vec<_>>()
        .join(", ");
    let table_q = qualified(engine, schema, table);
    let mut sql = format!("SELECT {cols} FROM {table_q}");
    if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
        // Strip an accidental leading WHERE if a caller passed it.
        let cond = if w.len() > 5
            && w.is_char_boundary(5)
            && w[..5].eq_ignore_ascii_case("where")
            && w.as_bytes()[5].is_ascii_whitespace()
        {
            w[5..].trim()
        } else {
            w
        };
        if !cond.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(cond);
        }
    }
    sql
}

/// One column specification for `CREATE TABLE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateColumn {
    pub name: String,
    pub sql_type: String,
    pub nullable: bool,
}

/// Builds `CREATE TABLE` with `NOT NULL` and optional `PRIMARY KEY (...)`.
/// Never emits `DROP TABLE` or `TRUNCATE TABLE`.
pub fn create_table_sql(
    engine: DbKind,
    schema: Option<&str>,
    table: &str,
    cols: &[CreateColumn],
    pk_columns: &[String],
) -> String {
    let mut lines: Vec<String> = cols
        .iter()
        .map(|c| {
            let mut s = format!("  {} {}", quote_ident(engine, &c.name), c.sql_type);
            if !c.nullable {
                s.push_str(" NOT NULL");
            }
            s
        })
        .collect();
    if !pk_columns.is_empty() {
        let pk = pk_columns
            .iter()
            .map(|c| quote_ident(engine, c))
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("  PRIMARY KEY ({pk})"));
    }
    format!(
        "CREATE TABLE {} (\n{}\n)",
        qualified(engine, schema, table),
        lines.join(",\n")
    )
}

/// Placeholder for one bound value on `target_engine`.
///
/// Oracle needs explicit `TO_DATE` / `TO_TIMESTAMP` / `TO_TIMESTAMP_TZ` to
/// parse ISO 8601 strings without depending on session `NLS_*` settings.
fn slot(engine: DbKind, ty: &NeutralType) -> &'static str {
    match (engine, ty) {
        (DbKind::Oracle, NeutralType::Date) => "TO_DATE(?, 'YYYY-MM-DD')",
        (DbKind::Oracle, NeutralType::DateTime { with_tz: false, .. }) => {
            "TO_TIMESTAMP(?, 'YYYY-MM-DD HH24:MI:SS.FF9')"
        }
        (DbKind::Oracle, NeutralType::DateTime { with_tz: true, .. }) => {
            "TO_TIMESTAMP_TZ(?, 'YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM')"
        }
        _ => "?",
    }
}

/// Per-statement row cap, reusing the import module's driver parameter limits.
pub fn batch_rows_per_stmt(engine: DbKind, ncols: usize, batch_size: usize) -> usize {
    rows_per_statement(engine, ncols, batch_size)
}

/// Builds a parameterized multi-row `INSERT` (or Oracle `INSERT ALL ... SELECT 1 FROM DUAL`).
pub fn insert_sql(
    engine: DbKind,
    table_q: &str,
    cols: &[(String, NeutralType)],
    rows: usize,
) -> String {
    let names = cols
        .iter()
        .map(|(n, _)| quote_ident(engine, n))
        .collect::<Vec<_>>()
        .join(", ");
    let tuple = format!(
        "({})",
        cols.iter()
            .map(|(_, ty)| slot(engine, ty))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if engine == DbKind::Oracle {
        let mut s = String::from("INSERT ALL");
        for _ in 0..rows {
            s.push_str(&format!(" INTO {table_q} ({names}) VALUES {tuple}"));
        }
        s.push_str(" SELECT 1 FROM DUAL");
        s
    } else {
        format!(
            "INSERT INTO {table_q} ({names}) VALUES {}",
            vec![tuple; rows].join(", ")
        )
    }
}

/// Converts a streamed [`Cell`] into a bound [`Param`] for `target_engine`
/// without routing integers/decimals through floats or shifting timestamps
/// across time zones.
///
/// For [`NeutralType::Binary`], both `Cell::Bytes` and `Cell::Text` (valid
/// UTF-8 byte sequences!) are emitted as `Param::Bytes`.
pub fn cell_to_param(target_engine: DbKind, ty: &NeutralType, cell: Cell<'_>) -> Param {
    match cell {
        Cell::Null => Param::Null,
        Cell::Bytes(b) => Param::Bytes(b.to_vec()),
        Cell::Text(s) => match ty {
            NeutralType::Binary { .. } => Param::Bytes(s.as_bytes().to_vec()),
            NeutralType::Bool => Param::Text(normalize_bool(s)),
            NeutralType::Date => Param::Text(normalize_date(s)),
            NeutralType::Time { with_tz, precision } => {
                Param::Text(normalize_time(target_engine, s, *with_tz, *precision))
            }
            NeutralType::DateTime { with_tz, precision } => {
                Param::Text(normalize_datetime(target_engine, s, *with_tz, *precision))
            }
            _ => Param::Text(s.to_string()),
        },
    }
}

fn normalize_bool(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "t" | "true" | "y" | "yes" => "1".to_string(),
        "0" | "f" | "false" | "n" | "no" => "0".to_string(),
        _ => s.to_string(),
    }
}

/// Keeps the `YYYY-MM-DD` date prefix without any time-zone math.
fn normalize_date(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' {
        t[..10].to_string()
    } else {
        t.to_string()
    }
}

fn clamp_fraction(frac: &str, max_digits: usize) -> &str {
    if frac.len() > max_digits {
        &frac[..max_digits]
    } else {
        frac
    }
}

/// Splits a trailing time zone (`Z`, `+HH:MM`, `-HH:MM`, `+HH`, `-HH`, `+HHMM`)
/// off a time/datetime body WITHOUT shifting the wall-clock time.
fn split_tz(body: &str) -> (&str, Option<&str>) {
    let b = body.trim();
    if let Some(stem) = b.strip_suffix(['Z', 'z']) {
        return (stem.trim_end(), Some("+00:00"));
    }
    // Look for '+' or '-' only after the HH:MM portion (at least index 5).
    for (i, ch) in b.char_indices().rev() {
        if i < 5 {
            break;
        }
        if matches!(ch, '+' | '-') {
            let after = &b[i + 1..];
            if !after.is_empty()
                && after.bytes().all(|c| c.is_ascii_digit() || c == b':')
                && (after.len() == 2 || after.len() == 4 || after.len() == 5)
            {
                return (b[..i].trim_end(), Some(&b[i..]));
            }
            break;
        }
    }
    (b, None)
}

fn format_tz_offset(tz: &str) -> String {
    let sign = &tz[..1];
    let rest = &tz[1..];
    if let Some((h, m)) = rest.split_once(':') {
        format!("{sign}{h:0>2}:{m:0>2}")
    } else if rest.len() == 4 {
        format!("{sign}{}:{}", &rest[..2], &rest[2..])
    } else {
        format!("{sign}{rest:0>2}:00")
    }
}

fn normalize_time(engine: DbKind, s: &str, with_tz: bool, precision: Option<u8>) -> String {
    let (body, tz) = split_tz(s);
    let max_frac = match engine {
        DbKind::Mysql | DbKind::Postgres => precision.unwrap_or(6).min(6) as usize,
        DbKind::SqlServer => precision.unwrap_or(7).min(7) as usize,
        DbKind::Oracle | DbKind::Sqlite | DbKind::Redis => 9,
    };
    let clean = match body.split_once('.') {
        Some((main, frac)) => {
            let f = clamp_fraction(frac, max_frac);
            if f.is_empty() {
                main.to_string()
            } else {
                format!("{main}.{f}")
            }
        }
        None => body.to_string(),
    };
    if with_tz
        && let Some(off) = tz
        && matches!(engine, DbKind::Postgres | DbKind::Sqlite)
    {
        format!("{clean}{}", format_tz_offset(off))
    } else {
        clean
    }
}

/// Normalizes ISO 8601 / SQL timestamps without shifting time zones.
fn normalize_datetime(engine: DbKind, s: &str, with_tz: bool, precision: Option<u8>) -> String {
    let trimmed = s.trim();
    // Separate date and time without losing fractional digits or offset.
    let (date_part, rest) =
        if trimmed.len() > 10 && matches!(trimmed.as_bytes()[10], b'T' | b't' | b' ') {
            (&trimmed[..10], trimmed[11..].trim())
        } else if trimmed.len() == 10 {
            (trimmed, "00:00:00")
        } else {
            return trimmed.to_string();
        };
    let (time_body, tz) = split_tz(rest);
    let max_frac = match engine {
        DbKind::Mysql | DbKind::Postgres => precision.unwrap_or(6).min(6) as usize,
        DbKind::SqlServer => precision.unwrap_or(7).min(7) as usize,
        DbKind::Oracle => 9,
        DbKind::Sqlite | DbKind::Redis => 9,
    };
    let time_clean = match time_body.split_once('.') {
        Some((hms, frac)) => {
            let f = clamp_fraction(
                frac.trim_end_matches(|c: char| !c.is_ascii_digit()),
                max_frac,
            );
            let f = if engine == DbKind::SqlServer {
                f.trim_end_matches('0')
            } else {
                f
            };
            if f.is_empty() {
                hms.to_string()
            } else {
                format!("{hms}.{f}")
            }
        }
        None => time_body.to_string(),
    };
    match engine {
        DbKind::Oracle => {
            if with_tz {
                let off = tz.map(format_tz_offset).unwrap_or_else(|| "+00:00".into());
                format!("{date_part} {time_clean} {off}")
            } else {
                format!("{date_part} {time_clean}")
            }
        }
        DbKind::Mysql => {
            // MySQL DATETIME has no offset; keep exact wall-clock digits.
            format!("{date_part} {time_clean}")
        }
        DbKind::Postgres | DbKind::SqlServer | DbKind::Sqlite | DbKind::Redis => {
            if with_tz && let Some(off) = tz {
                format!("{date_part} {time_clean}{}", format_tz_offset(off))
            } else {
                format!("{date_part} {time_clean}")
            }
        }
    }
}
