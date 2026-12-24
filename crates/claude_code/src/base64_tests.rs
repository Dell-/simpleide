//! The base64 decoder: standard alphabet, padded.

use super::base64::decode;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The test's own encoder (standard alphabet, with padding), written apart from the code under test.
fn encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Break (bug): a decoder that loses the last block, or the partial group of a length that is no multiple of
/// three. Every length 0..=300 (bounded loop), bytes from a fixed xorshift so the run repeats.
#[test]
fn decode_of_encode_is_the_input_for_every_length_up_to_300() {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for len in 0..=300usize {
        let bytes: Vec<u8> = (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect();
        assert_eq!(decode(&encode(&bytes)).unwrap(), bytes, "length {len}");
    }
}

/// Break (bug): an invalid character or a wrong padding accepted (garbage bytes), or a panic on malformed input.
#[test]
fn invalid_characters_and_wrong_padding_are_errors_never_panics() {
    for bad in ["Zm9v!mFy", "Zm9vYg=", "Zm9vYg", "Zm9", "Zm9vY===", "=m9v", "Zm=vYmFy", "Zm9vYg=A", "Zm9vé===", "Zm9v YmFy", "\0\0\0\0", "====", "="] {
        assert!(decode(bad).is_err(), "{bad:?} must be an error");
    }
}
