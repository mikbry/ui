"""Exercise the Button Group card in the normal Console showcase."""

import os
import re
import sys

from carousel_pty import run
from retained_toast_pty import check_modes


def button_group(session):
    session.expect("GitHub")
    # Fit the wide actions, but keep narrow Send and Schedule on page two.
    rows = 95
    session.resize(100, rows, "[ Data Table ]", "[ Kbd ]", "[ Item ]", "[ Typography ]",
                   "Choose a fruit", "Loading...", "Saving changes...",
                   "[ New project ]", "[ Import ]",
                   "[ Undo ][ Redo ][ Reset ]",
                   "[ Zoom in ]\n    [ Zoom out ]", "[ Send ][ Schedule ]")
    assert "│".encode() in session.transcript

    down = b"\x1b[B"
    # Tab leaves the Menubar for Data Table. Pass Kbd, Item, Typography and Fruit to reach Delivery.
    os.write(session.master, down + b"\t" + down * 5 + b"\x1b[D")
    session.expect("Standard", "Europe (disabled)")
    # Disabled Region is skipped. Pass both Empty actions and six individual buttons to reach Undo.
    os.write(session.master, down * 9)
    session.expect("[ Undo ]")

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

    session.resize(24, rows, "[ Undo ]\n    [ Redo ]\n    [ Reset ]",
                   absent=("[ Send ]", "[ Schedule ]"))
    # Send and Schedule share the next page with the Combobox, which enables focus reporting.
    assert b"\x1b[?1004h" not in session.transcript
    os.write(session.master, b"\x1b[6~")
    session.expect("[ Send ]", "[ Schedule ]", "Project framework")
    activate(b"\r", [b"Send"])
    activate(down + b"\r", [b"Schedule"])
    assert b"unrecognized class" not in session.transcript
    session.finish()
    check_modes(session)


if __name__ == "__main__":
    run(sys.argv[1], (), button_group)
