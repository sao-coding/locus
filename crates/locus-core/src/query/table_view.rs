//! Table view: the SQL behind a table opened from the object tree, shown as a
//! grid with a WHERE field and a sort instead of an editor.

/// One table and the filter and sort around it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TableView {
    /// Empty = no schema qualifier.
    pub schema: String,
    pub table: String,
    /// A raw SQL condition as the user typed it (a leading `WHERE` is dropped).
    pub filter: String,
    /// Column and descending.
    pub order: Option<(String, bool)>,
}

impl TableView {
    pub fn new(schema: impl Into<String>, table: impl Into<String>) -> Self {
        Self {
            schema: schema.into(),
            table: table.into(),
            ..Default::default()
        }
    }

    /// The condition without a leading `WHERE` and surrounding blanks or `;`.
    pub fn condition(&self) -> &str {
        let f = self.filter.trim().trim_end_matches(';').trim_end();
        match f.get(..5) {
            Some(w)
                if w.eq_ignore_ascii_case("where")
                    && f[5..].starts_with(|c: char| c.is_whitespace() || c == '(') =>
            {
                f[5..].trim_start()
            }
            _ => f,
        }
    }

    /// `SELECT * FROM <schema>.<table> [WHERE ..] [ORDER BY ..]`; identifiers go through `quote`.
    pub fn sql(&self, quote: impl Fn(&str) -> String) -> String {
        let mut sql = String::from("SELECT * FROM ");
        if !self.schema.is_empty() {
            sql.push_str(&quote(&self.schema));
            sql.push('.');
        }
        sql.push_str(&quote(&self.table));
        let cond = self.condition();
        if !cond.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(cond);
        }
        if let Some((col, desc)) = &self.order {
            sql.push_str(" ORDER BY ");
            sql.push_str(&quote(col));
            sql.push_str(if *desc { " DESC" } else { " ASC" });
        }
        sql
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dq(s: &str) -> String {
        format!("\"{}\"", s.replace('"', "\"\""))
    }
    fn bt(s: &str) -> String {
        format!("`{}`", s.replace('`', "``"))
    }

    #[test]
    fn plain_table() {
        assert_eq!(
            TableView::new("public", "users").sql(dq),
            r#"SELECT * FROM "public"."users""#
        );
        assert_eq!(TableView::new("", "t").sql(bt), "SELECT * FROM `t`");
    }

    #[test]
    fn quotes_names_with_quotes() {
        let mut v = TableView::new("my\"s", "we`ird");
        v.order = Some(("na\"me".into(), false));
        assert_eq!(
            v.sql(dq),
            r#"SELECT * FROM "my""s"."we`ird" ORDER BY "na""me" ASC"#
        );
        assert_eq!(
            v.sql(bt),
            "SELECT * FROM `my\"s`.`we``ird` ORDER BY `na\"me` ASC"
        );
    }

    #[test]
    fn where_and_order() {
        let mut v = TableView::new("s", "t");
        v.filter = "  email LIKE '%@x.com' ;".into();
        v.order = Some(("id".into(), true));
        assert_eq!(
            v.sql(dq),
            r#"SELECT * FROM "s"."t" WHERE email LIKE '%@x.com' ORDER BY "id" DESC"#
        );
    }

    #[test]
    fn leading_where_is_dropped() {
        let mut v = TableView::new("", "t");
        v.filter = "where a = 1".into();
        assert_eq!(v.sql(dq), r#"SELECT * FROM "t" WHERE a = 1"#);
        v.filter = "WHERE(a = 1)".into();
        assert_eq!(v.condition(), "(a = 1)");
        // A column named `whereabouts` is not a keyword.
        v.filter = "whereabouts = 'x'".into();
        assert_eq!(v.condition(), "whereabouts = 'x'");
        v.filter = "   ".into();
        assert_eq!(v.sql(dq), r#"SELECT * FROM "t""#);
    }
}
