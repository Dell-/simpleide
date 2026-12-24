//! Route real window ports to a disposable contribution without starting a shell.

mod dispatch;

use std::cell::RefCell;

use contract::points::TerminalService;
use contract::{
    BoundDispatch, Contributes, DispatchOutcome, ItemKey, OpenedTerminal, Point, TerminalError, TerminalFacts,
    TerminalInput, TerminalOpening, TerminalRoutes, TerminalScope, TerminalTarget, WindowParts, dispatch_pair,
};
use gpui_kit::{App, TestAppContext, component::IconName};

use super::{open_list, PathBuf};

struct Shells {
    scope: TerminalScope,
    rows: RefCell<Vec<TerminalFacts>>,
}

impl Default for Shells {
    fn default() -> Self {
        let scope = TerminalScope::new();
        let target = scope.issue(ItemKey(1));
        let rows = RefCell::new(vec![TerminalFacts {
            target,
            label: "initial".into(),
            folder: "/fixture/initial".into(),
            shell_pid: Some(101),
            observation: None,
            opened_by: None,
            user_has_it: false,
        }]);
        Self { scope, rows }
    }
}

fn change(
    target: &TerminalTarget, parts: &WindowParts, suffix: &str,
) -> Result<(), TerminalError> {
    let state = parts.get::<Shells>();
    if !state.scope.is_current(target) {
        return Err(TerminalError::Gone);
    }
    let mut rows = state.rows.borrow_mut();
    let row = rows.iter_mut().find(|row| &row.target == target).ok_or(TerminalError::Gone)?;
    row.label.push_str(suffix);
    Ok(())
}

struct Pending {
    folder: PathBuf,
    input: TerminalInput,
    grant: BoundDispatch,
}

thread_local! {
    static READINESS: RefCell<Vec<Pending>> = const { RefCell::new(Vec::new()) };
}

const ROUTES: TerminalRoutes = TerminalRoutes {
    list: |parts, _| Ok(parts.get::<Shells>().rows.borrow().clone()),
    show: |target, parts, _| change(target, parts, " shown"),
    paste: |target, text, parts, _| change(target, parts, text),
    enter: |target, parts, _| change(target, parts, " Enter"),
    kind: "tkind",
    read: |_, _, _, _| Err(TerminalError::Gone),
    running: |_, _, _| Err(TerminalError::Gone),
    close: |_, _, _| Err(TerminalError::Gone),
    open: |TerminalOpening { folder, input, by }, permit, parts, _, _, _| {
        let state = parts.get::<Shells>();
        let mut rows = state.rows.borrow_mut();
        let target = state.scope.issue(ItemKey(rows.len() as u64 + 1));
        let (grant, receipt) = permit.bind(&target)?;
        rows.push(TerminalFacts {
            target: target.clone(),
            label: "accepted".into(),
            folder: folder.clone(),
            shell_pid: None,
            observation: None,
            opened_by: by,
            user_has_it: false,
        });
        READINESS.with_borrow_mut(|queued| queued.push(Pending { folder, input, grant }));
        Ok((target, receipt))
    },
};

const SERVICE: contract::Component = contract::Component {
    id: "fixture-service",
    name: "Fixture Terminal Routes",
    icon: IconName::FolderOpen,
    written_for: contract::VERSION,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[Contributes { point: TerminalService::ID, what: "Terminal routes for a test fixture" }],
    start: |start| start.contribute::<TerminalService>(ROUTES),
};
const FIXTURE: &[contract::Component] = &[SERVICE, super::test_kind::TKIND];

fn take_open() -> Pending {
    READINESS.with_borrow_mut(|queued| queued.pop().expect("the fixture accepted one open"))
}

fn program_open(port: &contract::Terminals, cx: &mut App) -> (contract::DispatchIssuer, OpenedTerminal) {
    let (issuer, permit) = dispatch_pair();
    let input = TerminalInput::Program {
        executable: "/fixture/test program".into(),
        args: vec!["--fixture".into(), "one 'argument' ; $(text)".into()],
        env: vec![("FIXTURE_ENV".into(), "scoped value".into())],
    };
    let opened = port.open(TerminalOpening { folder: "/fixture/new project".into(), input, by: None }, permit, cx).expect("window service accepts open");
    (issuer, opened)
}

// Break (bug): absent service accidentally runs a route or reports that an empty Terminal is available.
#[gpui_kit::test]
fn terminal_port_reports_unavailable_for_all_routes_when_no_service_exists(cx: &mut TestAppContext) {
    let window = open_list(cx, &[], None);
    let terminals = window.ports(cx).terminals;
    let target = TerminalScope::new().issue(ItemKey(1));
    let (_issuer, permit) = dispatch_pair();
    cx.update(|cx| {
        assert_eq!(terminals.list(cx).unwrap_err(), TerminalError::Unavailable);
        assert_eq!(terminals.show(&target, cx), Err(TerminalError::Unavailable));
        assert_eq!(terminals.paste(&target, "text", cx), Err(TerminalError::Unavailable));
        assert_eq!(terminals.enter(&target, cx), Err(TerminalError::Unavailable));
        let error = terminals.open(TerminalOpening { folder: "/fixture".into(), input: TerminalInput::Typed("command".into()), by: None }, permit, cx).unwrap_err();
        assert_eq!(error, TerminalError::Unavailable);
    });
}

// Break (bug): use shared window parts, address by item number, forward a different payload or treat tab acceptance
// as command dispatch. Exercise actual frame routing and observe distinct terminal states in two open windows.
#[gpui_kit::test]
fn terminal_port_routes_exact_targets_and_generic_open_data_in_its_own_window(cx: &mut TestAppContext) {
    let first = open_list(cx, FIXTURE, None);
    let second = open_list(cx, FIXTURE, None);
    let a = first.ports(cx).terminals;
    let b = second.ports(cx).terminals;
    cx.update(|cx| {
        let first = a.list(cx).unwrap().remove(0);
        let second = b.list(cx).unwrap().remove(0);
        assert_eq!(first.shell_pid, Some(101));
        assert_eq!(second.shell_pid, Some(101));
        assert_ne!(first.target, second.target);
        assert_eq!(first.folder, PathBuf::from("/fixture/initial"));
        assert_eq!(b.show(&first.target, cx), Err(TerminalError::Gone));
        assert_eq!(b.paste(&first.target, "foreign", cx), Err(TerminalError::Gone));
        assert_eq!(b.enter(&first.target, cx), Err(TerminalError::Gone));
        a.show(&first.target, cx).unwrap();
        a.paste(&first.target, " literal '\u{1b}'", cx).unwrap();
        a.enter(&first.target, cx).unwrap();
        assert_eq!(a.list(cx).unwrap()[0].label, "initial shown literal '\u{1b}' Enter");
        assert_eq!(b.list(cx).unwrap()[0].label, "initial");

        let (issuer, (target, receipt)) = program_open(&a, cx);
        let rows = a.list(cx).unwrap();
        assert_eq!([&rows[0].target, &rows[1].target], [&first.target, &target]);
        assert_eq!(rows[1].folder, PathBuf::from("/fixture/new project"));
        assert_eq!(b.list(cx).unwrap().len(), 1);
        assert_eq!(receipt.target(), &target);
        assert_eq!(receipt.id(), issuer.id());
        assert_eq!(receipt.try_outcome(), None);
        let Pending { folder, input, grant } = take_open();
        assert_eq!(folder, PathBuf::from("/fixture/new project"));
        assert_eq!(input, TerminalInput::Program {
            executable: "/fixture/test program".into(),
            args: vec!["--fixture".into(), "one 'argument' ; $(text)".into()],
            env: vec![("FIXTURE_ENV".into(), "scoped value".into())],
        });
        grant.try_consume().unwrap().dispatched();
        assert!(!issuer.cancel(), "later cancellation cannot revoke a consumed attempt");
        assert_eq!(receipt.try_outcome(), Some(DispatchOutcome::Dispatched));
    });
}

// Break (bug): typed opens skip the grant path or an accepted open continues after its issuer cancels before readiness.
#[gpui_kit::test]
fn terminal_port_revokes_a_typed_open_without_a_provider_worker(cx: &mut TestAppContext) {
    let window = open_list(cx, FIXTURE, None);
    let port = window.ports(cx).terminals;
    cx.update(|cx| {
        let (issuer, permit) = dispatch_pair();
        let (target, receipt) = port.open(TerminalOpening { folder: "/fixture/typed".into(), input: TerminalInput::Typed("typed command".into()), by: None }, permit, cx).unwrap();
        let pending = take_open();
        assert_eq!(pending.input, TerminalInput::Typed("typed command".into()));
        assert_eq!(receipt.target(), &target);
        assert!(issuer.cancel());
        assert!(pending.grant.try_consume().is_err(), "a refused attempt dispatches zero commands");
        assert!(matches!(receipt.try_outcome(), Some(DispatchOutcome::Refused(_))));
    });
}

thread_local! {
    static OBSERVATION: std::cell::Cell<Option<contract::TerminalObservation>> = const { std::cell::Cell::new(None) };
}

const OBSERVATION_FIXTURE: &[contract::Component] = &[contract::Component {
    start: |start| start.contribute::<TerminalService>(TerminalRoutes {
        list: |parts, cx| {
            let mut rows = (ROUTES.list)(parts, cx)?;
            rows[0].observation = OBSERVATION.get();
            Ok(rows)
        },
        ..ROUTES
    }),
    ..SERVICE
}];

// Break (bug): list loses the optional process observation or caches it for the lifetime of the terminal target.
#[gpui_kit::test]
fn terminal_port_lists_fresh_foreground_identity_without_rebinding_the_target(cx: &mut TestAppContext) {
    use contract::{ProcessIdentity, TerminalObservation};

    let window = open_list(cx, OBSERVATION_FIXTURE, None);
    let port = window.ports(cx).terminals;
    let shell = ProcessIdentity { pid: 101, start: 1001 };
    let first = TerminalObservation {
        shell,
        foreground: ProcessIdentity { pid: 202, start: 2001 },
        generation: 1,
    };
    let replacement = TerminalObservation {
        shell,
        foreground: ProcessIdentity { pid: 202, start: 2002 },
        generation: 2,
    };
    cx.update(|cx| {
        OBSERVATION.set(None);
        let initial = port.list(cx).unwrap().remove(0);
        assert_eq!(initial.observation, None);
        assert_eq!(initial.shell_pid, Some(101));
        for observation in [first, replacement] {
            OBSERVATION.set(Some(observation));
            let current = port.list(cx).unwrap().remove(0);
            assert_eq!(current.target, initial.target);
            assert_eq!(current.shell_pid, initial.shell_pid);
            assert_eq!(current.observation, Some(observation));
        }
        OBSERVATION.set(None);
    });
}
