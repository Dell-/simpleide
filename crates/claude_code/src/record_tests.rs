//! Unit tests of `record`: the one table of bookkeeping kinds and the one cleaning function.

use std::time::{Duration, UNIX_EPOCH};

use crate::record::{clean_text, parse_line, Meta, Record, Span};

fn span_of(line: &str, offset: u64) -> Span {
    Span { offset, len: line.len() as u32 }
}

/// Break (bug): a kind lost from the table (it becomes `Unknown` and is drawn as an unknown entry), or a
/// kind mapped to the wrong variant. The list is every bookkeeping kind, `queue-operation` and `system` included, and
/// is written out here, not read from the code.
#[test]
fn every_kind_of_the_table_is_bookkeeping_with_its_kind_and_span() {
    let kinds = [
        "api-request", "api-request-route", "api-request-shape", "api-request-blob", "data-flow-records", "atis-latch",
        "session-owner", "tools-used", "cost-state",
        "last-prompt", "mode", "permission-mode", "file-history-snapshot", "derived-from",
        "queue-operation", "attachment",
    ];
    for kind in kinds {
        let line = format!("{{\"type\":\"{kind}\",\"sessionId\":\"s\"}}");
        assert_eq!(parse_line(line.as_bytes(), 123), Record::Bookkeeping { kind: kind.to_string(), meta: Meta::default(), span: span_of(&line, 123) }, "{kind}");
    }
}

/// Break (bug): an invented kind taken for bookkeeping (a new Claude Code record would vanish instead of
/// showing as unknown), or a known kind with a field missing taken for a record.
#[test]
fn an_invented_kind_or_a_known_kind_missing_its_fields_is_unknown() {
    let invented = "{\"type\":\"zz-invented-kind\",\"sessionId\":\"s\"}";
    assert_eq!(parse_line(invented.as_bytes(), 0), Record::Unknown { kind: "zz-invented-kind".into(), span: span_of(invented, 0) });
    let no_message = "{\"type\":\"user\",\"uuid\":\"u\"}";
    assert_eq!(parse_line(no_message.as_bytes(), 5), Record::Unknown { kind: "user".into(), span: span_of(no_message, 5) });
    let no_title = "{\"type\":\"ai-title\"}";
    assert_eq!(parse_line(no_title.as_bytes(), 9), Record::Unknown { kind: "ai-title".into(), span: span_of(no_title, 9) });
}

/// Break (bug): the `pasted_content` wrapper or an `[Image #n]` mark left in the
/// text, or ordinary text with brackets / angle brackets damaged.
#[test]
fn the_cleaning_function_removes_the_wrapper_and_the_image_mark_only() {
    let pasted = "\n\n<pasted_content id=\"5dff\">\nline one\n    indented\n</pasted_content id=\"5dff\">\n";
    let cleaned = clean_text(pasted);
    assert_eq!(cleaned.trim_end(), "line one\n    indented");
    assert_eq!(cleaned, cleaned.trim_start());
    assert_eq!(clean_text("[Image #1]> a quoted line\nsecond"), "> a quoted line\nsecond");
    for plain in ["plain text", "a < b and [x] and [Image] and Image #1", "if a<b { c[1] }"] {
        assert_eq!(clean_text(plain), plain);
    }
}

/// Break (bug): the time / folder / version of a bookkeeping row dropped (a card's first and last time and folder
/// read them through `Record::meta`).
#[test]
fn every_row_carries_its_time_folder_and_newer_mark_in_meta() {
    for kind in ["system", "attachment", "api-request"] {
        let line = format!("{{\"type\":\"{kind}\",\"timestamp\":\"2026-12-01T10:00:00.000Z\",\"cwd\":\"/p/sub\",\"version\":\"2.1.1000\"}}");
        let record = parse_line(line.as_bytes(), 0);
        let meta = record.meta().unwrap_or_else(|| panic!("{kind}: {record:?}"));
        assert_eq!(meta.at, Some(UNIX_EPOCH + Duration::from_secs(1_796_119_200)), "{kind}");
        assert_eq!(meta.cwd.as_deref(), Some("/p/sub"), "{kind}");
        assert!(meta.newer, "{kind}: 2.1.1000 is newer than 2.1.346");
    }
    assert_eq!(parse_line(b"{\"type\":\"ai-title\",\"aiTitle\":\"t\"}", 0).meta(), None);
}
