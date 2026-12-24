//! The one table of the kinds that are no part of the conversation.

/// The kinds a transcript of 2.1.346 is mostly made of, the rarer ones, `queue-operation` and `system` (every
/// subtype, seen or not, is hidden).
const BOOKKEEPING: &[&str] = &[
    "api-request",
    "api-request-route",
    "api-request-shape",
    "api-request-blob",
    "data-flow-records",
    "atis-latch",
    "session-owner",
    "tools-used",
    "cost-state",
    "attachment",
    "last-prompt",
    "mode",
    "permission-mode",
    "file-history-snapshot",
    "derived-from",
    "queue-operation",
    "system",
];

pub(super) fn is_bookkeeping(kind: &str) -> bool {
    BOOKKEEPING.contains(&kind)
}
