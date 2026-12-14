"""Exercise the Button Group card in the normal Console showcase."""

import os
import re
import sys

from carousel_pty import run


def button_group(session):
    session.expect("GitHub")
    session.resize(100, 54, "[ Data Table ]", "[ Kbd ]", "[ Undo ][ Redo ][ Reset ]",
                   "[ Zoom in ]\n    [ Zoom out ]", "[ Send ][ Schedule ]")
    assert "│".encode() in session.transcript

    down = b"\x1b[B"
    # Tab leaves the Menubar for Data Table. Pass Kbd and six individual buttons.
    os.write(session.master, down + b"\t" + down * 8)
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

    session.resize(24, 54, "[ Undo ]\n    [ Redo ]\n    [ Reset ]")
    # With both Data display launchers, Schedule now starts the next page.
    os.write(session.master, b"\x1b[6~")
    session.expect("[ Schedule ]")
    activate(b"\r", [b"Schedule"])
    assert b"unrecognized class" not in session.transcript
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], (), button_group)
