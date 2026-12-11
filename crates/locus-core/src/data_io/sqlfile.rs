//! .sql files opened from disk or dropped on the window.

use std::path::Path;

/// A file that opens in an editor tab (`.sql`, any letter case).
pub fn is_sql_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
}

/// File bytes as editor text: a UTF-8 BOM is dropped, other encodings are read as lossy UTF-8.
pub fn decode_sql(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes);
    String::from_utf8_lossy(b).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_extension_any_case() {
        assert!(is_sql_file(Path::new("C:/a/b.sql")));
        assert!(is_sql_file(Path::new("x.SQL")));
        assert!(!is_sql_file(Path::new("x.csv")));
        assert!(!is_sql_file(Path::new("sql")));
        assert!(!is_sql_file(Path::new("dir.sql/readme")));
    }

    #[test]
    fn bom_is_stripped() {
        assert_eq!(decode_sql(b"\xEF\xBB\xBFselect 1"), "select 1");
        assert_eq!(decode_sql(b"select 1"), "select 1");
        assert_eq!(decode_sql(b"a\xFFb"), "a\u{FFFD}b");
    }
}
