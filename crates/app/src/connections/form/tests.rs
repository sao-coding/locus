//! What the form saves for the chosen icon.
use crate::shell::ui_tests::{frame, in_window, locus, sqlite};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use locus_core::connection::store::Env;

/// A chosen icon survives editing and saving, and clearing it brings the logo back.
#[gpui_kit::test]
fn saving_keeps_the_chosen_icon_until_it_is_cleared(cx: &mut TestAppContext) {
    let (h, l) = locus(
        cx,
        1300.,
        vec![sqlite("d1", "demo", Env::Dev)],
        &["d1"],
        Some("d1"),
    );
    let save = |cx: &mut TestAppContext, pick: Option<Option<&str>>| {
        in_window(cx, h, |window, cx| {
            l.update(cx, |l, cx| {
                let c = l.conns[0].clone();
                l.open_form(Some(c), window, cx);
                let form = l.form.clone().expect("form open");
                form.update(cx, |f, cx| {
                    if let Some(icon) = pick {
                        f.icon = icon.map(str::to_string);
                    }
                    f.save(cx);
                });
            });
        });
        frame(cx, h);
        let icon = cx.update(|cx| l.read(cx).conns[0].icon.clone());
        let drawn = in_window(cx, h, |w, _| !w.find_all("own-icon").is_empty());
        assert_eq!(drawn, icon.is_some(), "the badges follow the saved choice");
        icon
    };
    assert_eq!(save(cx, Some(Some("star"))).as_deref(), Some("star"));
    // Editing something else keeps it.
    assert_eq!(save(cx, None).as_deref(), Some("star"));
    assert_eq!(save(cx, Some(None)), None);
}
