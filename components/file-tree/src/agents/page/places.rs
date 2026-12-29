//! Below the open row's buttons: where on this system the agent was looked for.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::*;
use terminal::lookup::{Step, System};

use super::words;
use crate::agents::{Agents, Known, Row, Shell};
use crate::page_look::{NARROW, muted};

/// The line that has the program in use.
enum Used {
    Paths,
    Place(usize),
    OtherPlaces,
}

pub(super) fn draw(known: &Known, row: &Row, agents: &Agents, window: &Window) -> Div {
    let system = System::running();
    let places = known.places(system);
    let used = match row {
        Row::Found(found) => {
            let var = |name: &str| agents.var(name);
            let home = agents.home();
            let listed = places.iter().position(|(place, _)| is_at(&found.file, place, home.as_deref(), &var));
            Some(match listed {
                Some(at) => Used::Place(at),
                None if found.step == Step::Usual => Used::OtherPlaces,
                None => Used::Paths,
            })
        }
        Row::NotFound | Row::Given { .. } | Row::GivenUnusable { .. } => None,
    };
    // Only when the closed row says it.
    let says_not_found = *row == Row::NotFound && agents.shell() != Shell::Asking;
    let listed = places.into_iter().enumerate().map(|(at, (place, whose))| {
        let is_used = matches!(used, Some(Used::Place(used)) if used == at);
        line(("agents-place", at), Some(&place), words::whose(whose), is_used, window).pl(px(16.))
    });
    let searched = |id: &'static str, text: &str, is_used| line(id, None, text, is_used, window).pl(px(16.));
    let head = words::looked_for(system, says_not_found);
    muted(div())
        .flex()
        .flex_col()
        .text_size(px(12.))
        .child(line("agents-places-head", None, &head, false, window))
        .child(searched("agents-places-path", words::paths_searched(system), matches!(used, Some(Used::Paths))))
        .children(listed)
        .child(searched("agents-places-rest", words::OTHER_PLACES, matches!(used, Some(Used::OtherPlaces))))
}

/// The mark of the place in use stands in the indent, so no line grows when its place comes into use.
fn line(id: impl Into<ElementId>, place: Option<&str>, text: &str, is_used: bool, window: &Window) -> Div {
    let text = if is_used { format!("{text}, {}", words::USED) } else { text.to_owned() };
    let spoken = place.map_or_else(|| text.clone(), |place| format!("{place}, {text}"));
    let path = place.map(|place| {
        let column = px(if window.viewport_size().width < NARROW { 240. } else { 300. });
        div().min_w(column).whitespace_nowrap().font(theme::mono_font(window)).child(place.to_owned())
    });
    let said = div().id(id).role(Role::Label).aria_label(spoken).flex().flex_wrap().gap_x(px(10.));
    let check = is_used.then(|| {
        let icon = Icon::new(Lucide::Check).size(px(14.)).text_color(rgb(theme::ACCENT));
        div().absolute().left_0().top(px(2.5)).child(icon)
    });
    div().relative().child(said.children(path).child(div().min_w_0().child(text)).test_support()).children(check)
}

/// Whether `file` is what the shown `place` names: `~` or `%VARIABLE%` first, `*` for a part that varies.
fn is_at(file: &Path, place: &str, home: Option<&Path>, var: &dyn Fn(&str) -> Option<OsString>) -> bool {
    let is_separator = |c| c == '/' || c == '\\';
    let Some((first, rest)) = place.split_once(is_separator) else { return false };
    let base = match first {
        "~" => home.map(Path::to_path_buf),
        "" => Some(PathBuf::from("/")),
        variable => var(variable.trim_matches('%')).map(PathBuf::from),
    };
    let Some(below) = base.and_then(|base| file.strip_prefix(base).ok()) else { return false };
    let wanted = rest.split(is_separator);
    below.iter().count() == wanted.clone().count() && below.iter().zip(wanted).all(|(have, want)| want == "*" || have == want)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use terminal::lookup::System;

    use super::is_at;
    use crate::agents::KNOWN;

    // Breaks (bug): on macOS or Windows, where no test runs, the mark is at another line than the program's, or none.
    #[test]
    fn each_shown_place_is_the_one_marked_for_a_program_in_it() {
        let var = |name: &str| Some(OsString::from(format!("/variable/{name}")));
        for system in [System::Linux, System::Macos, System::Windows] {
            for known in &KNOWN {
                let places = known.places(system);
                for (at, (place, _)) in places.iter().enumerate() {
                    let mut parts = place.split(['/', '\\']);
                    let base = match parts.next().unwrap() {
                        "~" => "/the-home".to_owned(),
                        "" => String::new(),
                        variable => format!("/variable/{}", variable.trim_matches('%')),
                    };
                    let below: Vec<_> = parts.map(|part| if part == "*" { "v22" } else { part }).collect();
                    let file = PathBuf::from(format!("{base}/{}", below.join("/")));
                    let home = Path::new("/the-home");
                    let marked: Vec<_> = (0..places.len()).filter(|&i| is_at(&file, &places[i].0, Some(home), &var)).collect();
                    assert_eq!(marked, [at], "{system:?} {} {place}", known.name);
                }
            }
        }
    }
}
