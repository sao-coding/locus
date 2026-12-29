//! Corners come from `scale`: no number in a radius call, and none of the kit's
//! `rounded_sm()` family, in the UI sources of this crate, the app and the ER diagram.
use std::path::Path;

/// (end of the file's path, the call as written without spaces). Say why.
const ALLOWED: &[(&str, &str)] = &[
    // The bars of a settings picture stand for lines of text: a drawing, not a UI corner.
    ("app/src/settings/page/cards.rs", "rounded(px(2.))"),
];

/// Calls that take a radius in px.
const PX_CALLS: [&str; 3] = ["(px(", "_radii(px(", "Corners::all(px("];
const SIZES: [&str; 7] = ["xs", "sm", "md", "lg", "xl", "2xl", "3xl"];

/// The radius written out in the source at `at`, if there is one.
fn literal(code: &str, at: usize) -> Option<&str> {
    let rest = &code[at..];
    let name_end = rest.find('(')?;
    let name = &rest[..name_end];
    if let Some(suffix) = name.strip_prefix("rounded_")
        && SIZES.contains(&suffix.rsplit('_').next().unwrap_or(suffix))
    {
        return Some(&rest[..name_end + 1]);
    }
    let call = PX_CALLS.iter().find_map(|c| {
        let head = if *c == "(px(" { name_end } else { 0 };
        rest[head..].starts_with(c).then(|| head + c.len())
    })?;
    rest[call..]
        .starts_with(|c: char| c.is_ascii_digit())
        .then(|| rest.find("))").map_or(rest, |end| &rest[..end + 2]))
}

/// Every written-out radius of one source file as (line, call).
fn literals(source: &str) -> Vec<(usize, String)> {
    // Without comments and spaces, so a call that rustfmt wrapped still reads as one.
    let mut code = String::new();
    let mut lines = Vec::new();
    for (n, line) in source.lines().enumerate() {
        let line = line.split("//").next().unwrap_or_default();
        for c in line.chars().filter(|c| !c.is_whitespace()) {
            code.push(c);
            lines.resize(code.len(), n + 1);
        }
    }
    let mut found = Vec::new();
    for start in ["rounded", "corner_radii(", "Corners::all("] {
        for (at, _) in code.match_indices(start) {
            let call = if start == "corner_radii(" {
                // `literal` reads from the `_radii` on.
                literal(&code, at + "corner".len())
            } else {
                literal(&code, at)
            };
            if let Some(call) = call {
                found.push((lines[at], call.to_string()));
            }
        }
    }
    found
}

fn scan(dir: &Path, bad: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("source folder") {
        let path = entry.expect("source file").path();
        if path.is_dir() {
            scan(&path, bad);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let name = path.to_string_lossy().replace('\\', "/");
            let source = std::fs::read_to_string(&path).expect("readable source");
            for (line, call) in literals(&source) {
                if !ALLOWED
                    .iter()
                    .any(|(file, ok)| name.ends_with(file) && call == *ok)
                {
                    bad.push(format!("{name}:{line}: {call}"));
                }
            }
        }
    }
}

#[test]
fn radii_come_from_the_scale() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut bad = Vec::new();
    for krate in ["app", "ui", "er-diagram"] {
        scan(&crates.join(krate).join("src"), &mut bad);
    }
    assert!(
        bad.is_empty(),
        "use `R_TAG`, `R_CONTROL`, `R_SURFACE`, `inner` or `pill` from `locus_ui::scale`:\n{}",
        bad.join("\n")
    );
}

#[test]
fn a_written_out_radius_is_found() {
    for bad in [
        "d.rounded(px(6.))",
        "d.rounded_tl(px(4.0))",
        "d.rounded(px(\n    8.0,\n))",
        "d.rounded_md()",
        "d.rounded_b_lg()",
        "fill(b, c).corner_radii(px(1.))",
        "Corners::all(px(3.))",
    ] {
        assert_eq!(literals(bad).len(), 1, "{bad}");
    }
    for ok in [
        "d.rounded(px(R_TAG + 3.))",
        "d.rounded_full()",
        "d.rounded_b(px(inner(R_SURFACE, 1.)))",
        "// d.rounded(px(6.))",
    ] {
        assert!(literals(ok).is_empty(), "{ok}");
    }
}
