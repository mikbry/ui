"""Exercise the Empty section in the normal grouped Console showcase."""

import sys

from carousel_pty import run
from menubar_pty import finish, step


def empty(session):
    session.expect("GitHub")
    session.resize(100, 96, "Saving changes...", "Empty", "No results", "Try a different search.",
                   "@", "No mentions", "Mentions will appear here.",
                   "No projects", "Personal workspace", "[ New project ]", "[ Import ]")
    session.resize(30, 96, "No projects", "Create or import a project.",
                   "Personal workspace", "[ New project ]", "[ Import ]")
    # Pass the Data display launchers and skip the static Empty content.
    step(session, b"\x1b[B", "[> File]")
    step(session, b"\t", "[File]", "[ Data Table ]")
    step(session, b"\x1b[B", "[ Kbd ]")
    step(session, b"\x1b[B", "[ Item ]")
    # Pass the six enabled Profile controls.
    step(session, b"\x1b[B" * 7, "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[B", "[ Import ]")
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    # At ordinary terminal height a page of static content precedes both actions.
    actions = ("[ New project ]", "[ Import ]")
    session.resize(80, 24, "[ Data Table ]", "[ Kbd ]", absent=actions)
    step(session, b"\x1b[6~", "Profile", absent=actions)
    step(session, b"\x1b[6~", "Bio", "Weekly digest", absent=actions)
    step(session, b"\x1b[6~", "Spinner", "No results", "No mentions", absent=actions)
    step(session, b"\x1b[6~", "No projects", *actions)
    step(session, b"\x1b[5~", "No results", absent=actions)
    step(session, b"\x1b[5~", "Bio", absent=actions)
    step(session, b"\x1b[5~", "Profile", absent=actions)
    step(session, b"\x1b[5~", "[ Kbd ]", absent=actions)
    # At 19 rows the actions straddle a page break.
    session.resize(80, 19, "GitHub", absent=actions)
    step(session, b"\x1b[6~", "[ Kbd ]", absent=actions)
    step(session, b"\x1b[6~", "Bio", absent=actions)
    step(session, b"\x1b[6~", "Weekly digest", absent=actions)
    step(session, b"\x1b[6~", "No results", absent=actions)
    step(session, b"\x1b[6~", "No projects", "[ New project ]", absent=("[ Import ]",))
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
