//! One row of the tree: its measures, what it draws and what it says under the pointer.

use file_tree::{Hidden, Message, broken_link_tooltip, cannot_read, link_tooltip, only_hidden};
use file_tree_points::StateKind;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, h_flex};

use super::*;
use crate::file_icon;

pub(super) const ROW_HEIGHT: f32 = 24.;
// The row's layout: the label starts after the indent, the twistie box and the gap; the icons of a link and of
// an open file end it.
const ROW_INSET: f32 = 38.;
const INDENT: f32 = 19.;
const TWISTIE: f32 = 16.;
const GAP: f32 = 4.;
const END_ICON: f32 = 14.;
const END_MARGIN: f32 = 4.;
const LABEL_SIZE: f32 = 13.;
const CHEVRON: f32 = 14.;
const LOCK: f32 = 14.;
const GUIDE: f32 = 1.;
const BAR: f32 = 3.;
/// How strong the icons of a hidden entry are.
const HIDDEN_ICONS: f32 = 0.6;

impl TreeView {
    /// What the row says under the pointer: its path when the label is cut, a link's target and its state.
    pub(super) fn row_tooltip(&self, row: &Row, has_tab: bool, window: &Window) -> Option<String> {
        if row.message.is_some() {
            return link_text(row);
        }
        let state = self.states.of(&row.path).map(|state| state.words.to_string());
        let path = self.label_is_cut(row, has_tab, window).then(|| {
            row.path.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")
        });
        let hidden = (row.hidden == Hidden::Listed).then(|| self.hidden_by(&row.path)).flatten();
        let lines: Vec<_> = path.into_iter().chain(link_text(row)).chain(state).chain(hidden).chain(self.pick_off_words(row)).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// The label is wider than the room its row leaves it, so the row shows "…". The list reports its width once it
    /// has been laid out; before that nothing is cut.
    fn label_is_cut(&self, row: &Row, has_tab: bool, window: &Window) -> bool {
        let Some(size) = self.scroll.0.borrow().last_item_size else { return false };
        let ends = if self.picking.is_some() { 1 } else { usize::from(row.hidden == Hidden::Listed) + usize::from(has_tab) };
        let icons = usize::from(row.target.is_some()) + ends;
        let ends = icons as f32 * (GAP + END_ICON + END_MARGIN);
        let room = size.item.width - px(2. * theme::SIDEBAR_CONTENT_INSET + name_x(row.depth) + ends);
        let style = window.text_style();
        let run = TextRun {
            len: row.name.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(row.name.clone().into(), px(LABEL_SIZE), &[run], None);
        shaped.width > room
    }

    /// `outlined` is the row that carries the focus outline, none while the tree has no focus.
    pub(super) fn render_row(
        &self,
        index: usize,
        outlined: Option<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &self.rows[index];
        let menu_open = self.menu.as_ref().is_some_and(|open| open.path == row.path);
        let marked = self.marked.contains(&row.path);
        let message = row.message.is_some();
        let unreadable = matches!(row.message, Some(Message::CannotRead(_)));
        let hidden = row.hidden != Hidden::No;
        let broken = row.kind == EntryKind::BrokenLink;
        let state_colour = self.states.of(&row.path).map(|state| state_colour(state.kind));
        let selected_bg = if outlined.is_some() { theme::LIST_ACTIVE } else { theme::LIST_INACTIVE };
        let label = div()
            .id(("name", index))
            .test_support()
            .flex_1()
            .min_w_0()
            .truncate()
            .child(label(row))
            .when(message, |d| d.italic())
            .when_some(state_colour.filter(|_| !message && !broken), |d, colour| d.text_color(rgb(colour)));
        let link = link_text(row).map(|_| {
            let icon = if broken { Lucide::Link2Off } else { Lucide::Link };
            end_icon(("link", index), icon, if broken { theme::ERROR } else { theme::FG_MUTED })
        });
        let has_tab = self.has_tab(row);
        let shown = has_tab && self.is_shown(row);
        let colour = match () {
            () if broken || unreadable => theme::ERROR,
            () if hidden || message => theme::FG_MUTED,
            () if has_tab => theme::FG_STRONG,
            () => theme::FG,
        };
        #[cfg(feature = "test-support")]
        self.mark_lookups.set(self.mark_lookups.get() + 1);
        let picking = self.picking.is_some();
        let open_mark = (has_tab && !picking).then(|| end_icon(("open-mark", index), Lucide::Bookmark, theme::FG_STRONG));
        // In a picker each row has its eye.
        let pick_mark = (picking && !message).then(|| {
            let icon = if hidden { Lucide::EyeOff } else { Lucide::Eye };
            let faint = self.pick_off(row).is_some();
            let mark = end_icon(("pick-mark", index), icon, theme::FG_MUTED);
            div().flex_none().when(faint, |place| place.opacity(HIDDEN_ICONS)).child(mark)
        });
        let hidden_mark = (row.hidden == Hidden::Listed && !picking)
            .then(|| end_icon(("hidden-mark", index), Lucide::EyeOff, theme::FG_MUTED));
        let lane = SharedString::from(format!("row-lane-{index}"));
        let card = h_flex()
            .id(("row", index))
            .test_support()
            .relative()
            .h(px(ROW_HEIGHT))
            .w_full()
            .rounded(px(4.))
            .pl(px(ROW_INSET + INDENT * row.depth as f32))
            .gap(px(GAP))
            .text_size(px(LABEL_SIZE))
            .text_color(rgb(colour))
            .when(row.selected || marked, |d| d.bg(rgb(selected_bg)))
            .when(!row.selected && !marked, |d| {
                d.group_hover(lane.clone(), |s| s.bg(rgb(theme::LIST_HOVER)))
            })
            .when(!row.selected && menu_open, |d| d.bg(rgb(theme::LIST_HOVER)))
            // Before the chevron and the icons: they are drawn over the guides.
            .children((0..row.depth).map(|level| guide(index, level)))
            .children(chevron(index, row))
            .child(
                box_icon(index, row, &self.ports)
                    .w(px(TWISTIE))
                    .flex_none()
                    .when(hidden, |d| d.opacity(HIDDEN_ICONS)),
            )
            .child(label)
            .children(link)
            .children(hidden_mark)
            .children(open_mark)
            .children(pick_mark)
            .when(outlined == Some(index), |d| d.child(theme::focus_outline(("focus-row", index))))
            .when(shown, |d| d.child(shown_bar(index)));
        // The row answers across the whole side bar, also beside its card.
        div()
            .id(lane.clone())
            .group(lane)
            .w_full()
            .px(px(theme::SIDEBAR_CONTENT_INSET))
            .cursor_pointer()
            .child(card)
            .when_some(self.row_tooltip(row, has_tab, window), |d, text| {
                d.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // The press neither focuses the tree nor selects: the menu keeps the focus it took.
                    window.prevent_default();
                    cx.stop_propagation();
                    this.open_menu(Some(index), event.position, MenuOpening::Pointer, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.swallow_click = this.closed_press.take() == Some(event.position);
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // As for a key: a reveal still waiting is over. The click may ask for one of its own.
                this.revealing = None;
                if this.picking.is_some() {
                    this.swallow_click = false;
                    this.pick_click(index, event, window, cx);
                } else if !std::mem::take(&mut this.swallow_click) && !this.mark(index, event.modifiers(), cx) {
                    this.click(index, event.click_count(), window, cx);
                }
            }))
            .into_any_element()
    }
}

fn state_colour(kind: StateKind) -> u32 {
    match kind {
        StateKind::Modified => theme::LINK,
        StateKind::Added => theme::GIT_ADDED,
        StateKind::Deleted => theme::ERROR,
        StateKind::Conflicted => theme::GIT_CONFLICTED,
        StateKind::Renamed => theme::GIT_RENAMED,
        StateKind::Untracked => theme::GIT_UNTRACKED,
        StateKind::Ignored => theme::GIT_IGNORED,
    }
}

/// The content of the row's 16 px box.
fn box_icon(index: usize, row: &Row, ports: &Ports) -> Div {
    if let Some(message) = row.message {
        let icon = if matches!(message, Message::CannotRead(_)) { Lucide::Lock } else { Lucide::EyeOff };
        return div().child(Icon::new(icon).w(px(LOCK)).h(px(LOCK)));
    }
    match (row.kind.is_folder(), row.expanded) {
        (true, expanded) => {
            let (id, icon) =
                if expanded { ("folder-open", Lucide::FolderOpen) } else { ("folder-closed", Lucide::Folder) };
            let icon = Icon::new(icon).w(px(TWISTIE)).h(px(TWISTIE)).text_color(rgb(theme::FOLDER_ICON));
            div().child(div().id((id, index)).test_support().child(icon))
        }
        (false, _) => {
            file_icon::choose(row, ports)
                .map_or_else(|| file_icon::plain(index, TWISTIE), |icon| file_icon::element(index, icon, TWISTIE))
        }
    }
}

fn chevron(index: usize, row: &Row) -> Option<impl IntoElement> {
    if row.message.is_some() || !row.kind.is_folder() {
        return None;
    }
    let icon = if row.expanded { IconName::ChevronDown } else { IconName::ChevronRight };
    let chevron = div()
        .id(("chevron", index))
        .test_support()
        .absolute()
        .left(px(ROW_INSET + INDENT * row.depth as f32 - GAP - CHEVRON))
        .top(px((ROW_HEIGHT - CHEVRON) / 2.))
        .when(row.hidden != Hidden::No, |d| d.opacity(HIDDEN_ICONS))
        .child(Icon::new(icon).w(px(CHEVRON)).h(px(CHEVRON)).text_color(rgb(theme::FG)));
    Some(chevron)
}

/// The line of `level`, under the middle of that level's box.
fn guide(index: usize, level: usize) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("guide-{index}-{level}")))
        .test_support()
        .absolute()
        .left(px(ROW_INSET + INDENT * level as f32 + TWISTIE / 2.))
        .top_0()
        .bottom_0()
        .w(px(GUIDE))
        .bg(rgb(theme::INDENT_GUIDE))
}

fn shown_bar(index: usize) -> impl IntoElement {
    div()
        .id(("shown-bar", index))
        .test_support()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(BAR))
        .bg(rgb(theme::FG_STRONG))
}

/// Where the icon of a row at `depth` starts, from the row's left edge.
pub(super) fn icon_x(depth: usize) -> f32 {
    ROW_INSET + INDENT * depth as f32
}

/// Where the name of a row at `depth` starts, from the row's left edge.
pub(super) fn name_x(depth: usize) -> f32 {
    ROW_INSET + INDENT * depth as f32 + TWISTIE + GAP
}

fn end_icon(id: (&'static str, usize), icon: Lucide, colour: u32) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .mr(px(END_MARGIN))
        .flex_none()
        .child(Icon::new(icon).w(px(END_ICON)).h(px(END_ICON)).text_color(rgb(colour)))
}

pub(super) fn label(row: &Row) -> String {
    match row.message {
        Some(Message::CannotRead(kind)) => cannot_read(kind),
        Some(Message::OnlyHidden(count)) => only_hidden(count),
        None => row.name.clone(),
    }
}

/// The tooltip of a link row.
fn link_text(row: &Row) -> Option<String> {
    let target = row.target.as_deref()?;
    Some(if row.kind == EntryKind::BrokenLink { broken_link_tooltip(target) } else { link_tooltip(target) })
}
