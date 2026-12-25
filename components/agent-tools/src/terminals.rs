//! The tools on terminals. An agent uses those that agents opened freely, and the user's own when the user allows it.

use std::rc::Rc;
use std::time::Duration;

use agent_link::{Call, ClientId, Tool};
use contract::points::Running;
use contract::{
    DispatchOutcome, TerminalError, TerminalFacts, TerminalInput, TerminalOpening, TerminalTarget, dispatch_pair,
};
use gpui_kit::{App, AppContext as _};
use serde_json::{Value, json};

use crate::permission::{self, Wish};
use crate::tools::{answer, inside};
use crate::{AgentsWindow, Place};

const LIST: &str = "list_terminals";
const OPEN: &str = "open_terminal";
const READ: &str = "read_terminal";
const TYPE: &str = "send_terminal_input";
const WAIT: &str = "wait_for_terminal";
const CLOSE: &str = "close_terminal";

/// Open at once, for all agents of the window: each is a shell.
const MOST_OPEN: usize = 16;
const MOST_LINES: u64 = 1000;
const LINES: u64 = 200;
/// Seconds; an agent gives up a call after a minute or later.
const LONGEST_WAIT: u64 = 45;
const USUAL_WAIT: u64 = 30;
const LOOK: Duration = Duration::from_millis(200);
/// So many looks in a row without a program are its end: a command just typed has not started yet.
const QUIET: u32 = 5;
/// The shell writes its first output, or the terminal stops waiting for it, sooner than this.
const TYPED: Duration = Duration::from_secs(10);

pub(crate) fn list() -> Vec<Tool> {
    let id = json!({ "type": "integer", "description": "As list_terminals and open_terminal give it." });
    let lines = json!({ "type": "integer", "minimum": 1, "maximum": MOST_LINES, "description": "By default 200." });
    let input = |properties: Value, required: &[&str]| json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false });
    vec![
        Tool {
            name: LIST,
            description: "The terminals open in the user's Simple IDE window: id, title, folder, what runs in each and who \
                          opened it (null: the user). For the user's own, the other tools ask the user first. \
                          The user can take one that an agent opened (taken_by_user): then it can only be read.",
            input: input(json!({}), &[]),
            read_only: true,
            destructive: false,
        },
        Tool {
            name: OPEN,
            description: "Opens a terminal the user sees, as a tab in Simple IDE, and types a command into its shell. Use it \
                          for what the user should see or keep running, such as a server. Gives its id.",
            input: input(
                json!({
                    "command": { "type": "string", "description": "Typed with Enter; none: an empty prompt." },
                    "folder": { "type": "string", "description": "In the open folder, which is the default." },
                }),
                &[],
            ),
            read_only: false,
            destructive: true,
        },
        Tool {
            name: READ,
            description: "The last lines of a terminal, as plain text.",
            input: input(json!({ "id": id, "lines": lines }), &["id"]),
            read_only: true,
            destructive: false,
        },
        Tool {
            name: TYPE,
            description: "Types text into a terminal, with Enter after it unless enter is false. In a terminal of the user, \
                          the user sees the text first and allows it or not. In one the user has taken it \
                          waits until they give it back and types nothing: read it, then send again.",
            input: input(
                json!({ "id": id, "text": { "type": "string" }, "enter": { "type": "boolean" } }),
                &["id", "text"],
            ),
            read_only: false,
            destructive: true,
        },
        Tool {
            name: WAIT,
            description: "Waits until a text is among the last lines of a terminal, or no program \
                          runs in it any more, and gives the last lines. The command as it was typed counts as text too. \
                          No exit code is told, and a pause of the shell itself can look like the end: when it matters, let the \
                          command print a last line and wait for that.",
            input: input(
                json!({
                    "id": id,
                    "text": { "type": "string", "description": "None: only the end of the program is waited for." },
                    "seconds": { "type": "integer", "minimum": 1, "maximum": LONGEST_WAIT, "description": "By default 30." },
                }),
                &["id"],
            ),
            read_only: true,
            destructive: false,
        },
        Tool {
            name: CLOSE,
            description: "Closes a terminal and ends what runs in it. While the user has taken it, it waits until they \
                          give it back and closes nothing: call again.",
            input: input(json!({ "id": id }), &["id"]),
            read_only: false,
            destructive: true,
        },
    ]
}

/// Answers the call; one of another tool comes back.
pub(crate) fn run(window: &Rc<AgentsWindow>, place: &Place, call: Call, cx: &mut App) -> Option<Call> {
    match call.tool.as_str() {
        LIST => show_list(window, place, call, cx),
        OPEN => open(window, place, call, cx),
        READ | TYPE | WAIT | CLOSE => touch(window, place, call, cx),
        _ => return Some(call),
    }
    None
}

const KEPT: &str = "Nothing was done: the user keeps this terminal as their own now. The next call asks them first.";

fn words(error: TerminalError) -> String {
    match error {
        TerminalError::Unavailable => "This window has no terminals.".into(),
        TerminalError::Gone => "This terminal is closed.".into(),
        TerminalError::Busy => {
            "The user has taken this terminal and did not give it back. You can read it, open another one, \
                                or ask the user in the chat to press Return to Agent."
                .into()
        }
        TerminalError::GivenBack => {
            "Nothing was done: the user had this terminal and has given it back. Read it, then call again.".into()
        }
        TerminalError::Refused(why) => why,
    }
}

/// The open terminals with the numbers the agents know them by: one is never given again.
fn known(window: &AgentsWindow, place: &Place, cx: &App) -> Result<Vec<(u64, TerminalFacts)>, String> {
    let facts = place.ports.terminals.list(cx).map_err(words)?;
    let mut ids = window.terminals.borrow_mut();
    ids.retain(|(_, target)| facts.iter().any(|facts| facts.target == *target));
    let number = |facts: TerminalFacts| {
        let id = ids.iter().find(|(_, target)| *target == facts.target).map(|(id, _)| *id).unwrap_or_else(|| {
            let id = window.last_terminal.get() + 1;
            window.last_terminal.set(id);
            ids.push((id, facts.target.clone()));
            id
        });
        (id, facts)
    };
    Ok(facts.into_iter().map(number).collect())
}

fn named(window: &AgentsWindow, place: &Place, call: &Call, cx: &App) -> Result<TerminalFacts, String> {
    let id = call.arguments["id"].as_u64().ok_or("Give the id of the terminal.")?;
    known(window, place, cx)?
        .into_iter()
        .find(|(known, _)| *known == id)
        .map(|(_, facts)| facts)
        .ok_or("No open terminal has this id: list_terminals gives those there are.".into())
}

fn touch(window: &Rc<AgentsWindow>, place: &Place, call: Call, cx: &mut App) {
    let asked = named(window, place, &call, cx).and_then(|facts| Ok((wish(&call)?, facts)));
    let (wish, facts) = match asked {
        Ok(asked) => asked,
        Err(why) => return answer(call, Err(why), cx),
    };
    let reads = matches!(wish, Wish::Read);
    if facts.opened_by.is_some() || (reads && window.permissions.borrow().may_read(call.client, &facts.target)) {
        return act(window, place, call, facts.target, Duration::ZERO, cx);
    }
    let (of, there, target) = (Rc::downgrade(window), place.clone(), facts.target.clone());
    let asked = cx.background_executor().now();
    let then = move |call, cx: &mut App| {
        let spent = cx.background_executor().now().duration_since(asked);
        if let Some(window) = of.upgrade() {
            act(&window, &there, call, target, spent, cx);
        }
    };
    permission::ask(window, place, (facts.target, facts.label), wish, call, then, cx);
}

/// What the call wants, its arguments checked, so that the user is not asked for what cannot be done.
fn wish(call: &Call) -> Result<Wish, String> {
    let arguments = &call.arguments;
    number(arguments, "lines", LINES, MOST_LINES)?;
    number(arguments, "seconds", USUAL_WAIT, LONGEST_WAIT)?;
    match call.tool.as_str() {
        TYPE => {
            let text = arguments["text"].as_str().ok_or("Give the text.")?.to_string();
            let enter = match &arguments["enter"] {
                Value::Null => true,
                value => value.as_bool().ok_or("enter is true or false.")?,
            };
            Ok(Wish::Type { text, enter })
        }
        CLOSE => Ok(Wish::Close),
        _ => Ok(Wish::Read),
    }
}

/// Does what is allowed, in this very terminal; the user took `spent` to allow it.
fn act(window: &Rc<AgentsWindow>, place: &Place, call: Call, target: TerminalTarget, spent: Duration, cx: &mut App) {
    match wish(&call) {
        Err(why) => answer(call, Err(why), cx),
        Ok(Wish::Read) if call.tool == WAIT => wait(window, place, call, target, spent, cx),
        Ok(Wish::Read) => read(place, call, &target, cx),
        Ok(wish) => match change(place, &wish, &target, cx) {
            Err(TerminalError::Busy) => ask_back(window, place, call, target, spent, cx),
            done => answer(call, done.map(String::from).map_err(words), cx),
        },
    }
}

fn change(place: &Place, wish: &Wish, target: &TerminalTarget, cx: &mut App) -> Result<&'static str, TerminalError> {
    let terminals = &place.ports.terminals;
    match wish {
        Wish::Read => Ok("Nothing to do."),
        Wish::Type { text, enter } => {
            if !text.is_empty() {
                terminals.paste(target, text, cx)?;
            }
            if *enter {
                terminals.enter(target, cx)?;
            }
            Ok("Typed.")
        }
        Wish::Close => terminals.close(target, cx).map(|()| "The terminal is closed."),
    }
}

/// The user has taken the terminal: they see that it is asked for, and the call waits until they give it back. It does nothing
/// then: the user may have left a line there, or stopped the agent meanwhile.
fn ask_back(
    window: &Rc<AgentsWindow>,
    place: &Place,
    call: Call,
    target: TerminalTarget,
    spent: Duration,
    cx: &mut App,
) {
    let name = window.clients.borrow().get(&call.client).cloned();
    let (window, place) = (Rc::downgrade(window), place.clone());
    let looks = permission::PATIENCE.saturating_sub(spent).as_millis() / LOOK.as_millis();
    cx.spawn(async move |cx| {
        let mut why = words(TerminalError::Busy);
        for _ in 0..looks {
            cx.background_executor().timer(LOOK).await;
            let asked = cx.update(|cx| {
                // The agent left, or the tools were switched off: nobody waits.
                let window = window.upgrade()?;
                let here = window.is_on() && window.clients.borrow().get(&call.client) == name.as_ref();
                if !here {
                    return None;
                }
                // No text only asks. A yes: another call has heard of the return, or the user keeps the terminal.
                Some(match place.ports.terminals.paste(&target, "", cx) {
                    Err(TerminalError::Busy) => None,
                    Err(why) => Some(words(why)),
                    Ok(()) if is_users(&place, &target, cx) => Some(KEPT.into()),
                    Ok(()) => Some(words(TerminalError::GivenBack)),
                })
            });
            let Some(asked) = asked else { return };
            if let Some(told) = asked {
                why = told;
                break;
            }
        }
        cx.update(|cx| answer(call, Err(why), cx));
    })
    .detach();
}

fn is_users(place: &Place, target: &TerminalTarget, cx: &App) -> bool {
    let rows = place.ports.terminals.list(cx).unwrap_or_default();
    rows.iter().any(|facts| facts.target == *target && facts.opened_by.is_none())
}

/// Whether the agent may still read it: the user may have started the shell again, or the agent may be gone.
fn may_read(
    window: &AgentsWindow,
    place: &Place,
    client: ClientId,
    target: &TerminalTarget,
    cx: &App,
) -> Result<(), String> {
    let rows = place.ports.terminals.list(cx).map_err(words)?;
    let facts = rows.iter().find(|facts| facts.target == *target).ok_or(words(TerminalError::Gone))?;
    if facts.opened_by.is_some() || window.permissions.borrow().may_read(client, target) {
        Ok(())
    } else {
        Err("This terminal is the user's.".into())
    }
}

fn number(arguments: &Value, name: &str, usual: u64, most: u64) -> Result<u64, String> {
    match &arguments[name] {
        Value::Null => Ok(usual),
        value => value
            .as_u64()
            .filter(|number| (1..=most).contains(number))
            .ok_or(format!("{name} is a whole number from 1 to {most}.")),
    }
}

fn show_list(window: &AgentsWindow, place: &Place, call: Call, cx: &App) {
    let rows = match known(window, place, cx) {
        Ok(rows) => rows,
        Err(why) => return answer(call, Err(why), cx),
    };
    let rows: Vec<_> = rows
        .into_iter()
        .map(|(id, facts)| (id, place.ports.terminals.running(&facts.target, cx).ok(), facts))
        .collect();
    // Asking the system what runs takes a moment.
    cx.background_spawn(async move {
        let row = |(id, probe, facts): (u64, Option<contract::points::BusyProbe>, TerminalFacts)| {
            let (running, program) = match probe.map(|probe| probe()) {
                Some(Running::Idle) => (json!(false), None),
                Some(Running::Front(name) | Running::Background(name)) => (json!(true), name),
                Some(Running::Unknown) | None => (Value::Null, None),
            };
            json!({
                "id": id, "title": facts.label, "folder": facts.folder.to_string_lossy(), "running": running,
                "program": program, "opened_by": facts.opened_by, "taken_by_user": facts.user_has_it,
            })
        };
        let rows: Vec<Value> = rows.into_iter().map(row).collect();
        call.answer(&Ok(json!({ "terminals": rows }).to_string()));
    })
    .detach();
}

fn open(window: &Rc<AgentsWindow>, place: &Place, call: Call, cx: &mut App) {
    let text = |name: &str| match &call.arguments[name] {
        Value::Null => Ok(None),
        value => value.as_str().map(|text| Some(text.to_string())).ok_or(format!("{name} is a text.")),
    };
    let (line, folder) = match text("command").and_then(|line| Ok((line.unwrap_or_default(), text("folder")?))) {
        Ok(asked) => asked,
        Err(why) => return answer(call, Err(why), cx),
    };
    let name = window.clients.borrow().get(&call.client).cloned();
    let (window, place, root) = (window.clone(), place.clone(), place.folder.clone());
    let folder = cx.background_spawn(async move {
        let folder = inside(&root, folder.as_deref().unwrap_or("."))?;
        if folder.is_dir() { Ok(folder) } else { Err(format!("{} is not a folder.", folder.display())) }
    });
    cx.spawn(async move |cx| {
        let folder = folder.await;
        cx.update(|cx| {
            let opened = folder.and_then(|folder| {
                let here = window.place.borrow().as_ref().is_some_and(|now| now.folder == place.folder);
                if !here || !window.is_on() || window.clients.borrow().get(&call.client) != name.as_ref() {
                    return Err("The window has another folder now, or the agent tools were switched off.".into());
                }
                let open = known(&window, &place, cx)?.iter().filter(|(_, facts)| facts.opened_by.is_some()).count();
                if open >= MOST_OPEN {
                    return Err(format!("{open} terminals of agents are open. Close one with close_terminal first."));
                }
                let (issuer, permit) = dispatch_pair();
                let by = Some(name.unwrap_or_else(|| "an agent".into()));
                let opening = TerminalOpening { folder, input: TerminalInput::Typed(line), by };
                let (target, receipt) = place.ports.terminals.open(opening, permit, cx).map_err(words)?;
                let rows = known(&window, &place, cx)?;
                let (id, _) = rows.into_iter().find(|(_, facts)| facts.target == target).ok_or("It closed at once.")?;
                Ok((id, issuer, receipt))
            });
            match opened {
                Err(why) => answer(call, Err(why), cx),
                Ok((id, issuer, receipt)) => {
                    // Until the command is typed; the issuer would take it back.
                    std::thread::spawn(move || {
                        let typed = receipt.wait_timeout(TYPED);
                        drop(issuer);
                        call.answer(&match typed {
                            Some(DispatchOutcome::Dispatched) => Ok(json!({ "id": id }).to_string()),
                            // The terminal gave the grant up.
                            Some(DispatchOutcome::Refused(_)) => Err(format!(
                                "The command was not typed: the terminal {id} did not start or was closed, or the user \
                                 took it first. list_terminals tells which."
                            )),
                            _ => Err(format!("The terminal {id} is open, but the command was not typed.")),
                        });
                    });
                }
            }
        });
    })
    .detach();
}

fn read(place: &Place, call: Call, target: &TerminalTarget, cx: &App) {
    let lines = number(&call.arguments, "lines", LINES, MOST_LINES);
    let reader = lines.and_then(|lines| place.ports.terminals.read(target, lines as usize, cx).map_err(words));
    match reader {
        Ok(reader) => cx.background_spawn(async move { call.answer(&Ok(reader())) }).detach(),
        Err(why) => answer(call, Err(why), cx),
    }
}

fn wait(window: &Rc<AgentsWindow>, place: &Place, call: Call, target: TerminalTarget, spent: Duration, cx: &App) {
    let seconds = number(&call.arguments, "seconds", USUAL_WAIT, LONGEST_WAIT).unwrap_or(USUAL_WAIT);
    let seconds = seconds.min(permission::PATIENCE.as_secs().saturating_sub(spent.as_secs())).max(1);
    let text = call.arguments["text"].as_str().filter(|text| !text.is_empty()).map(String::from);
    let (window, place) = (Rc::downgrade(window), place.clone());
    cx.spawn(async move |cx| {
        let looks = u128::from(seconds) * 1000 / LOOK.as_millis();
        let (mut quiet, mut last) = (0, String::new());
        for _ in 0..looks {
            let asked = cx.update(|cx| {
                let window = window.upgrade().ok_or("The window is closed.")?;
                may_read(&window, &place, call.client, &target, cx)?;
                let terminals = &place.ports.terminals;
                let reader = terminals.read(&target, LINES as usize, cx).map_err(words)?;
                Ok((reader, terminals.running(&target, cx).map_err(words)?))
            });
            let (reader, probe) = match asked {
                Ok(asked) => asked,
                Err(why) => return cx.update(|cx| answer(call, Err(why), cx)),
            };
            let idle;
            (last, idle) = cx.background_spawn(async move { (reader(), probe() == Running::Idle) }).await;
            quiet = if idle { quiet + 1 } else { 0 };
            let found = text.as_ref().is_some_and(|text| last.contains(text));
            if found || quiet == QUIET {
                let told = json!({ "ended_by": if found { "text" } else { "no program runs" }, "text": last });
                return cx.update(|cx| answer(call, Ok(told.to_string()), cx));
            }
            cx.background_executor().timer(LOOK).await;
        }
        let told = json!({ "ended_by": "time", "text": last });
        cx.update(|cx| answer(call, Ok(told.to_string()), cx));
    })
    .detach();
}
