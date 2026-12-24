//! How an open item follows its file: a look at it for every change in its folder.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::Context;

use crate::watch::{Look, Watches};

/// Calls `look` on the view for every change in the folder of `path`, until the view is gone. The returned `Look`
/// asks for the same in another folder.
pub(crate) fn start<T: 'static>(
    watches: &Rc<Watches>,
    path: &Path,
    look: fn(&mut T, &mut Context<T>),
    cx: &mut Context<T>,
) -> Look {
    let view = cx.weak_entity();
    let look: Look = Rc::new(move |cx| {
        let _ = view.update(cx, look);
    });
    if let Some(folder) = path.parent() {
        watches.watch(cx.entity_id(), folder, look.clone(), cx);
    }
    look
}

/// The nearest folder of `path` that is there: a removed one is seen to come back from its parent. Blocking.
pub(crate) fn nearest_folder(path: &Path) -> Option<PathBuf> {
    path.ancestors().skip(1).find(|folder| folder.is_dir()).map(Path::to_path_buf)
}
