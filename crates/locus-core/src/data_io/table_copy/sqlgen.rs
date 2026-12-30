//! SQL generation and lossless cell-to-parameter conversion for table copy.
//!
//! Reuses [`crate::data_io::import::sqlgen`] for identifier quoting, qualified
//! table names, and per-statement parameter limits. Adds `NOT NULL`,
//! `PRIMARY KEY`, binary `Param::Bytes`, Oracle fractional-second / time-zone
//! timestamp placeholders, and exact UTC conversion for timestamps with time
//! zone when writing to targets without offset storage.

use super::types::NeutralType;
use crate::connection::store::DbKind;
use crate::data_io::import::sqlgen::{qualified, quote_ident, rows_per_statement};
use db_core::{Cell, Param};

/// Builds the streaming `SELECT` statement for the source table.
///
/// MySQL writes a `FLOAT` with only 6 significant digits; adding a double zero
/// makes it send every digit, on all MySQL and MariaDB versions.
pub fn select_sql(
    engine: DbKind,
    schema: Option<&str>,
    table: &str,
    columns: &[(String, NeutralType)],
    where_clause: Option<&str>,
) -> String {
    let cols = columns
        .iter()
        .map(|(c, ty)| {
            let q = quote_ident(engine, c);
            match (engine, ty) {
                (DbKind::Mysql, NeutralType::Float32) => format!("({q} + 0E0) AS {q}"),
                _ => q,
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let table_q = qualified(engine, schema, table);
    let mut sql = format!("SELECT {cols} FROM {table_q}");
    if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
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
        // A NULL is bound as text, which SQL Server does not turn into binary by itself.
        (DbKind::SqlServer, NeutralType::Binary { .. }) => "CONVERT(VARBINARY(MAX), ?)",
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
/// without routing integers/decimals through floats.
///
/// * For [`NeutralType::Binary`], both `Cell::Bytes` and `Cell::Text` (valid
///   UTF-8 byte sequences) are emitted as `Param::Bytes`.
/// * For `DateTime` values **with** a time zone written into a target column
///   or engine **without** offset support (e.g., MySQL `DATETIME` or appending
///   `timestamptz` into `timestamp`), the instant is converted to UTC exactly
///   (handling date/month/year/leap-year rollovers and preserving fractions).
///   If the offset is missing or cannot be parsed, returns `Err` so the row is
///   reported instead of silently corrupted.
/// * For `DateTime` values **without** a time zone, wall-clock digits are
///   never shifted.
/// * For `TIME WITH TIME ZONE`, wall-clock digits are never shifted.
pub fn cell_to_param(
    target_engine: DbKind,
    source_ty: &NeutralType,
    target_ty: &NeutralType,
    cell: Cell<'_>,
) -> Result<Param, String> {
    match cell {
        Cell::Null => Ok(Param::Null),
        Cell::Bytes(b) => Ok(Param::Bytes(b.to_vec())),
        Cell::Text(s) => match target_ty {
            NeutralType::Binary { .. } => Ok(Param::Bytes(s.as_bytes().to_vec())),
            NeutralType::Bool => Ok(Param::Text(normalize_bool(s))),
            NeutralType::Date => normalize_date(s).map(Param::Text),
            NeutralType::Time { with_tz, precision } => Ok(Param::Text(normalize_time(
                target_engine,
                s,
                *with_tz,
                *precision,
            ))),
            NeutralType::DateTime { with_tz, precision } => {
                let source_with_tz =
                    matches!(source_ty, NeutralType::DateTime { with_tz: true, .. });
                let target_stores_offset = *with_tz
                    && matches!(
                        target_engine,
                        DbKind::Postgres | DbKind::Oracle | DbKind::SqlServer | DbKind::Sqlite
                    );
                normalize_datetime(
                    target_engine,
                    s,
                    source_with_tz,
                    target_stores_offset,
                    *precision,
                )
                .map(Param::Text)
            }
            NeutralType::Text { .. }
                if matches!(source_ty, NeutralType::DateTime { with_tz: true, .. })
                    && target_engine == DbKind::Sqlite =>
            {
                // SQLite stores timestamptz as ISO-8601 text keeping its offset verbatim.
                let source_with_tz = true;
                normalize_datetime(target_engine, s, source_with_tz, true, None).map(Param::Text)
            }
            _ => Ok(Param::Text(s.to_string())),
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

fn reject_special_date(s: &str) -> Result<(), String> {
    let lower = s.trim().to_ascii_lowercase();
    if lower == "infinity" || lower == "-infinity" || lower == "+infinity" {
        return Err(format!("non-finite date/timestamp '{s}' is not supported"));
    }
    if lower.ends_with(" bc") || lower.contains(" bc+") || lower.contains(" bc-") {
        return Err(format!("BC date/timestamp '{s}' is not supported"));
    }
    Ok(())
}

fn normalize_date(s: &str) -> Result<String, String> {
    let t = s.trim();
    reject_special_date(t)?;
    if t.len() >= 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' {
        Ok(t[..10].to_string())
    } else {
        Ok(t.to_string())
    }
}

fn clamp_fraction(frac: &str, max_digits: usize) -> &str {
    if frac.len() > max_digits {
        &frac[..max_digits]
    } else {
        frac
    }
}

/// Splits a trailing time-zone token (`Z`, `+HH`, `-HH`, `+HHMM`, `-HHMM`,
/// `+HH:MM`, `-HH:MM`, or any trailing `+`/`-` token) off a time body without
/// shifting the wall-clock time.
fn split_tz(body: &str) -> (&str, Option<&str>) {
    let b = body.trim();
    if let Some(stem) = b.strip_suffix(['Z', 'z']) {
        return (stem.trim_end(), Some("Z"));
    }
    // Search backwards after HH:MM (at least index 5).
    for (i, ch) in b.char_indices().rev() {
        if i < 5 {
            break;
        }
        if matches!(ch, '+' | '-') {
            return (b[..i].trim_end(), Some(&b[i..]));
        }
    }
    (b, None)
}

/// Parses an ISO-8601 time-zone offset into `(signed_seconds_from_utc, has_seconds)`.
/// Accepts `Z`, `z`, `±HH`, `±HHMM`, `±HH:MM`, and `±HH:MM:SS` (e.g. PostgreSQL
/// historical LMT offsets like `+08:05:43`).
fn parse_tz_offset(raw: &str) -> Result<(i64, bool), String> {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("z") {
        return Ok((0, false));
    }
    let (sign, rest) = if let Some(r) = t.strip_prefix('+') {
        (1i64, r)
    } else if let Some(r) = t.strip_prefix('-') {
        (-1i64, r)
    } else {
        return Err(format!("invalid time zone offset '{raw}'"));
    };
    let (hh, mm, ss): (i64, i64, i64) = if rest.contains(':') {
        let parts: Vec<&str> = rest.split(':').collect();
        if !(parts.len() == 2 || parts.len() == 3)
            || !parts
                .iter()
                .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(format!("invalid time zone offset '{raw}'"));
        }
        let h = parts[0].parse().unwrap();
        let m = parts[1].parse().unwrap();
        let s = if parts.len() == 3 {
            parts[2].parse().unwrap()
        } else {
            0
        };
        (h, m, s)
    } else if rest.len() == 4 && rest.bytes().all(|b| b.is_ascii_digit()) {
        (rest[..2].parse().unwrap(), rest[2..].parse().unwrap(), 0)
    } else if rest.len() == 2 && rest.bytes().all(|b| b.is_ascii_digit()) {
        (rest.parse().unwrap(), 0, 0)
    } else {
        return Err(format!("invalid time zone offset '{raw}'"));
    };
    if hh > 23 || mm > 59 || ss > 59 {
        return Err(format!("time zone offset out of range '{raw}'"));
    }
    Ok((sign * (hh * 3600 + mm * 60 + ss), ss != 0))
}

fn format_tz_offset_secs(offset_secs: i64) -> String {
    let sign = if offset_secs < 0 { '-' } else { '+' };
    let abs = offset_secs.abs();
    let hh = abs / 3600;
    let mm = (abs % 3600) / 60;
    format!("{sign}{hh:02}:{mm:02}")
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Howard Hinnant's exact civil-date to days-since-1970-01-01 conversion.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400; // [0, 399]
    let m = i64::from(m);
    let d = i64::from(d);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`].
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m, d)
}

/// Converts a local `(date_part, hms_part)` with known `offset_secs` to UTC
/// `(YYYY-MM-DD, HH:MM:SS)` using exact integer arithmetic.
fn shift_to_utc(
    date_part: &str,
    hms_part: &str,
    offset_secs: i64,
) -> Result<(String, String), String> {
    let d_parts: Vec<&str> = date_part.split('-').collect();
    let t_parts: Vec<&str> = hms_part.split(':').collect();
    if d_parts.len() != 3 || t_parts.len() < 2 || t_parts.len() > 3 {
        return Err(format!("invalid timestamp '{date_part} {hms_part}'"));
    }
    let y: i32 = d_parts[0]
        .parse()
        .map_err(|_| format!("invalid year in '{date_part}'"))?;
    let mo: u32 = d_parts[1]
        .parse()
        .map_err(|_| format!("invalid month in '{date_part}'"))?;
    let d: u32 = d_parts[2]
        .parse()
        .map_err(|_| format!("invalid day in '{date_part}'"))?;
    if !(1..=12).contains(&mo) || d == 0 || d > days_in_month(y, mo) {
        return Err(format!("date out of range '{date_part}'"));
    }
    let h: i64 = t_parts[0]
        .parse()
        .map_err(|_| format!("invalid hour in '{hms_part}'"))?;
    let mi: i64 = t_parts[1]
        .parse()
        .map_err(|_| format!("invalid minute in '{hms_part}'"))?;
    let s: i64 = if t_parts.len() == 3 {
        t_parts[2]
            .parse()
            .map_err(|_| format!("invalid second in '{hms_part}'"))?
    } else {
        0
    };
    if !(0..=23).contains(&h) || !(0..=59).contains(&mi) || !(0..=59).contains(&s) {
        return Err(format!("time out of range '{hms_part}'"));
    }
    let total_secs = days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset_secs;
    let utc_days = total_secs.div_euclid(86_400);
    let sec_of_day = total_secs.rem_euclid(86_400);
    let (uy, umo, ud) = civil_from_days(utc_days);
    let uh = sec_of_day / 3600;
    let umi = (sec_of_day % 3600) / 60;
    let us = sec_of_day % 60;
    Ok((
        format!("{uy:04}-{umo:02}-{ud:02}"),
        format!("{uh:02}:{umi:02}:{us:02}"),
    ))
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
    // TIME WITH TIME ZONE is never shifted; keep offset only on targets that store it.
    if with_tz
        && let Some(off) = tz
        && let Ok((secs, false)) = parse_tz_offset(off)
        && matches!(engine, DbKind::Postgres | DbKind::Sqlite)
    {
        format!("{clean}{}", format_tz_offset_secs(secs))
    } else {
        clean
    }
}

fn normalize_datetime(
    engine: DbKind,
    s: &str,
    source_with_tz: bool,
    target_stores_offset: bool,
    precision: Option<u8>,
) -> Result<String, String> {
    let trimmed = s.trim();
    reject_special_date(trimmed)?;
    let (date_part, rest) =
        if trimmed.len() > 10 && matches!(trimmed.as_bytes()[10], b'T' | b't' | b' ') {
            (&trimmed[..10], trimmed[11..].trim())
        } else if trimmed.len() == 10 {
            if source_with_tz {
                return Err(format!("missing time zone offset in '{trimmed}'"));
            }
            (trimmed, "00:00:00")
        } else {
            return if source_with_tz {
                Err(format!("invalid timestamp with time zone '{trimmed}'"))
            } else {
                Ok(trimmed.to_string())
            };
        };

    let (time_body, tz) = split_tz(rest);
    // Always truncate consistently in Rust to the target column's precision.
    let max_frac = match engine {
        DbKind::Mysql | DbKind::Postgres => precision.unwrap_or(6).min(6) as usize,
        DbKind::SqlServer => precision.unwrap_or(7).min(7) as usize,
        DbKind::Oracle => precision.unwrap_or(6).min(9) as usize,
        DbKind::Sqlite | DbKind::Redis => 9,
    };
    let (hms_part, frac_clean) = match time_body.split_once('.') {
        Some((hms, frac)) => {
            let digits = frac.trim_end_matches(|c: char| !c.is_ascii_digit());
            let f = clamp_fraction(digits, max_frac);
            let f = if engine == DbKind::SqlServer {
                f.trim_end_matches('0')
            } else {
                f
            };
            (hms, f)
        }
        None => (time_body, ""),
    };

    let format_time = |hms: &str| {
        if frac_clean.is_empty() {
            hms.to_string()
        } else {
            format!("{hms}.{frac_clean}")
        }
    };

    if source_with_tz {
        let Some(tz_raw) = tz else {
            return Err(format!("missing time zone offset in '{trimmed}'"));
        };
        let (offset_secs, has_seconds) = parse_tz_offset(tz_raw)?;
        if !target_stores_offset || has_seconds {
            // Convert exact instant to UTC when the target cannot store offsets
            // or cannot store sub-minute offset seconds (e.g. +08:05:43).
            let (utc_date, utc_hms) = shift_to_utc(date_part, hms_part, offset_secs)?;
            if !target_stores_offset {
                return Ok(format!("{utc_date} {}", format_time(&utc_hms)));
            }
            return match engine {
                DbKind::Oracle => Ok(format!("{utc_date} {} +00:00", format_time(&utc_hms))),
                _ => Ok(format!("{utc_date} {}+00:00", format_time(&utc_hms))),
            };
        }
        let off_fmt = format_tz_offset_secs(offset_secs);
        return match engine {
            DbKind::Oracle => Ok(format!("{date_part} {} {off_fmt}", format_time(hms_part))),
            _ => Ok(format!("{date_part} {}{off_fmt}", format_time(hms_part))),
        };
    }

    // Source has NO time zone: never shift wall-clock digits.
    // When targeting a column WITH time zone support, always append +00:00
    // deterministically so the stored instant never depends on target session TZ.
    if target_stores_offset {
        let off_fmt = match tz {
            Some(tz_raw) => {
                let (secs, has_seconds) = parse_tz_offset(tz_raw)?;
                if has_seconds {
                    let (utc_date, utc_hms) = shift_to_utc(date_part, hms_part, secs)?;
                    return match engine {
                        DbKind::Oracle => {
                            Ok(format!("{utc_date} {} +00:00", format_time(&utc_hms)))
                        }
                        _ => Ok(format!("{utc_date} {}+00:00", format_time(&utc_hms))),
                    };
                }
                format_tz_offset_secs(secs)
            }
            None => "+00:00".to_string(),
        };
        return match engine {
            DbKind::Oracle => Ok(format!("{date_part} {} {off_fmt}", format_time(hms_part))),
            _ => Ok(format!("{date_part} {}{off_fmt}", format_time(hms_part))),
        };
    }
    Ok(format!("{date_part} {}", format_time(hms_part)))
}
