"""Exercise the Empty section in the normal grouped Console showcase."""

import sys

from carousel_pty import run
from menubar_pty import finish, step


def empty(session):
    session.expect("GitHub")
    session.resize(100, 48, "Empty", "No results", "Try a different search.",
                   "@", "No mentions", "Mentions will appear here.",
                   "No projects", "Personal workspace", "[ New project ]", "[ Import ]")
    session.resize(30, 48, "No projects", "Create or import a project.",
                   "Personal workspace", "[ New project ]", "[ Import ]")
    # Leave the grouped Menubar through Tab. Static Empty content has no stops.
    step(session, b"\x1b[B", "[> File]")
    step(session, b"\t", "[File]", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[B", "[ Import ]")
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    # At ordinary terminal height the actions are on the next scroll page.
    session.resize(80, 24, "No results", absent=("[ Import ]",))
    step(session, b"\x1b[6~", "No projects", "[ New project ]", "[ Import ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 3
    assert session.transcript.count(b"Empty: ") == 4
    finish(session)


if __name__ == "__main__":
    run(sys.argv[1], (), empty)
