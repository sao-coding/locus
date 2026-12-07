use super::*;

/// The grid's context menu for display row `r`, column `col`. `picked` is the
/// number of rows picked in the gutter when `r` is one of them (0 otherwise): the
/// row items then act on all of them.
pub fn grid_menu(
    me: WeakEntity<TableState<ResultGrid>>,
    r: usize,
    col: usize,
    editable: bool,
    picked: usize,
    nav: Vec<NavItem>,
    menu: PopupMenu,
) -> PopupMenu {
    // Label on the left, the shortcut (if any) right-aligned in `tx4`.
    let item = |label: String,
                kbd: Option<&'static str>,
                f: fn(
        &mut ResultGrid,
        usize,
        usize,
        &mut Window,
        &mut Context<TableState<ResultGrid>>,
    )| {
        let me = me.clone();
        crate::shell::menu::row(label, None, kbd, false, move |window, cx| {
            let _ = me.update(cx, |t, cx| f(t.delegate_mut(), r, col, window, cx));
        })
    };
    let mut menu = menu
        .item(item(
            t!("grid.copy_selection").into_owned(),
            Some("Ctrl+C"),
            |g, r, c, _, cx| {
                let text = g.copy_range().unwrap_or_else(|| g.copy_cell(r, c));
                cx.write_to_clipboard(ClipboardItem::new_string(text))
            },
        ))
        .item(item(
            t!("grid.copy_cell").into_owned(),
            None,
            |g, r, c, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(g.copy_cell(r, c))),
        ))
        .item(item(
            t!("grid.copy_row").into_owned(),
            None,
            |g, r, _, _, cx| {
                let n = g.rs.columns().len();
                cx.write_to_clipboard(ClipboardItem::new_string(
                    g.copy_rows_tsv(&g.menu_rows(r), 0..n),
                ))
            },
        ))
        .item(item(
            t!("grid.copy_csv").into_owned(),
            None,
            |g, r, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(g.copy_rows_csv(&g.menu_rows(r))))
            },
        ))
        .item(item(
            t!("grid.copy_insert").into_owned(),
            None,
            |g, r, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    g.copy_rows_insert(&g.menu_rows(r)),
                ))
            },
        ))
        .separator()
        .item(item(
            t!("grid.copy_column_name").into_owned(),
            Some("Ctrl+Shift+C"),
            |g, _, c, _, cx| {
                if let Some(col) = g.rs.columns().get(c) {
                    cx.write_to_clipboard(ClipboardItem::new_string(col.name.clone()))
                }
            },
        ))
        .item(item(
            t!("grid.copy_column_names").into_owned(),
            None,
            |g, _, _, _, cx| {
                let names: Vec<String> = g.rs.columns().iter().map(|c| c.name.clone()).collect();
                cx.write_to_clipboard(ClipboardItem::new_string(names.join(", ")))
            },
        ))
        .separator()
        .item(item(
            t!("grid.view_value").into_owned(),
            None,
            |g, r, c, window, cx| open_viewer(g, r, c, window, cx),
        ));
    if !nav.is_empty() {
        menu = menu.separator();
        for n in nav {
            let me = me.clone();
            let sql = n.sql;
            menu = menu.item(crate::shell::menu::new(n.label).on_click(move |_, _, cx| {
                let _ = me.update(cx, |t, cx| t.delegate().up(GridUp::Open(sql.clone()), cx));
            }));
        }
    }
    if editable {
        menu = menu
            .separator()
            .item(item(
                t!("grid.edit_cell").into_owned(),
                Some("F2"),
                |g, r, c, window, cx| g.start_edit(r, c, window, cx),
            ))
            .item(item(
                t!("grid.set_null").into_owned(),
                None,
                |g, r, c, _, cx| {
                    g.stage(r, c, None);
                    cx.notify();
                },
            ))
            .item(item(
                t!("grid.add_row").into_owned(),
                None,
                |g, _, _, _, cx| {
                    let r = g.add_row();
                    cx.notify();
                    let _ = r;
                },
            ))
            .separator()
            .item({
                let me = me.clone();
                let label = if picked > 1 {
                    t!("grid.delete_rows", n = picked.to_string()).into_owned()
                } else {
                    t!("grid.delete_row").into_owned()
                };
                crate::shell::menu::row(label, None, Some("Del"), true, move |_, cx| {
                    let _ = me.update(cx, |t, cx| {
                        let g = t.delegate_mut();
                        if picked > 1 {
                            g.delete_selected();
                        } else {
                            g.toggle_delete(r);
                        }
                        cx.notify();
                    });
                })
            });
    }
    menu
}
