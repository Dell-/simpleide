#!/usr/bin/env python3
"""Writes the two mode-tracker streams (see README). Usage: gen_streams.py <output dir>"""
import sys, os

out = sys.argv[1]
E = b"\x1b"


def csi(s):
    return E + b"[" + s.encode()


def paint(rows, cols=100):
    b = b""
    for r in range(1, rows + 1):
        b += csi(f"{r};1H") + csi(f"38;5;{30 + r % 200}m") + (f"~ line {r:03d} " + "x" * (r % 60)).encode()
        b += csi("0m") + csi("K")
    return b


# A full-screen program (vim / less shape): alternate screen, application cursor and keypad, mouse (click, drag,
# SGR), focus events, bracketed paste, a hidden cursor while painting, mode changes while it runs.
full = b"user@host:~$ vim notes.txt\r\n"
full += csi("?2004l")  # the shell turns bracketed paste off before running the command
full += csi("?1049h") + csi("?1h") + E + b"=" + csi("?25l") + csi("?1000h") + csi("?1002h") + csi("?1006h")
full += csi("?2004;1004h")  # a list of two modes in one sequence
full += csi("?1005h") + paint(40)
full += csi("?25h") + csi("5;5H")
for i in range(30):  # typing: repaint of the status line
    full += csi("40;1H") + f"-- INSERT -- {i}".encode() + csi("K")
full += csi("?1005l") + csi("?1002l") + csi("?1003h")  # drag reporting off, any-motion on
full += paint(40)
full += csi("?1049l") + csi("?1l") + E + b">" + csi("?25h")  # leaves: back to the main screen
full += b"user@host:~$ less log.txt\r\n"
full += csi("?1049h") + csi("?1h") + E + b"=" + csi("?1002h") + csi("?1007l") + paint(40)  # and enters a second program
full += csi("?1000h") + csi("?1003h") + csi("?1006h") + paint(60)
for i in range(200):
    full += csi(f"{1 + i % 40};1H") + csi("7m") + f"row {i}".encode() + csi("0m") + csi("K")
full += csi("?1002l") + csi("?25l") + csi("?25h")
open(os.path.join(out, "fullscreen.stream"), "wb").write(full)

# A main-screen program (a shell with readline; an ink-like prompt): bracketed paste around prompts, application
# cursor and keypad while a command line is edited, coloured output, text that only looks like a sequence.
main = b""
for i in range(60):
    main += csi("?2004h") + b"user@host:~/src$ " + csi("?1h") + E + b"=" + b"ls -l\r\n"
    main += csi("?1l") + E + b">" + csi("?2004l")
    main += csi("1;34m") + f"drwxr-xr-x 2 user user 4096 dir{i}".encode() + csi("0m") + b"\r\n"
    main += csi("?7h") + csi("?12h") + csi("?25l") + csi("?25h")  # modes outside the tracked list
    if i == 30:
        main += b"echo '[?1049h and ESC ]0;title' is text without ESC\r\n"
main += csi("?2004h") + b"user@host:~/src$ "
open(os.path.join(out, "mainscreen.stream"), "wb").write(main)
