# UI inspection

Layout is measured, not eyeballed. Run `cargo test -p app ui_inspect`.


Helpers live in `crates/app/src/shell/ui_inspect.rs` (test-only). They read the
last rendered frame of a real view in a headless GPUI window (`gpui_kit::test`),
all in logical window pixels at scale 1.

## 1. Make the elements measurable

An element appears in the dump / `find` only when its id is registered:
`.id("x").test_support()`. Kit controls (Button, Input, ...) register themselves.
`.test_support()` changes the type (`Observed<..>`), so add it where the element
is handed to `.child(...)` (or last in the chain), not inside a function that must
return `Stateful<Div>`. Text appears in `texts` only when drawn through the
text-support path (e.g. `bar_text`), not plain `div().child("...")`.

## 2. Dump the geometry

```rust
use crate::shell::ui_inspect::*;
use crate::shell::ui_tests::{in_window, locus, open, sqlite};

let (h, _) = locus(cx, 1300., vec![sqlite("d1", "demo", Env::Dev)], &["d1"], None);
in_window(cx, h, |w, _| {
    let file = dump_to_file(w, "sidebar"); // target/ui-inspect/sidebar.json
});
```

JSON: `elements[]` (`path` = ElementId chain joined by `/`, `role`, `label`,
`visible`, `bounds {x,y,w,h,right,bottom,cx,cy}`) and `texts[]` (`text`, `path`,
`bounds`). Grep it for the ids you care about. Use `open(cx, w, h, |window, cx| ...)`
for a single view instead of the whole window.

## 3. Automatic sweep (run this first)

`assert_clean(w, "name")` (or `sweep(w, max_row_h, tol)` for the list) checks every
measured box of the frame without per-element assertions:

- a text inside a row-sized box (<= 40 px tall) is vertically centred (1 px);
- no element or text sticks out of its nearest measured parent;
- no two sibling elements overlap (catches negative-margin collisions).

It only sees what is measurable (see step 1), so tag new rows and controls with
`.id(..).test_support()` and draw bar text with `bar_text`. The sweep tests
`sweep_main_window`, `sweep_table_view` and `sweep_settings` cover the main screens;
add a `sweep_after(cx, "name", |locus, window, cx| ...)` case for a new screen.
`sweep_reports_overlap_and_off_centre_text` proves the sweep catches both bugs.

## 4. Assert specific relations

- `bounds(w, "id")`, `text_bounds(w, "Painted text")`
- `assert_left_aligned(&[("a", a), ("b", b)], tol)`, `assert_right_aligned`
- `assert_v_centers_aligned(&[...], tol)`
- `assert_inset(outer, inner, min_px, "what")` (padding on every side)

Failures print the measured values, e.g.
`left edges differ by 2 px (tolerance 0.5): [("search", 12.0), ("connections header", 10.0)]`.
Use 0.5 for boxes, 1.0 when text boxes are involved (pixel snapping).
Spacing constants are in `crate::shell::scale` (`S1`=2 .. `S5`=12).

Run: `cargo test -p app ui_inspect` (add `-- --include-ignored` for known-failing
checks). Examples: `ui_inspect::tests` and `shell/ui_tests.rs`.

## 5. Look at the real app (Windows)

Headless tests do not render pixels. For a visual check run the app and use the
`sightline` skill: `sight list --exe locus`, then
`sight shot --hwnd H --settle 300` (add `--crop x,y,w,h --max-edge 0` for 1:1
pixels of one area) and open `data.path`. Use the dump for numbers, the shot to
confirm what a person sees.
