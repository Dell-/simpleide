//! The window's ports: the router, the notice key, `Ports` per window, `Contributions`
//! and the clock. Expected values are written here by hand.

use std::sync::Arc;

use ::frame::test_support::{LocalTime, ProjectsSetup, civil_time, route};
use contract::{
    CivilTime, FileRequest, NoticeAction, NoticeKey, NoticeRun, Opening, Point, PointId, Routed, Start, Tone, Weekday,
};
use gpui_kit::{SharedString, rgb};
use gpui_kit::component::IconName;

use super::projects_support::open_in;
use super::*;

// --- the router: a pure table ---

// Breaks (bug): a request for `/etc/x` reveals in the tree (a prefix test on the folder's name, "/projx"), a `..`
// that leaves the folder is read as inside, a request with no folder or no reveal contribution says `Tree`, or a
// path that goes through a link is judged by where the link points (I/O in the router: it must never block).
#[test]
fn a_path_inside_the_folder_with_a_reveal_goes_to_the_tree_and_every_other_is_nowhere() {
    let folder = Path::new("/proj");
    let at = |path: &str, folder: Option<&Path>, reveal: bool| route(folder, Path::new(path), reveal);
    assert_eq!(at("/proj/src/a.rs", Some(folder), true), Routed::Tree);
    assert_eq!(at("/proj/a/../b.rs", Some(folder), true), Routed::Tree, "a `..` that stays inside is inside");
    assert_eq!(at("/etc/x", Some(folder), true), Routed::Nowhere);
    assert_eq!(at("/projx/a.rs", Some(folder), true), Routed::Nowhere, "a sibling with the same prefix is outside");
    assert_eq!(at("/proj/../etc/x", Some(folder), true), Routed::Nowhere, "a `..` that leaves the folder is outside");
    assert_eq!(at("/proj/src/a.rs", None, true), Routed::Nowhere, "no folder");
    assert_eq!(at("/proj/src/a.rs", Some(folder), false), Routed::Nowhere, "no reveal contribution");
}

// Breaks (bug): the router follows a link (a read of the disk): a link inside the folder that points outside is judged
// by its target. The test is lexical (no I/O), so the answer is the lexical one.
#[test]
fn a_link_inside_the_folder_is_not_read_so_a_path_through_it_is_inside() {
    let (_guard, root) = dir();
    let (_other_guard, other) = dir();
    let folder = root.join("proj");
    std::fs::create_dir(&folder).unwrap();
    std::os::unix::fs::symlink(&other, folder.join("link")).unwrap();
    assert_eq!(route(Some(&folder), &folder.join("link").join("f.rs"), true), Routed::Tree);
    assert_eq!(route(Some(&folder), &other.join("f.rs"), true), Routed::Nowhere, "the link's target is outside");
}

// --- PostNotice: a key, a dismiss, and the new fields ---

fn plain(title: &str) -> contract::Notice {
    contract::Notice { title: title.into(), detail: String::new(), path: None, detail_path: None, tone: Tone::Error, actions: vec![] }
}

// Breaks (bug): a notice its poster cannot close: the key dismisses nothing, two keys are equal (the second
// notice goes with the first), a second or a stale key removes another notice.
#[gpui_kit::test]
fn a_posted_notice_is_dismissed_by_its_key_and_only_by_it(cx: &mut TestAppContext) {
    let app = open_list(cx, TKIND_ALONE, None);
    let ports = app.ports(cx);
    let (one, two) = cx.update(|cx| (ports.notices.post(plain("first"), cx), ports.notices.post(plain("second"), cx)));
    assert_ne!(one, two, "each notice has its own key");
    let titles = |cx: &mut TestAppContext| app.shown_notices(cx).into_iter().map(|n| n.title).collect::<Vec<_>>();
    assert_eq!(titles(cx), ["first", "second"]);
    cx.update(|cx| ports.notices.dismiss(two, cx));
    assert_eq!(titles(cx), ["first"]);
    cx.update(|cx| {
        ports.notices.dismiss(two, cx);
        ports.notices.dismiss(NoticeKey(u64::MAX - 7), cx);
    });
    assert_eq!(titles(cx), ["first"], "a second dismissal and a stale key change nothing");
}

// Breaks (bug): `frame_notice` drops the new fields: the tone falls back to Error, the buttons are lost.
#[gpui_kit::test]
fn a_posted_notice_keeps_its_tone_and_its_actions(cx: &mut TestAppContext) {
    let app = open_list(cx, TKIND_ALONE, None);
    let ports = app.ports(cx);
    let mut notice = plain("changed on disk");
    notice.tone = Tone::Warning;
    notice.actions = vec![
        NoticeAction { label: "Compare".into(), primary: false, run: NoticeRun::new(|_| {}) },
        NoticeAction { label: "Overwrite".into(), primary: true, run: NoticeRun::new(|_| {}) },
    ];
    cx.update(|cx| ports.notices.post(notice, cx));
    let shown = app.shown_notices(cx);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].tone, Tone::Warning);
    assert_eq!(shown[0].actions, ["Compare", "Overwrite"]);
}

impl Fixture {
    /// Whether a fill of that colour covers the element's rectangle.
    pub(crate) fn is_filled_with(&self, id: SharedString, color: u32, cx: &mut TestAppContext) -> bool {
        let bounds = self.bounds_of(id, cx);
        cx.update_window(self.window.into(), |_, window, _| {
            let bounds = bounds.scale(window.scale_factor());
            window.painted_quads().iter().any(|quad| quad.bounds == bounds && quad.background == rgb(color).into())
        })
        .unwrap()
    }
}

fn warning(title: &str, actions: &[(&str, bool)], ran: &Rc<RefCell<Vec<String>>>) -> contract::Notice {
    let actions = actions
        .iter()
        .map(|&(label, primary)| {
            let (ran, name) = (ran.clone(), label.to_string());
            NoticeAction { label: label.into(), primary, run: NoticeRun::new(move |_| ran.borrow_mut().push(name.clone())) }
        })
        .collect();
    contract::Notice { tone: Tone::Warning, actions, ..plain(title) }
}

// Breaks (bug): a warning looks like an error, its buttons are not drawn or are in the wrong order, a click runs
// nothing or leaves the toast or takes another one with it, the x runs an action, or Tab reaches a button (an Enter
// would then answer a toast).
#[gpui_kit::test]
fn a_warning_toast_draws_its_buttons_and_a_click_runs_one_and_closes_only_its_toast(cx: &mut TestAppContext) {
    let app = open(cx, None);
    let ports = app.ports(cx);
    let ran = Rc::new(RefCell::new(Vec::new()));
    let post = |cx: &mut TestAppContext| {
        let notice = warning("changed", &[("Compare", false), ("Overwrite", true)], &ran);
        cx.update(|cx| ports.notices.post(notice, cx));
        app.frame(cx);
    };
    let tab_around = |cx: &mut TestAppContext| -> Vec<bool> {
        (0..8)
            .map(|_| {
                app.keys("tab", cx);
                app.frame(cx);
                app.open_folder_button_has_focus(cx)
            })
            .collect()
    };
    cx.update(|cx| ports.notices.post(plain("an error"), cx));
    app.frame(cx);
    let stops = tab_around(cx);
    assert!(stops.contains(&true), "the setup: Tab reaches the window's own button");
    post(cx);
    let drawn = app.drawn(cx);
    assert_eq!([drawn[0].icon, drawn[1].icon], [theme::ERROR_ICON, theme::WARNING]);
    let id = app.shown_notices(cx)[1].id;
    let button = |label: &str| SharedString::from(format!("toast-action-{id}-{label}"));
    assert!(app.bounds_of(button("Compare"), cx).right() < app.bounds_of(button("Overwrite"), cx).left());

    assert!(app.is_filled_with(button("Overwrite"), theme::PRIMARY_BUTTON, cx), "the primary button");
    assert!(!app.is_filled_with(button("Compare"), theme::PRIMARY_BUTTON, cx), "the secondary button");

    assert_eq!(tab_around(cx), stops, "the toast's buttons add no Tab stop");

    app.click(button("Overwrite"), cx);
    assert_eq!(*ran.borrow(), ["Overwrite"]);
    assert_eq!(titles(&app, cx), ["an error"]);

    post(cx);
    app.click(("toast-close", app.shown_notices(cx)[1].id as usize), cx);
    assert_eq!(*ran.borrow(), ["Overwrite"], "the x runs no action");
    assert_eq!(titles(&app, cx), ["an error"]);
}

// --- Ports per window ---

fn titles(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    app.shown_notices(cx).into_iter().map(|n| n.title).collect()
}

// Breaks (bug): one shared `PostNotice` for all windows: what the side-view maker or the title element posts through
// the ports it was given shows in the wrong window. Each window's makers get that window's own ports.
#[gpui_kit::test]
fn the_side_view_maker_and_the_title_element_get_their_windows_own_ports(cx: &mut TestAppContext) {
    let (_a_guard, a_folder) = dir();
    let (_b_guard, b_folder) = dir();
    let a = open_list(cx, MAKERS_ALONE, Some(&a_folder));
    let b = open_list(cx, MAKERS_ALONE, Some(&b_folder));
    cx.run_until_parked();
    let (title, side) = (title_element_ports(), side_view_ports());
    assert_eq!((title.len(), side.len()), (2, 2), "each window made one of each");
    cx.update(|cx| {
        title[0].notices.post(plain("title of a"), cx);
        side[1].notices.post(plain("side of b"), cx);
    });
    assert_eq!(titles(&a, cx), ["title of a"]);
    assert_eq!(titles(&b, cx), ["side of b"]);
}

// Breaks (bug): `ItemKind`'s open gets no ports, or another window's: a notice its item posts later lands elsewhere.
#[gpui_kit::test]
fn an_item_kinds_open_gets_its_own_windows_ports(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let a = open_list(cx, TKIND_ALONE, Some(&folder));
    let b = open_list(cx, TKIND_ALONE, Some(&folder));
    a.add_items(1, cx);
    b.add_items(1, cx);
    let items = opened_items();
    cx.update(|cx| items[0].ports.notices.post(plain("from a's item"), cx));
    assert_eq!(titles(&a, cx), ["from a's item"]);
    assert_eq!(titles(&b, cx), Vec::<String>::new());
}

// Breaks (bug): an opener with no `Ports`: the request does not reach the `FileOpener`
// contribution, or its toast lands in another window; the router answers `Nowhere` although an opener exists.
#[gpui_kit::test]
fn a_file_request_reaches_the_opener_with_the_windows_own_ports(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let a = open_list(cx, MAKERS_ALONE, Some(&folder));
    let b = open_list(cx, MAKERS_ALONE, Some(&folder));
    let ports = a.ports(cx);
    let request = FileRequest { path: folder.join("x.rs"), at: None, opening: Opening::Keep };
    let routed = cx.update(|cx| (ports.open_file)(request, cx));
    assert_eq!(routed, Routed::Editor);
    assert!(titles(&a, cx).contains(&format!("open {}", folder.join("x.rs").display())));
    assert!(!titles(&b, cx).iter().any(|t| t.starts_with("open ")));
    for (asked, opened) in [("sub/y.rs", folder.join("sub/y.rs")), ("/elsewhere/z.rs", "/elsewhere/z.rs".into())] {
        let request = FileRequest { path: asked.into(), at: None, opening: Opening::Keep };
        cx.update(|cx| (ports.open_file)(request, cx));
        assert!(titles(&a, cx).contains(&format!("open {}", opened.display())), "{asked}: {:?}", titles(&a, cx));
    }
}

thread_local! {
    static REVEALED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn record_reveal(path: &Path, _: &contract::WindowParts, _: &mut gpui_kit::App) {
    REVEALED.with_borrow_mut(|seen| seen.push(path.to_path_buf()));
}

const REVEALER: contract::Component =
    words_part("revealer", |s| s.contribute::<contract::points::RevealFile>(record_reveal));
const REVEALER_ALONE: &[contract::Component] = &[REVEALER];

// Breaks (bug): the router answers `Tree` but never calls the `RevealFile` contribution, so
// the tree does not select the row; or it calls it for a path outside the folder.
#[gpui_kit::test]
fn routing_a_path_of_the_tree_calls_the_reveal_contribution_with_that_path(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, REVEALER_ALONE, Some(&folder));
    let ports = app.ports(cx);
    let inside = folder.join("src").join("a.rs");
    let request = |path: PathBuf| FileRequest { path, at: None, opening: Opening::Reveal };
    let routed = cx.update(|cx| (ports.open_file)(request(inside.clone()), cx));
    assert_eq!(routed, Routed::Tree);
    assert_eq!(REVEALED.with_borrow(|seen| seen.clone()), [inside], "the contribution got the path");
    let routed = cx.update(|cx| (ports.open_file)(request(PathBuf::from("/etc/x")), cx));
    assert_eq!(routed, Routed::Nowhere);
    assert_eq!(REVEALED.with_borrow(Vec::len), 1, "a path outside the folder reveals nothing");
}

// Breaks (bug): the frame drops `SideViewMade.focus` at the folder's opening, so the side view cannot be
// focused through the handle the frame kept (`side_focus` answers none, or another view's handle).
#[gpui_kit::test]
fn the_side_view_is_focused_through_the_handle_the_frame_kept(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, MAKERS_ALONE, Some(&folder));
    let made = side_view_focus().pop().expect("the maker ran for the folder");
    cx.update_window(app.window.into(), |_, window, _| assert!(!made.is_focused(window), "not focused before")).unwrap();
    cx.update_window(app.window.into(), |_, window, cx| {
        let kept = app.app.read(cx).side_focus().expect("the frame kept the handle");
        kept.focus(window, cx);
    })
    .unwrap();
    app.frame(cx);
    cx.update_window(app.window.into(), |_, window, _| assert!(made.is_focused(window), "the maker's view has the focus"))
        .unwrap();
}

// --- Ports.contributions ---

struct Words;

impl Point for Words {
    const ID: PointId = PointId { host: "frame-test", name: "words" };
    type Contribution = &'static str;
}

struct Unused;

impl Point for Unused {
    const ID: PointId = PointId { host: "frame-test", name: "unused" };
    type Contribution = &'static str;
}

const fn words_part(id: &'static str, start: fn(&mut Start)) -> contract::Component {
    contract::Component {
        id,
        name: id,
        icon: IconName::FolderOpen,
        written_for: contract::VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: &[],
        start,
    }
}

const WORDS_B: contract::Component = words_part("b-words", |s| s.contribute::<Words>("b-one"));
const WORDS_A: contract::Component = words_part("a-words", |s| {
    s.contribute::<Words>("a-one");
    s.contribute::<Words>("a-two");
});
const BOTH: &[contract::Component] = &[WORDS_B, WORDS_A];
const A_ONLY: &[contract::Component] = &[WORDS_A];

// Breaks (bug): the window's contributions are not the registry's (empty, or in the order the list gave); a point
// nobody gave to is not empty; two windows read one set; or the registry copies its storage per reader.
#[gpui_kit::test]
fn a_windows_contributions_are_its_registrys_in_component_id_order_and_per_window(cx: &mut TestAppContext) {
    let both = open_list(cx, BOTH, None);
    let only_a = open_list(cx, A_ONLY, None);
    let words = |app: &Fixture, cx: &mut TestAppContext| app.ports(cx).contributions.of::<Words>().to_vec();
    assert_eq!(words(&both, cx), ["a-one", "a-two", "b-one"]);
    assert_eq!(words(&only_a, cx), ["a-one", "a-two"]);
    assert!(both.ports(cx).contributions.of::<Unused>().is_empty());
}

// --- Ports.clock ---

struct Zone(i32);

impl LocalTime for Zone {
    fn civil(&self, unix_seconds: u64) -> workbench::project_text::CivilTime {
        civil_time(unix_seconds as i64, self.0)
    }
}

fn clock_window(now: u64, offset: i32, cx: &mut TestAppContext) -> Fixture {
    let projects = ProjectsSetup { clock: Arc::new(move || now), time: Arc::new(Zone(offset)), ..ProjectsSetup::none() };
    open_in(cx, None, projects)
}

fn civil(year: i32, month: u8, day: u8, weekday: Weekday, hour: u8, minute: u8) -> CivilTime {
    CivilTime { year, month, day, weekday, hour, minute }
}

// Breaks (bug): a time that ignores the injected zone (UTC always), a weekday that does not follow the day edge, a
// field dropped or swapped (month and day), a whole-hour assumption (the minutes of +05:30 and +05:45 lost).
#[gpui_kit::test]
fn the_clock_gives_the_civil_values_of_the_injected_zone_across_day_and_year_edges(cx: &mut TestAppContext) {
    // 2026-12-09 22:30:00 UTC, a Wednesday.
    let at = 1_796_855_400;
    let utc = clock_window(at, 0, cx).ports(cx).clock;
    assert_eq!(utc.now(), at as i64, "now() is Unix seconds");
    assert_eq!(utc.civil(at as i64), civil(2026, 12, 9, Weekday::Wednesday, 22, 30));
    let india = clock_window(at + 60, 19_800, cx).ports(cx).clock;
    assert_eq!(india.now(), (at + 60) as i64);
    assert_eq!(utc.now(), at as i64, "making another window does not replace the original clock");
    assert_eq!(india.civil(at as i64), civil(2026, 12, 10, Weekday::Thursday, 4, 0), "+05:30 is the next day");
    // 2026-12-31 23:30:00 UTC.
    let nepal = clock_window(at, 20_700, cx).ports(cx).clock;
    assert_eq!(nepal.civil(1_798_759_800), civil(2027, 1, 1, Weekday::Friday, 5, 15), "+05:45 turns the year");
    let west = clock_window(at, -12_600, cx).ports(cx).clock;
    assert_eq!(west.civil(at as i64), civil(2026, 12, 9, Weekday::Wednesday, 19, 0), "-03:30 stays on the day");
}
