"""Exercise both Actions previews through the grouped and direct Console routes."""
import os
import sys

from carousel_pty import run

DOWN = b"\x1b[B"
RIGHT = b"\x1b[C"


def toggle(session):
    session.expect("[ ] Bold", "[x] Italic (disabled)")
    os.write(session.master, DOWN + b" ")
    session.expect("[x] Bold", "[x] Italic (disabled)")
    os.write(session.master, b"\r")
    session.expect("[ ] Bold", "[x] Italic (disabled)")


def group(session):
    session.expect("[x] Align left", "[ ] Align center (disabled)", "[ ] Align right")
    os.write(session.master, RIGHT + b" ")
    session.expect("[ ] Align left", "[x] Align right")
    os.write(session.master, b"\r")
    session.expect("[ ] Align left", "[ ] Align right")
    os.write(session.master, DOWN + RIGHT + b" ")
    session.expect("[x] Bold", "[x] Italic", "[ ] Underline")
    os.write(session.master, b"\x1b[F\r")
    session.expect("[x] Bold", "[x] Italic", "[x] Underline")


def grouped(session):
    session.expect("GitHub")
    session.resize(40, 24, "GitHub")
    os.write(session.master, b"\x1b[6~")
    session.expect("[ Item ]", "[ Typography ]", "[ Avatar ]", "Actions", "[ Toggle ]", "[ Toggle Group ]")
    os.write(session.master, DOWN * 4 + b"\r")
    toggle(session)
    os.write(session.master, b"q")
    session.expect("[ Toggle ]")
    os.write(session.master, DOWN + b"\r")
    group(session)
    os.write(session.master, b"q")
    session.expect("[ Toggle Group ]")
    session.finish(focus_reporting=False)


def direct_toggle(session):
    session.expect("[ ] Bold")
    session.resize(40, 24, "[ ] Bold")
    toggle(session)
    session.finish(focus_reporting=False)


def direct_group(session):
    session.expect("Alignment")
    session.resize(40, 24, "Formatting")
    group(session)
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--toggle",), direct_toggle)
    run(sys.argv[1], ("--toggle-group",), direct_group)
    run(sys.argv[1], (), grouped)
