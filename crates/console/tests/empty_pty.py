"""Exercise the Empty section in the normal grouped Console showcase."""

import sys

from carousel_pty import run
from menubar_pty import step
from retained_toast_pty import finish


def empty(session):
    session.expect("GitHub")
    session.resize(100, 61, "Saving changes...", "Empty", "No results", "Try a different search.",
                   "@", "No mentions", "Mentions will appear here.",
                   "No projects", "Personal workspace", "[ New project ]", "[ Import ]")
    session.resize(30, 61, "No projects", "Create or import a project.",
                   "Personal workspace", "[ New project ]", "[ Import ]")
    # Pass the Data display launchers and skip the static Empty content.
    step(session, b"\x1b[B", "[> File]")
    step(session, b"\t", "[File]", "[ Data Table ]")
    step(session, b"\x1b[B", "[ Kbd ]")
    step(session, b"\x1b[B", "[ Item ]")
    step(session, b"\x1b[B", "[ Typography ]")
    step(session, b"\x1b[B\r", "Dimensions", "100%")
    step(session, b"\x1b", "[ Open popover ]", absent=("Dimensions",))
    step(session, b"\x1b[B", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[B", "[ Import ]")
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    # At ordinary terminal height Popover and Spinner precede both actions.
    actions = ("[ New project ]", "[ Import ]")
    session.resize(80, 24, "[ Data Table ]", "[ Kbd ]", absent=actions)
    step(session, b"\x1b[6~", "Open popover", "Spinner", "No results", absent=actions)
    step(session, b"\x1b[6~", "No mentions", "No projects", *actions)
    step(session, b"\x1b[5~", "No results", absent=actions)
    step(session, b"\x1b[5~", "[ Kbd ]", absent=actions)
    # At 17 rows the static Empty content fills a page without controls.
    session.resize(80, 17, "GitHub", absent=actions)
    step(session, b"\x1b[6~", "[ Kbd ]", absent=actions)
    step(session, b"\x1b[6~", "Open popover", "Spinner", absent=actions)
    step(session, b"\x1b[6~", "No results", "No projects", absent=actions)
    step(session, b"\x1b[6~", *actions)
    step(session, b"\x1b[5~" * 4, "GitHub", absent=actions)
    # Put the two actions on opposite sides of the first page break.
    session.resize(80, 59, "No projects", "[ New project ]", absent=("[ Import ]",))
    new_project = b"\x1b[B\t" + b"\x1b[B" * 5
    step(session, new_project, "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 3
    # This page also mounts the Combobox and enables focus reporting.
    assert b"\x1b[?1004h" not in session.transcript
    step(session, b"\x1b[6~", "[ Import ]", "Project framework", absent=("[ New project ]",))
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 2
    step(session, b"\x1b[5~", "[ New project ]", absent=("[ Import ]",))
    step(session, new_project, "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 4
    assert session.transcript.count(b"Empty: ") == 6
    finish(session)


if __name__ == "__main__":
    run(sys.argv[1], (), empty)
