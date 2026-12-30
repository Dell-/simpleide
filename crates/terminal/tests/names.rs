//! The tab names: the shell's file name and the smallest number not used by an open tab.

use terminal::TerminalNames;

#[test]
fn a_name_is_the_shells_file_name_and_a_number() {
    let mut names = TerminalNames::new();
    assert_eq!(names.take("/bin/bash"), "bash 1");
    assert_eq!(names.take("/usr/bin/fish"), "fish 1");
    assert_eq!(names.take("sh"), "sh 1");
}

#[test]
fn the_number_is_the_smallest_one_no_open_tab_uses() {
    let mut names = TerminalNames::new();
    assert_eq!(names.take("/bin/bash"), "bash 1");
    assert_eq!(names.take("/bin/bash"), "bash 2");
    assert_eq!(names.take("/bin/bash"), "bash 3");
    names.release("bash 2");
    assert_eq!(names.take("/bin/bash"), "bash 2");
    assert_eq!(names.take("/bin/bash"), "bash 4");
    names.release("bash 1");
    names.release("bash 4");
    assert_eq!(names.take("/bin/bash"), "bash 1");
}

#[test]
fn releasing_a_name_that_is_not_taken_changes_nothing() {
    let mut names = TerminalNames::new();
    assert_eq!(names.take("/bin/bash"), "bash 1");
    names.release("bash 7");
    assert_eq!(names.take("/bin/bash"), "bash 2");
}

#[test]
fn a_last_exe_is_no_part_of_a_tabs_name() {
    let mut names = TerminalNames::new();
    assert_eq!(names.take("powershell.exe"), "powershell 1");
    assert_eq!(names.take("PWSH.EXE"), "PWSH 1");
    assert_eq!(names.take("/bin/bash"), "bash 1");
    assert!(TerminalNames::is_own("powershell 1", "powershell.exe"));
}
