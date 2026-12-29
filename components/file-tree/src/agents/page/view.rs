//! The page drawn: the heads, then one row of two lines per agent.

use std::path::Path;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use terminal::lookup::{Found, Step};
use workbench::display_path;

use super::{Page, drawn_path, programs, words};
use crate::agents::{Known, Row, Shell};
use crate::page_look::{self, NARROW, muted};

/// Below it the program's column is narrow: the grey line and the "not found" sentence are short, and the open row
/// is one column.
pub(super) const NARROW_PROGRAM_BELOW: Pixels = px(1000.);

fn columns(name: impl IntoElement, program: impl IntoElement, window: &Window) -> Div {
    let name_width = px(if window.viewport_size().width < NARROW { 118. } else { 232. });
    let name = div().w(name_width).flex_none().child(name);
    div().flex().gap(px(16.)).child(name).child(div().flex_1().min_w_0().child(program))
}

fn labelled(id: &'static str, label: SharedString) -> Stateful<Div> {
    div().id(id).role(Role::Label).aria_label(label)
}

fn said(id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    labelled(id, text.clone()).child(text)
}

pub(super) fn heads(window: &Window) -> AnyElement {
    let strong = |id, word| said(id, word).font_weight(FontWeight::SEMIBOLD).test_support();
    let computer = muted(said("agents-head-computer", words::HEAD_COMPUTER).test_support());
    let program = div().flex().gap(px(4.)).child(strong("agents-head-program", words::HEAD_PROGRAM)).child(computer);
    columns(strong("agents-head-name", words::HEAD_NAME), program, window).text_size(px(13.)).into_any_element()
}

struct Shown {
    program: String,
    is_path: bool,
    /// The row is the user's own, not what the search found.
    is_given: bool,
    fault: Option<String>,
    under: String,
}

fn shown(known: &Known, row: &Row, shell: Shell, home: Option<&Path>, window: &Window) -> Shown {
    let path = drawn_path(row, home);
    let is_path = path.is_some();
    let program = path.unwrap_or_else(|| {
        if shell == Shell::Asking { words::LOOKING } else { words::NOT_FOUND }.to_owned()
    });
    let default_line = |default: &Option<Found>| {
        let path = default.as_ref().map(|found| display_path(&found.file, home));
        words::default(path.as_deref())
    };
    let (is_given, fault, under) = match row {
        Row::Found(found) => {
            let under = match found.step {
                Step::AppPath => words::ON_PATH,
                Step::ShellPath => words::ON_SHELL_PATH,
                Step::Usual => words::IN_USUAL_PLACE,
            };
            (false, None, under.to_owned())
        }
        Row::Given { default, .. } => (true, None, default_line(default)),
        Row::GivenUnusable { fault, default, .. } => {
            (true, Some(words::fault(fault, &programs(known))), default_line(default))
        }
        Row::NotFound if shell == Shell::Asking => (false, None, words::ASKING.to_owned()),
        Row::NotFound => {
            let is_short = window.viewport_size().width < NARROW_PROGRAM_BELOW;
            (false, None, words::not_found(&programs(known), is_short))
        }
    };
    Shown { program, is_path, is_given, fault, under }
}

/// For a text that can be cut.
pub(super) fn whole_text(id: &'static str, text: String) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = SharedString::from(text);
    move |window, cx| {
        let text = text.clone();
        Tooltip::element(move |_, _| said(id, text.clone()).test_support()).build(window, cx)
    }
}

/// `element` with `text` in it, and the whole text in a tooltip only while what is drawn is cut.
fn whole_when_cut(element: Stateful<Div>, tooltip: &'static str, text: String) -> Stateful<Div> {
    let drawn = StyledText::new(text.clone());
    let layout = drawn.layout().clone();
    let whole = whole_text(tooltip, text.clone());
    element.child(drawn).tooltip(move |window, cx| {
        // An empty view draws no tooltip.
        if layout.text() == text { cx.new(|_| EmptyView).into() } else { whole(window, cx) }
    })
}

fn program_box(shown: &Shown, is_hovered: bool, window: &Window) -> Stateful<Div> {
    let boxed = labelled("agents-box", shown.program.clone().into())
        .h(px(19.))
        .max_w_full()
        .px(px(5.))
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(if is_hovered { theme::ACCENT } else { theme::WIDGET_BORDER }))
        .text_size(px(12.))
        .line_height(px(17.));
    if shown.is_path {
        whole_when_cut(boxed, "agents-path-tooltip", shown.program.clone())
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis_middle()
            .font(theme::mono_font(window))
            .bg(rgb(theme::WIDGET_BG))
    } else {
        boxed.child(shown.program.clone()).border_dashed().text_color(rgb(theme::FG_MUTED))
    }
}

fn line_under(id: &'static str, text: String) -> Div {
    let line = whole_when_cut(labelled(id, text.clone().into()), "agents-under-tooltip", text);
    muted(line.truncate().test_support()).max_w_full()
}

fn fault_line(fault: String) -> Div {
    let sign = Icon::new(Lucide::TriangleAlert).size(px(14.)).text_color(rgb(theme::WARNING));
    let line = line_under("agents-fault", fault).min_w_0();
    div().flex().items_center().gap(px(4.)).max_w_full().child(div().flex_none().child(sign)).child(line)
}

/// What shows that a click changes the row.
fn pencil(right: Pixels) -> impl IntoElement {
    let icon = Icon::new(Lucide::Pencil).size(px(14.)).text_color(rgb(theme::FG_MUTED));
    div().id("agents-pencil").absolute().top(px(2.)).right(right).child(icon).test_support()
}

fn agent_row(
    known: &'static Known,
    shown: Shown,
    is_outlined: bool,
    is_first: bool,
    page: &Page,
    window: &Window,
    cx: &mut Context<Page>,
) -> AnyElement {
    let open = page.draw_open(known.id, window, cx);
    let is_open = open.is_some();
    let is_hovered = page.hovered == Some(known.id);
    let fault = shown.fault.as_deref().map(|fault| format!("{fault} ")).unwrap_or_default();
    let spoken = format!("{}, {}, {fault}{}", known.name, shown.program, shown.under);
    let arrow = (shown.is_given && !is_open).then(|| {
        let reset = cx.listener(move |page, _, window, cx| {
            // The row under it would open.
            cx.stop_propagation();
            page.reset_at_once(known.id, window, cx);
        });
        let button = page_look::icon_button(
            "agents-reset".into(),
            Lucide::Undo2,
            words::RESET.into(),
            &page.arrow_focus,
            reset,
            window,
            cx,
        );
        div().absolute().top(px(-4.)).right_0().child(button)
    });
    let program = match open {
        Some(open) => div().child(open),
        None => div()
            .flex()
            .flex_col()
            .items_start()
            .relative()
            .when(shown.is_given, |program| program.pr(px(48.)))
            .child(program_box(&shown, is_hovered, window).test_support())
            .children(shown.fault.map(fault_line))
            .child(line_under("agents-under", shown.under))
            .children(is_hovered.then(|| pencil(if shown.is_given { px(30.) } else { px(0.) })))
            .children(arrow),
    };
    let name = said("agents-name", known.name).test_support();
    let body = if is_open && window.viewport_size().width < NARROW_PROGRAM_BELOW {
        div().flex().flex_col().gap(px(6.)).child(name).child(program)
    } else {
        columns(name, program, window)
    };
    div()
        .id(SharedString::from(format!("agents-row-{}", known.id)))
        .role(Role::ListItem)
        .aria_label(spoken)
        .relative()
        .py(px(5.))
        .border_t_1()
        // The page's own line stands there, and stays when the rows scroll.
        .border_color(if is_first { transparent_black() } else { rgb(theme::BORDER).into() })
        .when(is_open, |row| {
            row.mx(px(-10.)).px(px(9.)).rounded(px(5.)).border_1().border_color(rgb(theme::ACCENT)).bg(rgb(theme::LIST_HOVER))
        })
        .when(is_hovered && !is_open, |row| row.bg(rgb(theme::LIST_HOVER)))
        .when(shown.is_given, |row| row.child(page_look::changed_bar().id("agents-changed").test_support()))
        .child(body)
        .when(is_outlined, |row| {
            // As far from the text as on Keyboard Shortcuts, which leaves the text where it is.
            let line = theme::focus_outline("agents-row-focus");
            row.child(div().absolute().top_0().bottom_0().left(px(-6.)).right(px(-6.)).child(line))
        })
        .on_hover(cx.listener(move |page, is_over: &bool, _, cx| {
            if *is_over {
                page.hovered = Some(known.id);
            } else if page.hovered == Some(known.id) {
                page.hovered = None;
            }
            cx.notify();
        }))
        .when(!is_open, |row| row.on_click(cx.listener(move |page, _, window, cx| page.open(known.id, window, cx))))
        .test_support()
        .into_any_element()
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.show_placeholder(window, cx);
        let agents = self.agents.read(cx);
        let (home, shell) = (agents.home(), agents.shell());
        let found = self.found(cx);
        let outlined = theme::focus_visible(&self.rows_focus, window, cx).then(|| self.place(&found));
        let shown: Vec<_> =
            found.into_iter().map(|(known, row)| (known, shown(known, row, shell, home.as_deref(), window))).collect();
        let mut rows: Vec<_> = shown
            .into_iter()
            .enumerate()
            .map(|(at, (known, shown))| {
                agent_row(known, shown, outlined == Some(at), at == 0, self, window, cx)
            })
            .collect();
        if rows.is_empty() {
            rows.push(page_look::no_match());
        }
        let rows = page_look::scrolled("agents-rows", &self.scroll, rows, window);
        div()
            .id("agents-page")
            .size_full()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .track_focus(&self.rows_focus)
            .on_key_down(cx.listener(Self::rows_key))
            .child(rows)
            .test_support()
    }
}
