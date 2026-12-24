//! The find bar of both text views: its fields, toggles and buttons, what was asked, and the status it is
//! given. It reads no text and no match.
//!
//! Its element ids, which the behaviour tests use: `find-bar`, `find-case`, `find-word`, `find-expression`,
//! `find-replace-toggle`, `find-previous`, `find-next`, `find-status`, `find-close`, `find-replace-one`,
//! `find-replace-all`.

use editor::find::Query;
use editor::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    Enter, Escape, IndentInline, Input, InputEvent, InputState, OutdentInline, Replace, Search,
};
use gpui_kit::component::label::Label;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, ElementExt as _, Selectable as _, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// A selection up to this many bytes goes into the query field.
const SELECTION_TAKEN: usize = 4096;
/// The characters of a count that the narrowest panel (220 px) shows whole.
const WHOLE_COUNT: usize = 9;
/// Left free after a match that was scrolled to sideways.
pub(crate) const BESIDE: Pixels = px(24.);

/// The selection of `len` bytes, when it goes into the query field: a short one within one line. `text` is not asked
/// for a longer one.
pub(crate) fn for_field<T: AsRef<str>>(len: usize, text: impl FnOnce() -> T) -> Option<T> {
    (len <= SELECTION_TAKEN).then(text).filter(|text| !text.as_ref().contains('\n'))
}

/// What a view tells the bar to show in the count's place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindStatus {
    /// The query is empty, or a new one (or a new toggle) is being searched.
    Blank,
    /// What a search knows of the matches.
    Count {
        /// The current match; `None` while none is named.
        current: Option<Current>,
        total: u64,
        /// The search has not come to the end of the text: `total` is what it has found so far.
        more: bool,
        /// A match was cut (`Search::cut`).
        cut: bool,
        /// The expression names a line end.
        line_end: bool,
    },
    /// The expression does not compile; the reason is one line.
    Invalid(String),
    TooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Current {
    /// Its number among the matches, from 1.
    Numbered(u64),
    /// Named before its number is known.
    Unnumbered,
}

/// The status as the bar shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusWords {
    /// The count, or the message in its place; empty when nothing stands there.
    pub text: String,
    /// `text` is in fg.muted.
    pub muted: bool,
    /// What follows the count, in fg.muted.
    pub note: Option<&'static str>,
    pub tooltip: Option<String>,
}

pub fn status_words(status: &FindStatus) -> StatusWords {
    let message = |message: &str, tooltip| StatusWords { text: message.into(), muted: true, note: None, tooltip };
    match status {
        FindStatus::Blank => StatusWords::default(),
        &FindStatus::Count { current, total, more, cut, line_end } => {
            let nothing = current.is_none() && total == 0 && !more;
            let plus = if more { "+" } else { "" };
            let count = match current {
                Some(Current::Numbered(number)) => format!("{number}/{total}{plus}"),
                _ if nothing => "0/0".into(),
                _ => format!("{total}{plus}"),
            };
            let note = if cut { Some(text::FIND_CUT) } else { (line_end && nothing).then_some(text::FIND_ONE_LINE) };
            // In a narrow bar the note may be cut, and without one a long count.
            let tooltip = note.map(str::to_string).or_else(|| (count.len() > WHOLE_COUNT).then(|| count.clone()));
            StatusWords { text: count, muted: nothing, note, tooltip }
        }
        FindStatus::Invalid(reason) => message(text::FIND_INVALID, Some(reason.clone())),
        FindStatus::TooLarge => message(text::FIND_TOO_LARGE, None),
    }
}

/// What the user asked of the view.
pub(crate) enum Asked {
    /// The query field or a toggle changed.
    Query,
    Next,
    Previous,
    Replace,
    ReplaceAll,
    Close,
}

#[derive(Clone, Copy)]
enum Toggle {
    Case,
    Word,
    Expression,
}

pub(crate) struct FindBar {
    query: Entity<InputState>,
    replacement: Entity<InputState>,
    match_case: bool,
    whole_word: bool,
    expression: bool,
    replace: bool,
    replaceable: bool,
    status: FindStatus,
    /// The width of the query field, which the replacement field takes too.
    width: Pixels,
    _typed: Subscription,
}

impl EventEmitter<Asked> for FindBar {}

impl FindBar {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx));
        let typed = cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.emit(Asked::Query);
            }
        });
        Self {
            query,
            replacement: cx.new(|cx| InputState::new(window, cx)),
            match_case: false,
            whole_word: false,
            expression: false,
            replace: false,
            replaceable: false,
            status: FindStatus::Blank,
            width: px(0.),
            _typed: typed,
        }
    }

    pub(crate) fn query(&self, cx: &App) -> Query {
        Query {
            text: self.query.read(cx).value().to_string(),
            match_case: self.match_case,
            whole_word: self.whole_word,
            expression: self.expression,
        }
    }

    pub(crate) fn replacement(&self, cx: &App) -> SharedString {
        self.replacement.read(cx).value()
    }

    pub(crate) fn shows_replace(&self) -> bool {
        self.replace && self.replaceable
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn status(&self) -> &FindStatus {
        &self.status
    }

    pub(crate) fn set_status(&mut self, status: FindStatus, cx: &mut Context<Self>) {
        if let FindStatus::Count { current, more, .. } = &status {
            if current.is_some() {
                contract::probe::stamp("find_current", cx);
            }
            if !more {
                contract::probe::stamp("find_counted", cx);
            }
        }
        self.status = status;
        cx.notify();
    }

    /// Without `replaceable` there is no replace toggle and no replace row.
    pub(crate) fn set_replaceable(&mut self, replaceable: bool, cx: &mut Context<Self>) {
        if self.replaceable != replaceable {
            self.replaceable = replaceable;
            cx.notify();
        }
    }

    /// The next opening starts without the replace row.
    pub(crate) fn closed(&mut self) {
        self.replace = false;
    }

    /// Shows the bar's fields to the user: `selection` in the query field when there is one, its text selected and
    /// focused.
    pub(crate) fn open(&mut self, replace: bool, selection: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        // Ctrl+F in an open bar leaves the row as it is.
        self.replace |= replace;
        if let Some(selection) = selection {
            self.fill(selection, window, cx);
        }
        self.focus_query(window, cx);
        cx.notify();
    }

    /// Puts `selection` into the query field, as a literal under either reading, and leaves the focus where it is.
    pub(crate) fn fill(&mut self, selection: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = if self.expression { editor::find::escape(selection) } else { selection.to_string() };
        self.query.update(cx, |query, cx| {
            query.set_value(text, window, cx);
            query.select_all(window, cx);
        });
    }

    fn focus_query(&self, window: &mut Window, cx: &mut App) {
        self.query.update(cx, |query, cx| {
            query.focus(window, cx);
            query.select_all(window, cx);
        });
    }

    fn toggle_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replaceable {
            return;
        }
        self.replace = !self.replace;
        if self.replace {
            self.replacement.update(cx, |field, cx| field.focus(window, cx));
        } else {
            self.focus_query(window, cx);
        }
        cx.notify();
    }

    /// Tab goes between the two fields, in either direction, and nowhere else.
    fn other_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_replace() {
            return;
        }
        let in_query = self.query.read(cx).focus_handle(cx).is_focused(window);
        let other = if in_query { &self.replacement } else { &self.query };
        other.update(cx, |field, cx| field.focus(window, cx));
    }

    fn toggle(
        &self,
        id: &'static str,
        icon: IconName,
        tooltip: &'static str,
        which: Toggle,
        cx: &Context<Self>,
    ) -> Button {
        let on = match which {
            Toggle::Case => self.match_case,
            Toggle::Word => self.whole_word,
            Toggle::Expression => self.expression,
        };
        let button = Button::new(id).selected(on).toggled(on).xsmall().compact().text().icon(icon).tooltip(tooltip);
        pressed(button.size(px(16.)), on).on_click(cx.listener(move |this, _, _, cx| {
            let value = match which {
                Toggle::Case => &mut this.match_case,
                Toggle::Word => &mut this.whole_word,
                Toggle::Expression => &mut this.expression,
            };
            *value = !*value;
            cx.emit(Asked::Query);
            cx.notify();
        }))
    }

    /// The status takes the room its row leaves and never more: no control moves with what it says.
    fn status_line(&self, cx: &Context<Self>) -> impl IntoElement {
        let words = status_words(&self.status);
        let muted = cx.theme().muted_foreground;
        let tooltip = words.tooltip;
        let label = Label::new(words.text).when(words.muted, |label| label.text_color(muted));
        let count = div().id("find-count").test_support();
        // Beside a note the count stays whole and the note is cut.
        let count = if words.note.is_some() {
            count.flex_none().child(label)
        } else {
            count.min_w_0().child(label.truncate())
        };
        h_flex()
            .id("find-status")
            .test_support()
            .flex_1()
            .min_w_0()
            .gap_2()
            .overflow_hidden()
            .child(count)
            .when_some(words.note, |this, note| this.child(div().min_w_0().truncate().text_color(muted).child(note)))
            .when_some(tooltip, |this, tooltip| {
                this.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            })
    }
}

/// A pressed toggle as VS Code's dark theme draws it; the kit's own selected style cannot be told from an unpressed one.
fn pressed(button: Button, on: bool) -> Button {
    button.when(on, |button| {
        button
            .bg(rgba(theme::INPUT_OPTION_ACTIVE_BG))
            .border_1()
            .border_color(rgb(theme::INPUT_OPTION_ACTIVE_BORDER))
            .rounded(px(3.))
            .text_color(rgb(theme::FG_STRONG))
    })
}

/// A button of the bar's first row that asks the view for something.
fn asking(
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    ask: fn() -> Asked,
    cx: &Context<FindBar>,
) -> Button {
    Button::new(id)
        .xsmall()
        .ghost()
        .icon(icon)
        .tooltip(tooltip)
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(ask())))
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (found, cut) = match self.status {
            FindStatus::Count { current, total, cut, .. } => (current.is_some() || total > 0, cut),
            _ => (false, false),
        };
        // The actions' row without the replace toggle is narrower by it and its gap.
        let (actions_least, actions_most) = if self.replaceable { (188., 352.) } else { (160., 324.) };
        v_flex()
            .id("find-bar")
            .test_support()
            .occlude()
            .on_action(cx.listener(|_, action: &Enter, _, cx| {
                cx.emit(if action.shift { Asked::Previous } else { Asked::Next });
            }))
            .on_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(Asked::Close)))
            .on_action(cx.listener(|this, _: &IndentInline, window, cx| this.other_field(window, cx)))
            .on_action(cx.listener(|this, _: &OutdentInline, window, cx| this.other_field(window, cx)))
            .on_action(cx.listener(|this, _: &Replace, window, cx| this.toggle_replace(window, cx)))
            .on_action(cx.listener(|this, _: &Search, window, cx| this.focus_query(window, cx)))
            .font_family(cx.theme().font_family.clone())
            .text_sm()
            .items_center()
            .py_2()
            .px_3()
            .w_full()
            .gap_1()
            .bg(cx.theme().tokens.popover)
            .border_b_1()
            .rounded(cx.theme().radius.half())
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_x_2()
                    .gap_y_1()
                    .child(
                        div()
                            .id("find-field")
                            .test_support()
                            .flex()
                            .flex_grow(1.)
                            .flex_basis(px(132.))
                            .min_w(px(132.))
                            .gap_1()
                            .child(
                                Input::new(&self.query)
                                    .focus_bordered(false)
                                    .suffix(
                                        h_flex()
                                            .gap(px(1.))
                                            .child(self.toggle(
                                                "find-case",
                                                IconName::CaseSensitive,
                                                text::FIND_MATCH_CASE,
                                                Toggle::Case,
                                                cx,
                                            ))
                                            .child(self.toggle(
                                                "find-word",
                                                IconName::WholeWord,
                                                text::FIND_WHOLE_WORD,
                                                Toggle::Word,
                                                cx,
                                            ))
                                            .child(self.toggle(
                                                "find-expression",
                                                IconName::Regex,
                                                text::FIND_EXPRESSION,
                                                Toggle::Expression,
                                                cx,
                                            )),
                                    )
                                    .small()
                                    .w_full()
                                    .shadow_none(),
                            )
                            .on_prepaint({
                                let bar = cx.entity();
                                move |bounds, _, cx| bar.update(cx, |bar, _| bar.width = bounds.size.width)
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_grow(1.)
                            .flex_shrink(1.)
                            .min_w_0()
                            .flex_basis(px(actions_least))
                            .max_w(px(actions_most))
                            .when(self.replaceable, |this| {
                                let toggle = Button::new("find-replace-toggle")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Replace)
                                    .tooltip(text::FIND_TOGGLE_REPLACE)
                                    .selected(self.replace)
                                    .toggled(self.replace);
                                this.child(
                                    pressed(toggle, self.replace)
                                        .on_click(cx.listener(|this, _, window, cx| this.toggle_replace(window, cx))),
                                )
                            })
                            .child(
                                asking("find-previous", IconName::ChevronLeft, text::FIND_PREVIOUS, || Asked::Previous, cx)
                                    .disabled(!found),
                            )
                            .child(
                                asking("find-next", IconName::ChevronRight, text::FIND_NEXT, || Asked::Next, cx)
                                    .disabled(!found),
                            )
                            .child(self.status_line(cx))
                            .child(asking("find-close", IconName::Close, text::FIND_CLOSE, || Asked::Close, cx)),
                    ),
            )
            .when(self.shows_replace(), |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .gap_x_2()
                        .gap_y_1()
                        .child(Input::new(&self.replacement).focus_bordered(false).small().w(self.width).shadow_none())
                        .child(
                            Button::new("find-replace-one")
                                .small()
                                .label(text::REPLACE)
                                // A cut match may be a part of the real one, or a false one.
                                .disabled(!found || cut)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::Replace))),
                        )
                        .child(
                            Button::new("find-replace-all")
                                .small()
                                .label(text::REPLACE_ALL)
                                .disabled(!found || cut)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::ReplaceAll))),
                        ),
                )
            })
    }
}
