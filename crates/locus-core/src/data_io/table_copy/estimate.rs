//! How many rows a table has, as the server's own statistics say: cheap, never a scan
//! (SQLite, a local file, is counted). Only for showing progress.
use crate::connection::store::DbKind;
use crate::data_io::import::sqlgen::qualified;
use db_core::{Cell, Driver, QueryEvent, QueryOptions};

fn literal(engine: DbKind, s: &str) -> String {
    let s = s.replace('\'', "''");
    match engine {
        DbKind::Mysql => format!("'{}'", s.replace('\\', "\\\\")),
        _ => format!("'{s}'"),
    }
}

fn estimate_sql(engine: DbKind, schema: &str, table: &str) -> Option<String> {
    let (s, t) = (literal(engine, schema), literal(engine, table));
    Some(match engine {
        DbKind::Mysql => format!(
            "SELECT TABLE_ROWS FROM information_schema.TABLES WHERE TABLE_SCHEMA = {s} AND TABLE_NAME = {t}"
        ),
        DbKind::Postgres => format!(
            "SELECT c.reltuples::bigint FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {s} AND c.relname = {t}"
        ),
        DbKind::Oracle => {
            format!("SELECT NUM_ROWS FROM ALL_TABLES WHERE OWNER = {s} AND TABLE_NAME = {t}")
        }
        DbKind::SqlServer => format!(
            "SELECT SUM(p.rows) FROM sys.partitions p JOIN sys.objects o ON o.object_id = p.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE p.index_id IN (0, 1) AND s.name = N{s} AND o.name = N{t}"
        ),
        DbKind::Sqlite => format!(
            "SELECT COUNT(*) FROM {}",
            qualified(engine, (!schema.is_empty()).then_some(schema), table)
        ),
        DbKind::Redis => return None,
    })
}

/// The estimate, or `None` when the server has none (never analysed, no rights, an error).
pub async fn estimated_rows(
    driver: &dyn Driver,
    engine: DbKind,
    schema: &str,
    table: &str,
) -> Option<u64> {
    let mut h = driver.query(
        estimate_sql(engine, schema, table)?,
        QueryOptions::default(),
    );
    let mut found = None;
    while let Some(ev) = h.next().await {
        match ev {
            QueryEvent::Batch(b) if found.is_none() && b.rows() > 0 => {
                if let Cell::Text(s) = b.cell(0, 0) {
                    // PostgreSQL: -1 = never analysed.
                    found = s.trim().parse().ok();
                }
            }
            QueryEvent::Finished(_) => break,
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_their_quotes() {
        let sql = estimate_sql(DbKind::Mysql, "s", "a\\' OR 1=1 -- ").unwrap();
        assert!(sql.ends_with("TABLE_NAME = 'a\\\\'' OR 1=1 -- '"), "{sql}");
        assert!(estimate_sql(DbKind::Redis, "", "x").is_none());
    }
}
