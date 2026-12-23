//! The system's dialogs for opening and saving files.
//!
//! On Linux the desktop provides them (XDG desktop portal) and may have none; a toast then says
//! why nothing opened.
use gpui_kit::{App, PathPromptOptions, Task};
use rust_i18n::t;
use std::path::{Path, PathBuf};

/// Asks for existing files or folders. `None`: cancelled, or there is no dialog.
pub(crate) fn open(options: PathPromptOptions, cx: &mut App) -> Task<Option<Vec<PathBuf>>> {
    let answer = cx.prompt_for_paths(options);
    chosen(answer, cx)
}

/// Asks where to save a file, starting with `name` in `dir`. `None` as for [`open`].
pub(crate) fn save(dir: &Path, name: &str, cx: &mut App) -> Task<Option<PathBuf>> {
    let answer = cx.prompt_for_new_path(dir, Some(name));
    chosen(answer, cx)
}

fn chosen<T: 'static, E>(
    answer: impl Future<Output = Result<anyhow::Result<Option<T>>, E>> + 'static,
    cx: &mut App,
) -> Task<Option<T>> {
    cx.spawn(async move |cx| match answer.await {
        Ok(Ok(chosen)) => chosen,
        Ok(Err(e)) => {
            let msg = t!("file.no_dialog", msg = format!("{e:#}")).into_owned();
            cx.update(|cx| crate::shell::toast::show(msg, cx));
            None
        }
        Err(_) => None,
    })
}
