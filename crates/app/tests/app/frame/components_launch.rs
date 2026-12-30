//! The launch as the user's components file has it.

use std::fs;
use std::sync::Arc;

use ::frame::registry::Launch;
use component_set::Choices;
use contract::Component;
use workbench::components_file;

use super::part_rows::{HOST, ICONS, TERMINAL};
use super::process_init::window_only;
use super::*;

const PARTS: &[Component] = &[HOST, ICONS, TERMINAL];

/// The components file of the user whose HOME is `home`.
fn file_of(home: &Path) -> PathBuf {
    let app_home = home.join(".simple-ide");
    fs::create_dir_all(&app_home).unwrap();
    components_file::path(&app_home)
}

fn launch_of(home: &Path) -> Launch {
    let facts = crate::frame::test_facts(&[("HOME", home.as_os_str())]);
    Launch::from_file(PARTS, Arc::new(facts)).unwrap()
}

/// The parts that this launch does not run although every one of them is on by default.
fn off(launch: &Launch) -> Vec<&'static str> {
    launch.rows(&Choices::all_on()).iter().filter(|row| row.differs).map(|row| row.id).collect()
}

/// The notices of a first and of a second window of `launch`, each as (title, detail).
fn notices_of(launch: &Launch, cx: &mut TestAppContext) -> [Vec<(String, String)>; 2] {
    cx.executor().allow_parking();
    cx.update(|cx| ::frame::test_support::init_prepared(cx, None, launch));
    [(), ()].map(|()| {
        let app = window_only(cx, None);
        app.frame(cx);
        cx.run_until_parked();
        app.notices(cx).into_iter().zip(app.details(cx)).collect()
    })
}

// Break (bug): the launch starts a part the file has off, or one that needs it, or an id this build lacks stops it.
#[test]
fn the_launch_leaves_off_what_the_file_has_off() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(off(&launch_of(home.path())), [""; 0], "without a file");

    let file = file_of(home.path());
    let text = "format = 1\nghost = off\nterminal = off\n";
    fs::write(&file, text).unwrap();
    assert_eq!(off(&launch_of(home.path())), ["terminal", "terminal-host"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

// Break (bug): an unreadable file switches parts off, is changed by the launch, is said in each window or not at all,
// or the notice carries the file's own text.
#[gpui_kit::test]
fn an_unreadable_file_starts_every_part_and_is_said_once(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    let file = file_of(home.path());
    let text = format!("terminal = off\nformat = \u{202e}{}\n", "x".repeat(60_000));
    fs::write(&file, &text).unwrap();
    let launch = launch_of(home.path());
    assert_eq!(off(&launch), [""; 0]);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);

    let title = "Cannot read the component settings ~/.simple-ide/components: format is not a number.";
    let detail = "Every component is on for now. The file is left as it is until you change a switch.";
    assert_eq!(notices_of(&launch, cx), [vec![(title.to_string(), detail.to_string())], Vec::new()]);
}

// Break (bug): a user without a home is told of a file that cannot be read.
#[gpui_kit::test]
fn without_a_home_there_is_no_file_and_nothing_is_said(cx: &mut TestAppContext) {
    let launch = Launch::from_file(PARTS, Arc::new(crate::frame::test_facts(&[]))).unwrap();
    assert_eq!(off(&launch), [""; 0]);
    assert_eq!(notices_of(&launch, cx), [Vec::new(), Vec::new()]);
}

// Break (bug): a folder that is there but refused counts as no home: every part on, in silence.
#[gpui_kit::test]
fn a_refused_folder_of_the_program_is_said_once(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join(".simple-ide"), "").unwrap();
    let launch = launch_of(home.path());
    assert_eq!(off(&launch), [""; 0]);
    let [first, second] = notices_of(&launch, cx);
    let [(title, detail)] = &first[..] else { panic!("one notice: {first:?}") };
    assert!(title.starts_with("Cannot use the folder ~/.simple-ide: "), "{title}");
    assert_eq!((title.matches(".simple-ide").count(), detail.as_str()), (1, "Every component is on for now."));
    assert_eq!(second, []);
}
