//! The page drawn: the two switches, then the list with Add….

use contract::settings::SettingsLevel;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::{FocusableExt as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, Selectable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Page;
use super::list::{Group, Kind, ListRow, Toggle};

pub(super) const NOT_FOUND: &str = "No setting matches the search.";
pub(super) const NOTHING_HIDDEN: &str = "Nothing is hidden.";
/// Under it a row's note stands below its text, as the keys do on Keyboard Shortcuts.
const NARROW: Pixels = px(800.);

pub(super) fn muted(text: impl IntoElement) -> Div {
    div().text_color(rgb(theme::FG_MUTED)).child(text)
}

/// With our focus outline instead of the kit's ring.
fn outlined(focus: &FocusHandle, button: Button, window: &Window, cx: &App) -> Div {
    div().relative().flex_none().child(button.focus_ring(false).track_focus(focus)).when(
        theme::focus_visible(focus, window, cx),
        |place| place.child(theme::focus_outline_at("tree-page-focus", theme::OUTLINE_OUTSIDE)),
    )
}

/// Beside what the project has of its own.
fn changed_bar() -> Div {
    div().absolute().left(px(-10.)).top(px(4.)).bottom(px(4.)).w(px(3.)).bg(rgb(theme::ACCENT))
}

fn heading(text: impl IntoElement) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(theme::FG_STRONG)).child(text)
}

fn on_off(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

impl Page {
    pub(super) fn controls(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let focus = self.stop("tree-list-reset", cx);
        let off = self.reset_to(cx).is_none();
        let button = Button::new("tree-list-reset")
            .label(self.reset_label())
            .h(px(28.))
            .on_click(cx.listener(|page, _, window, cx| page.ask_reset(window, cx)));
        let reason = if self.is_project() { "The project changes nothing." } else { "Nothing is changed." };
        let button = if off { button.disabled(true).tooltip(reason) } else { button };
        outlined(&focus, button, window, cx)
    }

    fn draw_toggle(&mut self, toggle: Toggle, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let hidden = self.hidden.read(cx);
        let own = (toggle.of)(hidden.list(self.level));
        let global = (toggle.of)(hidden.list(SettingsLevel::Global)).unwrap_or(false);
        let covers = self.is_project() && own.is_some();
        let below = covers.then(|| format!("Global: {}", on_off(global)));
        let (id, name) = (toggle.id, toggle.name);
        let text = v_flex().flex_1().min_w_0().child(name).child(muted(toggle.says)).children(below.clone().map(muted));
        let arrow = covers.then(|| {
            let words = format!("Reset to Global: {}", on_off(global));
            self.icon_button(format!("{id}-reset"), Lucide::Undo2, words, window, cx, move |page, _, cx| {
                page.turn(id, None, cx);
            })
        });
        let switch = Switch::new(id)
            .checked(own.unwrap_or(global))
            .accessibility_label(name)
            .on_change(cx.listener(move |page, on: &bool, _, cx| page.turn(id, Some(*on), cx)));
        h_flex()
            .relative()
            .items_start()
            .gap(px(12.))
            .py(px(8.))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .children(covers.then(changed_bar))
            .child(text)
            .children(arrow)
            .child(switch)
            .into_any_element()
    }

    fn icon_button(
        &mut self,
        id: String,
        icon: Lucide,
        words: String,
        window: &Window,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        let id = SharedString::from(id);
        let focus = self.stop(id.clone(), cx);
        let button = Button::new(id)
            .ghost()
            .icon(Icon::new(icon).size(px(14.)).text_color(rgb(theme::FG_MUTED)))
            .accessibility_label(words.clone())
            .tooltip(words)
            .w(px(28.))
            .h(px(28.))
            .on_click(cx.listener(move |page, _, window, cx| act(page, window, cx)));
        outlined(&focus, button, window, cx)
    }

    fn draw_row(
        &mut self,
        row: ListRow,
        next: Option<SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = row.text();
        let id = row_button(&row);
        let removed = row.kind == Kind::Removed;
        let (icon, words) = match row.kind {
            Kind::Removed => (Lucide::Undo2, format!("Put Back {text}")),
            Kind::Own | Kind::FromGlobal => (Lucide::X, format!("Remove {text}")),
        };
        let eye = if row.is_open() { Lucide::Eye } else { Lucide::EyeOff };
        let marked = self.is_project() && row.kind != Kind::FromGlobal;
        let note = row.note.clone().map(|note| muted(note).min_w_0());
        let name = div().min_w_0().child(text.clone()).when(removed, |name| name.line_through());
        let narrow = window.viewport_size().width < NARROW;
        let words_of_row = if narrow {
            v_flex().py(px(5.)).child(name).children(note)
        } else {
            h_flex().gap(px(12.)).child(name).children(note)
        };
        let act = {
            let row = row.clone();
            move |page: &mut Self, window: &mut Window, cx: &mut Context<Self>| page.act_on(&row, next.clone(), window, cx)
        };
        let button = self.icon_button(id.to_string(), icon, words, window, cx, act);
        h_flex()
            .id(SharedString::from(format!("tree-list-row-{text}")))
            .test_support()
            .relative()
            .min_h(px(31.))
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .hover(|row| row.bg(rgb(theme::LIST_HOVER)))
            .children(marked.then(changed_bar))
            .child(Icon::new(eye).size(px(14.)).flex_none().text_color(rgb(theme::FG_MUTED)))
            .child(words_of_row.flex_1().min_w_0())
            .child(button)
            .into_any_element()
    }

    fn draw_add(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let read = self.read_added(cx);
        let project = if self.project.is_empty() { "the project" } else { &*self.project }.to_owned();
        let Some(adding) = &self.adding else { return div().into_any_element() };
        let (input, shown) = (adding.input.clone(), adding.shown);
        let under = match (&adding.refused, read) {
            (Some(why), _) => div().text_color(rgb(theme::ERROR)).child(why.clone()),
            (None, Ok(rule)) => muted(rule.meaning(&project)),
            (None, Err(_)) => muted("target, /docs/old or *.log"),
        };
        let choice = |id: &'static str, label: &'static str, says_shown: bool| {
            let is_chosen = shown == says_shown;
            Button::new(id)
                .label(label)
                .h(px(28.))
                .selected(is_chosen)
                .when(is_chosen, |button| button.bg(rgb(theme::LIST_ACTIVE)).border_color(rgb(theme::ACCENT)))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if let Some(adding) = &mut page.adding {
                        (adding.shown, adding.refused) = (says_shown, None);
                    }
                    cx.notify();
                }))
        };
        let (hidden, always) = (choice("tree-add-hidden", "Hidden", false), choice("tree-add-shown", "Always shown", true));
        let save = Button::new("tree-add-save")
            .primary()
            .label("Save")
            .h(px(28.))
            .on_click(cx.listener(|page, _, window, cx| page.save_added(window, cx)));
        let cancel = Button::new("tree-add-cancel").label("Cancel").h(px(28.)).on_click(cx.listener(|page, _, window, cx| {
            page.close_open(cx);
            let add = page.stop("tree-list-add", cx);
            window.focus(&add, cx);
        }));
        let stops = [
            ("tree-add-hidden", hidden),
            ("tree-add-shown", always),
            ("tree-add-save", save),
            ("tree-add-cancel", cancel),
        ];
        let [hidden, always, save, cancel] = stops.map(|(id, button)| {
            let focus = self.stop(id, cx);
            outlined(&focus, button, window, cx)
        });
        v_flex()
            .id("tree-add")
            .test_support()
            .gap(px(6.))
            .my(px(6.))
            .p(px(10.))
            .bg(rgb(theme::BG_CHROME))
            .border_1()
            .border_color(rgb(theme::WIDGET_BORDER))
            .rounded(px(5.))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(div().flex_1().min_w(px(180.)).child(Input::new(&input).h(px(28.))))
                    .child(hidden)
                    .child(always),
            )
            .child(under)
            .child(h_flex().gap(px(6.)).child(save).child(cancel))
            .into_any_element()
    }

    fn draw_list(&mut self, groups: Vec<Group>, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut drawn = Vec::new();
        let searches = !self.typed.is_empty();
        let ids: Vec<_> = groups.iter().flat_map(|group| &group.rows).map(row_button).collect();
        let is_empty = ids.is_empty();
        let mut at = 0;
        for (number, group) in groups.into_iter().enumerate() {
            let add = (number == 0 && !searches).then(|| {
                let focus = self.stop("tree-list-add", cx);
                let button = Button::new("tree-list-add")
                    .label("Add…")
                    .h(px(28.))
                    .on_click(cx.listener(|page, _, window, cx| page.open_add(window, cx)));
                outlined(&focus, button, window, cx)
            });
            let head = h_flex().min_h(px(28.)).mt(px(16.)).mb(px(6.)).justify_between();
            drawn.push(head.child(heading(group.title)).children(add).into_any_element());
            if number == 0 && self.adding.is_some() {
                drawn.push(self.draw_add(window, cx));
            }
            if number == 0 && self.is_project() && group.rows.is_empty() {
                drawn.push(muted("The project adds nothing.").into_any_element());
            }
            for row in group.rows {
                // The one that takes the place of a row that goes, else the one before.
                let next = ids.get(at + 1).or_else(|| at.checked_sub(1).and_then(|before| ids.get(before))).cloned();
                drawn.push(self.draw_row(row, next, window, cx));
                at += 1;
            }
        }
        if is_empty && !searches {
            drawn.push(muted(NOTHING_HIDDEN).id("tree-list-empty").test_support().py(px(6.)).into_any_element());
        }
        drawn
    }
}

/// The id of the row's one button. A row of the project and a global one can say the same.
fn row_button(row: &ListRow) -> SharedString {
    let place = if row.kind == Kind::Own { "own" } else { "global" };
    format!("tree-list-{place}-{}", row.text()).into()
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut children: Vec<AnyElement> = Vec::new();
        for toggle in self.toggles() {
            children.push(self.draw_toggle(toggle, window, cx));
        }
        let groups = self.list_groups(cx);
        children.extend(self.draw_list(groups, window, cx));
        if children.is_empty() {
            children.push(muted(NOT_FOUND).pt(px(60.)).flex().justify_center().into_any_element());
        }
        let pad = px(if window.viewport_size().width < NARROW { 14. } else { 20. });
        let rows = div()
            .id("tree-page")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(pad)
            .pb(px(16.))
            .children(children);
        let slider = Scrollbar::vertical(&self.scroll)
            .mode(ScrollbarMode::Always)
            .viewport_from_layout()
            .styles(theme::slider_styles);
        div()
            .relative()
            .size_full()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(rgb(theme::FG))
            .child(rows)
            .child(div().absolute().top_0().bottom_0().right_0().w(px(theme::SLIDER_WIDTH)).child(slider))
    }
}
