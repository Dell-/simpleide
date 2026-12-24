//! The question before an agent touches a terminal the user opened.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use agent_link::{Call, ClientId};
use contract::{Notice, NoticeAction, NoticeKey, NoticeRun, TerminalTarget, Tone};
use gpui_kit::App;

use crate::tools::answer;
use crate::{AgentsWindow, Place};

/// No answer for so long is a no. An agent gives up a call after a minute or later.
pub(crate) const PATIENCE: Duration = Duration::from_secs(50);
/// The question shows the whole text, so one that is longer as shown is not asked about: the toast would leave the window.
const LONGEST_TEXT: usize = 400;
const LONGEST_NAME: usize = 40;
/// Between two questions: a second click meant for the last one must not answer the next.
const PAUSE: Duration = Duration::from_millis(1500);
/// A press sooner than this was not made after reading.
const SOONEST: Duration = Duration::from_secs(1);
/// The pause after a question that ended without a yes, doubled with each one more.
const REFUSED: Duration = Duration::from_secs(30);
const MOST_DOUBLED: u32 = 5;

pub(crate) enum Wish {
    /// Holds until the terminal or the connection closes.
    Read,
    /// Counts once, as closing does.
    Type {
        text: String,
        enter: bool,
    },
    Close,
}

/// What the user said, for each connection and terminal.
#[derive(Default)]
pub(crate) struct Permissions {
    may_read: Vec<(ClientId, TerminalTarget)>,
    /// Not asked for again: an agent could go on asking until the user presses the wrong button.
    may_not_read: Vec<(ClientId, TerminalTarget)>,
    asked: Option<Question>,
    last: u64,
    /// No question before this, whoever asks.
    pause: Option<Instant>,
    /// Questions in a row that ended without a yes.
    refused: u32,
}

/// One at a time in a window, so that each is seen whole.
struct Question {
    number: u64,
    client: ClientId,
    key: NoticeKey,
}

impl Permissions {
    pub(crate) fn may_read(&self, client: ClientId, target: &TerminalTarget) -> bool {
        self.may_read.iter().any(|(of, terminal)| *of == client && terminal == target)
    }

    /// The connection has ended. Its question, if any, is to be closed.
    pub(crate) fn forget(&mut self, client: ClientId, now: Instant) -> Option<NoticeKey> {
        self.may_read.retain(|(of, _)| *of != client);
        self.may_not_read.retain(|(of, _)| *of != client);
        let asked = self.asked.take_if(|asked| asked.client == client)?;
        self.rest(End::Refused, now);
        Some(asked.key)
    }

    /// All connections have ended. The count goes on: the clock of an old question must not close a new one.
    pub(crate) fn end(&mut self, now: Instant) -> Option<NoticeKey> {
        self.may_read.clear();
        self.may_not_read.clear();
        let asked = self.asked.take()?;
        self.rest(End::Refused, now);
        Some(asked.key)
    }

    /// The question, if it still waits; then it no longer does.
    fn close(&mut self, number: u64) -> Option<NoticeKey> {
        self.asked.take_if(|asked| asked.number == number).map(|asked| asked.key)
    }

    fn rest(&mut self, end: End, now: Instant) {
        let pause = match end {
            End::Allowed => {
                self.refused = 0;
                PAUSE
            }
            End::TooSoon => PAUSE,
            End::Refused => {
                self.refused += 1;
                REFUSED * 2u32.pow((self.refused - 1).min(MOST_DOUBLED))
            }
        };
        self.pause = Some(now + pause);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Allowed,
    TooSoon,
    Refused,
}

/// Asks the user and goes on with `then` after a yes; else the agent is told no.
pub(crate) fn ask(
    window: &Rc<AgentsWindow>,
    place: &Place,
    (target, label): (TerminalTarget, String),
    wish: Wish,
    call: Call,
    then: impl FnOnce(Call, &mut App) + 'static,
    cx: &mut App,
) {
    let client = call.client;
    let asked_at = cx.background_executor().now();
    let mut held = window.permissions.borrow_mut();
    let refused = match &wish {
        Wish::Read if held.may_not_read.iter().any(|(of, terminal)| *of == client && *terminal == target) => {
            Some("The user does not allow you to read this terminal.".into())
        }
        Wish::Type { text, enter } => cannot_type(text, *enter),
        _ => None,
    };
    let left = held.pause.map(|pause| pause.saturating_duration_since(asked_at)).filter(|left| !left.is_zero());
    let refused = refused.or_else(|| match (&held.asked, left) {
        (Some(_), _) => Some("The user is asked about something else now. Try again later.".into()),
        (None, Some(left)) => {
            Some(format!("The user cannot be asked again so soon. Try in {} seconds.", left.as_secs() + 1))
        }
        (None, None) => None,
    });
    if let Some(why) = refused {
        return answer(call, Err(why), cx);
    }
    held.last += 1;
    let number = held.last;
    drop(held);

    let name = window.clients.borrow().get(&client).cloned().unwrap_or_else(|| "An agent".into());
    let reads = matches!(wish, Wish::Read);
    let waits = Rc::new(RefCell::new(Some((call, then))));
    let button = |label: &str, allowed: bool| {
        let (window, waits, target) = (Rc::downgrade(window), waits.clone(), target.clone());
        let run = NoticeRun::new(move |cx| {
            let Some(window) = window.upgrade() else { return };
            let mut held = window.permissions.borrow_mut();
            if held.close(number).is_none() {
                return;
            }
            let now = cx.background_executor().now();
            let end = match allowed {
                true if now.duration_since(asked_at) < SOONEST => End::TooSoon,
                true => End::Allowed,
                false => End::Refused,
            };
            held.rest(end, now);
            if reads && end != End::TooSoon {
                let list = if allowed { &mut held.may_read } else { &mut held.may_not_read };
                list.push((client, target.clone()));
            }
            drop(held);
            let Some((call, then)) = waits.take() else { return };
            match end {
                End::Allowed => then(call, cx),
                End::TooSoon => {
                    answer(call, Err("The user pressed before the question could be read. Ask again.".into()), cx)
                }
                End::Refused => answer(call, Err("The user said no.".into()), cx),
            }
        });
        NoticeAction { label: label.into(), primary: false, run }
    };
    let actions = vec![button("Allow", true), button("Don't Allow", false)];
    let key = place.ports.notices.post(notice(&name, &label, &wish, actions), cx);
    window.permissions.borrow_mut().asked = Some(Question { number, client, key });

    let (window, notices) = (Rc::downgrade(window), place.ports.notices.clone());
    cx.spawn(async move |cx| {
        cx.background_executor().timer(PATIENCE).await;
        cx.update(|cx| {
            let Some(window) = window.upgrade() else { return };
            let mut held = window.permissions.borrow_mut();
            let Some(key) = held.close(number) else { return };
            held.rest(End::Refused, cx.background_executor().now());
            drop(held);
            notices.dismiss(key, cx);
            if let Some((call, _)) = waits.take() {
                answer(call, Err("The user did not answer the question. Ask them in the chat first.".into()), cx);
            }
        });
    })
    .detach();
}

/// Why the text cannot be typed into a terminal of the user, whatever they would say.
fn cannot_type(text: &str, enter: bool) -> Option<String> {
    if text.is_empty() && !enter {
        return Some("There is nothing to type.".into());
    }
    // The terminal may drop one of these, and the shell may make more of a tab than the text shown.
    if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r')) {
        return Some("Control characters are not typed into a terminal of the user.".into());
    }
    // A letter that is not ASCII can be twice as wide.
    let width: usize = typed(text).chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
    (width > LONGEST_TEXT).then(|| {
        format!(
            "The user has to see the text before it is typed in their terminal, so it may have {LONGEST_TEXT} characters, \
             each that is not ASCII counted twice."
        )
    })
}

/// The title is ours alone: the name is what the agent says of itself, and could finish the sentence in its own way. It
/// comes last, on its own line.
fn notice(name: &str, label: &str, wish: &Wish, actions: Vec<NoticeAction>) -> Notice {
    let (what, detail) = match wish {
        Wish::Read => (
            "read",
            "All its text, also what scrolled away and what comes, until the terminal is closed or the agent leaves."
                .into(),
        ),
        Wish::Type { text, enter: true } if text.is_empty() => {
            ("press Enter in", "Only Enter: it runs what is already on the line.".into())
        }
        Wish::Type { text, enter: true } => ("type in", format!("This text, then Enter:\n{}", typed(text))),
        Wish::Type { text, enter: false } => ("type in", format!("This text, without Enter:\n{}", typed(text))),
        Wish::Close => ("close", "What runs in it ends.".into()),
    };
    // The user may have pasted it.
    let label = visible(label);
    let name: String = name.chars().filter(|c| !matches!(c, '"' | '\u{201c}'..='\u{201f}')).collect();
    let name: String = visible(&name).chars().take(LONGEST_NAME).collect();
    Notice {
        title: format!("Allow an agent to {what} \"{label}\"?"),
        detail: format!("{detail}\nIt calls itself \"{name}\"."),
        path: None,
        // Not for the typed text: the frame shortens a path, and the user would allow another text than is typed.
        detail_path: None,
        tone: Tone::Warning,
        actions,
    }
}

/// The text as the question shows it. One of blanks only would look like nothing, yet each of them is a key.
fn typed(text: &str) -> String {
    if !text.trim().is_empty() {
        return visible(text);
    }
    let blank = |c| match c {
        ' ' => SPACE.into(),
        '\n' | '\r' => LINE_END.into(),
        c => c.escape_unicode().to_string(),
    };
    text.chars().map(blank).collect()
}

/// The text with what the user would not see made visible.
fn visible(text: &str) -> String {
    let mut shown = String::new();
    for c in text.chars() {
        match c {
            '\n' | '\r' => shown.push(LINE_END),
            c if hidden(c) => shown.extend(c.escape_unicode()),
            c => shown.push(c),
        }
    }
    shown
}

const LINE_END: char = '\u{23ce}';
const SPACE: char = '\u{2423}';

/// Characters that draw nothing, turn the direction of the text or draw over the one before, as `escape_debug` knows them,
/// the blanks that count as letters or symbols, the few that are as wide as a word, and the sign that stands for the end of a line here.
fn hidden(c: char) -> bool {
    let escaped = c.escape_debug().count() > 2;
    escaped
        || c.is_control()
        || matches!(
            c,
            LINE_END | '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{2e3a}' | '\u{2e3b}' | '\u{3164}' | '\u{fdfa}'
                ..='\u{fdfd}' | '\u{ffa0}'
        )
}
