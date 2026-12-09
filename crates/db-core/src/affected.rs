//! How many rows an UPDATE or DELETE is about to touch, for the confirmation
//! dialog: the statement rewritten as a read-only `SELECT COUNT(*)` over the
//! same table and `WHERE`.
//!
//! Only the plain single-table forms are rewritten. Joins, `UPDATE .. FROM`,
//! `DELETE .. USING`, CTEs, `ORDER BY` / `LIMIT` / `TOP`, `WHERE CURRENT OF`
//! and bind parameters give `None`: no count is better than a wrong one.

use crate::classify::{T, lex, side_effect_call, w};

/// Words that end the table part of `DELETE FROM t ..`.
const DELETE_TABLE_END: &[&str] = &["WHERE", "USING", "RETURNING", "ORDER", "LIMIT", "OUTPUT"];

/// Words that cannot be a table alias: seeing one means a join or a clause we do not rewrite.
const NOT_ALIAS: &[&str] = &[
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "CROSS",
    "NATURAL",
    "STRAIGHT_JOIN",
    "USING",
    "OUTPUT",
    "SET",
    "WHERE",
    "FROM",
    "TOP",
    "ONLY",
    "PARTITION",
];

/// `name`, `schema.name`, `db.schema.name`, each optionally followed by
/// `[AS] alias`; `ONLY` (PostgreSQL) may come first.
fn plain_table(t: &[T]) -> bool {
    let mut i = usize::from(w(t, 0) == Some("ONLY"));
    let name = |i: usize| matches!(t.get(i), Some(T::Word(_) | T::Lit));
    if !name(i) {
        return false;
    }
    i += 1;
    while matches!(t.get(i), Some(T::Punct(b'.'))) {
        if !name(i + 1) {
            return false;
        }
        i += 2;
    }
    if w(t, i) == Some("AS") {
        i += 1;
    }
    match t.get(i) {
        None => true,
        Some(T::Word(a)) if NOT_ALIAS.contains(&a.as_str()) => false,
        Some(T::Word(_) | T::Lit) => i + 1 == t.len(),
        _ => false,
    }
}

/// Bind parameters (`?`, `$1`, `${var}`, `:name`, `@var`) are not rewritten:
/// the count would run without their values.
fn has_parameters(t: &[T]) -> bool {
    t.iter().enumerate().any(|(i, x)| match x {
        T::Punct(b'?' | b'$' | b'@') => true,
        // `::` is a PostgreSQL cast; a lone `:` starts a named parameter.
        T::Punct(b':') => {
            !matches!(t.get(i + 1), Some(T::Punct(b':')))
                && !matches!(
                    i.checked_sub(1).and_then(|p| t.get(p)),
                    Some(T::Punct(b':'))
                )
        }
        _ => false,
    })
}

/// Every `)` closes an open `(` and none is left open.
fn balanced(t: &[T]) -> bool {
    let mut depth = 0i32;
    for x in t {
        match x {
            T::Punct(b'(') => depth += 1,
            T::Punct(b')') => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

/// Index of the first top-level token at or after `from` that `stop` accepts.
fn find_top(t: &[T], from: usize, stop: impl Fn(&T) -> bool) -> Option<usize> {
    let mut depth = 0i32;
    for (k, x) in t.iter().enumerate().skip(from) {
        match x {
            T::Punct(b'(') => depth += 1,
            T::Punct(b')') => depth -= 1,
            _ if depth == 0 && stop(x) => return Some(k),
            _ => {}
        }
    }
    None
}

fn is_word(x: &T, words: &[&str]) -> bool {
    matches!(x, T::Word(v) if words.contains(&v.as_str()))
}

/// The text of `WHERE ..` starting at token `k` (the `WHERE`), up to `RETURNING`
/// or `;`. `None` when the tail has a clause that changes which rows are touched.
fn where_text(sql: &str, t: &[T], starts: &[usize], k: usize) -> Option<String> {
    if w(t, k + 1) == Some("CURRENT") && w(t, k + 2) == Some("OF") {
        return None;
    }
    let end = find_top(t, k + 1, |x| {
        is_word(x, &["RETURNING", "ORDER", "LIMIT", "OPTION"])
    });
    if let Some(e) = end
        && is_word(&t[e], &["ORDER", "LIMIT", "OPTION"])
    {
        return None;
    }
    let from = *starts.get(k + 1)?;
    // `t` may stop before a trailing `;` that `starts` still has.
    let to = starts
        .get(end.unwrap_or(t.len()))
        .copied()
        .unwrap_or(sql.len());
    let cond = sql[from..to].trim();
    (!cond.is_empty()).then(|| cond.to_string())
}

fn count_sql(table: &str, cond: Option<String>) -> String {
    match cond {
        // A new line, not a space: a `--` or `#` comment at the end of `table` would
        // otherwise swallow the condition and count the whole table.
        Some(c) => format!("SELECT COUNT(*) FROM {table}\nWHERE {c}"),
        None => format!("SELECT COUNT(*) FROM {table}"),
    }
}

/// `SELECT COUNT(*)` of the rows a single `UPDATE` / `DELETE` statement
/// matches, or `None` when the statement is not one this can rewrite safely.
pub fn count_query(statement: &str) -> Option<String> {
    let lx = lex(statement);
    // A state-changing call (`nextval`, `get_lock`, ..) would already run when the
    // dialog opens; unbalanced parentheses hide the real `WHERE` from `find_top`.
    if lx.unsure
        || has_parameters(&lx.toks)
        || side_effect_call(&lx.toks).is_some()
        || !balanced(&lx.toks)
    {
        return None;
    }
    let (t, s) = (&lx.toks[..], &lx.starts[..]);
    // A trailing `;` is fine; a second statement is not.
    let last = match t.last() {
        Some(T::Punct(b';')) => t.len() - 1,
        _ => t.len(),
    };
    let t = &t[..last];
    if t.iter().any(|x| matches!(x, T::Punct(b';'))) {
        return None;
    }
    let mut i = 1;
    match w(t, 0)? {
        "UPDATE" => {
            while matches!(w(t, i), Some("LOW_PRIORITY" | "IGNORE")) {
                i += 1;
            }
            let set = find_top(t, i, |x| is_word(x, &["SET"]))?;
            if !plain_table(&t[i..set]) {
                return None;
            }
            let table = statement[s[i]..s[set]].trim();
            // `UPDATE .. SET .. FROM ..` (PostgreSQL / SQL Server) joins other tables.
            let tail = find_top(t, set + 1, |x| {
                is_word(x, &["FROM", "WHERE", "ORDER", "LIMIT", "OPTION"])
            });
            match tail {
                None => Some(count_sql(table, None)),
                Some(k) if w(t, k) == Some("WHERE") => {
                    Some(count_sql(table, Some(where_text(statement, t, s, k)?)))
                }
                Some(_) => None,
            }
        }
        "DELETE" => {
            while matches!(w(t, i), Some("LOW_PRIORITY" | "QUICK" | "IGNORE")) {
                i += 1;
            }
            if w(t, i) == Some("FROM") {
                i += 1;
            }
            // `DELETE t1 FROM t1 JOIN ..` (MySQL / SQL Server) deletes through a join.
            if find_top(t, i, |x| is_word(x, &["FROM"])).is_some() {
                return None;
            }
            let end = find_top(t, i, |x| is_word(x, DELETE_TABLE_END));
            let table_end = end.unwrap_or(t.len());
            if !plain_table(&t[i..table_end]) {
                return None;
            }
            let table = statement[s[i]..s.get(table_end).copied().unwrap_or(statement.len())]
                .trim()
                .trim_end_matches(';')
                .trim_end();
            match end {
                None => Some(count_sql(table, None)),
                Some(k) if w(t, k) == Some("WHERE") => {
                    Some(count_sql(table, Some(where_text(statement, t, s, k)?)))
                }
                Some(k) if w(t, k) == Some("RETURNING") => Some(count_sql(table, None)),
                Some(_) => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::count_query;

    #[test]
    fn every_token_knows_where_it_starts() {
        let sql = "DELETE FROM `t` -- c
 WHERE a = 'x' AND b::int > 2;";
        let lx = crate::classify::lex(sql);
        assert_eq!(lx.toks.len(), lx.starts.len());
        let text: Vec<&str> = lx.starts.iter().map(|&p| &sql[p..p + 1]).collect();
        assert_eq!(
            text,
            [
                "D", "F", "`", "W", "a", "=", "'", "A", "b", ":", ":", "i", ">", "2", ";"
            ]
        );
    }

    fn c(sql: &str) -> Option<String> {
        count_query(sql)
    }

    #[test]
    fn update_with_where() {
        assert_eq!(
            c("UPDATE users SET name = 'a' WHERE id > 5").as_deref(),
            Some("SELECT COUNT(*) FROM users\nWHERE id > 5")
        );
        assert_eq!(
            c("update app.users as u set u.flag = 1 where u.id in (1, 2);").as_deref(),
            Some("SELECT COUNT(*) FROM app.users as u\nWHERE u.id in (1, 2)")
        );
    }

    #[test]
    fn delete_with_where() {
        assert_eq!(
            c("DELETE FROM `orders` WHERE created_at < '2024-01-01'").as_deref(),
            Some("SELECT COUNT(*) FROM `orders`\nWHERE created_at < '2024-01-01'")
        );
        // Oracle / SQL Server: FROM is optional.
        assert_eq!(
            c("DELETE orders WHERE status = 'x'").as_deref(),
            Some("SELECT COUNT(*) FROM orders\nWHERE status = 'x'")
        );
    }

    #[test]
    fn without_where_counts_the_whole_table() {
        assert_eq!(
            c("DELETE FROM logs;").as_deref(),
            Some("SELECT COUNT(*) FROM logs")
        );
        assert_eq!(
            c("UPDATE t SET a = 1").as_deref(),
            Some("SELECT COUNT(*) FROM t")
        );
    }

    #[test]
    fn mysql_modifiers_and_postgres_only_and_returning() {
        assert_eq!(
            c("UPDATE LOW_PRIORITY IGNORE t SET a = 1 WHERE b = 2").as_deref(),
            Some("SELECT COUNT(*) FROM t\nWHERE b = 2")
        );
        assert_eq!(
            c("DELETE QUICK FROM t WHERE b = 2").as_deref(),
            Some("SELECT COUNT(*) FROM t\nWHERE b = 2")
        );
        assert_eq!(
            c("UPDATE ONLY t SET a = 1 WHERE b = 2 RETURNING *").as_deref(),
            Some("SELECT COUNT(*) FROM ONLY t\nWHERE b = 2")
        );
        assert_eq!(
            c("DELETE FROM t WHERE b = 2 RETURNING id").as_deref(),
            Some("SELECT COUNT(*) FROM t\nWHERE b = 2")
        );
    }

    #[test]
    fn where_keeps_subqueries_and_casts() {
        assert_eq!(
            c("DELETE FROM t WHERE id IN (SELECT id FROM u WHERE x = 1) AND d::date = now()::date")
                .as_deref(),
            Some(
                "SELECT COUNT(*) FROM t\nWHERE id IN (SELECT id FROM u WHERE x = 1) AND d::date = now()::date"
            )
        );
        // A `SET` value with a subquery and `FROM` inside parentheses is fine.
        assert_eq!(
            c("UPDATE t SET a = (SELECT max(b) FROM u) WHERE id = 1").as_deref(),
            Some("SELECT COUNT(*) FROM t\nWHERE id = 1")
        );
    }

    #[test]
    fn joins_and_multi_table_forms_are_not_rewritten() {
        for sql in [
            "UPDATE a JOIN b ON a.id = b.a_id SET a.x = 1 WHERE b.y = 2",
            "UPDATE a, b SET a.x = b.x WHERE a.id = b.id",
            "UPDATE a SET x = b.x FROM b WHERE a.id = b.id",
            "DELETE a FROM a JOIN b ON a.id = b.a_id WHERE b.y = 1",
            "DELETE FROM a USING b WHERE a.id = b.id",
            "DELETE FROM t OUTPUT deleted.id WHERE x = 1",
        ] {
            assert_eq!(c(sql), None, "{sql}");
        }
    }

    #[test]
    fn order_limit_top_and_cursors_are_not_rewritten() {
        for sql in [
            "DELETE FROM t WHERE a = 1 ORDER BY id LIMIT 10",
            "UPDATE t SET a = 1 LIMIT 5",
            "UPDATE TOP (10) t SET a = 1",
            "DELETE TOP (10) FROM t",
            "UPDATE t SET a = 1 WHERE CURRENT OF cur",
            "UPDATE t SET a = 1 WHERE b = 2 OPTION (MAXDOP 1)",
        ] {
            assert_eq!(c(sql), None, "{sql}");
        }
    }

    #[test]
    fn parameters_ctes_and_scripts_are_not_rewritten() {
        for sql in [
            "DELETE FROM t WHERE id = ?",
            "DELETE FROM t WHERE id = $1",
            "DELETE FROM t WHERE id = ${id}",
            "DELETE FROM t WHERE id = :id",
            "DELETE FROM t WHERE id = @id",
            "WITH x AS (SELECT 1) DELETE FROM t",
            "DELETE FROM t WHERE a = 1; DELETE FROM u",
            "INSERT INTO t VALUES (1)",
            "SELECT 1",
            "DELETE FROM t WHERE a = 'unterminated",
            "",
        ] {
            assert_eq!(c(sql), None, "{sql}");
        }
    }

    #[test]
    fn comments_and_quoted_names() {
        assert_eq!(
            c("-- clean up\nDELETE FROM \"Order Lines\" /* old */ WHERE qty = 0").as_deref(),
            Some("SELECT COUNT(*) FROM \"Order Lines\" /* old */\nWHERE qty = 0")
        );
        assert_eq!(
            c("UPDATE [dbo].[t] SET a = 1 WHERE b = N'x'").as_deref(),
            Some("SELECT COUNT(*) FROM [dbo].[t]\nWHERE b = N'x'")
        );
    }

    #[test]
    fn a_line_comment_after_the_table_keeps_the_where() {
        assert_eq!(
            c("DELETE FROM t -- old rows\nWHERE id > 5").as_deref(),
            Some("SELECT COUNT(*) FROM t -- old rows\nWHERE id > 5")
        );
        assert_eq!(
            c("UPDATE t -- note\nSET a = 1 WHERE id > 5").as_deref(),
            Some("SELECT COUNT(*) FROM t -- note\nWHERE id > 5")
        );
        assert_eq!(
            c("DELETE FROM t # mysql\nWHERE id > 5").as_deref(),
            Some("SELECT COUNT(*) FROM t # mysql\nWHERE id > 5")
        );
    }

    #[test]
    fn state_changing_calls_and_unbalanced_parentheses_are_not_rewritten() {
        for sql in [
            "DELETE FROM t WHERE id = nextval('s')",
            "UPDATE t SET a = 1 WHERE GET_LOCK('x', 1) = 1",
            "UPDATE t SET a = 1) WHERE id = 1",
            "DELETE FROM t WHERE (id = 1",
        ] {
            assert_eq!(c(sql), None, "{sql}");
        }
    }
}
