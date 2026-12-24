//! The one cleaning function of a message's shown text.

const OPEN: &str = "<pasted_content";
const CLOSE: &str = "</pasted_content";

/// The text a message shows: Claude Code's `pasted_content` wrapper, the blank lines before it and the `[Image #n]`
/// marks are removed; the rest is kept as it is.
pub(crate) fn clean_text(text: &str) -> String {
    let text = remove_image_marks(text);
    if !text.contains(OPEN) {
        return text;
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some((before, after_open)) = rest.split_once(OPEN) {
        let Some((_, body)) = after_open.split_once('>') else { break };
        let Some((pasted, after_close)) = body.split_once(CLOSE) else { break };
        let Some((_, after_tag)) = after_close.split_once('>') else { break };
        out.push_str(before);
        let pasted = pasted.strip_prefix('\n').unwrap_or(pasted);
        out.push_str(pasted.strip_suffix('\n').unwrap_or(pasted));
        rest = after_tag.strip_prefix('\n').unwrap_or(after_tag);
    }
    out.push_str(rest);
    out.trim_start_matches(['\n', '\r']).to_string()
}

/// `[Image #12]` marks are removed, other brackets stay.
fn remove_image_marks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("[Image #") {
        out.push_str(&rest[..at]);
        let after = &rest[at + "[Image #".len()..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && after[digits..].starts_with(']') {
            rest = &after[digits + 1..];
        } else {
            out.push_str("[Image #");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}
