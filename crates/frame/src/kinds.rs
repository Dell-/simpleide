//! The kinds of work items the started components contribute, in the order of the kind strip. The
//! frame knows a kind by its place in this list (`layout` keeps it as an opaque `KindId`) and by what `ItemKind` says.

use std::path::Path;
use std::rc::Rc;

use contract::points::{Home, ItemKind, NewItem, RestoreFn, RestoreItem};
use contract::{ItemEnded, Notice, PanelAction, Ports, WindowParts, WorkItem};
use gpui_kit::App;
use gpui_kit::assets::IconName;
use layout::KindId;
use layout::geometry::Size;

#[derive(Clone, Copy)]
pub struct Kind {
    pub id: KindId,
    /// The kind's own id, in element ids ("kind-terminal").
    pub key: &'static str,
    pub name: &'static str,
    pub icon: IconName,
    /// The least size of a panel of the kind in logical pixels.
    pub min: Size,
    pub opens_with_folder: bool,
    pub panel_actions: &'static [PanelAction],
    /// Where the kind's first panel opens.
    pub home: layout::Home,
    /// What the kind's icon makes: an item, or none for a kind whose icon only hints.
    new_item: NewItem,
    restore: Option<RestoreFn>,
}

impl Kind {
    /// The kind's icon only shows a hint and makes no item.
    pub fn is_hint(&self) -> bool {
        matches!(self.new_item, NewItem::Hint { .. })
    }

    /// The hint's phrase, by whether a side view is registered; `None` for a kind whose icon makes an item.
    pub fn hint(&self, with_side_view: bool) -> Option<&'static str> {
        match self.new_item {
            NewItem::Hint { with_side_view: with, without } => Some(if with_side_view { with } else { without }),
            NewItem::Open(_) => None,
        }
    }

    /// A new item, or that of the `kept` tab for a kind with `restore`; `None` for a kind whose `new_item` is a hint.
    pub fn open(
        &self,
        folder: &Path,
        kept: Option<&RestoreItem>,
        parts: &WindowParts,
        ports: Ports,
        ended: ItemEnded,
        cx: &mut App,
    ) -> Option<Result<Box<dyn WorkItem>, Notice>> {
        if let (Some(restore), Some(kept)) = (self.restore, kept) {
            return Some(restore(kept, folder, parts, ports, ended, cx));
        }
        match self.new_item {
            NewItem::Open(open) => Some(open(folder, parts, ports, ended, cx)),
            NewItem::Hint { .. } => None,
        }
    }
}

/// `layout` has no `Beside` yet: such a kind opens below until it has.
fn layout_home(home: Home) -> layout::Home {
    match home {
        Home::Above => layout::Home::Above,
        Home::Below | Home::Beside => layout::Home::Below,
    }
}

/// Every kind of the window, shared by its work area and strip.
#[derive(Clone)]
pub struct Kinds(Rc<[Kind]>);

impl Kinds {
    pub fn new(contributions: &[ItemKind]) -> Self {
        let kinds = contributions.iter().enumerate().map(|(at, kind)| Kind {
            id: KindId(at as u32),
            key: kind.id,
            name: kind.name,
            icon: kind.icon,
            min: Size { w: kind.least.w, h: kind.least.h },
            opens_with_folder: kind.opens_with_folder,
            panel_actions: kind.panel_actions,
            home: layout_home(kind.home),
            new_item: kind.new_item,
            restore: kind.restore,
        });
        Self(kinds.collect())
    }

    pub fn all(&self) -> &[Kind] {
        &self.0
    }

    /// The kind a contribution names by its own id.
    pub fn by_key(&self, key: &str) -> Option<&Kind> {
        self.0.iter().find(|kind| kind.key == key)
    }

    pub fn get(&self, id: KindId) -> &Kind {
        &self.0[id.0 as usize]
    }

    /// A kind's least panel size, for `layout::geometry`.
    pub fn min_size(&self, id: KindId) -> Size {
        self.get(id).min
    }
}
