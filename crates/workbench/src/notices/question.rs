//! The question after a crash: what one part's programs left running, one toast per part.

use super::Notices;
use crate::label_of;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    BringBack,
    EndThem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftRow {
    pub label: String,
    /// The program that still runs in it.
    pub detail: Option<String>,
    /// The part's own words after it.
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderRows {
    /// None when it is not known.
    pub folder: Option<String>,
    /// Empty when the part cannot be asked: the folder stands for itself.
    pub rows: Vec<LeftRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The asked part's name: its one question, and the toasts' order.
    pub part: String,
    /// The part's words for how many run; none for a part that is off.
    pub kept_running: Option<String>,
    pub folders: Vec<FolderRows>,
    pub returns: Returns,
    /// Set by `Notices::fail` only.
    pub failed: Option<String>,
}

/// Which of the programs Bring Back can bring back, and why none when none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Returns {
    /// `opens` are the folders that open in a window of their own.
    All { opens: Vec<String> },
    Some,
    /// The component of this name is off.
    Off(String),
    CannotRun(String),
    /// The part's half of the sentence (`contract::Left::stays`).
    Stays(String),
    /// No component has a name, or several reasons meet.
    NoneOfThem,
}

impl Returns {
    /// The line that says what the buttons do.
    pub fn muted_line(&self) -> String {
        let ends = "End Them ends their programs.";
        let they = match self {
            Returns::All { opens } => {
                let windows = match opens.as_slice() {
                    [] => String::new(),
                    [folder] => format!("; {folder} opens in its own window"),
                    _ => "; the other folders open in their own windows".into(),
                };
                return format!("Bring Back puts them in their panels and tabs{windows}. {ends}");
            }
            Returns::Some => {
                return "Bring Back puts those with a name in their panels and tabs; the others stay here. \
                        End Them ends the programs of all."
                    .into();
            }
            Returns::Off(component) => format!("{component} is off, so they"),
            Returns::CannotRun(component) => format!("{component} cannot run, so they"),
            Returns::Stays(why) => format!("{why}, so they"),
            Returns::NoneOfThem => "They".into(),
        };
        format!("{they} cannot be brought back. {ends}")
    }

    /// End Them is always offered.
    pub fn bring_back(&self) -> bool {
        matches!(self, Returns::All { .. } | Returns::Some)
    }
}

/// A folder's line and the rows drawn under it.
pub type DrawnFolder<'a> = (Option<&'a str>, &'a [LeftRow]);

const DRAWN_ROWS: usize = 4;
/// The rows and the folders' lines above them: what fits the smallest window.
const DRAWN_LINES: usize = 6;

impl Question {
    pub fn title(&self) -> String {
        format!("simple-ide closed unexpectedly; {}.", self.kept_running.as_deref().unwrap_or("programs kept running"))
    }

    /// The folders with the rows that are drawn, and the line for those that are not.
    pub fn drawn(&self) -> (Vec<DrawnFolder<'_>>, Option<String>) {
        let (mut rows, mut lines, mut more) = (DRAWN_ROWS, DRAWN_LINES, 0);
        let (mut folders, mut programs) = (Vec::new(), Vec::new());
        for folder in &self.folders {
            // A folder without rows is a row itself; one with rows has its own line above them.
            let size = folder.rows.len().max(1);
            let above = usize::from(!folder.rows.is_empty());
            let taken = size.min(rows).min(lines.saturating_sub(above));
            let shown = taken.min(folder.rows.len());
            if taken > 0 {
                folders.push((folder.folder.as_deref(), &folder.rows[..shown]));
                lines -= taken + above;
            }
            rows -= taken;
            more += size - taken;
            programs.extend(folder.rows[shown..].iter().filter_map(|row| row.detail.as_deref()));
        }
        let named = if programs.is_empty() { String::new() } else { format!(": {}", programs.join(", ")) };
        (folders, (more > 0).then(|| format!("and {more} more{named}")))
    }
}

impl Notices {
    /// Shows the part's question, in place of the one it has, whose failure stays said.
    pub fn ask(&mut self, mut question: Question) {
        // The rows are what foreign programs and a file on disk say.
        if let Returns::All { opens } = &mut question.returns {
            for folder in opens {
                *folder = label_of(folder);
            }
        }
        for folder in &mut question.folders {
            folder.folder = folder.folder.as_deref().map(label_of);
            for row in &mut folder.rows {
                row.label = label_of(&row.label);
                row.detail = row.detail.as_deref().map(label_of);
                row.note = row.note.as_deref().map(label_of);
            }
        }
        match self.questions.binary_search_by(|shown| shown.part.cmp(&question.part)) {
            Ok(at) => {
                question.failed = self.questions[at].failed.take();
                self.questions[at] = question;
            }
            Err(at) => self.questions.insert(at, question),
        }
    }

    pub fn questions(&self) -> &[Question] {
        &self.questions
    }

    pub fn fail(&mut self, part: &str, answer: Answer, reason: &str) {
        let action = match answer {
            Answer::BringBack => "bring them back",
            Answer::EndThem => "end them",
        };
        if let Some(question) = self.questions.iter_mut().find(|question| question.part == part) {
            question.failed = Some(format!("Cannot {action}: {}.", label_of(reason).trim_end_matches('.')));
        }
    }

    pub fn answered(&mut self, part: &str) {
        self.questions.retain(|question| question.part != part);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Notice;

    fn row(label: &str, detail: Option<&str>) -> LeftRow {
        LeftRow { label: label.into(), detail: detail.map(Into::into), note: None }
    }

    fn folder(name: &str, rows: Vec<LeftRow>) -> FolderRows {
        FolderRows { folder: Some(name.into()), rows }
    }

    fn question(part: &str, rows: Vec<LeftRow>) -> Question {
        Question {
            part: part.into(),
            kept_running: Some("2 terminals kept running".into()),
            folders: vec![folder("~/x", rows)],
            returns: Returns::Some,
            failed: None,
        }
    }

    fn parts(notices: &Notices) -> Vec<&str> {
        notices.questions().iter().map(|q| q.part.as_str()).collect()
    }

    // Breaks: the toasts in the order asked; a second toast for a part.
    #[test]
    fn there_is_one_question_per_part_in_name_order() {
        let mut notices = Notices::default();
        notices.ask(question("Terminal", vec![row("bash 1", None)]));
        notices.ask(question("Editor", Vec::new()));
        notices.ask(question("Terminal", vec![row("bash 2", None)]));
        assert_eq!(parts(&notices), ["Editor", "Terminal"]);
        assert_eq!(notices.questions()[1].folders[0].rows, [row("bash 2", None)]);
        notices.answered("Editor");
        assert_eq!(parts(&notices), ["Terminal"]);
    }

    // Breaks: errors push the question out, and nobody asks about those programs again.
    #[test]
    fn notices_past_the_cap_leave_the_question() {
        let mut notices = Notices::default();
        notices.ask(question("Terminal", Vec::new()));
        for title in ["a", "b", "c", "d"] {
            notices.push(Notice { id: 0, title: title.into(), detail: String::new(), path: None, detail_path: None });
        }
        assert_eq!(parts(&notices), ["Terminal"]);
    }

    #[test]
    fn the_first_line_says_what_happened_and_what_was_left() {
        assert_eq!(question("Terminal", Vec::new()).title(), "simple-ide closed unexpectedly; 2 terminals kept running.");
    }

    // Breaks: a number, or "terminals", for a part of which nothing runs.
    #[test]
    fn a_part_that_is_off_says_that_programs_kept_running() {
        let mut asked = question("Terminal", Vec::new());
        asked.kept_running = None;
        assert_eq!(asked.title(), "simple-ide closed unexpectedly; programs kept running.");
    }

    // Breaks: Bring Back promised for all when some cannot return, or a button that goes without a word.
    #[test]
    fn the_muted_line_says_what_the_buttons_do_and_why_none_can_return() {
        let all = |opens: &[&str]| Returns::All { opens: opens.iter().map(|&of| of.into()).collect() };
        let ends = "End Them ends their programs.";
        let cases = [
            (all(&[]), format!("Bring Back puts them in their panels and tabs. {ends}")),
            (all(&["~/q"]), format!("Bring Back puts them in their panels and tabs; ~/q opens in its own window. {ends}")),
            (
                all(&["~/q", "~/r"]),
                format!("Bring Back puts them in their panels and tabs; the other folders open in their own windows. {ends}"),
            ),
            (
                Returns::Some,
                "Bring Back puts those with a name in their panels and tabs; the others stay here. \
                 End Them ends the programs of all."
                    .into(),
            ),
            (Returns::Off("Terminal".into()), format!("Terminal is off, so they cannot be brought back. {ends}")),
            (Returns::CannotRun("Terminal".into()), format!("Terminal cannot run, so they cannot be brought back. {ends}")),
            (
                Returns::Stays("Another version of simple-ide started them".into()),
                format!("Another version of simple-ide started them, so they cannot be brought back. {ends}"),
            ),
            (Returns::NoneOfThem, format!("They cannot be brought back. {ends}")),
        ];
        for (returns, line) in cases {
            assert_eq!(returns.muted_line(), line);
            assert_eq!(returns.bring_back(), matches!(returns, Returns::All { .. } | Returns::Some));
        }
    }

    // Breaks: a toast taller than the window; a count that includes the drawn rows.
    #[test]
    fn four_rows_are_drawn_over_the_folders_and_the_rest_are_counted() {
        let rows: Vec<LeftRow> = (1..=3).map(|n| row(&format!("bash {n}"), None)).collect();
        let mut asked = question("Terminal", rows.clone());
        asked.folders.push(folder("~/y", rows.clone()));
        asked.folders.push(folder("~/z", Vec::new()));
        let drawn = vec![(Some("~/x"), &rows[..]), (Some("~/y"), &rows[..1])];
        assert_eq!(asked.drawn(), (drawn, Some("and 3 more".into())));
    }

    // Breaks (bug): a folder's line not counted, so four folders push the first line out of the window; a program that
    // End Them ends and nobody names.
    #[test]
    fn a_folder_s_line_counts_and_the_programs_left_out_are_named() {
        let programs = ["cargo", "npm", "make", "vim", "top"];
        let mut asked = question("Terminal", Vec::new());
        asked.folders = programs.map(|p| folder(&format!("~/{p}"), vec![row("bash", Some(p))])).into();
        let (folders, more) = asked.drawn();
        assert_eq!((folders.len(), more.as_deref()), (3, Some("and 2 more: vim, top")));
        for folder in &mut asked.folders {
            folder.rows[0].detail = None;
        }
        assert_eq!(asked.drawn().1.as_deref(), Some("and 2 more"));
    }

    // Breaks: a part that is off lists a folder a line without end.
    #[test]
    fn a_folder_without_rows_counts_as_one_row() {
        let mut asked = question("Terminal", Vec::new());
        asked.folders = (1..=6).map(|n| folder(&format!("~/{n}"), Vec::new())).collect();
        let (folders, more) = asked.drawn();
        assert_eq!((folders.len(), more.as_deref()), (4, Some("and 2 more")));
    }

    // Breaks: an escape sequence or a title of a megabyte from a foreign program reaches the screen.
    #[test]
    fn foreign_text_loses_its_control_characters_and_is_cut() {
        let mut notices = Notices::default();
        let long = "a".repeat(300);
        let mut asked = question("Terminal", vec![row(&long, Some("sl\u{1b}ee\np"))]);
        asked.folders[0].folder = Some("~/\u{7}x".into());
        asked.folders[0].rows[0].note = Some(", in\n the background".into());
        asked.returns = Returns::All { opens: vec!["~/\u{7}q".into()] };
        notices.ask(asked);
        let shown = &notices.questions()[0].folders[0];
        assert_eq!(shown.folder.as_deref(), Some("~/x"));
        let note = Some(", in the background".into());
        assert_eq!(shown.rows, [LeftRow { note, ..row(&"a".repeat(256), Some("sleep")) }]);
        assert_eq!(notices.questions()[0].returns, Returns::All { opens: vec!["~/q".into()] });
    }

    // Breaks: the failure is lost when the rows are read again, or the question goes with it.
    #[test]
    fn a_failed_answer_keeps_the_question_and_says_why() {
        let mut notices = Notices::default();
        notices.ask(question("Terminal", Vec::new()));
        notices.fail("Terminal", Answer::EndThem, "a program ignores the signal");
        let failed = Some("Cannot end them: a program ignores the signal.");
        assert_eq!(notices.questions()[0].failed.as_deref(), failed);
        notices.ask(question("Terminal", Vec::new()));
        assert_eq!(notices.questions()[0].failed.as_deref(), failed);
        notices.fail("Terminal", Answer::BringBack, "no answer.");
        assert_eq!(notices.questions()[0].failed.as_deref(), Some("Cannot bring them back: no answer."));
    }
}
