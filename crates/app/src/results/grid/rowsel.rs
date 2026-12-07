//! Whole-row selection from the row-number gutter: click picks one row, Shift
//! picks the run from the last clicked row, Ctrl adds or removes one row. The
//! selection is kept by source row (and by index for staged new rows), so a sort
//! or a filter does not move it to other rows.
use super::*;

/// A selected row: a fetched row by its source index, or a staged new row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowId {
    Src(usize),
    New(usize),
}

/// Width of the row-number gutter (and of the header cell above it).
pub const GUTTER_W: f32 = 48.;

#[derive(Default)]
pub struct RowSel {
    pub(super) rows: BTreeSet<RowId>,
    /// Display row of the last plain or Ctrl click: where a Shift click starts.
    pub(super) anchor: Option<usize>,
    /// The left button went down on the gutter and is still held.
    pub(super) dragging: bool,
}

impl ResultGrid {
    pub fn row_id(&self, r: usize) -> Option<RowId> {
        match self.source_row(r) {
            Some(src) => Some(RowId::Src(src)),
            None => {
                let i = r.checked_sub(self.view_rows())?;
                (i < self.staged.new_rows.len()).then_some(RowId::New(i))
            }
        }
    }

    pub fn row_selected(&self, r: usize) -> bool {
        self.row_id(r)
            .is_some_and(|id| self.rowsel.rows.contains(&id))
    }

    pub fn rows_selected(&self) -> usize {
        self.rowsel.rows.len()
    }

    /// Display rows of the selection on screen now, top to bottom.
    pub fn selected_display_rows(&self) -> Vec<usize> {
        if self.rowsel.rows.is_empty() {
            return Vec::new();
        }
        (0..self.rows_count_all())
            .filter(|&r| self.row_selected(r))
            .collect()
    }

    pub fn clear_row_selection(&mut self) {
        self.rowsel = RowSel::default();
    }

    /// A press on the gutter of display row `r`.
    pub fn click_row(&mut self, r: usize, shift: bool, ctrl: bool) {
        let Some(id) = self.row_id(r) else {
            return;
        };
        // Rows and a cell range are two different selections; only one is shown.
        self.range = None;
        self.sel_summary = None;
        match (shift, self.rowsel.anchor) {
            (true, Some(a)) => {
                if !ctrl {
                    self.rowsel.rows.clear();
                }
                self.select_run(a, r);
            }
            _ if ctrl => {
                if !self.rowsel.rows.remove(&id) {
                    self.rowsel.rows.insert(id);
                }
                self.rowsel.anchor = Some(r);
            }
            _ => {
                self.rowsel.rows.clear();
                self.rowsel.rows.insert(id);
                self.rowsel.anchor = Some(r);
            }
        }
        self.rowsel.dragging = true;
    }

    /// The pointer moved onto row `r` with the button held: the run from the anchor.
    pub fn drag_row(&mut self, r: usize) -> bool {
        let Some(a) = self.rowsel.anchor.filter(|_| self.rowsel.dragging) else {
            return false;
        };
        self.rowsel.rows.clear();
        self.select_run(a, r);
        true
    }

    pub fn end_row_drag(&mut self) {
        self.rowsel.dragging = false;
    }

    fn select_run(&mut self, a: usize, b: usize) {
        let (lo, hi) = (a.min(b), a.max(b));
        for r in lo..=hi.min(self.rows_count_all().saturating_sub(1)) {
            if let Some(id) = self.row_id(r) {
                self.rowsel.rows.insert(id);
            }
        }
    }

    /// True when every selected fetched row is already marked for deletion (and
    /// there is one): Delete then restores them instead.
    pub fn selection_all_deleted(&self) -> bool {
        let mut any = false;
        for id in &self.rowsel.rows {
            match id {
                RowId::Src(s) if self.staged.deleted.contains(s) => any = true,
                _ => return false,
            }
        }
        any
    }

    /// Marks the selected rows for deletion (or restores them, see
    /// `selection_all_deleted`); selected new rows are dropped. Clears the selection.
    pub fn delete_selected(&mut self) {
        let restore = self.selection_all_deleted();
        let mut new_rows = Vec::new();
        for id in std::mem::take(&mut self.rowsel.rows) {
            match id {
                RowId::Src(s) if restore => {
                    self.staged.deleted.remove(&s);
                }
                RowId::Src(s) => {
                    self.staged.deleted.insert(s);
                }
                RowId::New(i) => new_rows.push(i),
            }
        }
        // Highest first, so the earlier indexes still point at the same rows.
        for i in new_rows.into_iter().rev() {
            if i < self.staged.new_rows.len() {
                self.staged.new_rows.remove(i);
            }
        }
        self.editing = None;
        self.clear_row_selection();
    }

    /// The rows a row item of the context menu on row `r` acts on: the picked rows
    /// when `r` is one of them, else `r` alone.
    pub fn menu_rows(&self, r: usize) -> Vec<usize> {
        if self.row_selected(r) {
            self.selected_display_rows()
        } else {
            vec![r]
        }
    }

    /// `picked` for `grid_menu`: how many rows a right click on row `r` acts on.
    pub fn menu_picked(&self, r: usize) -> usize {
        if self.row_selected(r) {
            self.rows_selected()
        } else {
            0
        }
    }

    /// TSV of the selected rows (all columns), top to bottom.
    pub fn copy_selected_rows(&self) -> Option<String> {
        let rows = self.selected_display_rows();
        (!rows.is_empty()).then(|| self.copy_rows_tsv(&rows, 0..self.rs.columns().len()))
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings in gpui's own `test` attribute.
    use super::RowId;
    use crate::results::grid::ResultGrid;
    use locus_core::connection::db::{BatchBuilder, ColumnMeta};

    fn grid(rows: usize) -> ResultGrid {
        let mut g = ResultGrid::new();
        g.reset(vec![ColumnMeta {
            name: "id".into(),
            type_name: "INT".into(),
            nullable: None,
            origin: None,
        }]);
        let mut b = BatchBuilder::new(1);
        for i in 0..rows {
            b.push(Some(i.to_string().as_bytes()));
            b.end_row();
        }
        g.push(b.finish());
        g
    }

    fn ids(g: &ResultGrid) -> Vec<usize> {
        g.selected_display_rows()
    }

    #[test]
    fn click_shift_and_ctrl() {
        let mut g = grid(10);
        g.click_row(1, false, false);
        assert_eq!(ids(&g), [1]);
        g.click_row(4, true, false);
        assert_eq!(ids(&g), [1, 2, 3, 4]);
        g.click_row(7, false, true);
        assert_eq!(ids(&g), [1, 2, 3, 4, 7]);
        g.click_row(3, false, true);
        assert_eq!(ids(&g), [1, 2, 4, 7]);
        // Shift from the last Ctrl click, without Ctrl: only that run.
        g.click_row(5, true, false);
        assert_eq!(ids(&g), [3, 4, 5]);
        g.click_row(0, false, false);
        assert_eq!(ids(&g), [0]);
    }

    #[test]
    fn drag_selects_the_run_from_the_press() {
        let mut g = grid(10);
        g.click_row(6, false, false);
        assert!(g.drag_row(3));
        assert_eq!(ids(&g), [3, 4, 5, 6]);
        g.end_row_drag();
        assert!(!g.drag_row(9));
    }

    #[test]
    fn a_row_click_clears_the_cell_range() {
        let mut g = grid(5);
        g.range = Some(((0, 0), (2, 0)));
        g.click_row(1, false, false);
        assert!(g.range.is_none());
    }

    #[test]
    fn delete_marks_then_restores() {
        let mut g = grid(5);
        g.click_row(1, false, false);
        g.click_row(3, true, false);
        g.delete_selected();
        assert_eq!(
            g.staged.deleted.iter().copied().collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(g.rows_selected(), 0);
        g.click_row(2, false, false);
        assert!(g.selection_all_deleted());
        g.delete_selected();
        assert_eq!(g.staged.deleted.iter().copied().collect::<Vec<_>>(), [1, 3]);
        // A mix of deleted and kept rows: all get deleted.
        g.click_row(0, false, false);
        g.click_row(1, false, true);
        assert!(!g.selection_all_deleted());
        g.delete_selected();
        assert_eq!(
            g.staged.deleted.iter().copied().collect::<Vec<_>>(),
            [0, 1, 3]
        );
    }

    #[test]
    fn deleting_selected_new_rows_drops_them() {
        let mut g = grid(2);
        let a = g.add_row();
        let b = g.add_row();
        let c = g.add_row();
        g.stage(c, 0, Some("keep".into()));
        g.click_row(a, false, false);
        g.click_row(b, false, true);
        g.delete_selected();
        assert_eq!(g.staged.new_rows.len(), 1);
        assert_eq!(g.value(2, 0).as_deref(), Some("keep"));
    }

    #[test]
    fn selection_follows_the_source_row() {
        let mut g = grid(3);
        g.click_row(2, false, false);
        assert_eq!(g.row_id(2), Some(RowId::Src(2)));
        g.view = Some(vec![2, 1, 0]);
        assert_eq!(ids(&g), [0]);
    }

    #[test]
    fn copies_the_selected_rows() {
        let mut g = grid(4);
        g.click_row(1, false, false);
        g.click_row(3, false, true);
        assert_eq!(g.copy_selected_rows().as_deref(), Some("1\r\n3"));
        g.clear_row_selection();
        assert_eq!(g.copy_selected_rows(), None);
    }
}
