"""Run against the built console-showcase binary in a real PTY."""
import os
import re
import sys

from carousel_pty import run


def exercise(session):
    full = "[⌘] + [⇧] + [⌥] + [⌃]"
    ctrl = "[Ctrl] + [B]"
    for width, single, symbols, chord in (
        (100, "[Enter]", full, ctrl),
        (40, "[Enter]", full, ctrl),
        (22, "[Enter]", full, ctrl),
        (21, "[Enter]", "[⌘] + [⇧] + [⌥] + …", ctrl),
        (20, "[Enter]", "[⌘] + [⇧] + [⌥] + …", ctrl),
        (19, "[Enter]", "[⌘] + [⇧] + [⌥]…", ctrl),
        (13, "[Enter]", "[⌘] + [⇧]…", ctrl),
        (12, "[Enter]", "[⌘] + [⇧]…", "[Ctrl] + …"),
        (8, "[Enter]", "[⌘] + …", "[Ctrl]…"),
        (7, "…", "[⌘]…", "…"),
        (5, "…", "[⌘]…", "…"),
        (4, "…", "…", "…"),
        (2, "…", "…", "…"),
        (1, "", "", ""),
        (22, "[Enter]", full, ctrl),
    ):
        start = len(session.transcript)
        session.resize(width, 12)
        # The shared screen parser tracks ASCII. Decode this repaint by row
        # so a missing bracket or ellipsis cannot pass as a prefix match.
        frame = session.transcript[start:].decode()
        rows = re.split(r"\x1b\[\d+;1H", re.sub(r"\x1b\[[\d;]*[mK]", "", frame))[1:]
        assert rows == [
            "Kbd"[:width - 1], single, symbols, chord, "q/Esc Close"[:width - 1]
        ], (width, rows)
        os.write(session.master, b"\t\x02")
        assert not session.read(timeout=0.2), session.text


def grouped_kbd(session):
    session.expect("GitHub")
    session.resize(100, 26, "[File]", "Data display", "[ Data Table ]", "[ Kbd ]")
    os.write(session.master, b"\x1b[B")
    session.expect("[> File]")
    os.write(session.master, b"\t\x1b[B\r")
    session.expect("[Enter]", "[Ctrl] + [B]")
    exercise(session)
    # Fit the Field and Spinner cards together when the Kbd preview closes.
    session.resize(100, 72, "[Enter]", absent=("Loading...", "Saving changes..."))
    os.write(session.master, b"\x1b")
    session.expect(
        "Data display", "[ Kbd ]", "Field", "Feedback", "Spinner", "Loading...", "Saving changes...",
        absent=("q/Esc Close",),
    )
    session.finish(focus_reporting=False)


def direct_kbd(session):
    session.expect("[Enter]", "[Ctrl] + [B]")
    exercise(session)
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--kbd",), direct_kbd)
    run(sys.argv[1], (), grouped_kbd)
