//! The shared look: colours (VS Code Dark Modern), the kit's dark theme, the focus rule and the popup
//! frame.

mod loading_bar;
pub mod menu;
pub mod popup;

use std::sync::Arc;

pub use loading_bar::loading_bar;

use gpui_kit::base::ScrollbarStyles;
use gpui_kit::component::input::CursorBlink;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

pub const BG_MAIN: u32 = 0x1f1f1f;
pub const BG_CHROME: u32 = 0x181818;
pub const BORDER: u32 = 0x2b2b2b;
pub const FG: u32 = 0xcccccc;
pub const FG_STRONG: u32 = 0xffffff;
pub const FG_MUTED: u32 = 0x9d9d9d;
pub const ICON: u32 = 0xd7d7d7;
pub const ICON_INACTIVE: u32 = 0x868686;
pub const BADGE_BG: u32 = 0xcca700;
pub const BADGE_FG: u32 = 0x1e1e1e;
pub const ACCENT: u32 = 0x0078d4;
pub const ERROR: u32 = 0xf88070;
/// The error toast's icon (`error.icon`).
pub const ERROR_ICON: u32 = 0xf14c4c;
/// `warning.icon`.
pub const WARNING: u32 = 0xcca700;
pub const LIST_ACTIVE: u32 = 0x04395e;
pub const PRIMARY_BUTTON_HOVER: u32 = 0x026ec1;
pub const TOOLBAR_HOVER: u32 = 0x5a5d5e50;
/// The same colour twice as opaque: the kit halves it for a ghost button's hover.
const TOOLBAR_HOVER_KIT: u32 = 0x5a5d5ea0;
/// 10 % lighter than the hover (`toolbar.active`).
pub const TOOLBAR_ACTIVE: u32 = 0x6b6c6e50;
/// The selected tree row while focus is elsewhere (`list.sel.inactive`).
pub const LIST_INACTIVE: u32 = 0x37373d;
pub const LIST_HOVER: u32 = 0x2a2d2e;
/// The 10 px sliders (`scrollbar`): at rest, under the pointer, dragged.
pub const SCROLL_THUMB: u32 = 0x79797966;
pub const SCROLL_THUMB_HOVER: u32 = 0x646464b3;
pub const SCROLL_THUMB_DRAG: u32 = 0xbfbfbf66;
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
pub const INPUT_BG: u32 = 0x313131;
pub const INPUT_BORDER: u32 = 0x3c3c3c;
/// Popups: the panel list, the strip menu, the restart question (`widget`).
pub const WIDGET_BG: u32 = 0x202020;
pub const WIDGET_BORDER: u32 = 0x454545;
/// The muted text of the editor's notice bar; its background is `LIST_ACTIVE` (`notice.bg`).
pub const NOTICE_MUTED: u32 = 0xb8c7d3;
/// The rows of the compare view (`diff.inserted` / `diff.removed`), with alpha.
pub const DIFF_INSERTED: u32 = 0x9BB95533;
pub const DIFF_REMOVED: u32 = 0xFF000033;
/// Under a code block of a Markdown preview: the kit's own `muted`, on which its syntax colours can be read.
pub const CODE_BLOCK: u32 = 0x262626;
/// The band of the compare view where a side has no line.
pub const DIFF_MISSING: u32 = 0x303030;
/// The kit fills that band with `muted` at 30 %, which on `BG_MAIN` makes this `DIFF_MISSING`. It fills the folded
/// lines and the hunk separators with the same colour at 35 %.
const DIFF_MISSING_KIT: u32 = 0x585858;
/// The editor's surface.
pub const LINE_NUMBER: u32 = 0x868686;
pub const LINE_NUMBER_ACTIVE: u32 = FG;
const LINE_CURRENT: u32 = 0x282828;
pub const SELECTION: u32 = 0x264f78;
pub const SELECTION_INACTIVE: u32 = 0x3a3d41;
/// The indent guides of the file tree; the editor's own are the kit's `border`, the same grey.
pub const INDENT_GUIDE: u32 = 0x404040;
pub const INDENT_GUIDE_ACTIVE: u32 = 0x707070;
/// The folder icons of the file tree.
pub const FOLDER_ICON: u32 = 0xd7ba7d;
pub const FIND_MATCH: u32 = 0x9e6a03;
pub const FIND_OTHER: u32 = 0xea5c0055;
/// A pressed toggle of the find bar (VS Code's `inputOption.activeBackground` and `.activeBorder`, with alpha).
pub const INPUT_OPTION_ACTIVE_BG: u32 = 0x2489db82;
pub const INPUT_OPTION_ACTIVE_BORDER: u32 = 0x2488db;
const CURSOR: u32 = 0xaeafad;
/// The syntax colours (VS Code's Dark+).
const SYNTAX_BLUE: u32 = 0x569cd6;
const SYNTAX_PURPLE: u32 = 0xc586c0;
const SYNTAX_TEAL: u32 = 0x4ec9b0;
const SYNTAX_YELLOW: u32 = 0xdcdcaa;
const SYNTAX_ORANGE: u32 = 0xce9178;
const SYNTAX_GOLD: u32 = 0xd7ba7d;
const SYNTAX_PALE_GREEN: u32 = 0xb5cea8;
const SYNTAX_GREEN: u32 = 0x6a9955;
const SYNTAX_LIGHT_BLUE: u32 = 0x9cdcfe;
const SYNTAX_LIST_BLUE: u32 = 0x6796e6;
const SYNTAX_RED: u32 = 0xd16969;

/// The look of a class of highlighted text; an unknown class is plain.
pub fn syntax_style(class: &str) -> HighlightStyle {
    let color = match class {
        "keyword" | "constant" | "tag" | "heading" => SYNTAX_BLUE,
        "keyword.control" => SYNTAX_PURPLE,
        "type" => SYNTAX_TEAL,
        "function" => SYNTAX_YELLOW,
        "string" | "deleted" => SYNTAX_ORANGE,
        "string.escape" => SYNTAX_GOLD,
        "number" | "inserted" => SYNTAX_PALE_GREEN,
        "comment" => SYNTAX_GREEN,
        "property" => SYNTAX_LIGHT_BLUE,
        "list" => SYNTAX_LIST_BLUE,
        "regexp" => SYNTAX_RED,
        _ => return HighlightStyle::default(),
    };
    let font_weight = (class == "heading").then_some(FontWeight::BOLD);
    HighlightStyle { color: Some(rgb(color).into()), font_weight, ..HighlightStyle::default() }
}

/// The editor's text and its rows.
pub const EDITOR_TEXT_SIZE: f32 = 14.;
pub const EDITOR_LINE_HEIGHT: f32 = 19.;
/// The Markdown preview: its text, its code, the widest its lines get, and the words of `code` in a line.
pub const PREVIEW_TEXT_SIZE: f32 = 15.;
pub const PREVIEW_CODE_SIZE: f32 = 13.;
pub const PREVIEW_WIDTH: f32 = 900.;
pub const PREVIEW_CODE: u32 = SYNTAX_ORANGE;
pub const LINK: u32 = 0x4daafc;
/// The checkerboard behind a picture, seen where it is transparent.
pub const CHECKER_DARK: u32 = 0x2b2b2b;
pub const CHECKER_LIGHT: u32 = 0x3a3a3a;
pub const TOAST_BG: u32 = 0x1f1f1f;
/// The backdrop of every modal `Dialog` and sheet: black at 30 %.
pub const OVERLAY: u32 = 0x0000004D;

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    // The family the text system itself gives for the system font: the kit swaps in another family when this one has
    // no bold face.
    let text_system = cx.text_system();
    let system_family = text_system.get_font_for_id(text_system.resolve_font(&font(".SystemUIFont"))).map(|f| f.family);
    Theme::update(cx, |t| {
        if let Some(family) = system_family {
            t.font_family = family;
        }
        // The editor draws with the window's own colours, not with the kit theme's editor keys. The indent
        // guides are the kit's `border`, which already comes out as the wanted #404040.
        let style = &mut Arc::make_mut(&mut t.highlight_theme).style;
        style.editor_background = Some(rgb(BG_MAIN).into());
        style.editor_foreground = None;
        style.editor_active_line = Some(rgb(LINE_CURRENT).into());
        style.editor_line_number = None;
        style.editor_active_line_number = None;
        style.editor_invisible = None;
        t.colors.background = rgb(BG_MAIN).into();
        t.colors.foreground = rgb(FG).into();
        t.colors.border = rgb(WIDGET_BORDER).into();
        t.colors.title_bar_border = rgb(BORDER).into();
        // The kit's tooltips paint with these two (`widget`).
        t.colors.popover = rgb(WIDGET_BG).into();
        t.colors.overlay = rgba(OVERLAY).into();
        t.colors.sidebar = rgb(BG_CHROME).into();
        t.colors.sidebar_border = rgb(BORDER).into();
        t.colors.list = rgb(BG_CHROME).into();
        t.colors.list_active = rgb(LIST_ACTIVE).into();
        t.colors.list_hover = rgb(LIST_HOVER).into();
        t.colors.primary = rgb(ACCENT).into();
        t.colors.primary_hover = rgb(PRIMARY_BUTTON_HOVER).into();
        t.colors.primary_active = rgb(ACCENT).into();
        t.colors.primary_foreground = rgb(0xffffff).into();
        // A ghost button hovers with `accent` at half strength in the dark theme, presses with `button_active`
        // (toolbar.hover / toolbar.active).
        t.colors.accent = rgba(TOOLBAR_HOVER_KIT).into();
        t.colors.button_active = rgba(TOOLBAR_ACTIVE).into();
        t.colors.ring = rgb(ACCENT).into();
        t.colors.muted_foreground = rgb(FG_MUTED).into();
        t.colors.danger_foreground = rgb(ERROR).into();
        // The kit's Primary button reads these (accent, hover #026EC1).
        t.colors.button_primary = rgb(ACCENT).into();
        t.colors.button_primary_hover = rgb(PRIMARY_BUTTON_HOVER).into();
        t.colors.button_primary_active = rgb(ACCENT).into();
        t.colors.button_primary_foreground = rgb(0xffffff).into();
        // The kit's diff paints the changed part of a line with these two at 0.3, which comes out as the
        // `diff.*` text colours (#9CCC2C33, #FF000033).
        t.colors.success = rgba(0x9CCC2CAA).into();
        t.colors.danger = rgba(0xFF0000AA).into();
        t.colors.muted = rgb(CODE_BLOCK).into();
        t.colors.selection = rgb(SELECTION).into();
        t.colors.caret = rgb(CURSOR).into();
        // An idle window repaints nothing.
        t.cursor_blink = CursorBlink::steady();
    });
    // The update has just given the Markdown preview its code block colour from `muted`. Changed after it, without
    // `Theme::sync_base`, `muted` reaches the compare view and not the preview.
    Theme::global_mut(cx).colors.muted = rgb(DIFF_MISSING_KIT).into();
}

/// Terminal selection (`term.sel`), focused and not.
pub const TERM_SEL: u32 = 0x264f78ff;
pub const TERM_SEL_INACTIVE: u32 = 0x264f7880;
pub const TERM_CURSOR_INACTIVE: u32 = 0x5a5a5a;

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

/// The line on top of a panel's active tab: accent in the active panel, the border colour in the others.
pub fn tab_top_line(in_active_panel: bool) -> u32 {
    if in_active_panel { ACCENT } else { BORDER }
}

/// The first installed family wins.
const FONT_FAMILIES: [&str; 5] = ["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono", "Menlo", "Consolas"];

/// The mono font: the terminal's text and the paths in toasts.
pub fn mono_font(window: &Window) -> Font {
    let installed = window.text_system().all_font_names();
    let family = FONT_FAMILIES.iter().find(|family| installed.iter().any(|name| name == *family));
    font(*family.unwrap_or(&FONT_FAMILIES[0]))
}
