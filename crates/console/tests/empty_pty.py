"""Exercise the Empty section in the normal grouped Console showcase."""

import sys

from carousel_pty import run
from menubar_pty import check_mouse_restored, finish, step


def empty(session):
    session.expect("GitHub")
    session.resize(100, 60, "Saving changes...", "Empty", "No results", "Try a different search.",
                   "@", "No mentions", "Mentions will appear here.",
                   "No projects", "Personal workspace", "[ New project ]", "[ Import ]")
    session.resize(30, 60, "No projects", "Create or import a project.",
                   "Personal workspace", "[ New project ]", "[ Import ]")
    # Pass the Data display and Actions launchers and skip the static Empty content.
    step(session, b"\x1b[B", "[> File]")
    step(session, b"\t", "[File]", "[ Data Table ]")
    step(session, b"\x1b[B", "[ Kbd ]")
    step(session, b"\x1b[B", "[ Item ]")
    step(session, b"\x1b[B", "[ Typography ]")
    step(session, b"\x1b[B", "[ Toggle ]")
    step(session, b"\x1b[B", "[ Toggle Group ]")
    step(session, b"\x1b[B", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[B", "[ Import ]")
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    # At ordinary terminal height the first two Empty states precede both actions.
    actions = ("[ New project ]", "[ Import ]")
    session.resize(80, 24, "[ Data Table ]", "[ Kbd ]", absent=actions)
    step(session, b"\x1b[6~", "[ Toggle Group ]", "Spinner", "No results", absent=actions)
    step(session, b"\x1b[6~", "No mentions", "No projects", *actions)
    step(session, b"\x1b[5~", "No results", absent=actions)
    step(session, b"\x1b[5~", "[ Kbd ]", absent=actions)
    session.resize(80, 12, "GitHub", absent=actions)
    for label in ("Menubar", "[ Kbd ]", "[ Toggle ]", "Spinner", "No results", "No mentions"):
        step(session, b"\x1b[6~", label, absent=actions)
    step(session, b"\x1b[6~", "Personal workspace", *actions)
    finish(session)


def split_actions(session):
    # At 58 rows the actions straddle a page break. Wrap to the last button.
    session.expect("GitHub")
    session.resize(80, 58, "No projects", "[ New project ]", absent=("[ Import ]",))
    step(session, b"\x1b[A", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[6~", "[ Import ]", absent=("[ New project ]",))
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[5~\x1b[A", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    assert session.transcript.count(b"Empty: ") == 3
    # The second page also contains the Combobox, which enables focus reporting.
    session.finish()
    check_mouse_restored(session)


if __name__ == "__main__":
    run(sys.argv[1], (), empty)
    run(sys.argv[1], (), split_actions)
