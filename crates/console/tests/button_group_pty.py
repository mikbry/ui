"""Exercise the Button Group card in the normal Console showcase."""

import os
import re
import sys

from carousel_pty import run
from menubar_pty import step
from retained_toast_pty import check_modes


def button_group(session):
    session.expect("GitHub")
    # Fit Popover, Spinner, Empty and the wide actions, but keep narrow Schedule on page two.
    rows = 88
    session.resize(100, rows, "[ Data Table ]", "[ Kbd ]", "[ Item ]", "[ Typography ]", "[ Open popover ]",
                   "Loading...", "Saving changes...", "[ New project ]", "[ Import ]",
                   "[ Undo ][ Redo ][ Reset ]",
                   "[ Zoom in ]\n    [ Zoom out ]", "[ Send ][ Schedule ]")
    assert "│".encode() in session.transcript

    down = b"\x1b[B"
    # Tab leaves the Menubar for Data Table. Pass Kbd, Item and Typography to open Popover.
    step(session, down + b"\t" + down * 4 + b"\r", "Dimensions", "100%")
    step(session, b"\x1b", "[ Open popover ]", absent=("Dimensions",))
    # Focus returned to the trigger. Pass both Empty actions and six individual buttons to reach Undo.
    step(session, down * 9, "[ Undo ]")

    def activate(keys, expected):
        start = len(session.transcript)
        os.write(session.master, keys)
        session.expect("[ Schedule ]")
        delta = session.transcript[start:]
        assert delta, "expected a redraw"
        actions = re.findall(rb"Button Group: ([^\r\n]+)", delta)
        assert actions == expected, actions

    activate(b"\r", [b"Undo"])
    activate(down + b" \r", [])  # Disabled Redo ignores both activation keys.
    activate(down + b" ", [b"Reset"])
    activate(down + b"\r", [b"Zoom in"])
    activate(down + b" ", [b"Zoom out"])
    activate(down + b"\r", [b"Send"])
    activate(down + b" ", [b"Schedule"])

    session.resize(24, rows, "[ Undo ]\n    [ Redo ]\n    [ Reset ]", absent=("[ Schedule ]",))
    # Schedule shares the next page with the Combobox, which enables focus reporting.
    assert b"\x1b[?1004h" not in session.transcript
    os.write(session.master, b"\x1b[6~")
    session.expect("[ Schedule ]", "Project framework")
    activate(b"\r", [b"Schedule"])
    assert b"unrecognized class" not in session.transcript
    session.finish()
    check_modes(session)


if __name__ == "__main__":
    run(sys.argv[1], (), button_group)
