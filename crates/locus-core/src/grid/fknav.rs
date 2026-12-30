//! Foreign-key navigation from a result grid: which keys a cell takes part
//! in, and the `SELECT * ... WHERE ...` that opens the other side. Pure text;
//! the grid supplies the driver's identifier quoting and the cell values.

use crate::util::copyfmt::{Dialect, Value, sql_literal};
use db_core::ForeignKey;

/// One key column of the target row: its name, the cell value, whether
/// the column holds numbers (decided from the type name, like copy-as), and
/// the server type name (used for dialect-specific literals such as Oracle
/// `TO_DATE` / `TO_TIMESTAMP`).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyPart {
    pub column: String,
    pub value: Value,
    pub numeric: bool,
    pub type_name: String,
}

/// A foreign key seen from a result: the key, and for each column of the
/// side that is in the result its index in the result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link<'a> {
    pub fk: &'a ForeignKey,
    pub indexes: Vec<usize>,
}

fn indexes(cols: &[String], names: &[String]) -> Option<Vec<usize>> {
    names
        .iter()
        .map(|n| cols.iter().position(|c| c.eq_ignore_ascii_case(n)))
        .collect()
}

/// Keys declared on `table` whose columns are all in the result and include
/// result column `c`. `cols` are the table column names of the result columns.
pub fn outgoing<'a>(
    fks: &'a [ForeignKey],
    table: &str,
    cols: &[String],
    c: usize,
) -> Vec<Link<'a>> {
    fks.iter()
        .filter(|fk| fk.table.eq_ignore_ascii_case(table))
        .filter_map(|fk| indexes(cols, &fk.columns).map(|indexes| Link { fk, indexes }))
        .filter(|l| l.indexes.contains(&c))
        .collect()
}

/// Keys of other tables that reference `schema.table` through columns that
/// are all in the result and include result column `c`.
pub fn incoming<'a>(
    fks: &'a [ForeignKey],
    schema: &str,
    table: &str,
    cols: &[String],
    c: usize,
) -> Vec<Link<'a>> {
    fks.iter()
        .filter(|fk| {
            fk.ref_table.eq_ignore_ascii_case(table) && fk.ref_schema.eq_ignore_ascii_case(schema)
        })
        .filter_map(|fk| indexes(cols, &fk.ref_columns).map(|indexes| Link { fk, indexes }))
        .filter(|l| l.indexes.contains(&c))
        .collect()
}

/// `SELECT * FROM <schema>.<table> WHERE <col> = <value> AND ...`. A NULL
/// part becomes `IS NULL` (an `= NULL` would match nothing). `quote` is the
/// driver's identifier quoting.
pub fn select_where(
    d: Dialect,
    quote: &dyn Fn(&str) -> String,
    schema: &str,
    table: &str,
    parts: &[KeyPart],
) -> String {
    let target = if schema.is_empty() {
        quote(table)
    } else {
        format!("{}.{}", quote(schema), quote(table))
    };
    if parts.is_empty() {
        format!("SELECT * FROM {target}")
    } else {
        format!(
            "SELECT * FROM {target} WHERE {}",
            condition(d, quote, parts)
        )
    }
}

/// Wraps `sql` so the server returns at most one row (used by the linked-row
/// card, which shows a single row). Leaves other dialects untouched because
/// their drivers stop after the first batch.
pub fn first_row_sql(d: Dialect, sql: &str) -> String {
    if d == Dialect::Oracle {
        format!("SELECT * FROM ({sql}) WHERE ROWNUM <= 1")
    } else {
        sql.to_string()
    }
}

/// Formats an ISO 8601 date/timestamp value emitted by the Oracle sidecar
/// (`2006-01-02T15:04:05[.fraction][Z|±HH:MM]`) as an NLS-independent Oracle
/// literal (`TO_DATE`, `TO_TIMESTAMP`, or `TO_TIMESTAMP_TZ`).
fn oracle_temporal_literal(s: &str, type_name: &str) -> Option<String> {
    let ty = type_name.to_ascii_uppercase();
    let is_date = ty == "DATE";
    let is_ts = ty.starts_with("TIMESTAMP");
    if !is_date && !is_ts {
        return None;
    }
    let b = s.as_bytes();
    // Require `YYYY-MM-DD[T ]HH:MM:SS` before building an unquoted expression.
    if b.len() < 19
        || !matches!(b[10], b'T' | b' ')
        || b[4] != b'-'
        || b[7] != b'-'
        || b[13] != b':'
        || b[16] != b':'
        || ![0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .iter()
            .all(|&i| b[i].is_ascii_digit())
    {
        return None;
    }
    let base = format!("{} {}", &s[..10], &s[11..19]);
    if is_date {
        return Some(format!("TO_DATE('{base}', 'YYYY-MM-DD HH24:MI:SS')"));
    }
    let mut rest = &s[19..];
    let frac = if let Some(after_dot) = rest.strip_prefix('.') {
        let len = after_dot
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count()
            .min(9);
        let skip = after_dot.bytes().take_while(u8::is_ascii_digit).count();
        rest = &after_dot[skip..];
        (len > 0).then(|| &after_dot[..len])
    } else {
        None
    };
    let tz = if rest.is_empty() {
        None
    } else if rest == "Z" || rest == "z" {
        Some("+00:00".to_string())
    } else {
        let tb = rest.as_bytes();
        if tb.len() == 6
            && matches!(tb[0], b'+' | b'-')
            && tb[3] == b':'
            && [1, 2, 4, 5].iter().all(|&i| tb[i].is_ascii_digit())
        {
            Some(rest.to_string())
        } else {
            return None;
        }
    };
    let val = match frac {
        Some(f) => format!("{base}.{f}"),
        None => base,
    };
    match (tz, frac.is_some()) {
        (Some(offset), true) => Some(format!(
            "TO_TIMESTAMP_TZ('{val} {offset}', 'YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM')"
        )),
        (Some(offset), false) => Some(format!(
            "TO_TIMESTAMP_TZ('{val} {offset}', 'YYYY-MM-DD HH24:MI:SS TZH:TZM')"
        )),
        (None, true) => Some(format!(
            "TO_TIMESTAMP('{val}', 'YYYY-MM-DD HH24:MI:SS.FF9')"
        )),
        (None, false) => Some(format!("TO_TIMESTAMP('{val}', 'YYYY-MM-DD HH24:MI:SS')")),
    }
}

/// The condition of [`select_where`], without `WHERE`.
pub fn condition(d: Dialect, quote: &dyn Fn(&str) -> String, parts: &[KeyPart]) -> String {
    let conds: Vec<String> = parts
        .iter()
        .map(|p| match &p.value {
            Value::Null => format!("{} IS NULL", quote(&p.column)),
            Value::Text(s) if d == Dialect::Oracle => {
                if let Some(lit) = oracle_temporal_literal(s, &p.type_name) {
                    format!("{} = {lit}", quote(&p.column))
                } else {
                    format!(
                        "{} = {}",
                        quote(&p.column),
                        sql_literal(&p.value, p.numeric, d)
                    )
                }
            }
            v => format!("{} = {}", quote(&p.column), sql_literal(v, p.numeric, d)),
        })
        .collect();
    conds.join(" AND ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bt(s: &str) -> String {
        format!("`{}`", s.replace('`', "``"))
    }
    fn fk(name: &str, table: &str, cols: &[&str], rt: &str, rcols: &[&str]) -> ForeignKey {
        ForeignKey {
            name: name.into(),
            table: table.into(),
            columns: cols.iter().map(|s| s.to_string()).collect(),
            ref_schema: "erfk".into(),
            ref_table: rt.into(),
            ref_columns: rcols.iter().map(|s| s.to_string()).collect(),
        }
    }
    fn part(c: &str, v: Value, numeric: bool) -> KeyPart {
        KeyPart {
            column: c.into(),
            value: v,
            numeric,
            type_name: String::new(),
        }
    }
    fn typed_part(c: &str, v: Value, type_name: &str) -> KeyPart {
        KeyPart {
            column: c.into(),
            value: v,
            numeric: crate::util::copyfmt::is_numeric_type(type_name),
            type_name: type_name.into(),
        }
    }
    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn single_key_numeric_and_text() {
        let p = [part("id", Value::Text("7".into()), true)];
        assert_eq!(
            select_where(Dialect::Mysql, &bt, "erfk", "employee", &p),
            "SELECT * FROM `erfk`.`employee` WHERE `id` = 7"
        );
        let p = [part("code", Value::Text("O'Re\\illy".into()), false)];
        assert_eq!(
            select_where(Dialect::Mysql, &bt, "s", "t", &p),
            "SELECT * FROM `s`.`t` WHERE `code` = 'O''Re\\\\illy'"
        );
        let dq = |s: &str| format!("\"{s}\"");
        assert_eq!(
            select_where(Dialect::Postgres, &dq, "s", "t", &p),
            "SELECT * FROM \"s\".\"t\" WHERE \"code\" = 'O''Re\\illy'"
        );
    }

    #[test]
    fn numeric_column_with_non_number_text_stays_quoted() {
        let p = [part("id", Value::Text("1 OR 1=1".into()), true)];
        assert_eq!(
            select_where(Dialect::Mysql, &bt, "s", "t", &p),
            "SELECT * FROM `s`.`t` WHERE `id` = '1 OR 1=1'"
        );
    }

    #[test]
    fn composite_null_binary_and_quote_in_name() {
        let p = [
            part("order_id", Value::Text("3".into()), true),
            part("line`no", Value::Null, true),
            part("b", Value::Hex("0aff".into()), false),
        ];
        assert_eq!(
            select_where(Dialect::Mysql, &bt, "s", "order_item", &p),
            "SELECT * FROM `s`.`order_item` WHERE `order_id` = 3 AND `line``no` IS NULL AND `b` = 0x0aff"
        );
        assert_eq!(
            select_where(Dialect::Mysql, &bt, "", "t", &[]),
            "SELECT * FROM `t`"
        );
    }

    #[test]
    fn links_need_every_column_in_the_result() {
        let fks = vec![
            fk(
                "fk_ship",
                "shipment",
                &["order_id", "line_no"],
                "order_item",
                &["order_id", "line_no"],
            ),
            fk("fk_mgr", "employee", &["manager_id"], "employee", &["id"]),
        ];
        let cols = names(&["id", "Order_ID", "line_no"]);
        let l = outgoing(&fks, "shipment", &cols, 1);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].indexes, vec![1, 2]);
        assert!(outgoing(&fks, "shipment", &cols, 0).is_empty());
        assert!(outgoing(&fks, "shipment", &names(&["order_id"]), 0).is_empty());
        // The self reference is both outgoing (manager_id) and incoming (id).
        let emp = names(&["id", "manager_id"]);
        assert_eq!(outgoing(&fks, "employee", &emp, 1).len(), 1);
        assert_eq!(incoming(&fks, "erfk", "employee", &emp, 0).len(), 1);
        assert!(incoming(&fks, "other", "employee", &emp, 0).is_empty());
        let oi = names(&["order_id", "line_no"]);
        assert_eq!(
            incoming(&fks, "erfk", "order_item", &oi, 1)[0].fk.name,
            "fk_ship"
        );
    }

    #[test]
    fn oracle_lookup_sql_handles_types_quoting_and_row_limit() {
        let dq = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let p = [
            typed_part("NUM_ID", Value::Text("42".into()), "NUMBER(10)"),
            typed_part("CODE", Value::Text("O'Reilly".into()), "VARCHAR2(20)"),
            typed_part("TAG", Value::Text("AB  ".into()), "CHAR(4)"),
            typed_part("DT", Value::Text("2026-03-15T09:30:45".into()), "DATE"),
            typed_part(
                "TS",
                Value::Text("2026-03-15T09:30:45.123456".into()),
                "TIMESTAMP(6)",
            ),
            typed_part(
                "TSTZ",
                Value::Text("2026-03-15T09:30:45Z".into()),
                "TIMESTAMP(6) WITH TIME ZONE",
            ),
            typed_part("BIN_KEY", Value::Hex("0AFF".into()), "RAW(16)"),
        ];
        let sql = select_where(Dialect::Oracle, &dq, "HR", "my_child", &p);
        assert!(!sql.ends_with(';'));
        assert_eq!(
            sql,
            "SELECT * FROM \"HR\".\"my_child\" WHERE \
             \"NUM_ID\" = 42 AND \
             \"CODE\" = 'O''Reilly' AND \
             \"TAG\" = 'AB  ' AND \
             \"DT\" = TO_DATE('2026-03-15 09:30:45', 'YYYY-MM-DD HH24:MI:SS') AND \
             \"TS\" = TO_TIMESTAMP('2026-03-15 09:30:45.123456', 'YYYY-MM-DD HH24:MI:SS.FF9') AND \
             \"TSTZ\" = TO_TIMESTAMP_TZ('2026-03-15 09:30:45 +00:00', 'YYYY-MM-DD HH24:MI:SS TZH:TZM') AND \
             \"BIN_KEY\" = HEXTORAW('0AFF')"
        );
        // Non-date text on a DATE column stays safely quoted instead of breaking SQL.
        let bad = [typed_part("DT", Value::Text("1 OR 1=1".into()), "DATE")];
        assert_eq!(
            select_where(Dialect::Oracle, &dq, "HR", "T", &bad),
            "SELECT * FROM \"HR\".\"T\" WHERE \"DT\" = '1 OR 1=1'"
        );
        // A VARCHAR2 holding an ISO timestamp stays a plain string literal.
        let vc = [typed_part(
            "S",
            Value::Text("2026-03-15T09:30:45".into()),
            "VARCHAR2(30)",
        )];
        assert_eq!(
            select_where(Dialect::Oracle, &dq, "HR", "T", &vc),
            "SELECT * FROM \"HR\".\"T\" WHERE \"S\" = '2026-03-15T09:30:45'"
        );
        // Card query wraps Oracle SELECTs with ROWNUM <= 1 and leaves others alone.
        assert_eq!(
            first_row_sql(
                Dialect::Oracle,
                "SELECT * FROM \"HR\".\"T\" WHERE \"ID\" = 1"
            ),
            "SELECT * FROM (SELECT * FROM \"HR\".\"T\" WHERE \"ID\" = 1) WHERE ROWNUM <= 1"
        );
        assert_eq!(
            first_row_sql(
                Dialect::Postgres,
                "SELECT * FROM \"s\".\"t\" WHERE \"id\" = 1"
            ),
            "SELECT * FROM \"s\".\"t\" WHERE \"id\" = 1"
        );
    }
}
