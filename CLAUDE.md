# Locus: notes for agents

Code map: `docs/README.md`.

## UI changes

Every change to layout, spacing, alignment or a control's size must be measured
before it is reported done (see `docs/ui-inspect.md`, skill `ui-inspect`):

1. Tag new rows and controls with `.id(..).test_support()` so they are measurable.
2. Keep `cargo test -p app ui_inspect` green. The sweep tests (`assert_clean`) must
   pass; add a `sweep_after` case for a new screen and a specific assertion
   (`assert_left_aligned`, `assert_v_centers_aligned`, ...) for the relation you changed.
3. Run the real app and take a screenshot of the changed area with sightline
   (`sight shot --hwnd H --crop x,y,w,h`), and look at it, including hover states.
