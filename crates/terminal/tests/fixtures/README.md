# Recorded streams for the mode tracker (`tests/modes.rs`)

Both streams are byte streams of the escape sequences that vim / less (full screen) and bash with readline (main
screen) write, assembled by `gen_streams.py` from the sequences those programs were seen to emit, then committed so
the tests need neither program. Regenerate with:

    python3 crates/terminal/tests/fixtures/gen_streams.py crates/terminal/tests/fixtures

- `fullscreen.stream`: enters the alternate screen with application cursor and keypad, mouse click / drag / SGR,
  focus events and bracketed paste (one sequence with two modes), repaints, leaves, enters a second program.
  Final modes (hand-checked, asserted in `modes.rs`): alternate screen, application cursor and keypad, cursor
  visible, mouse motion (the last of 1000 / 1002 / 1003 wins) and SGR, focus events, bracketed paste; alternate scroll (1007) off.
- `mainscreen.stream`: sixty readline prompts (bracketed paste on / off, application cursor and keypad while a line
  is edited), coloured output, modes outside the tracked list (7, 12), text that merely looks like a sequence. Final
  modes: bracketed paste only.

Each file is at most 64 KB.
