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
    rows = 150
    session.resize(100, rows, "[ Data Table ]", "[ Kbd ]", "[ Item ]", "[ Hover Card ]", "[ Typography ]", "[ Avatar ]", "[ Toggle ]", "[ Toggle Group ]", "Choose a fruit", "[ Open popover ]", "Document",
                   "Loading...", "Saving changes...", "[ New project ]", "[ Import ]",
                   "[ Undo ][ Redo ][ Reset ]",
                   "[ Zoom in ]\n    [ Zoom out ]", "[ Send ][ Schedule ]")
    assert "│".encode() in session.transcript

    down = b"\x1b[B"
    # From Data Table, pass Kbd, Item, Hover Card, Typography, Avatar, both Toggle previews, Native Select, the six Profile controls, Popover, both Empty actions and six individual buttons.
    os.write(session.master, down + b"\t" + down * 26)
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

    # Split the action row across pages. Schedule must be the first selectable
    # on the next page, which also enables focus reporting for the Combobox.
    session.resize(24, 157, "[ Undo ]\n    [ Redo ]\n    [ Reset ]", "[ Send ]",
                   absent=("[ Schedule ]",))
    assert b"\x1b[?1004h" not in session.transcript
    os.write(session.master, b"\x1b[6~")
    session.expect("[ Schedule ]", "Project framework")
    activate(b"\r", [b"Schedule"])
    assert b"unrecognized class" not in session.transcript
    session.finish()
    check_modes(session)


if __name__ == "__main__":
    run(sys.argv[1], (), button_group)
