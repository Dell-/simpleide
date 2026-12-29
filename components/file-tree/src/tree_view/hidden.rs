//! The hidden entries: shown and hidden again by the eye in the header.

use contract::settings::SettingsLevel;
use file_tree::{HideList, HideRules, HiddenBy};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex};

use super::*;
use crate::hidden_files::MadeIn;

pub(crate) const SHOW: &str = "Show Hidden Files";
pub(super) const ALWAYS_SHOW: &str = "Always Show";

/// What the menu's row does with the entries it is opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HideAct {
    /// They are hidden ones that the eye shows: the row says Always Show, else Hide.
    pub(super) shows: bool,
    /// Why it cannot be used.
    pub(super) off: Option<&'static str>,
}

/// What one act of the tree makes, to say which of it a rule hides.
pub(super) struct Made {
    /// The folder it was made in (absolute): with that one hidden, nothing is said.
    dir: PathBuf,
    done: &'static str,
    /// Relative to the open folder: what was made, and of its path the part that is hidden.
    hidden: Vec<(PathBuf, PathBuf)>,
}

impl Made {
    pub(super) fn new(dir: &Path, done: &'static str) -> Self {
        Self { dir: dir.to_path_buf(), done, hidden: Vec::new() }
    }
}

pub(super) fn slashed(path: &Path) -> String {
    path.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")
}

impl TreeView {
    /// `path` (absolute) stands on the disk now, perhaps not yet in the tree. A line tells of it when a rule hides it.
    pub(super) fn tell_if_hidden(&mut self, path: &Path, made: &mut Made, cx: &mut Context<Self>) {
        let (Some(path), Some(dir)) = (self.relative(path), self.relative(&made.dir)) else { return };
        let parts: Vec<_> = path.ancestors().filter(|part| !part.as_os_str().is_empty()).collect();
        let blamed = parts.iter().rev().find_map(|part| {
            let by = self.hidden.read(cx).rules().hidden_by(part, self.is_system_hidden(part))?;
            Some((part.to_path_buf(), by))
        });
        let Some((part, by)) = blamed.filter(|(part, _)| !dir.starts_with(part)) else { return };
        made.hidden.push((path, part));
        let text = match made.hidden.as_slice() {
            [(path, _)] => {
                let by = match by {
                    HiddenBy::Global(rule) | HiddenBy::Project(rule) => format!("the rule {}", rule.shown()),
                    HiddenBy::System => "the system's rule".to_owned(),
                };
                format!("“{}” is {}, and hidden by {by}.", slashed(path), made.done)
            }
            hidden => format!("{} entries are {}, and hidden.", hidden.len(), made.done),
        };
        let mut parts: Vec<_> = made.hidden.iter().map(|(_, part)| part.clone()).collect();
        parts.dedup();
        self.hidden.update(cx, |hidden, cx| hidden.tell_made(text, parts, cx));
    }

    /// Also of an entry that no listing has yet.
    pub(super) fn is_system_hidden(&self, path: &Path) -> bool {
        let by_name = path.file_name().and_then(|name| name.to_str()).is_some_and(file_tree::is_system_hidden_name);
        by_name || self.tree.is_system_hidden(path)
    }

    /// The lists changed: the rows follow, and a change of "Show everything" sets the eye.
    pub(super) fn follow_hidden(&mut self, cx: &mut Context<Self>) {
        let rules = self.acting_rules(cx);
        let everything = rules.show_everything();
        // While the user picks, all is shown.
        let turned = self.picking.is_none() && everything != self.tree.hide_rules().show_everything();
        self.tree.set_hide_rules(rules);
        if turned {
            self.tree.show_hidden(everything);
        }
        self.build_rows(cx);
        self.drop_stale_menu(false, cx);
        cx.notify();
    }

    /// Another window, git or a hand may have changed the lists while the window was not the active one.
    pub(super) fn read_lists_when_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._activation.is_none() {
            self._activation = Some(cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.hidden.update(cx, |hidden, cx| hidden.read(cx));
                }
            }));
            self.agents.update(cx, |agents, cx| agents.look_when_active(window, cx));
        }
    }

    pub(super) fn hidden_by(&self, path: &Path) -> Option<String> {
        Some(match self.tree.hidden_by(path)? {
            HiddenBy::Global(rule) => format!("Hidden by {} (Global)", rule.shown()),
            HiddenBy::Project(rule) => format!("Hidden by {} (this project)", rule.shown()),
            HiddenBy::System => "Hidden by the system's rule".to_string(),
        })
    }

    /// The entries an act on `path` covers, relative to the open folder.
    fn covered_inside(&self, path: &Path) -> Vec<PathBuf> {
        let covered = self.covered(path);
        covered.iter().filter_map(|path| path.strip_prefix(&self.root).ok()).map(Path::to_path_buf).collect()
    }

    pub(super) fn hide_act(&self, path: &Path, cx: &App) -> HideAct {
        let paths = self.covered_inside(path);
        let shows = !path.as_os_str().is_empty() && paths.iter().all(|path| self.tree.hides(path));
        let inside = |path: &PathBuf| path.parent().is_some_and(|above| self.tree.hides_any_part(above));
        let off = match () {
            () if path.as_os_str().is_empty() => Some("Not for the open folder itself."),
            () if paths.iter().any(inside) => Some("Inside a hidden folder."),
            () if self.with_acted(&paths, shows, cx).is_none() => Some("Its name cannot be in a list."),
            () => self.hidden.read(cx).project_off(),
        };
        HideAct { shows, off }
    }

    /// The project's list once `paths` are hidden, or shown.
    fn with_acted(&self, paths: &[PathBuf], shows: bool, cx: &App) -> Option<HideList> {
        // Not the tree's rules: a picker for every project leaves the project's list out of them.
        let rules = self.hidden.read(cx).rules();
        paths.iter().try_fold(rules.project().clone(), |project, path| {
            let rules = HideRules::new(rules.global().clone(), project);
            let by_system = self.is_system_hidden(path);
            if shows { rules.showing(path, by_system) } else { rules.hiding(path, by_system) }
        })
    }

    pub(super) fn hide_or_show(&mut self, path: &Path, cx: &mut Context<Self>) {
        let HideAct { shows, off: None } = self.hide_act(path, cx) else { return };
        self.put_on_list(&self.covered_inside(path), shows, cx);
    }

    pub(super) fn put_on_list(&mut self, paths: &[PathBuf], shows: bool, cx: &mut Context<Self>) {
        let Some(list) = self.with_acted(paths, shows, cx) else { return };
        let done = if shows { "always shown" } else { "hidden" };
        let text = match paths {
            [path] => format!("“{}” is {done} in this project.", slashed(path)),
            paths => format!("{} entries are {done} in this project.", paths.len()),
        };
        self.hidden.update(cx, |hidden, cx| hidden.change(MadeIn::Tree, SettingsLevel::Project, list, text, cx));
    }

    /// What Hide or Always Show did, or what was made and is hidden, until the next act of the menu or its x: with no timer, for the way back is in it.
    pub(super) fn hidden_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let said = self.hidden.read(cx).said_in(MadeIn::Tree)?;
        let (text, offers_undo) = (said.text.clone(), said.offers_undo());
        let made = said.made.clone();
        let can_show =
            !made.is_empty() && self.hidden.read(cx).project_off().is_none() && self.with_acted(&made, true, cx).is_some();
        let whole = text.clone();
        let link = |id: &'static str, label: &'static str| Button::new(id).link().text_size(px(12.)).label(label);
        let undo = link("tree-hidden-undo", "Undo").on_click(cx.listener(|this, _, window, cx| {
            window.focus(&this.focus, cx);
            this.hidden.update(cx, |hidden, cx| hidden.undo(cx));
        }));
        let always = link("tree-hidden-always", ALWAYS_SHOW).on_click(cx.listener(move |this, _, window, cx| {
            window.focus(&this.focus, cx);
            this.put_on_list(&made, true, cx);
        }));
        let show = link("tree-hidden-show", SHOW).on_click(cx.listener(|this, _, window, cx| {
            window.focus(&this.focus, cx);
            this.toggle_hidden(cx);
        }));
        let close = Button::new("tree-hidden-close")
            .ghost()
            .icon(Icon::new(Lucide::X))
            .accessibility_label("Close")
            .w(px(20.))
            .h(px(20.))
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.hidden.update(cx, |hidden, cx| hidden.dismiss(cx));
            }));
        let text = div()
            .id("tree-hidden-text")
            .test_support()
            .flex_1()
            .min_w_0()
            // The rule's name stands at the end; the tooltip has what is over three lines.
            .whitespace_normal()
            .line_clamp(3)
            .text_ellipsis()
            .child(text)
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
        let links = h_flex()
            .flex_wrap()
            .gap(px(12.))
            .children(offers_undo.then_some(undo))
            .children(can_show.then_some(always))
            .children((!self.tree.shows_hidden()).then_some(show));
        let line = v_flex()
            .id("tree-hidden-line")
            .test_support()
            .flex_none()
            .gap(px(2.))
            .px(px(theme::SIDEBAR_CONTENT_INSET))
            .py(px(6.))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .text_size(px(12.))
            .text_color(rgb(theme::FG))
            // A press here is not one below the rows.
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(h_flex().items_start().gap(px(4.)).child(text).child(close))
            .child(links);
        Some(line.into_any_element())
    }

    pub(crate) fn shows_hidden(&self) -> bool {
        self.tree.shows_hidden()
    }

    pub(crate) fn anything_hidden(&self) -> bool {
        self.anything_hidden
    }

    /// Reads nothing from the disk and leaves the folders as they are. The row at the top stays there; at the very start
    /// of the list the start does, or an entry that comes above it would not be seen.
    pub(crate) fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let from = self.top_index();
        let into_row = -offset.y - px(ROW_HEIGHT) * from as f32;
        let before = std::mem::take(&mut self.rows);
        self.tree.show_hidden(!self.tree.shows_hidden());
        self.build_rows(cx);
        if offset.y < px(0.) {
            let places: HashMap<&Path, usize> =
                self.rows.iter().enumerate().map(|(at, row)| (row.path.as_path(), at)).collect();
            if let Some(at) = before.iter().skip(from).find_map(|row| places.get(row.path.as_path())) {
                handle.set_offset(point(offset.x, -(px(ROW_HEIGHT) * *at as f32 + into_row)));
            }
        }
        cx.notify();
    }

    pub(super) fn top_index(&self) -> usize {
        (-self.scroll.0.borrow().base_handle.offset().y / px(ROW_HEIGHT)).max(0.) as usize
    }

    /// In place of the rows when all of the open folder's entries are hidden.
    pub(super) fn only_hidden_view(count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let show = Button::new("show-hidden")
            .link()
            .text_size(px(13.))
            .label(SHOW)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_hidden(cx)));
        v_flex()
            .id("tree-only-hidden")
            .test_support()
            .pt(px(12.))
            .gap(px(4.))
            .items_start()
            .child(muted_line(only_hidden(count)))
            .child(div().px(px(theme::SIDEBAR_CONTENT_INSET)).child(show))
    }
}
