//! Windows: the two texts `CreateProcessW` reads, the command line and the environment block. Pure, so every system
//! tests it.

use std::collections::BTreeMap;
use std::io;

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// The line the started program splits into `program` and `args` again, with its closing zero.
pub(super) fn command_line(program: &[u16], args: &[Vec<u16>]) -> io::Result<Vec<u16>> {
    // The program is read by another rule than its arguments: to the next quote, backslashes as they are.
    if program.contains(&QUOTE) || program.contains(&0) || args.iter().any(|arg| arg.contains(&0)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut line = vec![QUOTE];
    line.extend_from_slice(program);
    line.push(QUOTE);
    for arg in args {
        line.extend([u16::from(b' '), QUOTE]);
        // Backslashes count only before a quote: there each is doubled.
        let mut backslashes = 0;
        for &unit in arg {
            if unit == QUOTE {
                line.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = if unit == BACKSLASH { backslashes + 1 } else { 0 };
            line.push(unit);
        }
        line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
    line.push(0);
    Ok(line)
}

/// `inherited` with `added` over it, a name taken whatever its letters' case.
pub(super) fn environment_block(
    inherited: impl IntoIterator<Item = (Vec<u16>, Vec<u16>)>,
    added: &[(String, String)],
) -> io::Result<Vec<u16>> {
    let refused = |(name, value): &(String, String)| name.is_empty() || name.contains(['=', '\0']) || value.contains('\0');
    if added.iter().any(refused) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let added = added.iter().map(|(name, value)| (name.encode_utf16().collect(), value.encode_utf16().collect()));
    let upper = |unit: u16| u8::try_from(unit).map_or(unit, |byte| byte.to_ascii_uppercase().into());
    let variables: BTreeMap<Vec<u16>, (Vec<u16>, Vec<u16>)> = inherited
        .into_iter()
        .chain(added)
        .map(|(name, value)| (name.iter().copied().map(upper).collect(), (name, value)))
        .collect();
    let mut block = Vec::new();
    for (name, value) in variables.into_values() {
        block.extend(name);
        block.push(u16::from(b'='));
        block.extend(value);
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn line(program: &str, args: &[&str]) -> io::Result<String> {
        let args: Vec<_> = args.iter().map(|arg| wide(arg)).collect();
        let mut line = command_line(&wide(program), &args)?;
        assert_eq!(line.pop(), Some(0), "the closing zero");
        Ok(String::from_utf16(&line).unwrap())
    }

    // Bug: a path or a folder the helper reads in pieces, or one that swallows the argument after it.
    #[test]
    fn the_command_line_keeps_the_program_and_each_argument_whole() {
        let rows: &[(&str, &[&str], &str)] = &[
            (r"C:\a\helper.exe", &[], r#""C:\a\helper.exe""#),
            (r"C:\P F\h.exe", &["--runtime", r"C:\a b"], r#""C:\P F\h.exe" "--runtime" "C:\a b""#),
            ("h", &[""], r#""h" """#),
            ("h", &[r#"a"b"#], r#""h" "a\"b""#),
            ("h", &[r#"a\"b"#], r#""h" "a\\\"b""#),
            ("h", &[r"C:\a b\", "next"], r#""h" "C:\a b\\" "next""#),
            ("h", &[r"a\\"], r#""h" "a\\\\""#),
            ("C:\\Andr\u{e9}\\h.exe", &["\u{e9} \u{4e2d}"], "\"C:\\Andr\u{e9}\\h.exe\" \"\u{e9} \u{4e2d}\""),
        ];
        for (program, args, expected) in rows {
            assert_eq!(line(program, args).unwrap(), *expected, "{program} {args:?}");
        }
    }

    // Bug: a quote in the program's path that starts another program, or a text cut at a zero.
    #[test]
    fn a_text_the_command_line_cannot_hold_is_refused() {
        for (program, args) in [(r#"a"b"#, &[][..]), ("a\0b", &[]), ("h", &["a\0b"])] {
            assert_eq!(line(program, args).unwrap_err().kind(), ErrorKind::InvalidInput, "{program:?} {args:?}");
        }
    }

    type Pairs<'a> = &'a [(&'a str, &'a str)];

    fn block(inherited: Pairs, added: Pairs) -> io::Result<String> {
        let inherited = inherited.iter().map(|(name, value)| (wide(name), wide(value)));
        let added: Vec<_> = added.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        environment_block(inherited, &added).map(|block| String::from_utf16(&block).unwrap())
    }

    // Bug: a variable given twice, so that the helper reads the window's old value; or a block with no end, which the
    // system reads past.
    #[test]
    fn the_environment_block_holds_each_name_once_in_order_and_ends_with_two_zeros() {
        let rows: &[(Pairs, Pairs, &str)] = &[
            (&[], &[], "\0\0"),
            (&[("b", "2"), ("A", "1")], &[], "A=1\0b=2\0\0"),
            (&[("Path", "old"), ("Z", "z")], &[("PATH", "new")], "PATH=new\0Z=z\0\0"),
            (&[("=C:", r"C:\a b\")], &[("EMPTY", ""), ("N\u{e9}", "\"\u{4e2d}\" =1")], "=C:=C:\\a b\\\0EMPTY=\0N\u{e9}=\"\u{4e2d}\" =1\0\0"),
        ];
        for (inherited, added, expected) in rows {
            assert_eq!(block(inherited, added).unwrap(), *expected, "{inherited:?} {added:?}");
        }
    }

    #[test]
    fn an_added_variable_the_block_cannot_hold_is_refused() {
        for added in [("", "v"), ("a=b", "v"), ("a\0", "v"), ("a", "v\0w")] {
            assert_eq!(block(&[], &[added]).unwrap_err().kind(), ErrorKind::InvalidInput, "{added:?}");
        }
    }
}
