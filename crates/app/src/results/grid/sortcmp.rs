//! Client-side sort of a result column: cells compare by the column's type
//! (numbers by value, dates as ISO text, the rest as text). NULL sorts first.

use locus_core::connection::db::Cell;
use locus_core::data_io::export::{ColKind, col_kind};
use std::cmp::Ordering;

/// How the cells of a column compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SortKind {
    Number,
    /// Text in `YYYY-MM-DD[ hh:mm:ss[.fff]]`: compares as text.
    Text,
}

pub(crate) fn sort_kind(type_name: &str) -> SortKind {
    match col_kind(type_name) {
        ColKind::Number => SortKind::Number,
        _ => SortKind::Text,
    }
}

/// Ascending order of two cells of one column. NULL < any value; a number
/// column's unparsable text sorts after its numbers, as text.
pub(crate) fn cmp_cells(kind: SortKind, a: &Cell<'_>, b: &Cell<'_>) -> Ordering {
    match (a, b) {
        (Cell::Null, Cell::Null) => Ordering::Equal,
        (Cell::Null, _) => Ordering::Less,
        (_, Cell::Null) => Ordering::Greater,
        (Cell::Text(x), Cell::Text(y)) if kind == SortKind::Number => {
            match (Num::parse(x), Num::parse(y)) {
                (Some(p), Some(q)) => p.cmp(&q).then_with(|| x.cmp(y)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => x.cmp(y),
            }
        }
        _ => bytes(a).cmp(bytes(b)),
    }
}

fn bytes<'a>(c: &Cell<'a>) -> &'a [u8] {
    match *c {
        Cell::Null => &[],
        Cell::Text(s) => s.as_bytes(),
        Cell::Bytes(b) => b,
    }
}

/// A decimal number as text, compared exactly (no float rounding); exponent
/// forms and specials (`1e5`, `NaN`) go through `f64`.
#[derive(Debug)]
enum Num<'a> {
    Dec {
        neg: bool,
        /// Without leading zeros.
        int: &'a str,
        /// Without trailing zeros.
        frac: &'a str,
    },
    Float(f64),
}

impl<'a> Num<'a> {
    fn parse(s: &'a str) -> Option<Self> {
        let t = s.trim();
        let (neg, body) = match t.as_bytes().first()? {
            b'-' => (true, &t[1..]),
            b'+' => (false, &t[1..]),
            _ => (false, t),
        };
        let (int, frac) = body.split_once('.').unwrap_or((body, ""));
        let digits = |p: &str| p.bytes().all(|c| c.is_ascii_digit());
        if (int.is_empty() && frac.is_empty()) || !digits(int) || !digits(frac) {
            return t.parse::<f64>().ok().map(Num::Float);
        }
        let int = int.trim_start_matches('0');
        let frac = frac.trim_end_matches('0');
        // -0 == 0
        let neg = neg && !(int.is_empty() && frac.is_empty());
        Some(Num::Dec { neg, int, frac })
    }

    fn to_f64(&self) -> f64 {
        match self {
            Num::Float(f) => *f,
            Num::Dec { neg, int, frac } => {
                let v: f64 = format!("0{int}.{frac}0").parse().unwrap_or(0.);
                if *neg { -v } else { v }
            }
        }
    }

    fn cmp(&self, o: &Self) -> Ordering {
        match (self, o) {
            (
                Num::Dec {
                    neg: n1,
                    int: i1,
                    frac: f1,
                },
                Num::Dec {
                    neg: n2,
                    int: i2,
                    frac: f2,
                },
            ) => {
                let mag = || i1.len().cmp(&i2.len()).then(i1.cmp(i2)).then(f1.cmp(f2));
                match (n1, n2) {
                    (false, false) => mag(),
                    (true, true) => mag().reverse(),
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                }
            }
            _ => self.to_f64().total_cmp(&o.to_f64()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Cell<'_> {
        Cell::Text(s)
    }

    fn sorted(kind: SortKind, v: &[Option<&str>]) -> Vec<Option<String>> {
        let mut cells: Vec<Cell<'_>> = v.iter().map(|c| c.map_or(Cell::Null, t)).collect();
        cells.sort_by(|a, b| cmp_cells(kind, a, b));
        cells
            .into_iter()
            .map(|c| match c {
                Cell::Text(s) => Some(s.to_string()),
                _ => None,
            })
            .collect()
    }

    fn s(v: &[Option<&str>]) -> Vec<Option<String>> {
        v.iter().map(|c| c.map(str::to_string)).collect()
    }

    #[test]
    fn kinds_from_type_names() {
        assert_eq!(sort_kind("INT"), SortKind::Number);
        assert_eq!(sort_kind("decimal(10,2)"), SortKind::Number);
        assert_eq!(sort_kind("bigint unsigned"), SortKind::Number);
        assert_eq!(sort_kind("varchar(20)"), SortKind::Text);
        assert_eq!(sort_kind("timestamp with time zone"), SortKind::Text);
        assert_eq!(sort_kind(""), SortKind::Text);
    }

    #[test]
    fn integers_by_value() {
        let n = SortKind::Number;
        assert_eq!(cmp_cells(n, &t("9"), &t("10")), Ordering::Less);
        assert_eq!(
            sorted(
                n,
                &[Some("10"), Some("9"), Some("-3"), Some("-20"), Some("0")]
            ),
            s(&[Some("-20"), Some("-3"), Some("0"), Some("9"), Some("10")])
        );
        // Beyond f64 precision.
        assert_eq!(
            cmp_cells(n, &t("9007199254740993"), &t("9007199254740992")),
            Ordering::Greater
        );
    }

    #[test]
    fn decimals_by_value() {
        let n = SortKind::Number;
        assert_eq!(
            sorted(
                n,
                &[
                    Some("2.5"),
                    Some("10.01"),
                    Some("-0.5"),
                    Some("-1.25"),
                    Some(".75")
                ]
            ),
            s(&[
                Some("-1.25"),
                Some("-0.5"),
                Some(".75"),
                Some("2.5"),
                Some("10.01")
            ])
        );
        assert_eq!(
            cmp_cells(n, &t("1.50"), &t("1.5")).reverse(),
            cmp_cells(n, &t("1.5"), &t("1.50"))
        );
        assert_eq!(
            cmp_cells(n, &t("-0"), &t("0.0")),
            cmp_cells(n, &t("0"), &t("0.0"))
        );
        assert_eq!(cmp_cells(n, &t("1e3"), &t("999.5")), Ordering::Greater);
        assert_eq!(cmp_cells(n, &t("-1.5e2"), &t("-149")), Ordering::Less);
    }

    #[test]
    fn null_first_and_garbage_last() {
        let n = SortKind::Number;
        assert_eq!(
            sorted(n, &[Some("abc"), Some("5"), None, Some("-1")]),
            s(&[None, Some("-1"), Some("5"), Some("abc")])
        );
        assert_eq!(
            sorted(SortKind::Text, &[Some("b"), None, Some("a")]),
            s(&[None, Some("a"), Some("b")])
        );
    }

    #[test]
    fn text_and_dates_as_text() {
        let x = SortKind::Text;
        assert_eq!(cmp_cells(x, &t("10"), &t("9")), Ordering::Less);
        assert_eq!(
            sorted(
                x,
                &[
                    Some("2024-10-01 00:00:00"),
                    Some("2024-09-30 23:59:59"),
                    Some("2023-12-31")
                ]
            ),
            s(&[
                Some("2023-12-31"),
                Some("2024-09-30 23:59:59"),
                Some("2024-10-01 00:00:00")
            ])
        );
    }
}
