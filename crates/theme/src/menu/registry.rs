//! What lies over a window and goes when a key acts on the window: the menus and the popovers.

use std::rc::Rc;

use gpui_kit::*;

type Close = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

#[derive(Default)]
struct Menus(Vec<(AnyWindowHandle, AnyWeakEntity, Close)>);

impl Global for Menus {}

/// Has `close_all` close what `owner` holds open over the window; `close` answers false where it has to stay.
pub fn closes_with_the_menus<T: 'static>(
    owner: WeakEntity<T>,
    close: fn(&mut T, &mut Window, &mut Context<T>) -> bool,
    window: &Window,
    cx: &mut App,
) {
    let of = window.window_handle();
    let key = AnyWeakEntity::from(owner.clone());
    let close: Close = Rc::new(move |window, cx| {
        // What its owner has dropped is closed already.
        owner.update(cx, |owner, cx| close(owner, window, cx)).unwrap_or(true)
    });
    let menus = &mut cx.default_global::<Menus>().0;
    menus.retain(|(_, known, _)| known.is_upgradable() && known.entity_id() != key.entity_id());
    menus.push((of, key, close));
}

/// Closes every menu and popover of the window as Escape does, whoever owns it. False when one has to stay.
pub fn close_all(window: &mut Window, cx: &mut App) -> bool {
    let here = window.window_handle();
    let menus = cx.default_global::<Menus>().0.clone();
    let mut all = true;
    for (_, _, close) in menus.into_iter().filter(|(of, ..)| *of == here) {
        all &= close(window, cx);
    }
    all
}
