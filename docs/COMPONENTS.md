Contract version: 14

# Writing a component for simple-ide

This guide holds only what the architecture rules and the checks already say, in the order an author works. It is
read as plain Markdown; it is not a second source of truth: where a statement and the cited rule differ, the rule wins
and the guide is stale (AR-15, MC-11).

## 1. What a component is

- The program is the frame plus components; a component is one crate behind one contract, and the frame names none of
  them.
- A component is included in a build by one line in the composition list `COMPONENTS` in `crates/app/src/lib.rs`.
  The user can switch an included component off on the page Components of Settings; it acts from the next launch.
- A component runs with the program's rights: there is no sandbox. Whoever builds it decides what to include.

## 2. Where it lives

- `components/<id>/`, package `<id>-component`, lib `<id>_component`. The id is lowercase ASCII
  letters, digits and `-`, not empty, unique in the build.
- Its logic and its words go into a GPUI-free crate of its own or a domain crate it owns; its views stay in the
  component crate (AR-3). Logic is tested there, without GPUI.
- A component that hosts points for others puts them in `components/<id>/points`, package `<id>-points`, which depends
  on `contract` only (MC-9).
- Every GPUI crate uses `gpui-kit` from `[workspace.dependencies]`; nobody depends on `gpui` directly (AR-2). Copy the
  `[package]`, `[lib]` (`test = false`, `doctest = false`) and dependency lines of `components/sample/Cargo.toml`
  (MC-10).

## 3. The contract (version 14)

The contract is the crate `crates/contract`; its version is `contract::VERSION`, raised by a change
an existing component must react to.

- **The descriptor**: a `pub const COMPONENT: contract::Component` that the crate publishes. Its fields: `id`; `name` (its name in words); `icon` (the kit's `IconName`);
  `written_for` (write the number, `14` for this version, as the sample does; the conformance module fails on a
  difference, and MC-11 refuses the constant `VERSION` in the sample); `keeps` (the
  version of what the component keeps alive across an update, so that the manifest can name it: `None` unless it has
  such a thing; Terminal and Background terminals name the host's protocol); `requires` and `replaces` (section 4); `contributes` (section 5); `start`.
- **Launch check**: set `can_run` to `None` if there is no launch prerequisite. Otherwise provide a query using
  `&dyn contract::LaunchFacts` before GPUI starts. It may inspect file metadata. It starts no process, opens no connection, reads no file
  contents, writes nothing and uses no GPUI. Ask the launch facts for an ordinary helper filename. An empty path
  means unavailable. Stop before lookup and do not use it as a base or try the working directory or search path.
  Return `CannotRun { reason, fix, not_on_this_system, said_at_start }` to explain the failed prerequisite and how the user can fix
  it. `not_on_this_system` is `true` only where the part is not built for the system it runs on; for a part that gives
  `TerminalService` the window then shows, at the launch and at a request for a terminal, its own notice with a button
  that reports it, in place of `reason` and `fix`. Write
  `reason` to complete “{name} cannot run: {reason}.” and `fix` as the instruction the user sees verbatim.
  Conformance calls the check before `start` with the test frame's injected absolute helper directory. Supply any
  helpers the query expects in that test directory. A failed check reports its reason and fix without calling
  `start`.
  A part is not asked while a part it needs is off. `not_on_this_system` of a part that gives no `TerminalService`
  brings no notice at all: the page Components of Settings says "Cannot run on this system".
  `said_at_start` is `true` for what the user can repair. `false` brings no notice at the launch: a choice of the user,
  the way their account is set up or an unknown is said only in Settings, Components, as "Cannot run: {reason}" with
  `fix` below it. It changes nothing where `not_on_this_system` is `true`.
- **`start`**: `fn(&mut Start)`; it gives the component's contributions with `Start::contribute::<P>(value)` and does
  nothing else at launch. Read injected launch facts through `Start::facts()`
  for the app home, the runtime folder and environment values: `var` gives one, `vars` the whole captured
  environment, which holds secrets and is neither logged nor kept. The registry calls it only when the component is on, so an
  off component has no view, thread, watch or process.
- **An item kind**: contribute `contract::points::ItemKind` (id, name, icon, least panel size, `home`, `new_item`,
  `restore`, panel actions, `opens_with_folder`, `single_panel`). `new_item` is `NewItem::Open(open)`:
  `open(folder, &WindowParts, Ports, ItemEnded, &mut App)` returns a `Box<dyn contract::WorkItem>`, or a `Notice` that
  says why it could not start; `NewItem::Hint { with_side_view, without }` makes the icon only focus the side view and show that
  phrase (the Editor). `WorkItem` is the only way the frame
  hosts an item: `title`, `view`, `focus_handle` and the optional `can_rename`, `rename`, `tab_act`, `use_tab_act`, `close`, `act`, `busy_probe`, `tab`, `unsaved`,
  `save`, `saves_itself`, `keep`, `is_kept`, `give_up`, `action_state`, `loading` (AR-8: an item never knows its panel or where it is placed). The
  nine last ones have defaults (`tab` is the title with no mark, `unsaved` is `None`, `save` is `Done` at once, `saves_itself` is false, nothing is kept, the
  action is enabled, `loading` is false; `tab` answers a `TabLook`, `unsaved` an `Unsaved`). Draw rule: a change the item makes to what `tab`, `unsaved` or `action_state`
  answers reaches the screen by the frame's next draw; the item calls no frame method to announce it.
  `loading` is true while the item still waits for what it is to show; a `Placement::close` then gives the file up, and a
  hidden panel that was shown for it hides again. `keep` comes before the window closes, opens another folder or restarts; the
  frame asks only about unsaved changes for which `is_kept` is then false. `give_up` comes when the user closes without saving.
  A panel action with a `Confirm` asks its question only of an item whose `busy_probe` is `Some`; a kind whose action
  must ask gives its items a probe.
- `restore: Some(restore)` brings an item back with the folder's kept layout: the frame calls it once per kept tab of
  the kind, instead of `new_item`, with `&RestoreItem { label, later_labels }` (the label the tab had, without control
  characters and at most 256 long) before the arguments of `open`. Make the item under that label where it can have it;
  a name it picks for itself instead is none of `later_labels`, the labels of the kept tabs brought back after it. An `Err` posts
  its notice, the tab is left out and the kept file stays as it is. `None`: a kept tab gets `new_item`. The label of a
  kind with `restore` is its item's name, not a state.
- A close of a tab or the window, opening a project here and an update's restart ask `unsaved` first; a saving
  answer goes on only once every `save` answered `Done`. A `save` that answers `Refused` posts its own notice.
  An `Unsaved` with `can_save: false` is a text no save can keep: they offer to lose it or to stay.
- **The window's ports**: the frame makes one `contract::Ports` per window and hands it to every maker (the `SideView`
  maker, `ItemKind`'s `open`, `FileOpener::open`, `TitleBarElement`): `open_file` (a `FileRequest` goes where the
  frame routes it and answers `Routed`), `notices` (`PostNotice`: `post` gives a `NoticeKey`, `dismiss(key)` closes
  it), `folder_gone`, `contributions` (`Contributions`), `clock` (`Clock`) and `open_files` (an entity holding the paths of the files
  that have a tab in this window, as their tabs spell them; only the frame writes it; a part observes it, as the File tree
  does for its bookmarks), `launch` (`Arc<dyn LaunchFacts>`, the facts of this launch, for a part that needs them after
  `start` or off the UI thread), `side_files` (`SideFiles`, for a part with a file in the project's `.side`, section 7) and
  `settings` (`OpenSettings`: `open(page, level)` opens Settings at a page, for a part whose page led the user out of it).
  No component builds a `Ports`.
- **Messages**: a `contract::Notice` is plain values (title, detail, the paths in them, `tone`, `actions`); the frame
  maps it to its own notice. `tone` picks the toast's icon; each of `actions` is a
  button under the text, and a click closes the toast, then runs it (a button is never focused). A component reaches the frame only through the handles the frame gives it: `WindowParts`
  (per-window values, one per type), `ItemEnded` (an item calls it when it ends itself), `Ports` (above) and
  `WindowRestart` (`facts` takes what the restart's target keeps and answers a task off the UI thread with the folder,
  the rows `ImpactRow { label, running }`, the unsaved items and `keeps`; `folder` reads the folder at once; `save_all`; `run`, the whole
  restart; `begin` takes those facts and answers a `Handing`
  with `record`, `folder`, `take_input`, `done` and `failed`; `close_window` asks the window's own
  close).
- **Look**: colours, the focus rule and the popup frame come from the crate `theme`; GPUI comes
  from the `gpui-kit` re-export only (AR-2).
- **Prepared launch facts**: `Start::facts()` reads the same owned snapshot used for the prerequisite queries.
  `helper` keeps its launch-time directory, `var` looks up a captured OS string and `app_home` returns the prepared
  absolute `<HOME>/.simple-ide` directory or the reason it is unavailable. `runtime()` answers the
  user's runtime folder, made ready (mode 0700) at each call, or a `RuntimeProblem`: `NoPlace`, or `Unusable { folder,
  fault }` with `NotAFolder`, `AnotherUsers` or `Refused` (the system's text of the error). A component uses these facts
  without rereading the process environment. They hold the whole environment, so they have no `Debug`.

## 4. What it needs

- `requires: &[&str]` names the ids without which the component cannot work; contributing to a point does not require
  its host.
- `replaces: Option<&str>` names the part it stands for. A part and its replacements are one group of which one runs,
  switched like a radio (the switches are not built yet).
- To replace a part, set `replaces` to its id and depend on its points crate, never on its crate. While the
  replacement is on, the replaced part is off ("conflicts with") and is not started; requirements on its id and
  contributions to its points are answered by the replacement. It gives what the frame should still show of that part
  (for File tree: `SideView`) and reads the part's points from `ports.contributions.of::<P>()`, as the host does
  (a worked case: `crates/app/tests/app/frame/replaced_tree.rs`). `tools/checks/architecture.sh` (MC-27) does not yet
  let a crate under `components/` read another part's points: the first such replacement changes that check to allow
  the points of the id in its `replaces`.
- Every id in `requires` and `replaces` is in the build, and the two form no cycle.
  A list that names an unknown id fails the build; the conformance test names the
  component and the id.
- A component never names another component's crate: the allowed edges between components are a points crate and an
  id in `requires` (AR-16; MC-9).

## 5. Adding to another part (a contribution)

- Pick the point and its crate: the frame's points are in `contract::points`; another component's points are in its
  points crate, which the contributor depends on, never on the host's component crate.
- Declare each contribution in `contributes: &[Contributes { point: P::ID, what: "..." }]`, `what` being what it adds in
  words ("Work area: Terminal panels"), one line the user reads on the page Components of Settings, so say what the
  part gives them, in the program's words; give it in `start`. Declared and given must be the same
  points.
- The frame's points today: `ItemKind`, `SideView` (one place; its maker is `fn(&Path, &WindowParts, Ports, &mut App) ->
  SideViewMade { view, focus }`), `SideHeaderElement` (one place; `fn(&WindowParts, &mut App) -> AnyView`, 28 x 28 buttons in the
  side bar's header, made right after the side view; while it asks for something it may lie over the whole header), `TitleBarElement`, `NoFolderPhrase`, `WindowClose`, `Shortcuts`,
  `FileOpener`, `RevealFile`, `SettingsPages`. `FileOpener::open` is
  `fn(FileRequest, &WindowParts, Ports, Placement, &mut App)`, so an opener posts its toasts through `ports.notices`
  (the router calls it for every `OpenFile` request and the request answers `Routed::Editor`); the `Placement` puts the opener's
  item into a panel of its kind: `add(item, AddMode { preview, focus })` (`NoRoom` changes nothing), `show`, `keep`, `close` (without a question; the focus moves only when the item's view holds it, back to where it was before), `exists`. A preview that holds unsaved text or is marked deleted is kept, not replaced; a `Placement` whose folder the window has left drops the item. `TitleBarElement` makes an element drawn at the title bar's right
  end, in component-id order. Its contribution is
  `fn(&WindowParts, &Ports, WindowRestart, &mut App) -> AnyView` (`crates/contract/src/lib.rs`, `TitleBarElement`;
  a worked case: `components/updates/src/lib.rs`). Word its `what` as the existing ones do ("Title bar: ...").
- `FolderOpened` is an `Rc<dyn Fn(&Path, &WindowParts, &Ports, &mut App)>`, called each time the window opens a folder, the
  first and every later one; it does no I/O on the UI thread (a worked case: `components/claude-ide/src/lib.rs`). It comes
  after the frame has checked the folder's `.side` and, where it asked the user, after the answer, so it can be long after
  the window shows the folder; the `SideView` is made then too.
- `Shortcuts` is a `ShortcutSet` of `const` data (`crates/contract/src/shortcuts.rs`; a worked case: `SHORTCUTS` in
  `components/sample/src/lib.rs`): the component's keys, which the Settings window shows and the user can change. A component
  never binds a key itself: one binder in the frame does, for every part (MC-24). A set has:
  - `rows`: one act each, in a section of its own (`sections`) or in one of the frame's (`GENERAL`, `TABS`, `TEXT`, ...). A row's
    `id` is written into users' files: never rename it. `Keys::Changeable` gives the default keys of each system, none being
    allowed, and the acts: an `Action` in a key context of the component, answered on the component's view (`on_action`), so only while that
    view is on the focus path; or, for a row of the place `WINDOW`, a `WindowAct` such as a new item of its kind, which the frame
    carries out wherever the focus is. An act on the window that has no `WindowAct` needs a new one in the contract first. `Keys::Fixed` shows a key the user cannot change, and `by` says who
    answers it: the frame binds it (`By::Binds`), or the kit, a key handler of the place or the program in the terminal does;
  - `places`: a key context of its own, with the keys it leaves to what runs in it (`keeps`); the inner place wins over `WINDOW`;
  - `more`: acts or bindings it adds to a row of another owner, as an editor does to `COPY`.
  A key is spelled as each system reports it: Shift with a sign is the sign alone (`ctrl-~`). Word its `what` as
  "Settings: the ... section of the keyboard shortcuts".
- `SettingsPages` is a `SettingsPageKind { id, title, icon, order, levels, make }` (`crates/contract/src/settings.rs`; a worked case:
  `components/sample/src/lib.rs`): a page of the Settings window. The frame draws the window, the left list, the search field, the switch
  Global / Project, the grey line and the bottom line with Undo; the page gives its content and the words. `make` runs for every
  page when Settings opens and starts no work; it and `state_changed` call no port that answers at once (`Ports.terminals`); `shown` is the moment to look at the disk or to start something. A page that names a program, such as a
  path to run, is `Levels::Global`: a project must never set one. Word its `what` as "Settings: the ... page".
- `Ports.contributions` reads the window's contributions, `of::<P>()` in component-id order; a component
  reads only the points it hosts, so `.of::<T>()` names a type of its own points crate (MC-27). `Ports.clock`
  gives `now()` in Unix seconds and `civil(t)` as plain civil values in the user's zone; a component has no clock or
  time-zone library of its own (MC-28's `jiff` part).
- A contribution idles while its host is off or not in the build: it is kept and costs nothing. Contributions are in component-id order; a single-place point shows the first and the others idle.
- `Ports.terminals` gives `list`, `by_use` (the terminals by how likely the user means them), `show`, `paste`, `enter`, `open`, `read`, `running` and `close` through the first window contribution to
  `TerminalService`. An absent service returns `TerminalError::Unavailable`. Pass the exact listed target to
  the others. `read` and `running` give a closure to call off the UI thread; `close` asks no question. To open with typed input or a checked absolute program, create a `dispatch_pair`,
  keep the issuer, and pass its permit with a `TerminalOpening { folder, input, by }`. The returned target identifies the new shell; the receipt
  tracks the attempt for that exact operation. A receipt can be read at once or waited on off the UI thread.
  The Terminal component contributes the service. It refuses an opening with a program and leaves
  `observation` empty. The frame itself does `show`, for an item whose `WorkItem::terminal` names the target.
- The File tree's point, `file_tree_points::FolderMenu` (crate `components/file-tree/points`, package `file-tree-points`,
  which depends on `contract` only; a points crate names `App` as `contract::App`): the entries of the menu
  of a folder row. A contribution is a `FolderMenuPart` with three functions, each given the folder (the open folder
  joined with the row's path; a link to a folder gives the link's own path), `&WindowParts` and `&Ports`:
  `opened(.., &mut App)` is a command, called once each time the menu opens, and must not delay it;
  `entries(.., &App) -> Vec<MenuEntry>` is a query read at every draw of the open menu, so it is cheap and does no
  I/O; `used(.., MenuKey, .., &mut App)` is called deferred, after the menu closed, only for an enabled act. A
  `MenuEntry` is `{ label, state: Enabled | Disabled(reason), content: Act(MenuKey) | Group(entries) }`; at most
  `MAX_DEPTH` (3) levels, a deeper entry and a group with no entries are dropped with a warning. Component-id order,
  then the contribution's own. The act gets nothing of the tree. A worked case: `components/sample/src/lib.rs`.
  `file_tree_points::FileMenu` is the same on the row of a file: the same `FolderMenuPart`, given the file's path.
- The Editor's point `editor_points::TextMenu`: an entry in the menu of a text (secondary click), below the Editor's own. A
  contribution is a maker, called once per window, of a `TextMenuEntry { label, disabled, used }`: `disabled` answers the
  reason why it cannot be used now, asked when the menu opens, without I/O; `used` gets a `TextPlace { path, lines }`, the
  lines from 0 with both ends, none without a selection. A worked case: `components/claude-ide/src/lib.rs`.
- The File tree's second point, `file_tree_points::FileIcon`: the icon of a file's row (and of a link to a file, by the
  link's own name), in the box where a folder has its folder icon; the name does not move. A contribution is plain data, `{ names, extensions, icon }`: whole file
  names matched exactly, extensions without the dot (may hold dots, matched after a dot without regard to case) and one
  `contract::Lucide`. An exact name beats an extension, a longer extension a shorter one, then the lower component id. A
  name that is only the dot and the extension does not match. It goes before the
  tree's own icon of a known file type (`crates/file_tree/src/file_type.rs`). A component that integrates a language contributes it for that language's files. The program carries the kit's default
  icons and the list in `crates/frame/src/assets.rs`: another icon compiles and draws nothing. Do not give a chevron,
  `folder`, `folder-open`, `lock`, `link`, `link-2-off` or `bookmark`, which have a meaning in a tree row. A worked
  case: `components/sample/src/lib.rs`.
- The File tree's `file_tree_points::RowStates`: what a version control says of the rows. `read(folder) -> FolderState` is
  called off the UI thread every few seconds and may start a program; a `RowState` is a `StateKind`, which picks the
  colour of the name, and the words of the tooltip. The first contribution counts.
- The Editor's `editor_points::FileHistory`: the committed version of a file, for the marks of the changed lines, and who
  changed each line. Its functions are called off the UI thread, only for a file on screen; the first contribution
  counts. A worked case for both: `components/git/src/lib.rs`.

## 6. Offering a point of its own

The File tree hosts the first point, `file_tree_points::FolderMenu` (section 5), and `file_tree_points::FileIcon` (section 5). The Terminal hosts `terminal_points::ShellHost`: a `HostProgram { component, command }`, where `command` answers a `HostCommand { program, env }`: the program beside the window that runs its shells, which the Terminal starts; the first contribution counts, and with none a shell runs in the window (`components/terminal-host`). It hosts `terminal_points::ShellVariables`: a maker, called once per window, of the variables each new shell gets; every program there reads them, so no secret goes in. The Editor hosts the second, `editor_points::ShownFile`: a maker, called once per window, of a listener that hears a `ShownState`: the file on screen with its selection, a hidden one by its path only, or nothing (contributors: `components/claude-ide`, `components/file-tree`, `components/agent-tools`). It hosts a third, `editor_points::Highlighter` (crate `components/editor/points`, package `editor-points`): `{ name, files: FileTypes { names, extensions }, make: fn() -> Box<dyn LineHighlight> }` colours one line at a
time (`initial`, `line(text, state, spans) -> state`; the spans ascending, not overlapping, on character boundaries,
their `class` one of the 16 of `editor_points::class`, an unknown one plain). For a file it names, it replaces the
Editor's built-in language in the text tab, the large view and Compare; an exact name beats an extension, a longer
extension a shorter one, then a contribution beats the built-in one, then the lower component id. `make` runs on the UI
thread, on a large file's thread and, for Compare, on a background thread. A tab asks only for painted lines and a
bounded number above them, the same line perhaps again; Compare asks for all lines of each changed block, each side by
itself and from `initial`; a line over 10,000 bytes is never asked for. A span that breaks the rules above is left out. A component with a grammar brings it in its own crate (MC-19).
A worked case: `components/sample/src/lib.rs`. The rules: a point is a type implementing `contract::Point` in the points crate (`const ID: PointId`, `type
Contribution`); the host reads it with `Ports.contributions.of::<P>()` and only its own points (MC-27: the type in `.of::<T>()` comes from its own points crate); the host never depends on a contributor; changing a point updates
its contributors in the same branch (AR-16).

## 7. Keeping state across a restart and after a crash

Of the window's points `WindowClose` serves this today, and `RestartImpact`: the frame asks each kind that has one what
a restart does to its items, when it is asked what a restart would end. The frame also asks `WindowState`: before the
new window starts it calls each part's `save` and writes what the parts answered into the window's record; the old
window then closes when every part that saved answers `taken`, and calls `over` when the hand-over ends without that.
`save` is not a plain query: it begins the hand-over for the part, which from then on leaves alone what it named until
`over` or the window's end (Terminal reads nothing more from its shells). A kind whose `impact` answered `Kept` must get a
state from `save` as long as it holds a program: if it saves nothing, the restart does not begin.

`impact` and `save` are given the rows of what the next program keeps, without those of the parts that its launch does
not run: a part that finds no row ends its programs. `RestartImpact`'s `impact` answers `Impact::Kept`, `Ends`,
`EndsBecause(sentence)`, whose sentence is shown to the user before the rows, or `EndsWithout(id)` when there is no row
for the component `id`; answer it before comparing versions. The frame names that part to the user if it removed the row
itself, and reads it as `Ends` if not.

`takes` answers whether this launch can take what the part saved, from the contributions alone. It is asked in the new
window: a state that no part takes stays recorded, and the old window keeps what it holds. `over` gets `Over::Ended`
(nothing takes the state any more) or `Over::Waits(TakenLate)`: the new window knows the state, and the part calls `tell` when it is taken after all.

The new window reads the record the restart file names and, once it has removed that file, calls `adopt` for each
started part that saved and `takes`, before it brings the kept layout back, so that a kind's `restore` finds the state.
`Adopted` holds the saved text, the recorded processes that may still run and the two deadlines. The `Placement` given to `adopt`
takes tabs for the part's `kind` as long as the window lives: it has room for every tab, also in a hidden panel, and it
follows the window into another folder. The record is claimed before `adopt` is called: a record that the old window has
taken back is not adopted. A restart file that cannot be removed, or a folder that does not open, leaves the record and
calls nothing. `Adopted.writer_gone` says that the window that saved the state had ended when this one took it over; its deadlines
then count from the claim, and a record whose process a living window holds, or may hold, is not adopted. `Adopted.writer` is that
window's pid and start time; it may end later than `writer_gone` was asked.

`state` answers what the window holds now, for its record while it works; unlike `save` it changes nothing and may be
asked at every draw, from memory alone: no file, no process, no wait. `waits` names, under the same rule, the adopted
processes that a tab of this window still waits for; it is `None` for a part whose `adopt` leaves nothing waiting.
`kept_running` gives the words for so many of the part's programs, or for a number that is not known ("2 terminals kept
running").

For what a gone window left, `left` answers for a saved state and one recorded process (`LeftState`, with the
`launch` facts of the window that asks, for a part that has heard no ports of it): how many run (`count`, none when
that is not known), one `LeftRow` each (`label`; `detail`, a program's name, drawn in the mono font; `note`, muted words
after it), and `stays`, why this launch cannot bring them back, as the first half of a sentence. `unowned`, given the
same `launch` facts, gives the
part's programs that no record names, one `UnownedLeft` per folder. Both are `None` for a part whose programs end with
their window.
The offer of what a crash left, which asks them, is not built yet.
`WorkItem::busy_probe` tells the frame what closing an item would end, off the UI thread; an item that holds no program
leaves it at `None`.

A setting that goes with a project is a file in its `.side`. What stands there is used only when this installation signed
it or the user accepted it, so a new file takes these steps:

1. its name in `workbench::side::CONCERNS`;
2. its row and its effect in `workbench::arrived_text` (`row`, `three_answers`), the words of the question;
3. reading and writing it only through `workbench::signed::{read, write}`, one write at a time;
4. a component also calls `Ports.side_files`: `keeps(concern, chosen)` when the folder opens, `arrived` when a read or a
   write answers `SideError::Unsigned`, `restored(concern)` when a write answers `Written::Restored`.

`chosen` gets `Restore` (write what the part holds, now), `Leave` (write nothing until the next opening) or `Read` (the file
was settled, here or in another window: it may be read again). It gets `Leave` at once after `keeps` when the project's
settings are not in use; the part then applies nothing of the file and writes nothing. A part whose file acts at once reads it
at `Read` and calls `settled` when it uses what it read; `components/file-tree/src/hidden_files.rs` does so. A part whose file
shows at the next opening does nothing at `Read`.

## 8. Including it

- In `crates/app/Cargo.toml`: an optional dependency on `<id>-component`, a feature `<id> = ["dep:<id>-component"]`,
  the feature in `default` if the product ships it, and the same crate with `features = ["test-support"]` in
  `[dev-dependencies]` only if it has such a feature (MC-9).
- In `COMPONENTS` of `crates/app/src/lib.rs`: one entry `#[cfg(feature = "<id>")] <id>_component::COMPONENT`. A `const`
  assertion over the list fails the build on a duplicate id or an unknown required id.
- Every `*-component` dependency of `simple-ide` appears in `COMPONENTS` (MC-9).
- `Cargo.lock` gains the new package and the dependency entry, or the `--locked` checks of MC-1 and MC-2 fail
  (`tools/checks/architecture.sh`). `cargo check` writes it; commit it.
- A component that only the tests build (the sample's way) is a dev-dependency of `simple-ide` (no `features`, no
  optional line, no `COMPONENTS` entry): `crates/app/Cargo.toml` `[dev-dependencies]` as for `sample-component`, because
  the conformance test names `<id>_component` through it. A product component goes
  in `COMPONENTS` and its feature instead, and then the test `every_component_of_the_product_list_is_in_the_conformance_build`
  (`conformance/tests.rs`) requires it in `BUILD` too.
- The `test-support` feature (a component's read-only queries of its own views for `simple-ide`'s tests) is only for a
  component whose views the tests must read (`components/terminal/Cargo.toml`); one without such queries omits it.
- To bring a component into the conformance build, add it to `BUILD` in
  `crates/app/tests/app/conformance/tests.rs`. The sample is in that build and never
  in `COMPONENTS`. The subset test in the same file lists the build's components
  by hand; a new component touches each of these places so that every subset with it on and off is started
  (AR-17): `IDS` (its id), the length of `STARTS` and one more `AtomicUsize`, a
  `counted_<id>` fn, an entry in `COUNTED`, the set count `0..256` (2 to the power of the component count, eight now), the part
  range `(0..8)` and `for part in 0..8`, and one assert of what the component shows when it is on and absent when it is
  off (for an item kind, `kind-<id>`).

## 9. Its tests

- Logic tests live in the GPUI-free crate; write the failing test first.
- Behaviour tests are a module of `simple-ide`'s test target: `crates/app/tests/app/components/<id>.rs`, listed in
  `crates/app/tests/app/components.rs` (AR-10).
- To test a contribution through the window, open it with `open_chosen(cx, &'static [Component], &Choices, Some(&folder))`
  and `dir()` from `crates/app/tests/app/frame/support.rs`, as `components/updates` tests do (AR-10). An element the
  test looks for needs an `.id(..)` and `.test_support()` (`components/updates/src/view/pill.rs`); `shows(id, cx)` reads
  it. An item kind's strip icon has the id `kind-<id>`, and those ids are the frame's: the frame has
  its own `kind-badge` (`crates/frame/src/kind_strip.rs`), so an item kind with the id `badge` is found even when the
  component is off. Pick an id that makes no frame element id (`kind-` plus a suffix the frame uses) and check the
  subset test's absent case (`conformance/tests.rs`).
- A GPUI crate other than `simple-ide` has no test target and no `tests/` folder (AR-10; MC-10).
- Run them with `cargo test --locked -p simple-ide <filter>`; the checks are `tools/checks/architecture.sh`.

## 10. The checks it must pass

- **MC-9** (`tools/checks/architecture.sh`): the independence of crates. A failure names the crate and the
  forbidden dependency; remove the edge or use a points crate (section 4).
- **MC-10**: no GPUI test target outside `simple-ide`. Move the test into `tests/app/components/<id>.rs`.
- **MC-11**: the versions. It fails when `crates/contract/src` changed against `tools/checks/versions`, when the
  `Contract version:` line of this guide differs from `contract::VERSION`, or when the sample's `written_for` differs. Each
  message names `tools/checks/record-versions.sh`; run it to re-record (AR-15).
  When the declared contract version changes, see a component or a guide that still declares the previous one fail, and
  the current one pass.
- **The conformance module** (`crates/app/tests/app/conformance.rs`): the id, `written_for`, `requires`, `replaces`,
  and `contributes` against what `start` gives; its message names the component.
- **The subset test** starts the program with every subset of the build's components, so no component may assume
  another is on (AR-17).

## 11. What it may not do

- Name another component's crate, the frame or `simple-ide`; the frame's source names no component id (AR-16; MC-9).
- Assume another part is on: everything works with any set, none included (AR-17).
- Run anything when off: it is never started. Block the UI thread or run
  at idle.
- Keep mutable state shared between threads (AR-7), or put `cfg(unix)` or `cfg(windows)` outside a module named `os`
  (AR-5).
- Add a dependency whose licence is not on the allowed list (AR-11).
- Change `crates/contract` without changing this guide and the sample in the same branch (AR-15).

## 12. The sample, step by step

`components/sample` is the worked example, built exactly as above:

1. `Cargo.toml` as in section 2.
2. `COMPONENT` with `written_for: 13`, `can_run: None`, no `requires`, no `replaces`, one `Contributes` for `ItemKind` (section 3).
3. `start` gives one `ItemKind` (id `sample`, `home`, `NewItem::Open`) whose `open` takes `Ports` and returns a `WorkItem` with a plain view (section 3).
4. A second contribution is one more `Contributes` and one more `start.contribute::<P>(..)` (section 5).
5. It is in the conformance `BUILD` and a dev-dependency of `simple-ide`, not in `COMPONENTS` (section 8).

Its second contribution is one `file_tree_points::FolderMenu` entry (section 5): a `Contributes` row for `FolderMenu::ID`, one `FolderMenuPart` given in `start`, and the dependency `file-tree-points` in its `Cargo.toml`. It also gives one `editor_points::Highlighter` (section 6) and one `file_tree_points::FileIcon` for the extension `sample` (section 5).

## 13. Change notes per contract version

- **Version 1**: the first version; nothing to change. Every later version adds a note here saying what an author of
  the version before changes (AR-15).
- **Version 2**: `ItemKind` has `home`, `new_item` (`NewItem::Open(open)` replaces `open`) and `restore`; every maker
  (`open`, the `SideView` maker, `FileOpener::open`) takes `Ports`, and the `SideView` maker returns `SideViewMade`;
  `TitleBarElement` takes `&Ports` and a `WindowRestart` where it took `PostNotice`; `Notice` has `tone` and `actions`;
  `PanelAction` has `icon`; the synchronous busy check of `WorkItem` and its old busy value are gone (use `busy_probe`); `WindowRestart::facts`
  answers a task; write `written_for: 2`.
- **Version 2, added**: `contract` re-exports `App` (`contract::App`), so a points crate such as `file_tree_points::FolderMenu`'s names it with no kit dependency; nothing to change.
- **Version 2, added**: specify `can_run: None` when the component has no launch prerequisite. A component with a
  prerequisite uses `LaunchFacts` and `CannotRun` (section 3).
- **Version 3**: write `written_for: 3`. Use `single_panel: false` for existing multi-panel kinds and
  `pinned: false` for ordinary placement. Keep legacy tabs with `lead: None` and `icon_only: None`.
  Use the prepared `Start::facts()` for launch facts and `Ports.terminals` for window-scoped terminal service.
- **Version 3, added**: the point `FolderOpened` (section 5); nothing to change.
- **Version 3, added**: `Ports.open_files`; only the frame builds a `Ports`, so nothing to change.
- **Version 3, added**: `RestartFacts.files_open`; nothing to change.
- **Version 3, added**: `WorkItem::can_rename` and `rename`, with defaults; nothing to change.
- **Version 4**: write `written_for: 4`. The descriptor has `keeps`; write `keeps: None`. A contributor to
  `TerminalService` gives `kind`, `read`, `running` and `close` too, its `open` takes a `TerminalOpening`, the window's
  `Ports` and a `Placement`, and `TerminalFacts` has `opened_by`. A caller of `Ports.terminals.open` gives a `TerminalOpening`.
- **Version 4, added**: the point `FileIcon` (section 5) and `contract::Lucide`; nothing to change.
- **Version 4, changed**: `RestartFacts.files_open` is gone. `RestoreFn` takes `&RestoreItem { label, later_labels }`
  where it took a `&str`; only a kind with `restore: Some` changes.
- **Version 4, added**: `TabMark::Question` for an item that asks the user something: the frame counts its tab as no open
  file and does not bring it back with the layout; nothing to change.
- **Version 5**: write `written_for: 5`. `Unsaved` has `can_save`; an item whose `save` keeps the text writes `true`. With `false` the closing
  paths offer to lose the text or to stay, and `save` is not called.
- **Version 5, changed**: the frame asks a panel action's `confirm` only of an item whose `busy_probe` is `Some`; a
  kind whose action must ask gives its items a probe.
- **Version 6**: write `written_for: 6`. `TerminalError` has `Busy`: the user has taken a terminal that a program opened.
  `paste`, `enter` and `close` of `Ports.terminals` answer it; ask again within a second for as long as you wait, which
  shows the user that you do. `GivenBack` answers the first input after the user gave it back, which is not typed; a
  `paste` of no text only asks. `TerminalFacts` has `user_has_it`, and `TabLead` has `Waiting`, an icon in the warning colour.
- **Version 6, added**: `WorkItem::loading`, with a default; nothing to change. An opener that adds an item before it has
  read the file may answer true until it has: closed through its `Placement` then, it hides again a panel shown for it.
- **Version 6, added**: `WorkItem::keep`, `is_kept` and `give_up`, with defaults; nothing to change. An item whose unsaved
  changes come back in the next window keeps them in `keep` and answers `is_kept`: the window then closes without a question.
- **Version 6, added**: `WorkItem::saves_itself`, with a default; nothing to change. An item that answers true is saved at the close of
  its tab without a question; only a refused `save` leaves one.
- **Version 6, added**: `WorkItem::kept_label`, with a default; nothing to change. An item whose tab shows a passing name
  answers the one a restored tab is to have.
- **Version 6, added**: `WorkItem::terminal`, with a default, and `Ports.terminals.by_use`; nothing to change. An item that shows a
  terminal of the service names its target.
- **Version 6, added**: the point `SideHeaderElement` (section 5); nothing to change.
- **Version 6, added**: `Ports.side_files` (section 7); nothing to change. `FolderOpened` comes after the check of `.side`
  (section 5).
- **Version 6, added**: `WorkItem::tab_act` and `use_tab_act`, with defaults; nothing to change. An item that has one act of its
  own for its tab gives its words and icon, and the tab's menu has a row for it after Rename….
- **Version 7**: write `written_for: 7`. The point `AppSetup` is gone: a component that contributed it drops the row and
  the call. Its keys are `Shortcuts` rows, and the handler of an action is on the component's view (`on_action`); a row of the place
  `WINDOW` uses a `WindowAct` (section 5).
- **Version 7, added**: the point `SettingsPages` (section 5); nothing to change.
- **Version 8**: write `written_for: 8`. `SideChoice` has a third value, `Read`: a `match` on it gets an arm, which does nothing
  for a file that shows at the next opening (section 7).
- **Version 8, added**: `Ports.side_files.settled` (section 7); nothing to change.
- **Version 9**: write `written_for: 9`. `CannotRun` has `not_on_this_system`; a part with a launch check writes
  `not_on_this_system: false`, unless it is not built for this system (section 3).
- **Version 9, added**: `Ports.settings` (this section); nothing to change.
- **Version 10**: write `written_for: 10`. `WindowRestart::facts` takes the target's `&[Keeps]`; `close_for_restart` is
  gone: call `begin` before the new window is launched, then `done` or `failed` on its `Handing`.
- **Version 10, added**: `WindowRestart::close_window`, and the points `WindowState` and `RestartImpact` (section 7);
  nothing to change.
- **Version 10, added**: `RestartInput`, a value in `WindowParts`: the part that `offer`s what makes the standard input of
  the program a restart starts `take`s, in the new window, the input itself (a `File`); `Handing::take_input`, for the
  part that starts that program. Nothing to change.
- **Version 10, added**: `Tone::Info`, for a notice that reports no failure; nothing to change unless a component matches
  on `Tone`.
- **Version 10, added**: the action `CloseItem`; nothing to change. An item's view that has a button of its own to close
  its tab dispatches it from a focus handle inside the view; the frame closes the tab as its x does.
- **Version 11**: write `written_for: 11`. `WindowRestart::begin` takes the `&RestartFacts` last asked, not `&[Keeps]`,
  and `RestartFacts.keeps` holds the rows the hand-over goes by (section 7).
- **Version 12**: write `written_for: 12`. `WindowStatePart` has `takes` (section 7); a `match` on `Impact` gets an arm for
  `EndsWithout`; `RestartFacts` has `off`, the name of the part whose going off ends programs.
- **Version 13**: write `written_for: 13`. `WindowRestart::run` is the whole restart: the caller gives the closure that
  starts the new program (`NewWindow`) and gets how it ended (`Restarted`); a part that restarts calls it instead of
  `begin`, `done` and `failed`. `RestartFacts::got_worse` compares the facts shown with those of the press. A part whose
  `impact` answered `Kept` has to save a state while its kind holds a program, or the restart does not begin (section 7).
- **Version 14**: write `written_for: 14`. `WindowStatePart` has `state`, `left`, `unowned`, `waits` and
  `kept_running`, the new `LeftState` holds `launch`, `unowned` is given it too, and `Adopted` has `writer_gone` and `writer` (section 7).
  `CannotRun` has `said_at_start`; a part with a launch check writes `true`, unless nobody can repair what it says
  (section 3).
