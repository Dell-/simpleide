//! The row that is open: the field, Browse, the check and save, Reset to Default, and Undo of the last change.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, OutdentInline};
use gpui_kit::component::{Disableable as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use terminal::lookup::{Fault, is_typable};
use workbench::display_path;

use super::{Page, drawn_path, places, programs, view, words};
use crate::agents::{Done, GiveError, KNOWN, Known, Row, Undo};
use crate::page_look::outlined;

pub(super) struct Open {
    id: &'static str,
    input: Entity<InputState>,
    placeholder: SharedString,
    /// Why the last Save was refused.
    error: Option<SharedString>,
    /// Of the field's text; no two rows ever have the same one, so an answer finds only the text it was asked for.
    version: u64,
    /// The user has changed the field, by hand or with Browse.
    touched: bool,
    /// Tab goes round inside it.
    focus: FocusHandle,
    browse_focus: FocusHandle,
    save_focus: FocusHandle,
    cancel_focus: FocusHandle,
    reset_focus: FocusHandle,
    _events: Subscription,
}

impl Open {
    pub(super) fn id(&self) -> &'static str {
        self.id
    }
}

/// What the bottom line says after a change of this page.
pub(super) struct Said {
    pub(super) text: SharedString,
    /// It says why something was not done.
    pub(super) failed: bool,
    pub(super) undo: Option<Undo>,
}

pub(super) fn known(id: &str) -> &'static Known {
    KNOWN.iter().find(|known| known.id == id).expect("an agent of the table")
}

fn button(
    id: &'static str,
    off: Option<&'static str>,
    focus: &FocusHandle,
    button: Button,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    outlined(focus, button.h(px(28.)).disabled(off.is_some()), window, cx)
        .id(id)
        .when_some(off, |place, why| place.tooltip(view::whole_text("agents-off", why.into())))
}

fn warned(id: &'static str, why: SharedString) -> Div {
    let sign = Icon::new(Lucide::TriangleAlert).size(px(14.)).text_color(rgb(theme::WARNING));
    let said = div().id(id).role(Role::Label).aria_label(why.clone()).child(why).test_support();
    div().flex().gap(px(4.)).child(div().flex_none().pt(px(2.)).child(sign)).child(said.min_w_0())
}

impl Page {
    pub(super) fn row<'a>(&self, id: &str, cx: &'a App) -> &'a Row {
        let at = KNOWN.iter().position(|known| known.id == id).expect("an agent of the table");
        &self.agents.read(cx).rows()[at]
    }

    fn given<'a>(&self, id: &str, cx: &'a App) -> Option<&'a str> {
        match self.row(id, cx) {
            Row::Given { text, .. } | Row::GivenUnusable { text, .. } => Some(text),
            Row::NotFound | Row::Found(_) => None,
        }
    }

    fn is_unchanged(&self, open: &Open, cx: &App) -> bool {
        // An untouched field may differ from the file: it cannot show every path, and another window may give one.
        !open.touched || open.input.read(cx).value().as_ref() == self.given(open.id, cx).unwrap_or_default()
    }

    pub(super) fn open(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // The field would drop or hide such a character, and show another path than the file has.
        let text = self.given(id, cx).filter(|text| is_typable(text)).unwrap_or_default().to_owned();
        let input = cx.new(|cx| InputState::new(window, cx));
        // Unlike a default value, this leaves the caret at the end.
        input.update(cx, |input, cx| input.set_value(text, window, cx));
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.save(window, cx),
            InputEvent::Change => this.text_changed(cx),
            _ => {}
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let stop = || cx.focus_handle().tab_stop(true);
        self.at = id;
        self.versions += 1;
        self.open = Some(Open {
            id,
            input,
            placeholder: SharedString::default(),
            error: None,
            version: self.versions,
            touched: false,
            focus: cx.focus_handle(),
            browse_focus: stop(),
            save_focus: stop(),
            cancel_focus: stop(),
            reset_focus: stop(),
            _events: events,
        });
        self.reveal_row(cx);
        cx.notify();
    }

    fn text_changed(&mut self, cx: &mut Context<Self>) {
        self.versions += 1;
        if let Some(open) = &mut self.open {
            (open.version, open.touched, open.error) = (self.versions, true, None);
        }
        cx.notify();
    }

    /// Closes the open row unchanged; false: none was open.
    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was = self.open.take().is_some();
        if was {
            window.focus(&self.rows_focus, cx);
            cx.notify();
        }
        was
    }

    fn placeholder(&self, id: &str, cx: &App) -> String {
        let found = match self.row(id, cx) {
            Row::NotFound => None,
            Row::Found(found) => Some(found),
            Row::Given { default, .. } | Row::GivenUnusable { default, .. } => default.as_ref(),
        };
        let home = self.agents.read(cx).home();
        let found = found.map(|found| display_path(&found.file, home.as_deref()));
        words::placeholder(found.as_deref(), &programs(known(id)))
    }

    /// A look that ends while the row is open may find another default.
    pub(super) fn show_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.open.as_ref().map(|open| open.id) else { return };
        let placeholder = SharedString::from(self.placeholder(id, cx));
        if let Some(open) = self.open.as_mut().filter(|open| open.placeholder != placeholder) {
            open.placeholder = placeholder.clone();
            open.input.update(cx, |input, cx| input.set_placeholder(placeholder, window, cx));
        }
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.open.as_ref().map(|open| open.id) else { return };
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let answered = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = answered.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.chosen(id, &path, window, cx));
        })
        .detach();
    }

    fn chosen(&mut self, id: &str, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|open| open.id == id) else { return };
        let Some(text) = path.to_str().filter(|text| is_typable(text)).map(str::to_owned) else {
            open.error = Some(words::fault(&Fault::Unseen, &[]).into());
            self.reveal_row(cx);
            cx.notify();
            return;
        };
        open.input.update(cx, |input, cx| input.set_value(text, window, cx));
        window.focus(&open.save_focus, cx);
        self.text_changed(cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        if self.is_unchanged(open, cx) {
            return;
        }
        let (id, typed) = (open.id, open.input.read(cx).value().to_string());
        self.change(id, (!typed.is_empty()).then_some(typed), window, cx);
    }

    pub(super) fn reset_at_once(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.at = id;
        window.focus(&self.rows_focus, cx);
        self.change(id, None, window, cx);
    }

    /// `None` goes back to the default.
    fn change(&mut self, id: &'static str, text: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let version = self.open.as_ref().filter(|open| open.id == id).map(|open| open.version);
        let given = text.is_some();
        let saved = self.agents.update(cx, |agents, cx| agents.give(id, text, cx));
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            let _ = this.update_in(cx, |this, window, cx| this.saved(id, version, given, saved, window, cx));
        })
        .detach();
    }

    /// `version` is the open row's when the change was made; the user may have typed, closed or opened since.
    fn saved(
        &mut self,
        id: &'static str,
        version: Option<u64>,
        given: bool,
        saved: Result<Done, GiveError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row_now = self.open.as_ref().filter(|open| open.id == id).map(|open| open.version);
        let is_as_asked = row_now.is_some() && row_now == version;
        match saved {
            Ok(done) => {
                if let Done::Changed(undo) = done {
                    let home = self.agents.read(cx).home();
                    let path = drawn_path(self.row(id, cx), home.as_deref());
                    let text = words::changed(known(id).name, path.as_deref(), given).into();
                    self.said = Some(Said { text, failed: false, undo: Some(undo) });
                }
                if let Some(open) = self.open.take_if(|_| is_as_asked) {
                    // The user may have gone on to the search meanwhile.
                    if open.focus.contains_focused(window, cx) {
                        window.focus(&self.rows_focus, cx);
                    }
                }
            }
            Err(error) => {
                let why = match error {
                    // About a text that is no longer in the field.
                    GiveError::Fault(_) if row_now.is_some() && !is_as_asked => return,
                    GiveError::Fault(fault) => {
                        let why = words::typed_fault(&fault, &programs(known(id)));
                        // In the bottom line no row says whose it is.
                        if row_now.is_none() { words::refused(known(id).name, &why) } else { why }
                    }
                    GiveError::CannotSave { path, reason } => self.cannot_save(&path, &reason, cx),
                };
                match self.open.as_mut().filter(|_| is_as_asked) {
                    Some(open) => {
                        open.error = Some(why.into());
                        self.reveal_row(cx);
                    }
                    None => self.fail(why, None),
                }
            }
        }
        cx.notify();
    }

    /// A write that failed changed nothing, so what could be undone before still can.
    fn fail(&mut self, why: String, undo: Option<Undo>) {
        let undo = undo.or_else(|| self.said.take().and_then(|said| said.undo));
        self.said = Some(Said { text: why.into(), failed: true, undo });
    }

    fn cannot_save(&self, path: &std::path::Path, reason: &str, cx: &App) -> String {
        let home = self.agents.read(cx).home();
        words::cannot_save(&display_path(path, home.as_deref()), reason)
    }

    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(undo) = self.said.take().and_then(|said| said.undo) else { return };
        let id = undo.id;
        self.at = id;
        // Undo goes with its message.
        window.focus(&self.rows_focus, cx);
        let again = undo.clone();
        let undone = self.agents.update(cx, |agents, cx| agents.undo(undo, cx));
        cx.spawn(async move |this, cx| {
            let undone = undone.await;
            let _ = this.update(cx, |this, cx| {
                // Whatever has been said since the Undo was taken is of a newer act, and stays.
                match undone {
                    Ok(_) if this.said.is_some() => {}
                    Ok(Done::Changed(_) | Done::Same) => {
                        this.said = Some(Said { text: words::UNDONE.into(), failed: false, undo: None });
                    }
                    Ok(Done::ChangedSince) => {
                        let text = words::changed_since(known(id).name).into();
                        this.said = Some(Said { text, failed: true, undo: None });
                    }
                    Err(GiveError::CannotSave { path, reason }) => {
                        match &mut this.said {
                            // A newer act that brought no Undo leaves this one.
                            Some(said) => _ = said.undo.get_or_insert(again),
                            None => {
                                let why = this.cannot_save(&path, &reason, cx);
                                this.fail(why, Some(again));
                            }
                        }
                    }
                    Err(GiveError::Fault(_)) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Shift+Tab in the field. The kit's focus trap stays on the field there, so the last button is named here.
    fn back_from_field(&mut self, _: &OutdentInline, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let last = if self.given(open.id, cx).is_some() { &open.reset_focus } else { &open.cancel_focus };
        theme::note_input(true, window, cx);
        window.focus(last, cx);
        cx.notify();
    }

    /// What stands in the place of the two lines of the row `id` while it is the open one.
    pub(super) fn draw_open(&self, id: &str, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.open.as_ref().filter(|open| open.id == id)?;
        let field = div()
            .id("agents-field")
            .role(Role::Group)
            .aria_label(open.placeholder.clone())
            .flex_1()
            .min_w_0()
            // `Input::h` is for a field of several lines only.
            .child(Styled::h(Input::new(&open.input), px(28.)).font(theme::mono_font(window)).text_size(px(12.)))
            .on_action(cx.listener(Self::back_from_field))
            .test_support();
        let browse = Button::new("agents-browse")
            .label(words::BROWSE)
            .on_click(cx.listener(|page, _, window, cx| page.browse(window, cx)));
        let chosen = div().flex().gap(px(6.)).child(field).child(button(
            "agents-browse-place",
            None,
            &open.browse_focus,
            browse,
            window,
            cx,
        ));
        // Read from the row at each draw, so it goes when the file is back.
        let unusable = match self.row(open.id, cx) {
            Row::GivenUnusable { fault, .. } if !open.touched => Some(words::fault(fault, &programs(known(open.id)))),
            _ => None,
        };
        let error = open.error.clone().map(|why| warned("agents-error", why));
        let error = error.or_else(|| unusable.map(|why| warned("agents-fault", why.into())));
        let save_off = self.is_unchanged(open, cx).then_some(words::SAVE_OFF);
        let save = Button::new("agents-save")
            .primary()
            .label(words::SAVE)
            .on_click(cx.listener(|page, _, window, cx| page.save(window, cx)));
        let cancel = Button::new("agents-cancel").label(words::CANCEL).on_click(cx.listener(|page, _, window, cx| {
            page.close(window, cx);
        }));
        let reset_off = self.given(open.id, cx).is_none().then_some(words::RESET_OFF);
        let id = open.id;
        let reset = Button::new("agents-reset-default")
            .link()
            .label(words::RESET)
            .on_click(cx.listener(move |page, _, window, cx| page.change(id, None, window, cx)));
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .child(button("agents-save-place", save_off, &open.save_focus, save, window, cx))
            .child(button("agents-cancel-place", None, &open.cancel_focus, cancel, window, cx))
            .child(button("agents-reset-place", reset_off, &open.reset_focus, reset, window, cx).ml_auto());
        let places = places::draw(known(id), self.row(id, cx), self.agents.read(cx), window);
        let parts = div().flex().flex_col().w_full().gap(px(6.));
        Some(
            parts
                .child(chosen)
                .children(error)
                .child(buttons)
                .child(places)
                .focus_trap(SharedString::from(format!("agents-open-{id}")), &open.focus)
                .into_any_element(),
        )
    }
}
