//! The standard base64 decoder with padding, private to the crate: images are decoded only when read.

/// The text is not valid standard base64 with padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Invalid;

/// The bytes of `text`: standard alphabet, padded to a multiple of four characters, no whitespace.
pub(crate) fn decode(text: &str) -> Result<Vec<u8>, Invalid> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(Invalid);
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let groups = bytes.len() / 4;
    for (at, group) in bytes.chunks(4).enumerate() {
        // Padding is only in the last group: one or two `=` at its end.
        let padding = if at + 1 == groups { group.iter().rev().take_while(|b| **b == b'=').count() } else { 0 };
        if padding > 2 {
            return Err(Invalid);
        }
        let mut n = 0u32;
        for byte in &group[..4 - padding] {
            n = (n << 6) | sextet(*byte).ok_or(Invalid)?;
        }
        n <<= 6 * padding;
        out.extend_from_slice(&n.to_be_bytes()[1..4 - padding]);
    }
    Ok(out)
}

fn sextet(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
