"""Exercise the Button Group card in the normal Console showcase."""

import os
import re
import sys

from carousel_pty import run
from retained_toast_pty import check_modes


def button_group(session):
    session.expect("GitHub")
    session.resize(100, 51, "[ Data Table ]", "[ Kbd ]", "[ Item ]", "Profile", "Language")
    down = b"\x1b[B"
    # Tab leaves the Menubar for Data Table. Page down into the rest of Profile.
    os.write(session.master, down + b"\t\x1b[6~")
    session.expect("Visibility", "Weekly digest", "Loading...", "Saving changes...",
                   "[ Undo ][ Redo ][ Reset ]",
                   "[ Zoom in ]\n    [ Zoom out ]", "[ Send ][ Schedule ]")
    assert "│".encode() in session.transcript

    # Pass the two remaining Field controls and six individual buttons.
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
    session.resize(24, 55, "[ Undo ]\n    [ Redo ]\n    [ Reset ]", absent=("[ Schedule ]",))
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
