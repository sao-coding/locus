//! Which columns the card of a linked row lists, and in what order.

/// A table with more columns than this gets a search field, its key columns first and its
/// NULL columns folded away.
pub const WIDE: usize = 15;

/// One column of the row.
#[derive(Clone, Debug, Default)]
pub struct Field<'a> {
    pub name: &'a str,
    /// `None` = NULL.
    pub text: Option<&'a str>,
    /// Part of a key, a link to another table, or used by the query.
    pub first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Heading of the key, linked and used columns.
    KeyHead,
    /// Heading of all others.
    OtherHead,
    /// The column with this index.
    Column(usize),
}

/// The lines of the card. A search looks at every column, folded ones too.
pub fn lines(fields: &[Field], search: &str, nulls: bool) -> Vec<Line> {
    let all = || 0..fields.len();
    if fields.len() <= WIDE {
        return all().map(Line::Column).collect();
    }
    let search = search.trim().to_lowercase();
    if !search.is_empty() {
        let has = |s: &str| s.to_lowercase().contains(&search);
        return all()
            .filter(|&i| has(fields[i].name) || fields[i].text.is_some_and(has))
            .map(Line::Column)
            .collect();
    }
    let shown = |first: bool| {
        all()
            .filter(move |&i| fields[i].first == first && (nulls || fields[i].text.is_some()))
            .map(Line::Column)
    };
    let mut out = Vec::new();
    for (first, head) in [(true, Line::KeyHead), (false, Line::OtherHead)] {
        let mut rows = shown(first).peekable();
        if rows.peek().is_some() {
            out.push(head);
            out.extend(rows);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide() -> Vec<Field<'static>> {
        const NAMES: [&str; 18] = [
            "note",
            "id",
            "a",
            "b",
            "c",
            "d",
            "e",
            "f",
            "g",
            "h",
            "i",
            "j",
            "k",
            "l",
            "m",
            "n",
            "region_id",
            "empty",
        ];
        NAMES
            .into_iter()
            .map(|name| Field {
                name,
                text: (name != "empty" && name != "a").then_some("Text"),
                first: matches!(name, "id" | "region_id"),
            })
            .collect()
    }

    #[test]
    fn a_small_table_is_listed_as_it_is() {
        let f = &wide()[..WIDE];
        let want: Vec<Line> = (0..WIDE).map(Line::Column).collect();
        assert_eq!(lines(f, "", false), want);
    }

    #[test]
    fn a_wide_table_has_its_keys_first_and_its_nulls_folded() {
        let f = wide();
        let l = lines(&f, "", false);
        assert_eq!(
            l[..5],
            [
                Line::KeyHead,
                Line::Column(1),
                Line::Column(16),
                Line::OtherHead,
                Line::Column(0)
            ]
        );
        assert_eq!(l.len(), 2 + 16);
        assert_eq!(lines(&f, "", true).len(), 2 + 18);
    }

    #[test]
    fn a_search_finds_names_values_and_folded_columns() {
        let f = wide();
        assert_eq!(lines(&f, " EMPTY ", false), [Line::Column(17)]);
        assert_eq!(lines(&f, "text", false).len(), 16);
        assert!(lines(&f, "zzz", false).is_empty());
    }
}
