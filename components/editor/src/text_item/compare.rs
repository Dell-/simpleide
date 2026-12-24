//! The compare view of a text tab: the disk's version beside the text of the tab, read-only. It is read by
//! the tab's look at the disk, so an open view follows the file and its left side is what Overwrite replaces.

use std::borrow::Cow;
use std::fs;
use std::future::Future;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use contract::{CivilTime, Weekday};
use editor::compare;
use editor::disk::Seen;
use editor::file::{self, OpenReason, Opened};
use editor::reload::{self, Found};
use editor::save::SaveMode;
use editor::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{DiffDecoration, DiffFile, DiffState};
#[cfg(feature = "test-support")]
use gpui_kit::component::diff::{DiffMode, DiffSide};
use gpui_kit::component::input::Rope;
use gpui_kit::*;
use workbench::project_text;

use super::TextView;
use super::saving::By;
use crate::diff_view;
use crate::highlighter::{self, Picked};
#[cfg(feature = "test-support")]
use crate::notice_bar::lead_style;
use crate::notice_bar::{notice_bar, to_the_edges};

/// A read that takes longer shows the loading bar.
const SIGN_AFTER: Duration = Duration::from_millis(300);

pub(super) enum Compare {
    /// Asked for: the text stays on screen until the disk's version is read.
    Reading { slow: bool, _sign: Task<()> },
    Shown(Box<Shown>),
}

pub(super) struct Shown {
    /// The version of the file at the left.
    seen: Seen,
    /// The text of the tab at the right.
    edits: Rope,
    header: SharedString,
    diff: Entity<DiffState>,
    marked: Vec<DiffDecoration>,
}

/// What a look at the disk needs to read for the view.
pub(super) struct Wanted {
    shown: Option<(Seen, Rope)>,
    edits: Rope,
    name: String,
    highlighter: Option<Picked>,
}

pub(super) enum Read {
    /// The bytes shown, perhaps written again.
    Same(Seen),
    Version {
        seen: Seen,
        edits: Rope,
        files: Vec<DiffFile>,
        highlighter: Option<Picked>,
        marked: Vec<DiffDecoration>,
    },
    Failed {
        toast: text::Toast,
        gone: bool,
    },
}

impl Wanted {
    /// None when the view already shows both texts. Blocking: `disk_read` and `patching` are where a test holds the
    /// two long steps.
    pub(super) async fn read(
        self,
        path: &Path,
        disk_read: impl Future<Output = ()>,
        patching: impl Future<Output = ()>,
    ) -> Option<Read> {
        let same_edits = self.shown.as_ref().is_some_and(|(_, edits)| *edits == self.edits);
        if same_edits && self.shown.as_ref().is_some_and(|(seen, _)| reload::look(path, seen) == Found::Unchanged) {
            return None;
        }
        disk_read.await;
        let shown = path.display().to_string();
        let failed = |reason| {
            let toast = text::cannot_compare(&shown, reason);
            Some(Read::Failed { toast, gone: reason == OpenReason::Gone })
        };
        let (disk, seen) = match file::open(path) {
            Ok(Opened::Text { text, seen, .. }) => (text, seen),
            Ok(Opened::Large(reason)) => {
                let bytes = fs::metadata(path).map_or(0, |meta| meta.len());
                return Some(Read::Failed { toast: text::too_large_to_compare(&shown, reason, bytes), gone: false });
            }
            Ok(Opened::Image) => return failed(OpenReason::NotText),
            Err(error) => return failed(error.reason),
        };
        if same_edits && self.shown.is_some_and(|(shown, _)| shown.hash == seen.hash) {
            return Some(Read::Same(seen));
        }
        let edits = self.edits.to_string();
        if compare::too_long_to_show(&disk) || compare::too_long_to_show(&edits) {
            return Some(Read::Failed { toast: text::too_long_a_line_to_compare(&shown), gone: false });
        }
        patching.await;
        let (files, marked) = match diff_view::diff(&disk, &edits, &self.name, self.highlighter, |text| Cow::Borrowed(text)) {
            Ok(diff) => diff,
            Err(error) => {
                log::warn!("no compare view of {shown}: {error}");
                return failed(OpenReason::NotText);
            }
        };
        Some(Read::Version { seen, edits: self.edits, files, highlighter: self.highlighter, marked })
    }
}

impl TextView {
    pub(super) fn shown(&self) -> Option<&Shown> {
        match &self.compare {
            Some(Compare::Shown(shown)) => Some(shown),
            _ => None,
        }
    }

    pub(super) fn reading_takes_long(&self) -> bool {
        matches!(self.compare, Some(Compare::Reading { slow: true, .. }))
    }

    /// Reads the disk's version and shows it beside the text.
    pub(super) fn open_compare(&mut self, cx: &mut Context<Self>) {
        // The click closed the toast that asked.
        self.conflict = None;
        if self.compare.is_none() {
            let sign = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SIGN_AFTER).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(Compare::Reading { slow, .. }) = &mut this.compare {
                        *slow = true;
                        cx.notify();
                    }
                });
            });
            self.compare = Some(Compare::Reading { slow: false, _sign: sign });
        }
        self.look_at_disk(cx);
    }

    /// The text of the tab, drawn or not.
    pub(super) fn edits(&self, cx: &App) -> Rope {
        let edits = self.editor.as_ref().map(|editor| editor.read(cx).text().clone());
        edits.unwrap_or_else(|| Rope::from(self.undrawn.as_ref().unwrap_or(&self.saved).as_ref()))
    }

    pub(super) fn wanted_by_compare(&self, path: &Path, cx: &App) -> Option<Wanted> {
        let shown = match self.compare.as_ref()? {
            Compare::Reading { .. } => None,
            Compare::Shown(shown) => Some((shown.seen.clone(), shown.edits.clone())),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let highlighter = highlighter::pick(&name, &self.ports.contributions);
        Some(Wanted { shown, edits: self.edits(cx), name, highlighter })
    }

    pub(super) fn follow_compare(&mut self, read: Option<Read>, cx: &mut Context<Self>) {
        // Typed while the disk was read: that answer is not shown, the next look has the text.
        if let Some(Read::Version { edits, .. }) = &read
            && *edits != self.edits(cx)
        {
            self.look_again = true;
            return;
        }
        // Left while the disk was read.
        let Some(open) = &mut self.compare else { return };
        match read {
            None => {}
            Some(Read::Same(seen)) => {
                if let Compare::Shown(shown) = open {
                    shown.header = header(&self.ports.clock, &seen);
                    shown.seen = seen;
                    cx.notify();
                }
            }
            Some(Read::Version { seen, edits, files, highlighter: picked, marked }) => {
                let asked = matches!(open, Compare::Reading { .. });
                let diff = match open {
                    Compare::Shown(shown) => {
                        shown.diff.update(cx, |state, cx| state.set_files(files, cx));
                        shown.diff.clone()
                    }
                    Compare::Reading { .. } => diff_view::state(files, picked, cx),
                };
                let header = header(&self.ports.clock, &seen);
                *open = Compare::Shown(Box::new(Shown { seen, edits, header, diff, marked }));
                // Asked while the view was being read: its Overwrite would replace any version.
                if asked {
                    self.withdraw_question(cx);
                }
                cx.notify();
            }
            Some(Read::Failed { toast, gone }) => {
                let asked = matches!(open, Compare::Reading { .. });
                self.end_compare(cx);
                // A file deleted under an open view is said by the tab's mark and bar.
                if asked || !gone {
                    self.failures.push(self.ports.notices.post(crate::error_notice(toast), cx));
                    self.ask_overwrite(false, cx);
                }
            }
        }
    }

    /// Back to the text, which takes the keys again.
    pub(super) fn end_compare(&mut self, cx: &mut Context<Self>) {
        if self.compare.take().is_some() {
            // A toast posted over the view points at its buttons.
            self.withdraw_question(cx);
            self.refocus = true;
            cx.notify();
        }
    }

    /// Writes the text shown over the version shown, and over no other; during a save, once it has ended.
    pub(super) fn overwrite_shown(&mut self, cx: &mut Context<Self>) {
        if let Some(saving) = &mut self.saving {
            saving.then_overwrite_shown = true;
            return;
        }
        let Some(shown) = self.shown() else { return };
        let seen = shown.seen.clone();
        // An input method changes the text with no event: the view is brought up to date instead.
        if shown.edits != self.edits(cx) {
            self.look_at_disk(cx);
            return;
        }
        self.request_save(SaveMode::Checked, By::User, Some(seen), Vec::new(), cx);
    }

    pub(super) fn focus_compare(&self, window: &mut Window, cx: &mut App) {
        if let Some(shown) = self.shown() {
            theme::focus_while_drawing(&shown.diff.focus_handle(cx), window, cx);
        }
    }

    fn compare_notice(&self) -> (String, &'static str) {
        text::comparing(&self.path.file_name().unwrap_or_default().to_string_lossy())
    }

    pub(super) fn compare_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let shown = self.shown()?;
        let (lead, rest) = self.compare_notice();
        let buttons = div()
            .flex()
            .flex_none()
            .gap(px(8.))
            .child(
                Button::new("compare-overwrite")
                    .primary()
                    .h(px(28.))
                    .label(text::OVERWRITE)
                    .on_click(cx.listener(|this, _, _, cx| this.overwrite_shown(cx))),
            )
            .child(
                Button::new("compare-back")
                    .secondary()
                    .h(px(28.))
                    .label(text::BACK_TO_EDITING)
                    .on_click(cx.listener(|this, _, _, cx| this.end_compare(cx))),
            );
        let header =
            diff_view::sides(("compare-on-disk", shown.header.clone()), ("compare-your-edits", text::YOUR_EDITS.into()));
        let column = div().flex().flex_col().flex_1().min_h_0();
        Some(
            to_the_edges(column)
                .child(notice_bar((IconName::GitCompare, theme::FG), lead, rest, Some(buttons.into_any_element())))
                .child(header)
                .child(diff_view::view(&shown.diff, &shown.marked, false)),
        )
    }
}

fn header(clock: &contract::Clock, seen: &Seen) -> SharedString {
    let changed = seen.stamp.modified.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let then = clock.civil(i64::try_from(changed).unwrap_or(i64::MAX));
    text::on_disk(&project_text::changed_when(civil(clock.civil(clock.now())), civil(then))).into()
}

fn civil(time: CivilTime) -> project_text::CivilTime {
    let weekday = match time.weekday {
        Weekday::Monday => project_text::Weekday::Monday,
        Weekday::Tuesday => project_text::Weekday::Tuesday,
        Weekday::Wednesday => project_text::Weekday::Wednesday,
        Weekday::Thursday => project_text::Weekday::Thursday,
        Weekday::Friday => project_text::Weekday::Friday,
        Weekday::Saturday => project_text::Weekday::Saturday,
        Weekday::Sunday => project_text::Weekday::Sunday,
    };
    let CivilTime { year, month, day, hour, minute, .. } = time;
    project_text::CivilTime { year, month, day, weekday, hour, minute }
}

/// What the view hands to the kit and draws around it, for the behaviour tests.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnCompare {
    /// The lead of the notice and its colour: a test reads no colour of painted text.
    pub lead: (String, Option<Hsla>),
    pub header: (String, String),
    pub split: bool,
    pub additions: usize,
    pub deletions: usize,
    /// Side, first line, last line and background of each marked run.
    pub marked: Vec<(DiffSide, usize, usize, Hsla)>,
    /// The first line of the right side on screen.
    pub top: Option<usize>,
}

#[cfg(feature = "test-support")]
impl TextView {
    pub fn compared(&self, cx: &App) -> Option<DrawnCompare> {
        let shown = self.shown()?;
        let state = shown.diff.read(cx);
        let file = state.files().first()?;
        let marked = shown.marked.iter().filter_map(|mark| {
            let lines = mark.range();
            Some((lines.side(), lines.start(), lines.end(), mark.background()?))
        });
        Some(DrawnCompare {
            lead: (self.compare_notice().0, lead_style().color),
            header: (shown.header.to_string(), text::YOUR_EDITS.to_string()),
            split: state.mode() == DiffMode::Split,
            additions: file.additions(),
            deletions: file.deletions(),
            marked: marked.collect(),
            top: state.top_visible_line(DiffSide::Modified).map(|position| position.line()),
        })
    }
}
