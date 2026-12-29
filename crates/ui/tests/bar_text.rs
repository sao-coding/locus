//! Texts of their own size in a row go through `bartext::bar_text`.
//!
//! `items_center` centres a text's line box, not its letters, so in a row with icons or
//! with text of another size a plain `div().text_size(..).child(text)` stands a pixel or
//! two off. This reads the UI sources and finds such texts. It sees rows written as one
//! chain of calls (`h_flex().child(..).child(..)`), not ones put together in steps.
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

/// Texts written before this check, per file. Numbers only go down: use `bar_text` for a
/// new one, and lower the number here when you convert an old one.
const KNOWN: &[(&str, usize)] = &[
    ("app/src/connections/list.rs", 1),
    ("app/src/git/actions.rs", 2),
    ("app/src/git/panel/history.rs", 1),
    ("app/src/history/page.rs", 3),
    ("app/src/history/page/detail.rs", 1),
    ("app/src/import/render.rs", 5),
    ("app/src/palette/render.rs", 4),
    ("app/src/prod/dialogs.rs", 1),
    ("app/src/query/findbar.rs", 1),
    ("app/src/query/params.rs", 3),
    ("app/src/query/tab/editbar.rs", 2),
    ("app/src/query/tab/render.rs", 1),
    ("app/src/query/vars_view.rs", 1),
    ("app/src/redis/browser.rs", 1),
    ("app/src/redis/console.rs", 1),
    ("app/src/redis/info.rs", 1),
    ("app/src/redis/key/render.rs", 1),
    ("app/src/results/grid/render.rs", 1),
    ("app/src/results/grid/valuepop.rs", 1),
    ("app/src/results/ui/panes.rs", 3),
    ("app/src/saved/ops.rs", 1),
    ("app/src/saved/page.rs", 6),
    ("app/src/settings/page/about.rs", 2),
    ("app/src/settings/page/fonts.rs", 2),
    ("app/src/settings/page/tools.rs", 1),
    ("app/src/shell/sidebar.rs", 1),
    ("app/src/shell/tab_list.rs", 2),
    ("app/src/shell/tab_motion.rs", 1),
    ("app/src/shell/welcome.rs", 2),
    ("app/src/structure/type_picker.rs", 1),
    ("app/src/structure/ui.rs", 1),
];

/// Calls that start an element; one of them inside a text's `child` means it is no text.
const ELEMENTS: [&str; 3] = ["div", "h_flex", "v_flex"];
const NOT_TEXT: [&str; 9] = [
    "div", "h_flex", "v_flex", "bar_text", "bar_mono", "icon", "canvas", "img", "svg",
];

struct Call<'a> {
    name: &'a str,
    /// What stands between the parentheses.
    arg: Range<usize>,
}

/// The source with strings, characters and comments blanked out, every byte in its place.
fn blank(source: &str) -> String {
    let b = source.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        let rest = &source[i..];
        let len = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if let Some(raw) = rest.strip_prefix("r#\"") {
            raw.find("\"#").map_or(rest.len(), |n| n + 5)
        } else if b[i] == b'"' {
            let mut n = 1;
            while i + n < b.len() && b[i + n] != b'"' {
                n += if b[i + n] == b'\\' { 2 } else { 1 };
            }
            n + 1
        } else if b[i] == b'\'' {
            // A character; a lifetime has no closing quote.
            let mut chars = rest[1..].char_indices();
            match chars.next() {
                Some((_, '\\')) => rest[3..].find('\'').map_or(1, |n| n + 4),
                Some(_) => match chars.next() {
                    Some((n, '\'')) => n + 2,
                    _ => 1,
                },
                None => 1,
            }
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let end = (i + len).min(b.len());
        for c in &mut out[i..end] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
        i = end;
    }
    String::from_utf8(out).expect("whole characters were blanked")
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The end of the bracket that opens at `open`.
fn closing(code: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (n, c) in code[open..].bytes().enumerate() {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + n);
                }
            }
            _ => {}
        }
    }
    None
}

/// The word and the bracket after it, at `at`: `child(`.
fn call(code: &str, at: usize) -> Option<Call<'_>> {
    let len = code[at..].bytes().take_while(|c| is_word(*c)).count();
    let open = at + len;
    if len == 0 || code.as_bytes().get(open) != Some(&b'(') {
        return None;
    }
    Some(Call {
        name: &code[at..open],
        arg: open + 1..closing(code, open)?,
    })
}

/// `h_flex().gap(..).child(..)` from `at` on, call by call.
fn chain(code: &str, at: usize) -> Vec<Call<'_>> {
    let mut calls = Vec::new();
    let mut next = call(code, at);
    while let Some(c) = next {
        let end = c.arg.end + 1;
        calls.push(c);
        let rest = code[end..].trim_start();
        next = rest.strip_prefix('.').and_then(|r| {
            let r = r.trim_start();
            call(code, code.len() - r.len())
        });
    }
    calls
}

/// Where a call that is no method starts, in `range`.
fn starts(code: &str, range: Range<usize>) -> impl Iterator<Item = usize> + '_ {
    let b = code.as_bytes();
    range.filter(move |&i| {
        is_word(b[i])
            && (i == 0 || !is_word(b[i - 1]) && b[i - 1] != b'.')
            && !b[i].is_ascii_digit()
    })
}

fn is_row(calls: &[Call]) -> bool {
    let has = |n: &str| calls.iter().any(|c| c.name == n);
    let children = calls
        .iter()
        .filter(|c| matches!(c.name, "child" | "children"))
        .count();
    children >= 2
        && (calls[0].name == "h_flex" || has("items_center") || has("justify_between"))
        && calls[0].name != "v_flex"
        && !["flex_col", "flex_wrap", "items_start", "items_baseline"]
            .iter()
            .any(|n| has(n))
}

/// A one-line text with a size of its own, that is not a `bar_text`.
fn is_plain_text(code: &str, calls: &[Call]) -> bool {
    let has = |n: &str| calls.iter().any(|c| c.name == n);
    let mut kids = calls.iter().filter(|c| c.name.starts_with("child"));
    let (Some(kid), None) = (kids.next(), kids.next()) else {
        return false;
    };
    calls[0].name == "div"
        && has("text_size")
        && !has("whitespace_normal")
        && !has("line_clamp")
        && !starts(code, kid.arg.clone())
            .filter_map(|at| call(code, at))
            .any(|c| NOT_TEXT.contains(&c.name))
}

/// The lines of the plain texts in the rows of one source file.
fn plain_texts(source: &str) -> Vec<usize> {
    let code = blank(source);
    let mut found = std::collections::BTreeSet::new();
    for at in starts(&code, 0..code.len()) {
        let row = chain(&code, at);
        if row.is_empty() || !is_row(&row) {
            continue;
        }
        for kid in row.iter().filter(|c| c.name.starts_with("child")) {
            // Only what stands in the row itself, not deeper in another element.
            let mut inside = 0;
            for at in starts(&code, kid.arg.clone()) {
                if at < inside || !call(&code, at).is_some_and(|c| ELEMENTS.contains(&c.name)) {
                    continue;
                }
                let el = chain(&code, at);
                inside = el.last().map_or(at, |c| c.arg.end);
                if is_plain_text(&code, &el) {
                    found.insert(at);
                }
            }
        }
    }
    found
        .into_iter()
        .map(|at| code[..at].matches('\n').count() + 1)
        .collect()
}

fn scan(dir: &Path, found: &mut BTreeMap<String, Vec<usize>>) {
    for entry in std::fs::read_dir(dir).expect("source folder") {
        let path = entry.expect("source file").path();
        let name = path.to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            scan(&path, found);
        } else if name.ends_with(".rs") {
            let file = name.rsplit("/../").next().unwrap_or(&name).to_string();
            if file.contains("test") || file.ends_with("ui_inspect.rs") {
                continue;
            }
            let lines = plain_texts(&std::fs::read_to_string(&path).expect("readable source"));
            if !lines.is_empty() {
                found.insert(file, lines);
            }
        }
    }
}

#[test]
fn texts_in_rows_use_bar_text() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = BTreeMap::new();
    for krate in ["app", "ui"] {
        scan(&crates.join(krate).join("src"), &mut found);
    }
    let known: BTreeMap<&str, usize> = KNOWN.iter().copied().collect();
    let mut bad = Vec::new();
    for (file, lines) in &found {
        let old = known.get(file.as_str()).copied().unwrap_or(0);
        if lines.len() > old {
            bad.push(format!(
                "{file}: {} plain texts in rows, {old} known; use `bar_text` for the new one (lines {lines:?})",
                lines.len()
            ));
        }
    }
    for (file, old) in KNOWN {
        let now = found.get(*file).map_or(0, Vec::len);
        if now < *old {
            bad.push(format!(
                "{file}: {now} left, lower its number in KNOWN from {old}"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_plain_text_in_a_row_is_found() {
    for bad in [
        // The count in the category list of Settings, as it was.
        r#"h_flex().id("a").items_center().child(icon(x)).children((n > 0).then(|| {
            div().flex_none().text_size(text_rem(TX_SM)).child(n.to_string())
        }))"#,
        // The one in the new connection window.
        "pressable(id, window, cx).justify_between()
            .child(div().truncate().child(label))
            .child(div().text_size(text_rem(TX_XS)).child(count.to_string()))",
        "div().flex().items_center().child(dot).child(div().text_size(s).child('(').id(\")\"))",
    ] {
        assert_eq!(plain_texts(bad).len(), 1, "{bad}");
    }
    for ok in [
        "h_flex().child(icon(x)).child(bar_text(label, TX_SM, cx))",
        // Two lines beside an icon: a column.
        "h_flex().child(icon(x)).child(v_flex().child(div().text_size(s).child(a)).child(b))",
        "v_flex().items_center().child(a).child(div().text_size(s).child(b))",
        "h_flex().items_baseline().child(a).child(div().text_size(s).child(b))",
        "h_flex().child(a).child(div().text_size(s).whitespace_normal().child(b))",
        "h_flex().child(a).child(div().text_size(s).child(icon(x)))",
        "// h_flex().child(a).child(div().text_size(s).child(b))",
    ] {
        assert!(plain_texts(ok).is_empty(), "{ok}");
    }
}
