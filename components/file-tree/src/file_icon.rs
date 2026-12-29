//! The icon of a file's row: a contribution of `FileIcon`, else the one of a known file type, else a plain sheet.

use std::sync::{Arc, LazyLock};

use contract::{Lucide, Ports};
use editor::highlight::{self, Candidate, FileTypes};
use file_tree::{EntryKind, FILE_TYPES, Row, file_type};
use file_tree_points::FileIcon;
use gpui_kit::component::Icon;
use gpui_kit::*;

/// Made once: a picture's id is the hash of its bytes, and a row asks at every draw.
static PICTURES: LazyLock<Vec<Arc<Image>>> = LazyLock::new(|| {
    let picture = |svg: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()));
    FILE_TYPES.iter().map(|known| picture(known.svg)).collect()
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Contributed(Lucide),
    /// The place in `FILE_TYPES`.
    Known(usize),
}

/// A contribution is picked by the rule the Editor picks a highlighter by.
pub(crate) fn choose(row: &Row, ports: &Ports) -> Option<Choice> {
    if !matches!(row.kind, EntryKind::File | EntryKind::LinkToFile) {
        return None;
    }
    let contributed = ports.contributions.of::<FileIcon>();
    let candidates: Vec<Candidate> = contributed
        .iter()
        .map(|c| FileTypes { names: c.names, extensions: c.extensions })
        .map(|files| Candidate { files, contributed: true })
        .collect();
    let picked = highlight::pick(&row.name, &candidates).map(|index| Choice::Contributed(contributed[index].icon));
    picked.or_else(|| file_type(&row.name).map(Choice::Known))
}

/// For a file of no known type and a broken link.
pub(crate) fn plain(index: usize, size: f32) -> Div {
    let icon = Icon::new(Lucide::File).w(px(size)).h(px(size));
    div().child(div().id(("plain-file-icon", index)).test_support().child(icon))
}

pub(crate) fn element(index: usize, choice: Choice, size: f32) -> Div {
    let icon = match choice {
        // The kit's icon inherits the row's text colour, so none is set here.
        Choice::Contributed(icon) => Icon::new(icon).w(px(size)).h(px(size)).into_any_element(),
        Choice::Known(place) => img(PICTURES[place].clone()).w(px(size)).h(px(size)).into_any_element(),
    };
    div().child(div().id(("file-icon", index)).test_support().child(icon))
}
