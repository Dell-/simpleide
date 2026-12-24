//! The kit's `InputHighlighter` over `editor::highlight`: the highlighter picked for a file, built-in or
//! contributed, coloured by class only for the lines the kit paints.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::LazyLock;

use contract::Contributions;
use editor::highlight::{
    self, Candidate, Checkpoints, FileTypes, LONG_LINE, Language, LineHighlight, LineState, Span,
};
use editor_points::Highlighter;
use gpui_kit::component::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope, RopeExt,
};
use gpui_kit::{Context, HighlightStyle, SharedString, Window};

static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(highlight::languages);

/// The highlighter of a file: a built-in language or one a component contributes.
#[derive(Clone, Copy)]
pub(crate) enum Picked {
    Builtin(&'static Language),
    Contributed(Highlighter),
}

impl Picked {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Builtin(language) => language.name,
            Self::Contributed(highlighter) => highlighter.name,
        }
    }

    pub(crate) fn make(self) -> Box<dyn LineHighlight> {
        match self {
            Self::Builtin(language) => Box::new(language),
            Self::Contributed(highlighter) => Box::new(Contributed((highlighter.make)())),
        }
    }
}

/// A contributed highlighter behind the engine's line contract.
struct Contributed(Box<dyn editor_points::LineHighlight>);

impl LineHighlight for Contributed {
    fn initial(&self) -> LineState {
        LineState(self.0.initial().0)
    }

    fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState {
        if text.len() > LONG_LINE {
            return state;
        }
        let mut own = Vec::new();
        let next = self.0.line(text, editor_points::LineState(state.0), &mut own);
        // A contributor's mistake must not end the program: the large view cuts the text at these places.
        let mut end = 0;
        own.retain(|span| {
            let fits = span.range.start >= end && text.get(span.range.clone()).is_some();
            if fits {
                end = span.range.end;
            }
            fits
        });
        spans.extend(own.into_iter().map(|span| Span { range: span.range, class: span.class }));
        LineState(next.0)
    }
}

/// The highlighter for `file_name`: among the window's contributions and the built-in list, the more specific file
/// type, then a contribution.
pub(crate) fn pick(file_name: &str, contributions: &Contributions) -> Option<Picked> {
    let contributed = contributions.of::<editor_points::Highlighter>();
    let candidates: Vec<Candidate> = contributed
        .iter()
        .map(|h| FileTypes { names: h.files.names, extensions: h.files.extensions })
        .map(|files| Candidate { files, contributed: true })
        .chain(LANGUAGES.iter().map(|l| Candidate { files: l.files, contributed: false }))
        .collect();
    let index = highlight::pick(file_name, &candidates)?;
    Some(match contributed.get(index) {
        Some(highlighter) => Picked::Contributed(*highlighter),
        None => Picked::Builtin(&LANGUAGES[index - contributed.len()]),
    })
}

/// The built-in highlighter that the info string of a Markdown fence names.
pub(crate) fn of_fence(info: &str) -> Option<Picked> {
    highlight::of_fence(info, &LANGUAGES).map(|index| Picked::Builtin(&LANGUAGES[index]))
}

/// The factory the kit calls when it needs a highlighter; the language name it passes is ignored.
pub(crate) fn factory(picked: Picked) -> InputHighlighterFactory {
    Rc::new(move |_| Some(Box::new(RuleHighlighter::new(picked)) as Box<dyn InputHighlighter>))
}

/// The same colours for a whole text at once, as the compare view asks: byte ranges into `text`.
pub(crate) fn runs(picked: Picked, text: &str) -> Vec<(Range<usize>, HighlightStyle)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let highlight = picked.make();
    let painted = Checkpoints::new(highlight.initial()).paint(
        highlight.as_ref(),
        &|line| lines[line].trim_end_matches('\r'),
        0,
        lines.len(),
    );
    let mut start = 0;
    let mut runs = Vec::new();
    for (line, spans) in lines.iter().zip(painted) {
        runs.extend(spans.into_iter().map(|span| (start + span.range.start..start + span.range.end, theme::syntax_style(span.class))));
        start += line.len() + 1;
    }
    runs
}

struct RuleHighlighter {
    name: &'static str,
    highlight: Box<dyn LineHighlight>,
    text: Rope,
    checkpoints: RefCell<Checkpoints>,
}

impl RuleHighlighter {
    fn new(picked: Picked) -> RuleHighlighter {
        let highlight = picked.make();
        let checkpoints = RefCell::new(Checkpoints::new(highlight.initial()));
        RuleHighlighter { name: picked.name(), highlight, text: Rope::new(), checkpoints }
    }

    /// The styled runs of the bytes `range` of the text.
    fn runs(&self, range: Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        let total = self.text.len();
        let (start, end) = (range.start.min(total), range.end.min(total));
        if start >= end {
            return vec![(range.clone(), HighlightStyle::default())];
        }
        let first = self.text.offset_to_point(start).row;
        let last = self.text.offset_to_point(end - 1).row;
        let mut checkpoints = self.checkpoints.borrow_mut();
        let from = checkpoints.start_for(first).line;
        let lines: Vec<String> = (from..=last).map(|line| self.line_text(line)).collect();
        let painted = checkpoints.paint(self.highlight.as_ref(), &|line| lines[line - from].as_str(), first, last - first + 1);

        let mut runs = Vec::new();
        let mut at = start;
        for (offset, spans) in painted.iter().enumerate() {
            let line_start = self.text.line_start_offset(first + offset);
            for span in spans {
                let (s, e) = ((line_start + span.range.start).max(start), (line_start + span.range.end).min(end));
                if s >= e || s < at {
                    continue;
                }
                if s > at {
                    runs.push((at..s, HighlightStyle::default()));
                }
                runs.push((s..e, theme::syntax_style(span.class)));
                at = e;
            }
        }
        if at < end {
            runs.push((at..end, HighlightStyle::default()));
        }
        if end < range.end {
            runs.push((end..range.end, HighlightStyle::default()));
        }
        runs
    }

    fn line_text(&self, line: usize) -> String {
        let mut text = self.text.slice_line(line).to_string();
        while text.ends_with('\r') {
            text.pop();
        }
        text
    }
}

impl InputHighlighter for RuleHighlighter {
    fn language(&self) -> SharedString {
        self.name.into()
    }

    fn update(&mut self, edit: Option<InputEdit>, text: &Rope, _folding: bool, _: &mut Window, _: &mut Context<EditorState>) {
        self.text = text.clone();
        let checkpoints = self.checkpoints.get_mut();
        match edit {
            Some(edit) => checkpoints.edit(text.offset_to_point(edit.start_byte).row),
            None => *checkpoints = Checkpoints::new(self.highlight.initial()),
        }
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        self.runs(range.clone())
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

#[cfg(feature = "test-support")]
pub(crate) fn line_colors(picked: Option<Picked>, text: &Rope, count: usize) -> Vec<Vec<(String, gpui_kit::Hsla)>> {
    let Some(picked) = picked else { return Vec::new() };
    let mut highlighter = RuleHighlighter::new(picked);
    highlighter.text = text.clone();
    (0..count.min(text.lines_len()))
        .map(|line| {
            let start = text.line_start_offset(line);
            let shown = highlighter.line_text(line);
            let runs = highlighter.runs(start..start + shown.len());
            runs.into_iter()
                .filter_map(|(run, style)| Some((shown[run.start - start..run.end - start].to_string(), style.color?)))
                .collect()
        })
        .collect()
}

/// The runs the editor paints for the bytes `range` of `text` with the built-in language of `file_name`, with the
/// colour of each, for the behaviour tests.
#[cfg(feature = "test-support")]
pub fn highlight_runs(file_name: &str, text: &str, range: Range<usize>) -> Vec<(Range<usize>, Option<gpui_kit::Hsla>)> {
    let Some(picked) = pick(file_name, &Contributions::new(Vec::new())) else { return Vec::new() };
    let mut highlighter = RuleHighlighter::new(picked);
    highlighter.text = Rope::from(text);
    highlighter.runs(range).into_iter().map(|(run, style)| (run, style.color)).collect()
}
