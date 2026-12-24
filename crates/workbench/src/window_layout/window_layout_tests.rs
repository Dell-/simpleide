//! A whole example, the body alone, the project form, error lines, value shape.

use super::window_layout_test_support::{EXAMPLE_BODY, EXAMPLE_BODY_RECORD, HEADER, body, decode, error_line, recode};
use super::{Form, decode_body, encode_body, encode_body_bytes};
use crate::keyvalue::{self, Line};

// Break (bug): the encoding drifts from the example body (a key renamed, the order changed, a
// share or index written differently), or the Record form loses / misplaces a restore line.
#[test]
fn example_round_trips_in_both_forms() {
    let file = format!("# simple-ide: this project's window layout\nformat = 1\n{EXAMPLE_BODY}");
    let lines: Vec<&str> = file.lines().collect();
    let body_text = format!("{}\n", lines[2..].join("\n"));
    assert_eq!(recode(&body_text, Form::Project), EXAMPLE_BODY.as_bytes());
    let again = format!("{}\n{}\n{}", lines[0], lines[1], String::from_utf8(recode(&body_text, Form::Project)).unwrap());
    assert_eq!(again, file);
    assert_eq!(recode(EXAMPLE_BODY_RECORD, Form::Record), EXAMPLE_BODY_RECORD.as_bytes());
}

// Break (bug): the body's encoder writes the store's comment or a `format` line (the record would then hold
// two `format` lines), or the decoder reads past its own lines.
#[test]
fn body_has_no_comment_and_no_format_line() {
    let layout = decode(EXAMPLE_BODY, Form::Project).unwrap();
    let lines = encode_body(&layout, Form::Project);
    assert_eq!(lines.first(), Some(&Line::Pair { key: "window".to_string(), value: b"1280 800".to_vec() }));
    for line in &lines {
        match line {
            Line::Pair { key, .. } => assert_ne!(key, "format"),
            other => panic!("the body holds only pairs, got {other:?}"),
        }
    }
    let bytes = encode_body_bytes(&layout, Form::Project);
    assert_eq!(bytes, keyvalue::encode(&lines));
    assert!(bytes.starts_with(b"window = 1280 800\n"));
    assert_eq!(decode_body(&lines, Form::Project).map(|l| encode_body_bytes(&l, Form::Project)), Ok(bytes));
}

// Record shape. Break (bug): the layout's decoder swallows the record's head (`process`, `state.<id>`,
// unknown head keys) into the value, so a crashed host is never found; or the re-encoded record loses a head
// line or writes `format` / the size twice.
#[test]
fn record_body_is_read_alone_and_the_head_is_untouched() {
    let head = "format = 1\nfolder = /home/ann/proj\nstate.1 = running\nprocess = 1 4242 99\nfuture-head = keep\n";
    let record = format!("{head}{EXAMPLE_BODY_RECORD}");
    let split_at = record.find("window = ").unwrap();
    let (head_part, body_part) = record.split_at(split_at);
    assert_eq!(head_part, head);
    let layout = decode(body_part, Form::Record).unwrap();
    let encoded = encode_body_bytes(&layout, Form::Record);
    let text = String::from_utf8(encoded.clone()).unwrap();
    for word in ["format", "folder", "state.1", "process", "future-head", "4242"] {
        assert!(!text.contains(word), "{word} leaked into the value: {text}");
    }
    let rebuilt = format!("{head_part}{text}");
    assert_eq!(rebuilt, record);
    assert_eq!(rebuilt.matches("format = ").count(), 1);
    assert_eq!(rebuilt.matches("window = ").count(), 1);
    // Given the whole record, the first line is not `window`: an error at line 1, never a value.
    assert_eq!(error_line(record.as_bytes(), Form::Record), 1);
}

// Break (bug): a session id leaks into a versioned file: `for_project` returns the value unchanged,
// or the Project encoder writes keys it holds; or a hostile `restore` line in `.side` is accepted.
#[test]
fn the_project_form_never_holds_a_restore_key() {
    let record = "window = 1280 800\nmaximized = no\nside = 200\nsplit = row 10000 1\npanel = terminal 10000\n\
tab = bash 1\nrestore = sess-1\ntab = bash 2\nrestore = sess-2\nactive = 1\nfocus = 0 1\n";
    let project = "window = 1280 800\nmaximized = no\nside = 200\nsplit = row 10000 1\npanel = terminal 10000\n\
tab = bash 1\ntab = bash 2\nactive = 1\nfocus = 0 1\n";
    let value = decode(record, Form::Record).unwrap();
    assert_eq!(encode_body_bytes(&value, Form::Record), record.as_bytes(), "the record keeps its keys");
    assert_eq!(encode_body_bytes(&value, Form::Project), project.as_bytes(), "Project writes none");
    let stripped = value.for_project();
    assert_eq!(encode_body_bytes(&stripped, Form::Record), project.as_bytes(), "for_project holds none");
    assert_eq!(encode_body_bytes(&stripped, Form::Project), project.as_bytes());
    assert_eq!(error_line(record.as_bytes(), Form::Project), 7, "a restore line makes the file unreadable");
}

// Break (bug): the report of a broken file names the wrong line: the error counts
// from 0, skips comment / blank lines, or is relative to the file instead of the lines given.
#[test]
fn error_line_is_one_based_within_the_lines_given() {
    let bad = "split = row 10000 2\npanel = terminal 5000\npanel = A 5000\n";
    let text = body(bad);
    assert_eq!(error_line(text.as_bytes(), Form::Project), 6);
    let with_comment = body(&format!("# a comment\n\n{bad}"));
    assert_eq!(error_line(with_comment.as_bytes(), Form::Project), 8, "comment and blank lines are counted");
    let escape = body("split = row 10000 1\npanel = terminal 10000\ntab = a\\qb\n");
    assert_eq!(error_line(escape.as_bytes(), Form::Project), 6, "a line the codec rejects");
    // The caller hands over only its tail of the file: the line is within the lines given.
    let record = format!("format = 1\nfolder = /home/ann/p\n{text}");
    let all = keyvalue::decode(record.as_bytes()).unwrap();
    assert_eq!(decode_body(&all[2..], Form::Project).unwrap_err().line, 6);
    assert_eq!(decode_body(&all[1..], Form::Project).unwrap_err().line, 1, "`folder` is not a `window` line");
}

// Break (bug): a crash or an error on an empty work area, an `active` written for a panel with no tab, or
// a kind the module does not know dropped (kinds are only text here).
#[test]
fn value_shape_edges_round_trip() {
    let empty = HEADER;
    assert_eq!(recode(empty, Form::Project), empty.as_bytes());
    let maximised = "window = 800 600\nmaximized = yes\nside = 0\n";
    assert_eq!(recode(maximised, Form::Project), maximised.as_bytes());
    let mixed = body("split = column 10000 2\npanel = zz-future-kind9 5000\npanel = terminal 5000\ntab = t\nactive = 0\n");
    assert_eq!(recode(&mixed, Form::Project), mixed.as_bytes(), "no tab: no `active`; unknown kind kept");
    // `hidden` only when hidden; a hidden panel with no tab.
    let hidden = body("split = row 10000 2\npanel = a 5000\nhidden = yes\npanel = b 5000\n");
    assert_eq!(recode(&hidden, Form::Project), hidden.as_bytes());
    // Required lines and their order.
    for bad in ["", "window = 1 1\n", "maximized = no\nwindow = 1 1\nside = 1\n", "window = 1 1\nmaximized = maybe\nside = 1\n"] {
        error_line(bad.as_bytes(), Form::Project);
    }
}
