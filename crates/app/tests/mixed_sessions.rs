//! Mixed-provider tests using invented retained histories and recording effects.
use std::any::Any;
use std::cell::Cell;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use agent_sessions::mixed::{
    Action, ActionPorts, LaunchRequest, MixedRow, MixedSessions, PageKind, Snapshot, TerminalLink,
};
use agent_sessions::{ConversationEntry, ProcessStart, SessionFault, SessionKey, SessionProvider, SessionSummary};
use claude_code::{adapter::ClaudeAdapter, home::ClaudeHome};
use codex::{CodexProvider, ResumeEvidence, ResumeSelection};

const ID: &str = "00000000-0000-4000-8000-000000000001";
const CLAUDE: &str = "claude_code";
const CODEX: &str = "codex";
const LEGACY: &str = include_str!("../../codex/tests/fixtures/legacy.jsonl");
const NAMES: &str = include_str!("../../codex/tests/fixtures/names.jsonl");
const PROJECT: &str = "/p";
const WINDOW: u64 = 7;

fn key(provider: &str) -> SessionKey {
    SessionKey::new(provider, ID)
}

struct World {
    _temp: tempfile::TempDir,
    claude: PathBuf,
    codex: PathBuf,
    app: PathBuf,
    transcript: PathBuf,
    rollout: PathBuf,
    process: Cell<ProcessStart>,
}

impl World {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let claude = temp.path().join("claude");
        let codex = temp.path().join("codex");
        let app = temp.path().join("app");
        let transcript = claude.join(format!("projects/-p/{ID}.jsonl"));
        let rollout = codex.join(format!("sessions/2026/12/17/rollout-2026-12-17T10-00-00-{ID}.jsonl"));
        fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        fs::create_dir_all(claude.join("sessions")).unwrap();
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("keep"), "unrelated scratch data").unwrap();
        // Same folder, title, creation and activity times as the Codex fixture.
        fs::write(
            &transcript,
            format!(
                concat!(
                    "{{\"type\":\"user\",\"uuid\":\"u-1\",\"cwd\":\"/p\",\"version\":\"2.1.341\",",
                    "\"timestamp\":\"2026-12-17T10:00:00.000Z\",\"sessionId\":\"{0}\",",
                    "\"message\":{{\"role\":\"user\",\"content\":\"Claude fixture prompt\"}}}}\n",
                    "{{\"type\":\"assistant\",\"uuid\":\"a-1\",\"cwd\":\"/p\",\"version\":\"2.1.341\",",
                    "\"timestamp\":\"2026-12-17T10:00:04.000Z\",\"sessionId\":\"{0}\",",
                    "\"message\":{{\"role\":\"assistant\",\"content\":\"Claude fixture answer\"}}}}\n",
                    "{{\"type\":\"ai-title\",\"sessionId\":\"{0}\",\"aiTitle\":\"Inspect map\"}}\n",
                ),
                ID,
            ),
        )
        .unwrap();
        let world =
            Self { _temp: temp, claude, codex, app, transcript, rollout, process: Cell::new(ProcessStart::Missing) };
        world.restore_codex();
        world
    }

    fn restore_codex(&self) {
        fs::create_dir_all(self.rollout.parent().unwrap()).unwrap();
        fs::write(&self.rollout, LEGACY).unwrap();
        fs::write(self.codex.join("session_index.jsonl"), NAMES).unwrap();
    }

    fn claude<'a>(&self, start: &'a dyn Fn(u32) -> ProcessStart) -> ClaudeAdapter<'a> {
        ClaudeAdapter::new(ClaudeHome::at(&self.claude), self.app.clone(), start)
    }

    fn codex(&self) -> CodexProvider {
        CodexProvider::new(self.codex.clone())
    }

    fn process_start(&self, pid: u32) -> ProcessStart {
        if pid == 8 { self.process.get() } else { ProcessStart::Missing }
    }

    fn live(&self, status: &str) {
        fs::write(
            self.claude.join("sessions/8.json"),
            format!(
                "{{\"pid\":8,\"sessionId\":\"{ID}\",\"cwd\":\"/p\",\"startedAt\":1797501600000,\
                  \"procStart\":\"100000\",\"version\":\"2.1.346\",\"kind\":\"interactive\",\"status\":\"{status}\"}}"
            ),
        )
        .unwrap();
        self.process.set(ProcessStart::Known(100000));
    }

    fn bytes(&self) -> [Vec<u8>; 4] {
        [
            fs::read(&self.transcript).unwrap(),
            fs::read(&self.rollout).unwrap(),
            fs::read(self.codex.join("session_index.jsonl")).unwrap(),
            fs::read(self.app.join("keep")).unwrap(),
        ]
    }
}

fn model<'a>(claude: &'a dyn SessionProvider, codex: &'a CodexProvider) -> MixedSessions<'a> {
    let mut model = MixedSessions::new(WINDOW, vec![claude, codex]).unwrap();
    model.activate(PROJECT.into());
    model
}

fn refresh(model: &mut MixedSessions<'_>, provider: &dyn SessionProvider) {
    let ticket = model.begin_list(provider.id()).expect("registered provider");
    assert!(model.apply_list(ticket, Ok(provider.list(Path::new(PROJECT)))));
}

fn rows(snapshot: &Snapshot) -> impl Iterator<Item = &MixedRow> {
    snapshot.live.iter().chain(&snapshot.ended).chain(&snapshot.unknown)
}

fn messages(entries: &[ConversationEntry]) -> Vec<&str> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            ConversationEntry::Message { text, .. } | ConversationEntry::Reply { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn load(model: &mut MixedSessions<'_>, key: &SessionKey) {
    let mut reader = model.open_conversation(key).expect("row opens its own provider");
    let ticket = model.begin_read(key).unwrap();
    assert!(model.apply_page(ticket, PageKind::Tail, reader.tail().unwrap()));
}

// Bug: registering the same provider twice silently gives a source ownership of another's rows.
#[test]
fn duplicate_provider_registration_is_rejected() {
    let world = World::new();
    let first = world.codex();
    let next = world.codex();
    assert!(MixedSessions::new(WINDOW, vec![&first, &next]).is_err());
}

// Bug: using native IDs as the row or conversation address drops one of the tied sessions.
#[test]
fn duplicate_id_survives_reverse_refresh_and_routes_both_conversations() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let path = Path::new(PROJECT);

    let claude_rows = claude.list(path).sessions;
    let codex_rows = codex.list(path).sessions;
    let (a, b) = (&claude_rows[0], &codex_rows[0]);
    assert_eq!(a.folder, b.folder);
    assert_eq!(a.title.as_deref(), Some("Inspect map"));
    assert_eq!(a.title, b.title);
    assert!(a.first.is_some() && a.last.is_some());
    assert_eq!((a.first, a.last), (b.first, b.last));

    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    refresh(&mut model, &codex);
    refresh(&mut model, &claude);

    let snapshot = model.snapshot(Some(path));
    assert_eq!(snapshot.ended[0].summary.key, key(CLAUDE));
    assert_eq!(snapshot.unknown[0].summary.key, key(CODEX));
    let keys: HashSet<_> = rows(&snapshot).map(|row| &row.summary.key).collect();
    assert_eq!(keys.len(), 2, "the tied rows must have distinct keys");
    assert_eq!(rows(&snapshot).count(), 2);
    assert_eq!(rows(&model.snapshot(Some(Path::new("/p2")))).count(), 0);

    for (provider, expected) in [
        (CLAUDE, ["Claude fixture prompt", "Claude fixture answer"]),
        (CODEX, ["Explain src/map.rs", "It exports a lookup table."]),
    ] {
        let session = key(provider);
        load(&mut model, &session);
        assert_eq!(messages(model.entries(&session).unwrap()), expected);
    }
    assert_eq!(messages(model.entries(&key(CLAUDE)).unwrap()), ["Claude fixture prompt", "Claude fixture answer"]);
}

// Bug: a result is matched by folder path instead of the activation that issued it.
#[test]
fn previous_activation_cannot_overwrite_either_row_after_returning() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    let old = model.begin_list(CODEX).unwrap();
    let old_rows = codex.list(Path::new(PROJECT));
    fs::write(world.codex.join("session_index.jsonl"), NAMES.replace("Inspect map", "Current map")).unwrap();

    model.activate("/other".into());
    assert_eq!(rows(&model.snapshot(None)).count(), 0);
    model.activate(PROJECT.into());
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    assert!(!model.apply_list(old, Ok(old_rows)));

    let snapshot = model.snapshot(None);
    assert_eq!(rows(&snapshot).count(), 2);
    assert_eq!(snapshot.ended[0].summary.title.as_deref(), Some("Inspect map"));
    assert_eq!(snapshot.unknown[0].summary.title.as_deref(), Some("Current map"));
}

// Bug: an older same-source failure erases a newer successful list while the project is unchanged.
#[test]
fn superseded_failure_cannot_erase_healthy_rows() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    let stale = model.begin_list(CODEX).unwrap();
    refresh(&mut model, &codex);
    let fault = SessionFault { key: None, reason: "retained source temporarily unreadable".into() };
    assert!(!model.apply_list(stale, Err(fault)));
    let snapshot = model.snapshot(None);
    assert_eq!(rows(&snapshot).count(), 2);
    assert!(snapshot.faults.is_empty());
}

// Bug: a queued page or listing is accepted by key after its retained source was replaced.
#[test]
fn source_replacement_retires_pending_listing_and_dialogue() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    load(&mut model, &key(CLAUDE));
    let codex_key = key(CODEX);
    let mut old_reader = model.open_conversation(&codex_key).unwrap();
    let old_read = model.begin_read(&codex_key).unwrap();
    let old_page = old_reader.tail().unwrap();
    let old_list = model.begin_list(CODEX).unwrap();
    let old_rows = codex.list(Path::new(PROJECT));

    let replacement = world.rollout.with_extension("next");
    fs::write(&replacement, LEGACY.replace("Explain src/map.rs", "Explain the replacement")).unwrap();
    fs::rename(replacement, &world.rollout).unwrap();
    fs::write(world.codex.join("session_index.jsonl"), NAMES.replace("Inspect map", "Replacement map")).unwrap();
    model.invalidate_source(CODEX);
    refresh(&mut model, &codex);
    load(&mut model, &codex_key);

    assert!(!model.apply_list(old_list, Ok(old_rows)));
    assert!(!model.apply_page(old_read, PageKind::Tail, old_page));
    assert_eq!(model.snapshot(None).unknown[0].summary.title.as_deref(), Some("Replacement map"));
    assert_eq!(messages(model.entries(&codex_key).unwrap()), ["Explain the replacement", "It exports a lookup table."]);
    assert_eq!(messages(model.entries(&key(CLAUDE)).unwrap()), ["Claude fixture prompt", "Claude fixture answer"]);
}

// Bug: a provider-wide fault is treated as either a healthy empty refresh or a fault of all providers.
#[test]
fn provider_fault_and_recovery_preserve_the_other_rows_and_both_stores() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);

    let away = world.codex.with_extension("away");
    fs::rename(&world.codex, &away).unwrap();
    refresh(&mut model, &codex);
    assert_codex_fault(&mut model);
    fs::rename(away, &world.codex).unwrap();
    refresh(&mut model, &codex);
    load(&mut model, &key(CODEX));

    let sessions = world.codex.join("sessions");
    let away = sessions.with_extension("away");
    fs::rename(&sessions, &away).unwrap();
    fs::write(&sessions, "not a directory").unwrap();
    refresh(&mut model, &codex);
    assert_codex_fault(&mut model);
    assert_eq!(fs::read_to_string(&sessions).unwrap(), "not a directory");
    fs::remove_file(&sessions).unwrap();
    fs::rename(away, sessions).unwrap();

    let incompatible = LEGACY.replace("0.179.0", "99.0.0");
    fs::write(&world.rollout, &incompatible).unwrap();
    let before = world.bytes();
    refresh(&mut model, &codex);
    assert_codex_fault(&mut model);
    assert_eq!(world.bytes(), before);

    world.restore_codex();
    let before = world.bytes();
    refresh(&mut model, &codex);
    load(&mut model, &key(CODEX));
    assert_eq!(model.snapshot(None).unknown[0].summary.key, key(CODEX));
    rejected(&mut model, CODEX, Action::Resume, &mut Recorder::default());
    assert_eq!(world.bytes(), before);
}

fn assert_codex_fault(model: &mut MixedSessions<'_>) {
    let snapshot = model.snapshot(None);
    assert_eq!(rows(&snapshot).map(|row| row.summary.key.clone()).collect::<Vec<_>>(), [key(CLAUDE)]);
    assert!(!snapshot.faults.is_empty());
    assert!(snapshot.faults.iter().all(|(provider, _)| provider == CODEX));
    assert!(!model.select(Some(&key(CODEX))));
    load(model, &key(CLAUDE));
    assert_eq!(messages(model.entries(&key(CLAUDE)).unwrap()), ["Claude fixture prompt", "Claude fixture answer"]);
}

#[derive(Debug, PartialEq, Eq)]
enum Effect {
    Focus(TerminalLink),
    Send(TerminalLink, String),
    Start(SessionKey, LaunchRequest),
}

#[derive(Default)]
struct Recorder<'a> {
    links: Vec<TerminalLink>,
    effects: Vec<Effect>,
    refuse_terminal_effects: bool,
    selected_source: Cell<u64>,
    codex: Option<(&'a CodexProvider, PathBuf)>,
}

impl ActionPorts for Recorder<'_> {
    fn link(&self, key: &SessionKey) -> Option<TerminalLink> {
        self.links.iter().find(|link| &link.key == key).cloned()
    }

    fn focus(&mut self, link: &TerminalLink) -> bool {
        self.effects.push(Effect::Focus(link.clone()));
        !self.refuse_terminal_effects
    }

    fn send(&mut self, link: &TerminalLink, text: &str) -> bool {
        self.effects.push(Effect::Send(link.clone(), text.to_owned()));
        !self.refuse_terminal_effects
    }

    fn select_resume(&self, project: &Path, row: &SessionSummary) -> Option<Box<dyn Any>> {
        if row.key.provider() == CODEX {
            let (provider, _) = self.codex.as_ref()?;
            let selection = provider.select_resume(project, &row.key).ok()?;
            return Some(Box::new(selection));
        }
        Some(Box::new(self.selected_source.get()))
    }

    fn prepare_resume(&self, _project: &Path, row: &SessionSummary, selected: &dyn Any) -> Option<LaunchRequest> {
        if row.key.provider() == CODEX {
            let (provider, root) = self.codex.as_ref()?;
            let selection = selected.downcast_ref::<ResumeSelection>()?;
            let evidence = ResumeEvidence {
                key: row.key.clone(),
                root: root.clone(),
                generation: 1,
                state: provider.observe(Path::new(PROJECT), &row.key).state,
                executable: Some("/fixture/codex".into()),
            };
            let data = provider.preflight_resume(selection, &evidence, &evidence).ok()?;
            return Some(LaunchRequest { program: data.program, args: data.args, cwd: data.cwd, environment: vec![] });
        }
        let identity = selected.downcast_ref::<u64>()?;
        (*identity == self.selected_source.get()).then(|| LaunchRequest {
            program: "/fixture/resume-stand-in".into(),
            args: vec!["restore-fixture".into(), row.key.native().into()],
            cwd: row.folder.clone(),
            environment: vec![],
        })
    }

    fn start(&mut self, key: &SessionKey, request: LaunchRequest) -> bool {
        self.effects.push(Effect::Start(key.clone(), request));
        true
    }
}

fn link(provider: &str, window: u64, terminal: u64) -> TerminalLink {
    TerminalLink { key: key(provider), window, terminal, incarnation: 3, pid: 8, process_start: 100000 }
}

fn rejected(model: &mut MixedSessions<'_>, provider: &str, action: Action, recorder: &mut Recorder<'_>) {
    assert!(model.select(Some(&key(provider))));
    let result = model.intent(action, recorder).and_then(|intent| model.dispatch(intent, recorder));
    assert!(result.is_err());
    assert!(recorder.effects.is_empty(), "{:?}", recorder.effects);
}

// Bug: a PID, tab identifier or unrelated process is treated as a verified current window link.
#[test]
fn focus_refuses_reused_pid_reconnected_terminal_and_external_process() {
    let world = World::new();
    world.live("idle");
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    let own = link(CLAUDE, WINDOW, 12);
    let external = link(CODEX, WINDOW + 1, 32);
    let mut ports = Recorder { links: vec![own.clone(), external.clone()], ..Recorder::default() };
    let before = world.bytes();

    assert!(model.select(Some(&key(CLAUDE))));
    let intent = model.intent(Action::Focus, &ports).unwrap();
    model.dispatch(intent, &mut ports).unwrap();
    assert_eq!(ports.effects, [Effect::Focus(own.clone())]);
    ports.effects.clear();

    for changed in [
        TerminalLink { process_start: 100001, ..own.clone() },
        TerminalLink { incarnation: 4, ..own.clone() },
        TerminalLink { window: WINDOW + 1, ..own.clone() },
        TerminalLink { key: SessionKey::new("unrelated", ID), ..own.clone() },
    ] {
        ports.links = vec![own.clone(), external.clone()];
        let pending = model.intent(Action::Focus, &ports).unwrap();
        ports.links = vec![changed, external.clone()];
        assert!(model.dispatch(pending, &mut ports).is_err());
        assert!(ports.effects.is_empty());
    }
    rejected(&mut model, CODEX, Action::Focus, &mut ports);
    assert_eq!(world.bytes(), before);
}

// Bug: focus eligibility or a previous idle observation authorizes a send after state or link changes.
#[test]
fn explicit_send_is_bound_to_current_idle_target_and_payload() {
    let world = World::new();
    world.live("idle");
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    let own = link(CLAUDE, WINDOW, 12);
    let mut ports = Recorder { links: vec![own.clone()], ..Recorder::default() };
    let before = world.bytes();

    assert!(model.select(Some(&key(CLAUDE))));
    let action = model.intent(Action::Send("An explicit reply".into()), &ports).unwrap();
    model.dispatch(action, &mut ports).unwrap();
    assert_eq!(ports.effects, [Effect::Send(own.clone(), "An explicit reply".into())]);
    ports.effects.clear();

    let action = model.intent(Action::Send("Hold this reply".into()), &ports).unwrap();
    ports.links[0].incarnation += 1;
    assert!(model.dispatch(action, &mut ports).is_err());
    ports.links[0] = own.clone();
    refresh(&mut model, &claude);
    assert!(ports.effects.is_empty(), "a recovered link must not retry");
    let action = model.intent(Action::Send("Still held".into()), &ports).unwrap();
    world.live("busy");
    assert!(model.dispatch(action, &mut ports).is_err());
    assert!(ports.effects.is_empty());

    ports.links.push(link(CODEX, WINDOW, 13));
    rejected(&mut model, CODEX, Action::Send("Wrong owner".into()), &mut ports);
    assert_eq!(world.bytes(), before);
}

// Bug: rebuilding a resume selection on refresh discards the evidence that the original source changed.
#[test]
fn resume_reuses_original_selection_and_refuses_unsupported_same_id() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    let mut ports = Recorder { codex: Some((&codex, world.codex.clone())), ..Recorder::default() };
    let before = world.bytes();

    assert!(model.select(Some(&key(CLAUDE))));
    let positive = model.intent(Action::Resume, &ports).unwrap();
    refresh(&mut model, &claude);
    model.dispatch(positive, &mut ports).unwrap();
    assert_eq!(
        ports.effects,
        [Effect::Start(
            key(CLAUDE),
            LaunchRequest {
                program: "/fixture/resume-stand-in".into(),
                args: vec!["restore-fixture".into(), ID.into()],
                cwd: PROJECT.into(),
                environment: vec![],
            },
        )]
    );
    ports.effects.clear();

    let stale = model.intent(Action::Resume, &ports).unwrap();
    ports.selected_source.set(1);
    refresh(&mut model, &claude);
    assert!(model.dispatch(stale, &mut ports).is_err());
    assert!(ports.effects.is_empty());

    // Real Codex can select a verified retained source, while its retained action capabilities stay unavailable.
    assert!(codex.select_resume(Path::new(PROJECT), &key(CODEX)).is_ok());
    rejected(&mut model, CODEX, Action::Resume, &mut ports);
    assert_eq!(world.bytes(), before);
}

// Bug: confirmation is treated as permission to forget a changed selection, replaced source or running session.
#[test]
fn confirmed_forget_revalidates_selection_source_and_liveness() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    let mut ports = Recorder::default();
    let before = world.bytes();

    assert!(model.select(Some(&key(CLAUDE))));
    let changed = model.intent(Action::ForgetConfirmed, &ports).unwrap();
    assert!(model.select(Some(&key(CODEX))));
    assert!(model.select(Some(&key(CLAUDE))));
    assert!(model.dispatch(changed, &mut ports).is_err());
    assert_eq!(world.bytes(), before);

    let replaced = model.intent(Action::ForgetConfirmed, &ports).unwrap();
    model.invalidate_source(CLAUDE);
    refresh(&mut model, &claude);
    assert!(model.select(Some(&key(CLAUDE))));
    assert!(model.dispatch(replaced, &mut ports).is_err());
    assert_eq!(world.bytes(), before);

    let running = model.intent(Action::ForgetConfirmed, &ports).unwrap();
    world.live("busy");
    assert!(model.dispatch(running, &mut ports).is_err());
    assert_eq!(world.bytes(), before);
    world.process.set(ProcessStart::Missing);

    rejected(&mut model, CODEX, Action::ForgetConfirmed, &mut ports);
    assert_eq!(world.bytes(), before);
    assert!(model.select(Some(&key(CLAUDE))));
    let eligible = model.intent(Action::ForgetConfirmed, &ports).unwrap();
    model.dispatch(eligible, &mut ports).unwrap();
    assert!(!world.transcript.exists());
    assert_eq!(fs::read(&world.rollout).unwrap(), before[1]);
    assert_eq!(fs::read(world.codex.join("session_index.jsonl")).unwrap(), before[2]);
    assert_eq!(fs::read(world.app.join("keep")).unwrap(), before[3]);
    assert!(ports.effects.is_empty());
    load(&mut model, &key(CODEX));
}

// Bug: a replaced reader accepts an already-fetched detail or appends its reset page to old dialogue.
#[test]
fn reader_restart_replaces_dialogue_and_invalidates_pending_detail() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &codex);
    let selected = key(CODEX);
    let mut reader = model.open_conversation(&selected).unwrap();
    let tail = reader.tail().unwrap();
    let token = tail
        .entries
        .iter()
        .find_map(|entry| match entry {
            ConversationEntry::Tool { detail, .. } => detail.as_deref(),
            _ => None,
        })
        .unwrap();
    let detail = reader.detail(token);
    assert!(detail.is_ok(), "control has real lazy detail");
    let ticket = model.begin_read(&selected).unwrap();
    assert!(model.apply_page(ticket, PageKind::Tail, tail));
    let pending_detail = model.begin_read(&selected).unwrap();
    let follow = model.begin_read(&selected).unwrap();

    let replacement = world.rollout.with_extension("next");
    fs::write(&replacement, LEGACY.replace("Explain src/map.rs", "Read the new history")).unwrap();
    fs::rename(replacement, &world.rollout).unwrap();
    let reset = reader.follow().unwrap();
    assert!(reset.restarted);
    assert!(model.apply_page(follow, PageKind::Follow, reset));
    assert!(model.accept_detail(pending_detail, detail).is_none());
    assert_eq!(messages(model.entries(&selected).unwrap()), ["Read the new history", "It exports a lookup table."]);
}

fn replace_claude_transcript(world: &World) {
    let old = fs::read_to_string(&world.transcript).unwrap();
    let replacement = world.transcript.with_extension("next");
    fs::write(&replacement, old.replace("Claude fixture prompt", "Claude replacement prompt")).unwrap();
    fs::rename(replacement, &world.transcript).unwrap();
}

// Bug: a restarted reader invalidates its pages but leaves its old action and provider listing usable.
#[test]
fn restarted_reader_retires_old_action_and_listing_only_for_its_provider() {
    let world = World::new();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    load(&mut model, &key(CODEX));
    let claude_key = key(CLAUDE);
    let mut reader = model.open_conversation(&claude_key).unwrap();
    let mut ports = Recorder::default();

    assert!(model.select(Some(&claude_key)));
    let control = model.intent(Action::Resume, &ports).unwrap();
    let control_list = model.begin_list(CLAUDE).unwrap();
    let tail = reader.tail().unwrap();
    assert!(!tail.restarted);
    let ticket = model.begin_read(&claude_key).unwrap();
    assert!(model.apply_page(ticket, PageKind::Tail, tail));
    assert!(model.apply_list(control_list, Ok(claude.list(Path::new(PROJECT)))));
    model.dispatch(control, &mut ports).unwrap();
    assert!(matches!(ports.effects.as_slice(), [Effect::Start(key, _)] if key == &claude_key));
    ports.effects.clear();

    let obsolete = model.intent(Action::Resume, &ports).unwrap();
    let old_list = model.begin_list(CLAUDE).unwrap();
    let old_rows = claude.list(Path::new(PROJECT));
    let peer_list = model.begin_list(CODEX).unwrap();
    let peer_rows = codex.list(Path::new(PROJECT));
    replace_claude_transcript(&world);

    let reset = reader.follow().unwrap();
    assert!(reset.restarted, "real adapter must report the replacement");
    let ticket = model.begin_read(&claude_key).unwrap();
    assert!(model.apply_page(ticket, PageKind::Follow, reset));
    let stale_list_accepted = model.apply_list(old_list, Ok(old_rows));
    let stale_action_dispatched = model.dispatch(obsolete, &mut ports).is_ok();

    assert_eq!((stale_list_accepted, stale_action_dispatched), (false, false));
    assert!(ports.effects.is_empty());
    assert!(model.apply_list(peer_list, Ok(peer_rows)));
    assert_eq!(messages(model.entries(&claude_key).unwrap()), ["Claude replacement prompt", "Claude fixture answer"]);
    assert_eq!(messages(model.entries(&key(CODEX)).unwrap()), ["Explain src/map.rs", "It exports a lookup table."]);
}

// Bug: confirmation bound only to a key deletes a valid replacement and its legacy note.
#[test]
fn confirmed_forget_refuses_unobserved_same_key_replacement() {
    assert_replacement_survives_forget(false);
}

// Bug: an ordinary refresh silently updates an outstanding confirmation to the replacement source.
#[test]
fn confirmed_forget_refuses_same_key_replacement_after_refresh() {
    assert_replacement_survives_forget(true);
}

fn assert_replacement_survives_forget(refresh_after_replace: bool) {
    let world = World::new();
    let note = world.app.join(format!("claude/threads/{ID}.json"));
    fs::create_dir_all(note.parent().unwrap()).unwrap();
    fs::write(&note, r#"{"fixture":"keep this note"}"#).unwrap();
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);

    let claude_key = key(CLAUDE);
    assert!(model.select(Some(&claude_key)));
    let mut ports = Recorder::default();
    let confirmation = model.intent(Action::ForgetConfirmed, &ports).unwrap();
    replace_claude_transcript(&world);
    let before = world.bytes();
    let before_note = fs::read(&note).unwrap();
    if refresh_after_replace {
        refresh(&mut model, &claude);
    }

    let outcome = model.dispatch(confirmation, &mut ports);
    assert!(outcome.is_err(), "confirmation deleted the replacement: {outcome:?}");
    assert_eq!(world.bytes(), before);
    assert_eq!(fs::read(&note).unwrap(), before_note);
    assert!(ports.effects.is_empty());
    load(&mut model, &claude_key);
    assert_eq!(messages(model.entries(&claude_key).unwrap()), ["Claude replacement prompt", "Claude fixture answer"]);
}

// Bug: project membership alone admits a live session that moved away from its selected creation folder.
#[test]
fn focus_and_send_refuse_same_live_key_moved_within_project() {
    for destination in ["/p/b", "/p/a/b"] {
        let world = World::new();
        let transcript = fs::read_to_string(&world.transcript).unwrap().replace(r#""cwd":"/p""#, r#""cwd":"/p/a""#);
        fs::write(&world.transcript, &transcript).unwrap();
        world.live("idle");
        let start = |pid| world.process_start(pid);
        let claude = world.claude(&start);
        let codex = world.codex();
        let mut model = model(&claude, &codex);
        refresh(&mut model, &claude);
        refresh(&mut model, &codex);
        let selected = key(CLAUDE);
        assert_eq!(model.snapshot(None).live[0].summary.folder, Path::new("/p/a"));
        assert!(model.select(Some(&selected)));
        let mut ports = Recorder { links: vec![link(CLAUDE, WINDOW, 12)], ..Recorder::default() };
        let focus = model.intent(Action::Focus, &ports).unwrap();
        let send = model.intent(Action::Send("Held reply".into()), &ports).unwrap();
        let before = claude.observe(Path::new(PROJECT), &selected);
        assert_eq!(before.pid, Some(8));

        let replacement = world.transcript.with_extension("next");
        fs::write(&replacement, transcript.replace(r#""cwd":"/p/a""#, &format!(r#""cwd":"{destination}""#))).unwrap();
        fs::rename(replacement, &world.transcript).unwrap();
        assert_eq!(claude.observe(Path::new(PROJECT), &selected), before, "same live session in project scope");

        let focus_outcome = model.dispatch(focus, &mut ports);
        let send_outcome = model.dispatch(send, &mut ports);
        assert!(
            focus_outcome.is_err() && send_outcome.is_err() && ports.effects.is_empty(),
            "{destination}: focus={focus_outcome:?}, send={send_outcome:?}, effects={:?}",
            ports.effects
        );
    }
}

// Bug: ordinary transcript growth is treated as loss of live identity, or a rejected terminal effect as success.
#[test]
fn live_actions_survive_append_and_propagate_terminal_refusal() {
    use std::io::Write;

    let world = World::new();
    world.live("idle");
    let start = |pid| world.process_start(pid);
    let claude = world.claude(&start);
    let codex = world.codex();
    let mut model = model(&claude, &codex);
    refresh(&mut model, &claude);
    refresh(&mut model, &codex);
    assert!(model.select(Some(&key(CLAUDE))));
    let own = link(CLAUDE, WINDOW, 12);
    let mut ports = Recorder { links: vec![own.clone()], ..Recorder::default() };
    let focus = model.intent(Action::Focus, &ports).unwrap();
    let send = model.intent(Action::Send("Still for this terminal".into()), &ports).unwrap();

    let mut transcript = fs::OpenOptions::new().append(true).open(&world.transcript).unwrap();
    writeln!(
        transcript,
        r#"{{"type":"assistant","uuid":"a-2","cwd":"/p","version":"2.1.341","timestamp":"2026-12-17T10:00:05.000Z","sessionId":"{ID}","message":{{"role":"assistant","content":"New row"}}}}"#
    )
    .unwrap();
    drop(transcript);
    model.dispatch(focus, &mut ports).unwrap();
    model.dispatch(send, &mut ports).unwrap();
    assert_eq!(
        ports.effects,
        [Effect::Focus(own.clone()), Effect::Send(own.clone(), "Still for this terminal".into())]
    );

    ports.effects.clear();
    ports.refuse_terminal_effects = true;
    let focus = model.intent(Action::Focus, &ports).unwrap();
    let send = model.intent(Action::Send("Rejected at the terminal".into()), &ports).unwrap();
    assert_eq!(model.dispatch(focus, &mut ports), Err(agent_sessions::mixed::ActionRefusal::EffectRefused));
    assert_eq!(model.dispatch(send, &mut ports), Err(agent_sessions::mixed::ActionRefusal::EffectRefused));
    assert_eq!(ports.effects, [Effect::Focus(own.clone()), Effect::Send(own, "Rejected at the terminal".into())]);
}
