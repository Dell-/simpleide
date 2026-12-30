//! Windows: the rules over what a token says of a process's rights.

use std::io;

use crate::values::WindowRights;

/// The values of the system's `TOKEN_ELEVATION_TYPE`.
const DEFAULT: u32 = 1;
const FULL: u32 = 2;
const LIMITED: u32 = 3;

/// The integrity level High, the one of an elevated program.
const HIGH: &str = "S-1-16-12288";

/// What an elevated token of the type Default says further, and what the system's policy says.
pub struct Witnesses {
    pub standing: Standing<String>,
    pub enable_lua: io::Result<Option<u32>>,
    pub filter_administrator_token: io::Result<Option<u32>>,
}

/// The rule over the token's two answers: whether it is elevated, and its elevation type. Answers that do not fit
/// each other tell nothing.
pub(super) fn rights_of(
    elevated: io::Result<u32>,
    kind: io::Result<u32>,
    witnesses: impl FnOnce() -> io::Result<Witnesses>,
) -> WindowRights {
    match (elevated, kind) {
        (Ok(0), Ok(DEFAULT | LIMITED)) => WindowRights::Ordinary,
        (Ok(1), Ok(FULL)) => WindowRights::StartedAsAdministrator,
        // No linked token says too little: a service, a task or a remote session gets such a token in an account
        // that has ordinary programs too.
        (Ok(1), Ok(DEFAULT)) => match witnesses() {
            Ok(said) if always_an_administrators(&said) => WindowRights::AlwaysAdministrator,
            Ok(_) => WindowRights::StartedAsAdministrator,
            Err(_) => WindowRights::CannotTell,
        },
        _ => WindowRights::CannotTell,
    }
}

/// Whether every program of the account is an administrator's: User Account Control is off, or the account is the
/// built-in Administrator and the policy does not filter it. A value that was not read opens nothing.
fn always_an_administrators(said: &Witnesses) -> bool {
    let Standing { user, level, administrators } = &said.standing;
    let control_off = matches!(said.enable_lua, Ok(Some(0)));
    // Absent is the documented default, not filtered.
    let unfiltered = matches!(said.filter_administrator_token, Ok(None | Some(0)));
    level == HIGH && *administrators && (control_off || is_built_in_administrator(user) && unfiltered)
}

/// The account that Windows itself makes, whatever it is called: a machine's or a domain's SID with the number 500.
fn is_built_in_administrator(sid: &str) -> bool {
    sid.strip_prefix("S-1-5-21-").is_some_and(|rest| rest.ends_with("-500"))
}

/// What of a process decides whether it may be the other end of the host's socket.
pub struct Standing<Sid> {
    pub user: Sid,
    pub level: Sid,
    /// The group Administrators is in force in its token: enabled, and not only there to deny.
    pub administrators: bool,
}

pub(super) fn may_meet<Sid: PartialEq>(theirs: &Standing<Sid>, ours: &Standing<Sid>) -> bool {
    theirs.user == ours.user && theirs.level == ours.level && theirs.administrators == ours.administrators
}

#[cfg(test)]
mod tests {
    use super::*;

    // Breaks (bug): an elevated window, or one that Windows says nothing sure about, gets a host that a program without
    // the rights can command.
    #[test]
    fn only_a_window_surely_without_the_rights_is_ordinary() {
        use WindowRights::{CannotTell, Ordinary, StartedAsAdministrator};
        let rows = [
            (Some(0), Some(DEFAULT), Ordinary),
            (Some(0), Some(LIMITED), Ordinary),
            (Some(1), Some(FULL), StartedAsAdministrator),
            (Some(1), Some(DEFAULT), StartedAsAdministrator),
            (Some(0), Some(FULL), CannotTell),
            (Some(1), Some(LIMITED), CannotTell),
            (Some(0), Some(4), CannotTell),
            (Some(1), Some(0), CannotTell),
            (None, Some(DEFAULT), CannotTell),
            (Some(0), None, CannotTell),
            (Some(1), None, CannotTell),
            (None, None, CannotTell),
        ];
        for (elevated, kind, rights) in rows {
            let answer = |value: Option<u32>| value.ok_or_else(|| io::Error::other("no answer"));
            let not_always = || Ok(witnesses("S-1-5-21-1-2-3-1001", HIGH, true, Some(1), None));
            assert_eq!(rights_of(answer(elevated), answer(kind), not_always), rights, "{elevated:?} {kind:?}");
        }
    }

    const BUILT_IN: &str = "S-1-5-21-1-2-3-500";

    /// A policy value of `None` is an absent one.
    fn witnesses(user: &str, level: &str, administrators: bool, lua: Option<u32>, filter: Option<u32>) -> Witnesses {
        Witnesses {
            standing: Standing { user: user.to_owned(), level: level.to_owned(), administrators },
            enable_lua: Ok(lua),
            filter_administrator_token: Ok(filter),
        }
    }

    fn of_an_elevated_default_token(said: io::Result<Witnesses>) -> WindowRights {
        rights_of(Ok(1), Ok(DEFAULT), || said)
    }

    // Breaks (bug): a window that an ordinary program of the same user runs beside gets a host, or one that is always
    // an administrator's gets none.
    #[test]
    fn a_window_is_always_an_administrators_only_when_both_witnesses_say_so() {
        use WindowRights::{AlwaysAdministrator as Always, StartedAsAdministrator as Started};
        const USER: &str = "S-1-5-21-1-2-3-1001";
        const SYSTEM_LEVEL: &str = "S-1-16-16384";
        let rows = [
            (USER, HIGH, true, Some(0), None, Always),
            (USER, HIGH, true, Some(0), Some(1), Always),
            (BUILT_IN, HIGH, true, Some(1), None, Always),
            (BUILT_IN, HIGH, true, Some(1), Some(0), Always),
            (BUILT_IN, HIGH, true, None, Some(0), Always),
            (USER, HIGH, true, Some(1), None, Started),
            (USER, HIGH, true, None, None, Started),
            (BUILT_IN, HIGH, true, Some(1), Some(1), Started),
            ("S-1-5-32-500", HIGH, true, Some(1), None, Started),
            ("S-1-5-21-500", HIGH, true, Some(1), None, Started),
            ("S-1-5-21-1-2-3-1500", HIGH, true, Some(1), None, Started),
            ("S-1-5-21-1-2-3-5000", HIGH, true, Some(1), None, Started),
            (USER, SYSTEM_LEVEL, true, Some(0), None, Started),
            (USER, HIGH, false, Some(0), None, Started),
        ];
        for (user, level, administrators, lua, filter, rights) in rows {
            let said = Ok(witnesses(user, level, administrators, lua, filter));
            let row = (user, level, administrators, lua, filter);
            assert_eq!(of_an_elevated_default_token(said), rights, "{row:?}");
        }
    }

    // Breaks (bug): a value that cannot be read counts as the one that opens the host.
    #[test]
    fn an_unread_policy_value_never_makes_a_window_always_an_administrators() {
        let unread = || Err(io::Error::other("no answer"));
        let mut no_lua = witnesses("S-1-5-21-1-2-3-1001", HIGH, true, None, None);
        no_lua.enable_lua = unread();
        let mut no_filter = witnesses(BUILT_IN, HIGH, true, Some(1), None);
        no_filter.filter_administrator_token = unread();
        for said in [no_lua, no_filter] {
            assert_eq!(of_an_elevated_default_token(Ok(said)), WindowRights::StartedAsAdministrator);
        }
    }

    // Breaks (bug): a failed call of the token reads as an answer about the window.
    #[test]
    fn witnesses_that_the_token_does_not_give_tell_nothing() {
        assert_eq!(of_an_elevated_default_token(Err(io::Error::other("no answer"))), WindowRights::CannotTell);
    }

    // Breaks (bug): the policy is read, and can answer, for a token it says nothing about.
    #[test]
    fn only_an_elevated_default_token_is_asked_further() {
        for (elevated, kind) in [(0, DEFAULT), (0, LIMITED), (0, FULL), (1, FULL), (1, LIMITED)] {
            rights_of(Ok(elevated), Ok(kind), || panic!("asked for {elevated} {kind}"));
        }
    }

    // Breaks (bug): a program the user started with fewer rights, its Administrators only denying, commands a shell
    // that has them in force.
    #[test]
    fn a_peer_that_differs_in_one_of_the_three_is_not_met() {
        let standing = |user, level, administrators| Standing { user, level, administrators };
        for administrators in [false, true] {
            let ours = standing("user", "high", administrators);
            let rows = [
                (standing("user", "high", administrators), true),
                (standing("other", "high", administrators), false),
                (standing("user", "medium", administrators), false),
                (standing("user", "high", !administrators), false),
            ];
            for (theirs, met) in rows {
                let row = (theirs.user, theirs.level, theirs.administrators, administrators);
                assert_eq!(may_meet(&theirs, &ours), met, "{row:?}");
            }
        }
    }
}
