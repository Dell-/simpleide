//! Helpers shared by the `window_layout` test files. Test code only.

use super::{Form, LayoutError, Node, Panel, WindowLayout, decode_body_bytes, encode_body_bytes};

/// The three required first lines, a valid window.
pub(super) const HEADER: &str = "window = 1280 800\nmaximized = no\nside = 200\n";

/// The example body in the Project form, with `active = 0` on the second panel (the grammar writes it).
pub(super) const EXAMPLE_BODY: &str = "window = 1280 800\nmaximized = no\nside = 200\nsplit = row 10000 2\n\
panel = terminal 5000\ntab = bash 1\ntab = bash 2\nactive = 0\npanel = terminal 5000\ntab = bash 3\nactive = 0\n\
focus = 1 0\n";

/// The same example in the Record form: each tab followed by its restore key.
pub(super) const EXAMPLE_BODY_RECORD: &str = "window = 1280 800\nmaximized = no\nside = 200\nsplit = row 10000 2\n\
panel = terminal 5000\ntab = bash 1\nrestore = s-1\ntab = bash 2\nrestore = s-2\nactive = 0\n\
panel = terminal 5000\ntab = bash 3\nrestore = s-3\nactive = 0\nfocus = 1 0\n";

pub(super) fn decode(text: &str, form: Form) -> Result<WindowLayout, LayoutError> {
    decode_body_bytes(text.as_bytes(), form)
}

/// Decode (must succeed) and encode again.
pub(super) fn recode(text: &str, form: Form) -> Vec<u8> {
    let layout = decode(text, form).unwrap_or_else(|error| panic!("{error:?} for:\n{text}"));
    encode_body_bytes(&layout, form)
}

/// `HEADER` plus the tail, as a string.
pub(super) fn body(tail: &str) -> String {
    format!("{HEADER}{tail}")
}

/// The error line of a body that must not decode.
pub(super) fn error_line(text: &[u8], form: Form) -> usize {
    match decode_body_bytes(text, form) {
        Ok(layout) => panic!("expected an error, got {layout:?} for {:?}", String::from_utf8_lossy(&text[..text.len().min(300)])),
        Err(error) => error.line,
    }
}

/// A tiny seeded generator (xorshift64*), our own, no dependency.
pub(super) struct Rng(pub u64);

impl Rng {
    pub(super) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 0..n
    pub(super) fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n
    }
}

/// The first panel in pre-order, for a test that edits a decoded value through its public fields.
pub(super) fn first_panel(layout: &mut WindowLayout) -> &mut Panel {
    let mut node = layout.root.as_mut().expect("a work area");
    loop {
        match node {
            Node::Panel(panel) => return panel,
            Node::Split(split) => node = split.children.first_mut().expect("a child"),
        }
    }
}
