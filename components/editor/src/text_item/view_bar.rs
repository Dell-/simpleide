//! The bar over a text that can also be looked at another way: Markdown rendered in the tab, a page in a browser of the
//! system.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use editor::browsers::{self, Browser, Places};
use editor::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{TextView, TogglePreview};

const ICON: f32 = 16.;

/// Where a window looks for the system's browsers; none until its folder is open.
pub(crate) type BrowserPlaces = Rc<RefCell<Places>>;

/// The browsers a page's tab offers.
pub(super) struct Browsers {
    places: BrowserPlaces,
    /// Looked for once, at the tab's first draw as a page.
    search: Option<Task<()>>,
    found: Vec<Browser>,
}

impl Browsers {
    pub(super) fn new(places: BrowserPlaces) -> Self {
        Self { places, search: None, found: Vec::new() }
    }
}

impl TextView {
    pub(super) fn view_bar(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let bar = div().flex().flex_row().justify_end().px_2().py_1().gap_1();
        if self.is_markdown() {
            return Some(bar.child(self.preview_button(cx)));
        }
        if !browsers::is_page(&self.path) {
            return None;
        }
        self.look_for_browsers(cx);
        let found = &self.browsers.found;
        (!found.is_empty())
            .then(|| bar.children(found.iter().enumerate().map(|(index, browser)| browser_button(index, browser, cx))))
    }

    fn preview_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = if self.preview { "Source" } else { "Preview" };
        button("markdown-toggle")
            .px_2()
            .text_sm()
            .text_color(rgb(theme::FG))
            .child(label)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_preview(window, cx)))
            .test_support()
    }

    pub(super) fn preview_key(&mut self, _: &TogglePreview, window: &mut Window, cx: &mut Context<Self>) {
        // Neither shows the preview's button.
        if !self.is_markdown() || self.shown().is_some() {
            return cx.propagate();
        }
        self.toggle_preview(window, cx);
    }

    fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preview = !self.preview;
        self.focus.focus(window, cx);
        self.refocus = true;
        cx.notify();
    }

    fn look_for_browsers(&mut self, cx: &mut Context<Self>) {
        if self.browsers.search.is_some() {
            return;
        }
        let places = self.browsers.places.borrow().clone();
        let search = cx.background_spawn(async move { browsers::installed(&places) });
        self.browsers.search = Some(cx.spawn(async move |this, cx| {
            let found = search.await;
            let _ = this.update(cx, |this, cx| {
                this.browsers.found = found;
                cx.notify();
            });
        }));
    }

    fn open_in_browser(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(browser) = self.browsers.found.get(index).cloned() else { return };
        let (path, notices): (PathBuf, _) = (self.path.clone(), self.ports.notices.clone());
        cx.spawn(async move |_, cx| {
            let (file, name) = (path.display().to_string(), browser.name.clone());
            if let Err(why) = cx.background_spawn(async move { browser.open(&path) }).await {
                let toast = text::cannot_open_in(&file, &name, &why.to_string());
                cx.update(|cx| notices.post(crate::error_notice(toast), cx));
            }
        })
        .detach();
    }
}

fn button(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).rounded_sm().cursor_pointer().hover(|style| style.bg(rgb(theme::LIST_HOVER)))
}

fn browser_button(index: usize, browser: &Browser, cx: &mut Context<TextView>) -> impl IntoElement + use<> {
    let tooltip = text::open_in(&browser.name);
    let globe = || Icon::new(IconName::Globe).size(px(ICON)).text_color(rgb(theme::FG)).into_any_element();
    button(("open-in-browser", index))
        .p_1()
        .map(|this| match &browser.icon {
            Some(file) => this.child(img(file.clone()).size(px(ICON)).with_fallback(globe)),
            None => this.child(globe()),
        })
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .on_click(cx.listener(move |this, _, _, cx| this.open_in_browser(index, cx)))
        .test_support()
}
