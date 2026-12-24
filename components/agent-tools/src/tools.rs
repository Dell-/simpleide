//! The tools: what an agent is told about each and what it does.

use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use agent_link::{Call, Tool};
use contract::{FileRequest, Opening, Routed, TextPosition};
use editor_points::Shown;
use gpui_kit::{App, AppContext as _};
use serde_json::{Value, json};

use crate::{AgentsWindow, terminals};

const WORKSPACE: &str = "get_workspace";
const SHOWN: &str = "get_open_file";
const OPEN: &str = "open_file";

pub(crate) fn list() -> Vec<Tool> {
    let nothing = json!({ "type": "object", "properties": {}, "additionalProperties": false });
    let read =
        |name, description| Tool { name, description, input: nothing.clone(), read_only: true, destructive: false };
    let mut tools = vec![
        read(WORKSPACE, "The folder open in the user's Simple IDE window and the version of the program."),
        read(
            SHOWN,
            "The file the user looks at in Simple IDE and what is selected in it, as on the screen, saved or not. Use it \
             when the user says \"this file\", \"here\" or \"the selected code\". Lines and columns count from 1, columns in \
             UTF-16 units. The text is null when a very long one is selected, and it can differ from the file on disk.",
        ),
        Tool {
            name: OPEN,
            description: "Shows a file of the open folder to the user in Simple IDE, at a line if one is given. It takes \
                          the place of the file shown this way before. It is refused while the user types in another file.",
            input: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Absolute, or relative to the open folder." },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 },
                },
                "required": ["path"],
                "additionalProperties": false,
            }),
            read_only: true,
            destructive: false,
        },
    ];
    tools.extend(terminals::list());
    tools
}

pub(crate) fn run(window: &Rc<AgentsWindow>, call: Call, cx: &mut App) {
    let Some(place) = window.place.borrow().clone() else { return };
    match call.tool.as_str() {
        WORKSPACE => {
            let told = json!({ "folder": place.folder.to_string_lossy(), "version": env!("CARGO_PKG_VERSION") });
            answer(call, Ok(told.to_string()), cx);
        }
        SHOWN => answer(call, Ok(shown(window.shown.borrow().as_ref()).to_string()), cx),
        OPEN => {
            let (path, at) = match asked(&call.arguments) {
                Ok(asked) => asked,
                Err(why) => return answer(call, Err(why), cx),
            };
            let (folder, window) = (place.folder.clone(), window.clone());
            let shown = window.shown.borrow().as_ref().map(|shown| shown.path.clone());
            let found = cx.background_spawn(async move { within(&folder, &path).map(|path| as_shown(path, shown)) });
            cx.spawn(async move |cx| {
                let found = found.await;
                cx.update(|cx| {
                    let outcome = found.and_then(|path| {
                        let request = FileRequest { opening: opening(&path, &window, cx)?, path, at };
                        match (place.ports.open_file)(request, cx) {
                            Routed::Editor => {
                                Ok("The editor opens the file. get_open_file tells what the user sees.".to_string())
                            }
                            Routed::Tree => Ok("The file is shown in the file tree.".to_string()),
                            Routed::Nowhere => Err("This window has nothing to show a file in.".to_string()),
                        }
                    });
                    answer(call, outcome, cx);
                });
            })
            .detach();
        }
        _ => {
            if let Some(call) = terminals::run(window, &place, call, cx) {
                answer(call, Err("This tool is not known.".into()), cx);
            }
        }
    }
}

/// How the file comes: in the place of the one shown before, unless the user types in another one. While the window is not
/// the active one nobody types there, and the focus goes to the file: left behind, it would be in a tab nobody sees.
fn opening(path: &Path, window: &AgentsWindow, cx: &App) -> Result<Opening, String> {
    let shown = window.shown.borrow();
    match shown.as_ref().filter(|shown| shown.focused && shown.path != path) {
        None => Ok(Opening::Preview),
        Some(_) if cx.active_window().is_none() => Ok(Opening::Reveal),
        Some(typed_in) => Err(format!(
            "Not opened: the user is typing in {}, and the file would take its place. Try again later or ask the user.",
            typed_in.path.display()
        )),
    }
}

pub(crate) fn answer(call: Call, outcome: Result<String, String>, cx: &App) {
    cx.background_spawn(async move { call.answer(&outcome) }).detach();
}

fn shown(shown: Option<&Shown>) -> Value {
    let Some(shown) = shown else { return json!({ "path": null, "selection": null }) };
    let place = |place: editor_points::Place| json!({ "line": place.line + 1, "column": place.character + 1 });
    let selection = shown.selection.as_ref().map(|selection| {
        json!({ "start": place(selection.start), "end": place(selection.end), "text": selection.text.as_deref() })
    });
    json!({ "path": shown.path.to_string_lossy(), "selection": selection })
}

fn asked(arguments: &Value) -> Result<(String, Option<TextPosition>), String> {
    let path = arguments["path"].as_str().filter(|path| !path.is_empty()).ok_or("Give the path of the file.")?;
    let number = |name: &str| match &arguments[name] {
        Value::Null => Ok(None),
        value => {
            let number = value.as_u64().and_then(|number| u32::try_from(number).ok()).filter(|number| *number > 0);
            number.map(Some).ok_or(format!("{name} is a whole number from 1."))
        }
    };
    let (line, column) = (number("line")?, number("column")?);
    Ok((path.to_string(), line.map(|line| TextPosition { line, column: column.unwrap_or(1) })))
}

/// The file inside the open folder, spelled as the window spells its files. A link that leads out is refused: the user
/// opened this folder to work with, not what lies outside it.
fn within(folder: &Path, asked: &str) -> Result<PathBuf, String> {
    let path = inside(folder, asked)?;
    if path.is_file() { Ok(path) } else { Err(format!("{asked} is not a file.")) }
}

/// The path the file is shown by, when the user opened it through a link: by its own it would count as another file.
fn as_shown(path: PathBuf, shown: Option<PathBuf>) -> PathBuf {
    let is_it = |shown: &PathBuf| {
        std::fs::canonicalize(shown).is_ok_and(|real| std::fs::canonicalize(&path).is_ok_and(|path| path == real))
    };
    shown.filter(is_it).unwrap_or(path)
}

/// What the name stands for inside the open folder, there on the disk.
pub(crate) fn inside(folder: &Path, asked: &str) -> Result<PathBuf, String> {
    let real_folder = std::fs::canonicalize(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let outside = || format!("{asked} is outside the open folder.");
    // By the name alone first: the disk is not asked for what lies outside, so the answer does not tell what is there.
    let named = plain(&folder.join(asked));
    if !named.starts_with(folder) && !named.starts_with(&real_folder) {
        return Err(outside());
    }
    let real = std::fs::canonicalize(&named).map_err(|error| format!("{asked}: {error}"))?;
    let inside = real.strip_prefix(&real_folder).map_err(|_| outside())?;
    // Joined with nothing, the folder would get a separator at its end.
    Ok(if inside.as_os_str().is_empty() { folder.to_path_buf() } else { folder.join(inside) })
}

/// The path without `.` and `..`, by its text.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(plain.pop()),
            part => plain.push(part),
        }
    }
    plain
}
