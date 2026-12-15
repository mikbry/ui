"""Exercise the Button Group card in the normal Console showcase."""

import os
import re
import sys

from carousel_pty import run
from retained_toast_pty import check_modes


def button_group(session):
    session.expect("GitHub")
    session.resize(100, 64, "[ Data Table ]", "[ Kbd ]", "[ Item ]", "[ Typography ]",
                   "Profile", "Language", "Visibility", "Weekly digest")
    down = b"\x1b[B"
    # Tab leaves the Menubar for Data Table. Page down to Spinner and Empty.
    os.write(session.master, down + b"\t\x1b[6~")
    session.expect("Loading...", "Saving changes...",
                   "[ New project ]", "[ Import ]",
                   "[ Undo ][ Redo ][ Reset ]",
                   "[ Zoom in ]\n    [ Zoom out ]", "[ Send ][ Schedule ]")
    assert "│".encode() in session.transcript

    # From New project, pass Import and six individual buttons.
    os.write(session.master, down * 8)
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

    # Leave room for Spinner and the stacked buttons, but not Schedule.
    session.resize(24, 66, "[ Send ]", "[ Undo ]\n    [ Redo ]\n    [ Reset ]", absent=("[ Schedule ]",))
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
