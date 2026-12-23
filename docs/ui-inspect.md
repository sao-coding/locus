# Checking UI layout

When you change layout, spacing or alignment, check it with numbers, not by eye.
`crates/app/src/shell/ui_inspect.rs` renders the real views in a headless window
and reads where every element ended up.

```sh
cargo test -p app ui_inspect
```

## What runs automatically

`assert_clean(window, "name")` scans the whole rendered frame and fails on:

- text that is not vertically centred in its row (more than 1 px off);
- an element sticking out of its parent;
- two neighbouring elements that overlap.

It already runs on the main window, a table view and the settings page
(`sweep_main_window`, `sweep_table_view`, `sweep_settings_*`). For a new screen, add a
case with `sweep_after(cx, "name", |locus, window, cx| { /* open the screen */ })`.

## Making an element measurable

Only measured elements are checked. Add an id and `.test_support()`:

```rust
div().id("my-row") /* ... */ .test_support()
```

Kit controls (Button, Input, ...) are measured already. Text is measured when it
is drawn with `bar_text` / `bar_mono`, not a plain `div().child("text")`.

## Checking one specific relation

```rust
let search = bounds(w, "sb-search");
let add = bounds(w, "add-conn");
assert_right_aligned(&[("search", search), ("add", add)], 0.5);
```

Other helpers: `assert_left_aligned`, `assert_v_centers_aligned`,
`assert_inset(outer, inner, min_px, "what")` and `text_bounds(w, "text")`. A failure prints
the measured values, e.g. `right edges differ by 4 px: [("search", 268.0), ("add", 272.0)]`.
Use 0.5 px tolerance for boxes, 1 px when text is involved.

`dump_to_file(w, "name")` writes every measured box to
`target/ui-inspect/name.json` if you want to look at the numbers.

## Limits

These tests see positions and sizes, not pixels: colours, hover and pressed states
still need a look at the running app.
