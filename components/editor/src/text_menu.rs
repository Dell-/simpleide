//! The entries every text of the Editor has in its menu. They are written out here: the kit's own menu holds entries
//! nobody asked for (Go to Definition, Show Code Actions), and an update of the kit may bring more.

use gpui_kit::App;
use gpui_kit::Entity;
use gpui_kit::component::input::{Copy, Cut, EditorState, Paste, SelectAll};
use gpui_kit::component::native_menu::NativeMenu;

pub(crate) fn clipboard(menu: NativeMenu, state: &Entity<EditorState>, cx: &App) -> NativeMenu {
    let can = state.read(cx).context_menu_capabilities();
    let editable = !can.is_disabled() && !can.is_readonly();
    menu.menu_with_disabled("Cut", !(editable && can.is_copyable()), Box::new(Cut))
        .menu_with_disabled("Copy", !can.is_copyable(), Box::new(Copy))
        .menu_with_disabled("Paste", !editable, Box::new(Paste))
        .separator()
        .menu("Select All", Box::new(SelectAll))
}
