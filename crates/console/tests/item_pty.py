"""Exercise both Item routes on the actual Console showcase binary."""

import os
import sys

from carousel_pty import run


def exercise(session):
    def step(keys, *expected):
        os.write(session.master, keys)
        session.expect(*expected, absent=("> [Share]",))

    session.expect("Project files", "> [Open]", "No actions yet")
    start = len(session.transcript)
    session.resize(40, 18, "[Share] (disabled)", "Offline copy", "Activity", "[Refresh]")
    assert session.transcript[start:].count(("─" * 39).encode()) == 2, session.text
    step(b"\r", "Open (1)")
    step(b"\t", "> [Refresh]", "Open (1)")
    step(b" ", "Refresh (2)")
    session.resize(24, 12, "> [Refresh]", "Refresh (2)", "yesterday.")
    step(b"\x1b[Z", "> [Open]", "Three files ready for\nreview.", "Refresh (2)")
    step(b" ", "Open (3)")
    session.resize(24, 8, "> [Open]", "Open (3)")
    offline = ("Offline copy\nSaved on this device.", "Open (3)")
    step(b"\x1b[6~", *offline)
    step(b"\t", "> [Refresh]", "Open (3)")
    step(b"\x1b[5~", *offline)
    step(b"\x1b[Z", "> [Open]", "Open (3)")
    step(b"\x1b[6~\x1b[6~", "  [Refresh]", "Open (3)")
    step(b"\x1b[B", "> [Refresh]", "Open (3)")
    step(b"\x1b[5~", *offline)
    step(b"\r", "> [Refresh]", "Refresh (4)")
    step(b"\x1b[A", "> [Open]", "Refresh (4)")
    assert b"unrecognized class" not in session.transcript


def grouped_item(session):
    session.expect("GitHub")
    session.resize(100, 26, "[File]", "Data display", "[ Kbd ]", "[ Item ]")
    os.write(session.master, b"\x1b[B")
    session.expect("[> File]")
    os.write(session.master, b"\t\x1b[B\x1b[B\r")
    exercise(session)
    session.resize(100, 26, "Refresh (4)")
    os.write(session.master, b"\x1b")
    session.expect("Data display", "[ Kbd ]", "[ Item ]", absent=("Project files",))
    os.write(session.master, b"\r")
    session.expect("No actions yet")
    os.write(session.master, b"q")
    session.expect("Data display", absent=("Project files",))
    session.finish(focus_reporting=False)


def direct_item(session):
    exercise(session)
    session.finish(focus_reporting=False)


def item_after_modifier(session):
    session.expect("Project files", "> [Open]", "No actions yet")
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--item",), direct_item)
    run(sys.argv[1], ("--fresh", "--item"), item_after_modifier)
    run(sys.argv[1], (), grouped_item)
