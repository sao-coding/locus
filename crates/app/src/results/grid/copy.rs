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

    pub fn copy_ids_insert(&self, ids: &[RowId]) -> String {
        let cols = self
            .rs
            .columns()
            .iter()
            .map(|c| format!("`{}`", c.name.replace('`', "``")))
            .collect::<Vec<_>>()
            .join(", ");
        ids.iter()
            .map(|&id| {
                let vals = (0..self.rs.columns().len())
                    .map(|c| match id {
                        RowId::Src(s) if !self.staged.cells.contains_key(&(s, c)) => {
                            match self.rs.cell(s, c) {
                                Cell::Bytes(b) => hex(b, usize::MAX),
                                _ => sql_literal(self.value_id(id, c)),
                            }
                        }
                        _ => sql_literal(self.value_id(id, c)),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "INSERT INTO {} ({cols}) VALUES ({vals});",
                    self.insert_table
                )
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    }
}

/// A value of "copy as INSERT": NULL or a quoted string.
fn sql_literal(v: Option<String>) -> String {
    match v {
        None => "NULL".into(),
        Some(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''")),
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
