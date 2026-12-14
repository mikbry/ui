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
    # Tab leaves the Menubar on the Data Table launcher. The next control
    # is New project, skipping the static Empty content.
    step(session, b"\x1b[B", "[> File]")
    step(session, b"\t", "[File]", "[ Data Table ]")
    step(session, b"\x1b[B", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[B", "[ Import ]")
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    # At ordinary terminal height the two actions straddle a page break.
    session.resize(80, 24, "[ Data Table ]", absent=("[ New project ]", "[ Import ]"))
    step(session, b"\x1b[6~", "No results", "No projects", "[ New project ]", absent=("[ Import ]",))
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 3
    step(session, b"\x1b[6~", "[ Import ]", absent=("[ New project ]",))
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 2
    step(session, b"\x1b[5~", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 4
    assert session.transcript.count(b"Empty: ") == 6
    finish(session)


if __name__ == "__main__":
    run(sys.argv[1], (), empty)
