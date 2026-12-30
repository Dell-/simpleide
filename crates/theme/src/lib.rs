//! The shared dark palette, the kit theme, the focus rule and the popup frame.

mod loading_bar;
pub mod menu;
pub mod popup;

use std::sync::Arc;

pub use loading_bar::loading_bar;

use gpui_kit::base::ScrollbarStyles;
use gpui_kit::component::input::CursorBlink;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

pub const BG_MAIN: u32 = 0x1e1f22;
pub const BG_CHROME: u32 = 0x191a1c;
pub const BG_WINDOW_BAR: u32 = 0x26282c;
pub const PANEL_CORNER_RADIUS: f32 = 10.;
pub const PANEL_EDGE_INSET: f32 = 4.;
pub const SIDEBAR_CONTENT_INSET: f32 = 12.;
pub const BORDER: u32 = 0x2b2d30;
pub const FG: u32 = 0xd1d3d9;
pub const FG_STRONG: u32 = 0xffffff;
pub const FG_MUTED: u32 = 0x9da0a8;
pub const ICON: u32 = 0xc3c5ca;
pub const ICON_INACTIVE: u32 = 0x81858e;
pub const BADGE_BG: u32 = 0xf2c55c;
pub const BADGE_FG: u32 = 0x1e1f22;
pub const ACCENT: u32 = 0x6089ef;
pub const ERROR: u32 = 0xf28b82;
/// The error toast's icon (`error.icon`).
pub const ERROR_ICON: u32 = 0xe85b61;
/// `warning.icon`.
pub const WARNING: u32 = 0xf2c55c;
pub const LIST_ACTIVE: u32 = 0x273555;
pub const TAB_INACTIVE_PANEL: u32 = 0x26282c;
/// Under white text, which is too faint on `ACCENT`. Darker under the pointer, so that the text stays readable.
pub const PRIMARY_BUTTON: u32 = 0x466fd5;
pub const PRIMARY_BUTTON_HOVER: u32 = 0x3d63c4;
pub const TOOLBAR_HOVER: u32 = 0x63677150;
/// The same colour twice as opaque: the kit halves it for a ghost button's hover.
const TOOLBAR_HOVER_KIT: u32 = 0x636771a0;
pub const TOOLBAR_ACTIVE: u32 = 0x81858e50;
/// The selected tree row while focus is elsewhere (`list.sel.inactive`).
pub const LIST_INACTIVE: u32 = 0x33353a;
pub const LIST_HOVER: u32 = 0x26282c;
pub const GIT_ADDED: u32 = 0x80b982;
pub const GIT_RENAMED: u32 = 0x71c4cf;
pub const GIT_UNTRACKED: u32 = 0xe08b80;
pub const GIT_IGNORED: u32 = 0xcd9d72;
pub const GIT_CONFLICTED: u32 = WARNING;
/// The 10 px sliders (`scrollbar`): at rest, under the pointer, dragged.
pub const SCROLL_THUMB: u32 = 0x999da366;
pub const SCROLL_THUMB_HOVER: u32 = 0x999da3a0;
pub const SCROLL_THUMB_DRAG: u32 = 0xaeb2bbc0;
pub const SLIDER_WIDTH: f32 = 10.;

/// The app's sliders on a kit scrollbar.
pub fn slider_styles(styles: ScrollbarStyles) -> ScrollbarStyles {
    let width = px(SLIDER_WIDTH);
    styles
        .track(|t| t.width(width))
        .thumb(|t| t.bg(rgba(SCROLL_THUMB)).width(width).inset(px(0.)))
        .thumb_hover(|t| t.bg(rgba(SCROLL_THUMB_HOVER)).width(width).inset(px(0.)))
        .thumb_active(|t| t.bg(rgba(SCROLL_THUMB_DRAG)).width(width).inset(px(0.)))
}
/// The search field (`input.bg`, `input.border`).
pub const INPUT_BG: u32 = 0x26282c;
pub const INPUT_BORDER: u32 = 0x43454a;
/// Popups: the panel list, the strip menu, the restart question (`widget`).
pub const WIDGET_BG: u32 = 0x33353a;
pub const WIDGET_BORDER: u32 = 0x43454a;
/// The muted text of the editor's notice bar; its background is `LIST_ACTIVE` (`notice.bg`).
pub const NOTICE_MUTED: u32 = 0xc3c5ca;
/// The rows of the compare view (`diff.inserted` / `diff.removed`), with alpha.
pub const DIFF_INSERTED: u32 = 0x9BB95533;
pub const DIFF_REMOVED: u32 = 0xFF000033;
/// Under a code block of a Markdown preview: the kit's own `muted`, on which its syntax colours can be read.
pub const CODE_BLOCK: u32 = 0x26282c;
/// The band of the compare view where a side has no line.
pub const DIFF_MISSING: u32 = 0x2f3032;
/// The kit fills that band with `muted` at 30 %, which on `BG_MAIN` makes this `DIFF_MISSING`. It fills the folded
/// lines and the hunk separators with the same colour at 35 %.
const DIFF_MISSING_KIT: u32 = 0x585858;
pub const EDITOR_FG: u32 = 0xbcbec3;
/// The editor's gutter.
pub const LINE_NUMBER: u32 = 0x8c8f96;
pub const LINE_NUMBER_ACTIVE: u32 = EDITOR_FG;
const LINE_CURRENT: u32 = 0x26282d;
pub const SELECTION: u32 = 0x2e436e;
pub const SELECTION_INACTIVE: u32 = 0x33353a;
/// The indent guides of the file tree.
pub const INDENT_GUIDE: u32 = 0x323438;
pub const INDENT_GUIDE_ACTIVE: u32 = 0x66686d;
/// The folder icons of the file tree.
pub const FOLDER_ICON: u32 = 0xc3c5ca;
pub const FIND_MATCH: u32 = 0x76562b;
pub const FIND_OTHER: u32 = 0xb7843b66;
/// The fill and border of a pressed toggle in the find bar.
pub const INPUT_OPTION_ACTIVE_BG: u32 = 0x6089ef45;
pub const INPUT_OPTION_ACTIVE_BORDER: u32 = 0x6089ef;
const CURSOR: u32 = 0xbcbec3;
const SYNTAX_ORANGE: u32 = 0xc59172;
const SYNTAX_PURPLE: u32 = 0xbd80b8;
const SYNTAX_BLUE: u32 = 0x6ba6ef;
const SYNTAX_TYPE: u32 = 0xb4b9d9;
const SYNTAX_GREEN: u32 = 0x79a978;
const SYNTAX_TEAL: u32 = 0x56a9b6;
const SYNTAX_GOLD: u32 = 0xcd9d72;
const SYNTAX_GREY: u32 = 0x8c8f96;
const SYNTAX_RED: u32 = 0xd98282;

/// The look of a class of highlighted text; an unknown class is plain.
pub fn syntax_style(class: &str) -> HighlightStyle {
    let color = match class {
        "keyword" | "keyword.control" | "property" | "tag" => SYNTAX_ORANGE,
        "constant" => SYNTAX_PURPLE,
        "heading" | "function" | "list" => SYNTAX_BLUE,
        "type" => SYNTAX_TYPE,
        "string" | "inserted" => SYNTAX_GREEN,
        "string.escape" => SYNTAX_GOLD,
        "number" => SYNTAX_TEAL,
        "comment" => SYNTAX_GREY,
        "deleted" | "regexp" => SYNTAX_RED,
        _ => return HighlightStyle::default(),
    };
    let font_weight = (class == "heading").then_some(FontWeight::BOLD);
    HighlightStyle { color: Some(rgb(color).into()), font_weight, ..HighlightStyle::default() }
}

/// The editor's font where the user has it installed; elsewhere the kit's own for the system.
const EDITOR_FAMILY: &str = "JetBrains Mono";
/// The editor's text and its rows.
pub const EDITOR_TEXT_SIZE: f32 = 13.;
pub const EDITOR_LINE_HEIGHT: f32 = 22.;
/// The Markdown preview: its text, its code, the widest its lines get, and the words of `code` in a line.
pub const PREVIEW_TEXT_SIZE: f32 = 15.;
pub const PREVIEW_CODE_SIZE: f32 = 13.;
pub const PREVIEW_WIDTH: f32 = 900.;
pub const PREVIEW_CODE: u32 = SYNTAX_ORANGE;
pub const LINK: u32 = 0x7ba0f7;
/// The checkerboard behind a picture, seen where it is transparent.
pub const CHECKER_DARK: u32 = 0x2b2b2b;
pub const CHECKER_LIGHT: u32 = 0x3a3a3a;
pub const TOAST_BG: u32 = 0x33353a;
/// The backdrop of every modal `Dialog` and sheet: black at 30 %.
pub const OVERLAY: u32 = 0x0000004D;
/// Over `OVERLAY` this makes 50 %: the dimming of Settings under its own question.
pub const OVERLAY_MORE: u32 = 0x00000049;

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    // The family the text system itself gives for the system font: the kit swaps in another family when this one has
    // no bold face.
    let text_system = cx.text_system();
    let system_family = text_system.get_font_for_id(text_system.resolve_font(&font(".SystemUIFont"))).map(|f| f.family);
    let has_editor_family = text_system.all_font_names().iter().any(|family| family == EDITOR_FAMILY);
    Theme::update(cx, |t| {
        if let Some(family) = system_family {
            t.font_family = family;
        }
        if has_editor_family {
            t.mono_font_family = EDITOR_FAMILY.into();
        }
        let style = &mut Arc::make_mut(&mut t.highlight_theme).style;
        style.editor_background = Some(rgb(BG_MAIN).into());
        style.editor_foreground = Some(rgb(EDITOR_FG).into());
        style.editor_active_line = Some(rgb(LINE_CURRENT).into());
        style.editor_line_number = None;
        style.editor_active_line_number = None;
        style.editor_invisible = None;
        t.colors.background = rgb(BG_MAIN).into();
        t.colors.foreground = rgb(FG).into();
        t.colors.border = rgb(WIDGET_BORDER).into();
        t.colors.input = rgb(INPUT_BORDER).into();
        t.colors.title_bar = rgb(BG_WINDOW_BAR).into();
        t.colors.title_bar_border = t.colors.title_bar;
        // The kit's tooltips paint with these two (`widget`).
        t.colors.popover = rgb(WIDGET_BG).into();
        t.colors.overlay = rgba(OVERLAY).into();
        t.colors.sidebar = rgb(BG_CHROME).into();
        t.colors.sidebar_border = rgb(BORDER).into();
        t.colors.list = rgb(BG_CHROME).into();
        t.colors.list_active = rgb(LIST_ACTIVE).into();
        t.colors.list_hover = rgb(LIST_HOVER).into();
        t.colors.primary = rgb(PRIMARY_BUTTON).into();
        t.colors.primary_hover = rgb(PRIMARY_BUTTON_HOVER).into();
        t.colors.primary_active = rgb(PRIMARY_BUTTON).into();
        t.colors.primary_foreground = rgb(0xffffff).into();
        // A ghost button hovers with `accent` at half strength in the dark theme, presses with `button_active`
        // (toolbar.hover / toolbar.active).
        t.colors.accent = rgba(TOOLBAR_HOVER_KIT).into();
        t.colors.button_active = rgba(TOOLBAR_ACTIVE).into();
        t.colors.ring = rgb(ACCENT).into();
        t.colors.link = rgb(LINK).into();
        t.colors.muted_foreground = rgb(FG_MUTED).into();
        t.colors.danger_foreground = rgb(ERROR).into();
        // The kit's Primary button reads these.
        t.colors.button_primary = rgb(PRIMARY_BUTTON).into();
        t.colors.button_primary_hover = rgb(PRIMARY_BUTTON_HOVER).into();
        t.colors.button_primary_active = rgb(PRIMARY_BUTTON).into();
        t.colors.button_primary_foreground = rgb(0xffffff).into();
        // The kit's diff paints the changed part of a line with these two at 0.3, which comes out as the
        // `diff.*` text colours (#9CCC2C33, #FF000033).
        t.colors.success = rgba(0x9CCC2CAA).into();
        t.colors.danger = rgba(0xFF0000AA).into();
        t.colors.muted = rgb(CODE_BLOCK).into();
        t.colors.selection = rgb(SELECTION).into();
        t.colors.caret = rgb(CURSOR).into();
        t.colors.switch_thumb = rgb(0xffffff).into();
        // An idle window repaints nothing.
        t.cursor_blink = CursorBlink::steady();
    });
    // The update has just given the Markdown preview its code block colour from `muted`. Changed after it, without
    // `Theme::sync_base`, `muted` reaches the compare view and not the preview.
    Theme::global_mut(cx).colors.muted = rgb(DIFF_MISSING_KIT).into();
}

/// Terminal selection (`term.sel`), focused and not.
pub const TERM_SEL: u32 = 0x2e436eff;
pub const TERM_SEL_INACTIVE: u32 = 0x2e436e80;
pub const TERM_CURSOR_INACTIVE: u32 = 0x66686d;

/// Whether the last key or press was a key. A pointer move changes nothing: the outline stays until a press.
struct KeyboardInput(bool);

impl Global for KeyboardInput {}

/// Records a key down (`true`) or a mouse down (`false`) and repaints when it changes what is visible.
pub fn note_input(keyboard: bool, window: &mut Window, cx: &mut App) {
    if cx.try_global::<KeyboardInput>().is_none_or(|last| last.0 != keyboard) {
        cx.set_global(KeyboardInput(keyboard));
        window.refresh();
    }
}

/// Notes every press in the window, also one a menu's or popover's backdrop takes (it hides the root's hitbox, so an
/// element listener never sees it).
pub fn note_presses() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseDownEvent, phase, window, cx| {
                if phase.capture() {
                    note_input(false, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Moves the focus from a render, where GPUI asks for no new frame: the parts drawn before would still show the old one.
pub fn focus_while_drawing(handle: &FocusHandle, window: &mut Window, cx: &mut App) {
    if handle.is_focused(window) {
        return;
    }
    window.focus(handle, cx);
    window.defer(cx, |window, _| window.refresh());
}

/// Whether a control shows its focus: it holds the focus and the focus came by the keyboard, not by a press.
/// Before any input the focus is the keyboard's.
pub fn focus_visible(focus: &FocusHandle, window: &Window, cx: &App) -> bool {
    focus.is_focused(window) && keyboard_input(cx)
}

/// Whether the last input was a key. Before any input it is the keyboard's.
pub fn keyboard_input(cx: &App) -> bool {
    cx.try_global::<KeyboardInput>().is_none_or(|last| last.0)
}

/// The outline's distance from the control's edge: one pixel in, or one pixel of gap outside (for a control that is
/// itself accent-coloured).
pub const OUTLINE_INSIDE: Pixels = px(1.);
pub const OUTLINE_OUTSIDE: Pixels = px(-2.);

/// The focus outline of a control reached by Tab: 1 px accent, one pixel in from the control's edge.
pub fn focus_outline(id: impl Into<ElementId>) -> impl IntoElement {
    focus_outline_at(id, OUTLINE_INSIDE)
}

/// `inset` is how far the outline's outer edge lies inside the control's edge (negative: outside).
pub fn focus_outline_at(id: impl Into<ElementId>, inset: Pixels) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .absolute()
        .top(inset)
        .left(inset)
        .right(inset)
        .bottom(inset)
        .border_1()
        .border_color(rgb(ACCENT))
}

/// The first installed family wins.
const FONT_FAMILIES: [&str; 5] = ["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono", "Menlo", "Consolas"];

/// The mono font: the terminal's text and the paths in toasts.
pub fn mono_font(window: &Window) -> Font {
    let installed = window.text_system().all_font_names();
    let family = FONT_FAMILIES.iter().find(|family| installed.iter().any(|name| name == *family));
    font(*family.unwrap_or(&FONT_FAMILIES[0]))
}

/// A line of text with `mono`, a range of its bytes, in the mono font.
pub fn mono_line(text: String, mono: Option<std::ops::Range<usize>>, window: &Window) -> StyledText {
    let Some(mono) = mono else { return StyledText::new(text) };
    let run = |len, font| TextRun { font, color: rgb(FG).into(), ..window.text_style().to_run(len) };
    let runs = vec![
        run(mono.start, window.text_style().font()),
        run(mono.len(), mono_font(window)),
        run(text.len() - mono.end, window.text_style().font()),
    ];
    StyledText::new(text).with_runs(runs)
}
