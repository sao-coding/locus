use super::*;

impl ResultGrid {
    pub fn rows_count_all(&self) -> usize {
        self.view_rows() + self.staged.new_rows.len()
    }

    fn tsv_field(v: Option<String>) -> String {
        v.unwrap_or_default()
            .replace(['\t', '\n'], " ")
            .replace('\r', "")
    }

    pub fn copy_cell(&self, r: usize, c: usize) -> String {
        self.value(r, c).unwrap_or_default()
    }

    /// Display rows as row ids (filler rows under the last one are skipped).
    fn ids_of(&self, rows: &[usize]) -> Vec<RowId> {
        rows.iter().filter_map(|&r| self.row_id(r)).collect()
    }

    /// Value as shown now of a row given by id, wherever it is (another page, or
    /// hidden by the filter): staged edit over the stored one. `None` = NULL.
    pub(super) fn value_id(&self, id: RowId, c: usize) -> Option<String> {
        match id {
            RowId::Src(src) => match self.staged.cells.get(&(src, c)) {
                Some(v) => v.clone(),
                None => cell_string(self.rs.cell(src, c)),
            },
            RowId::New(i) => self
                .staged
                .new_rows
                .get(i)
                .and_then(|row| row[c].clone().flatten()),
        }
    }

    pub fn copy_rows_tsv(&self, rows: &[usize], cols: std::ops::Range<usize>) -> String {
        self.copy_ids_tsv(&self.ids_of(rows), cols)
    }

    pub fn copy_ids_tsv(&self, ids: &[RowId], cols: std::ops::Range<usize>) -> String {
        ids.iter()
            .map(|&id| {
                cols.clone()
                    .map(|c| Self::tsv_field(self.value_id(id, c)))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    pub fn copy_ids_csv(&self, ids: &[RowId]) -> String {
        let n = self.rs.columns().len();
        let head = self
            .rs
            .columns()
            .iter()
            .map(|c| csv_field(Some(c.name.clone())))
            .collect::<Vec<_>>()
            .join(",");
        let mut out = vec![head];
        for &id in ids {
            out.push(
                (0..n)
                    .map(|c| csv_field(self.value_id(id, c)))
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        out.join("\r\n")
    }

    /// One INSERT per row, in the SQL of the engine the result came from.
    pub fn copy_ids_insert(&self, ids: &[RowId]) -> String {
        use locus_core::connection::{engine, store::DbKind};
        use locus_core::util::copyfmt;
        let spec = engine::spec(self.engine.unwrap_or(DbKind::Mysql));
        let metas = self.rs.columns();
        let table = copyfmt::Table {
            columns: metas.iter().map(|c| c.name.clone()).collect(),
            numeric: metas
                .iter()
                .map(|c| copyfmt::is_numeric_type(&c.type_name))
                .collect(),
            rows: ids
                .iter()
                .map(|&id| {
                    (0..metas.len())
                        .map(|c| match id {
                            RowId::Src(src) => self.copy_value(src, c),
                            RowId::New(_) => self
                                .value_id(id, c)
                                .map_or(copyfmt::Value::Null, copyfmt::Value::Text),
                        })
                        .collect()
                })
                .collect(),
        };
        let name = self.origin_table().unwrap_or_else(|| "table".into());
        copyfmt::insert(&table, &name, spec.copy_dialect, &|n| {
            spec.quote_identifier(n)
        })
    }
}

impl ResultGrid {
    /// Full text of a cell for the value viewer (binary as complete hex).
    pub fn full_text(&self, r: usize, c: usize) -> Option<String> {
        if let Some(src) = self.source_row(r)
            && !self.staged.cells.contains_key(&(src, c))
            && let Cell::Bytes(b) = self.rs.cell(src, c)
        {
            return Some(hex(b, usize::MAX));
        }
        self.value(r, c)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ResultGrid, RowId};
    use locus_core::connection::db::{BatchBuilder, ColumnMeta, ColumnOrigin};
    use locus_core::connection::store::DbKind;

    fn insert(engine: DbKind) -> String {
        let meta = |name: &str, type_name: &str| ColumnMeta {
            name: name.into(),
            type_name: type_name.into(),
            nullable: None,
            origin: Some(ColumnOrigin {
                schema: "s".into(),
                table: "my t".into(),
                column: name.into(),
            }),
        };
        let mut g = ResultGrid::new();
        g.reset(vec![
            meta("id", "INT"),
            meta("a.b", "VARCHAR"),
            meta("raw", "BLOB"),
        ]);
        g.engine = Some(engine);
        let mut b = BatchBuilder::new(3);
        b.push(Some(b"7"));
        b.push(Some(br"C:\it's"));
        b.push(Some(&[0xca, 0xfe, 0xff]));
        b.end_row();
        g.push(b.finish());
        g.copy_ids_insert(&[RowId::Src(0)])
    }

    #[test]
    fn copied_inserts_are_in_the_sql_of_the_engine() {
        for (engine, want) in [
            (
                DbKind::Mysql,
                r"INSERT INTO `my t` (`id`, `a.b`, `raw`) VALUES (7, 'C:\\it''s', 0xCAFEFF);",
            ),
            (
                DbKind::Postgres,
                r#"INSERT INTO "my t" ("id", "a.b", "raw") VALUES (7, 'C:\it''s', '\xCAFEFF');"#,
            ),
            (
                DbKind::Oracle,
                r#"INSERT INTO "my t" ("id", "a.b", "raw") VALUES (7, 'C:\it''s', HEXTORAW('CAFEFF'));"#,
            ),
            (
                DbKind::SqlServer,
                r"INSERT INTO [my t] ([id], [a.b], [raw]) VALUES (7, 'C:\it''s', 0xCAFEFF);",
            ),
            (
                DbKind::Sqlite,
                r#"INSERT INTO "my t" ("id", "a.b", "raw") VALUES (7, 'C:\it''s', X'CAFEFF');"#,
            ),
        ] {
            assert_eq!(insert(engine), want, "{engine:?}");
        }
    }
}
