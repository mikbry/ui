"""Exercise the Empty section in the normal grouped Console showcase."""

import sys

from carousel_pty import run
from menubar_pty import finish, step
from retained_toast_pty import finish as finish_with_focus_reporting


def empty(session):
    session.expect("GitHub")
    session.resize(100, 125, "Saving changes...", "Empty", "No results", "Try a different search.",
                   "@", "No mentions", "Mentions will appear here.",
                   "No projects", "Personal workspace", "[ New project ]", "[ Import ]")
    session.resize(30, 131, "No projects", "Create or import a project.",
                   "Personal workspace", "[ New project ]", "[ Import ]")
    # Pass the launchers, Document and both enabled inputs. Region and the static content are skipped.
    step(session, b"\x1b[B", "[> File]")
    step(session, b"\t", "[File]", "[ Data Table ]")
    step(session, b"\x1b[B", "[ Kbd ]")
    step(session, b"\x1b[B", "[ Item ]")
    step(session, b"\x1b[B", "[ Hover Card ]")
    step(session, b"\x1b[B", "[ Typography ]")
    step(session, b"\x1b[B", "[ Avatar ]")
    step(session, b"\x1b[B", "[ Toggle ]")
    step(session, b"\x1b[B", "[ Toggle Group ]")
    step(session, b"\x1b[B", "Choose a fruit")
    step(session, b"\x1b[B", "Express")
    # Pass the six enabled Profile controls.
    step(session, b"\x1b[B" * 6, "Weekly digest")
    step(session, b"\x1b[B\r", "Dimensions", "100%")
    step(session, b"\x1b", "[ Open popover ]", absent=("Dimensions",))
    step(session, b"\x1b[B", "Document")
    step(session, b"\x1b[B", "[ New project ]")
    step(session, b"\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[B", "[ Import ]")
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    # At ordinary terminal height Popover, Document and Spinner precede both actions.
    actions = ("[ New project ]", "[ Import ]")
    session.resize(80, 24, "[ Data Table ]", "[ Kbd ]", absent=actions)
    # The Profile card adds pages, so walk down to the actions and back by landmark.
    landmarks = {"Popover", "Document", "Spinner", "Native Select"}
    seen = set()
    for _ in range(16):
        seen |= {text for text in landmarks if text in session.text}
        if all(action in session.text for action in actions):
            break
        assert not any(action in session.text for action in actions), session.text
        step(session, b"\x1b[6~")
    else:
        raise AssertionError(session.text)
    assert seen == landmarks, seen
    step(session, b"\x1b[5~", "No results", absent=actions)
    for _ in range(16):
        if "[ Kbd ]" in session.text:
            break
        assert not any(action in session.text for action in actions), session.text
        step(session, b"\x1b[5~")
    else:
        raise AssertionError(session.text)
    # Put the two actions on opposite sides of the first page break.
    session.resize(80, 121, "GitHub", "No projects", "[ New project ]", absent=("[ Import ]",))
    new_project = b"\x1b[B\t" + b"\x1b[B" * 18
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
    finish_with_focus_reporting(session)


def short_pages(session):
    actions = ("[ New project ]", "[ Import ]")
    # At startup height, each section occupies its own page.
    session.expect("GitHub", absent=actions)
    for label in ("Menubar", "[ Hover Card ]", "[ Toggle Group ]", "Choose a fruit", "Region"):
        step(session, b"\x1b[6~", label, absent=actions)
    # The Profile card spans several short pages.
    profile = False
    while "Popover" not in session.text:
        previous = session.text
        step(session, b"\x1b[6~", absent=actions)
        assert session.text != previous, session.text
        profile |= "Profile" in session.text
    assert profile
    for label in ("Document", "Spinner", "No results", "No projects"):
        step(session, b"\x1b[6~", label, absent=actions)
    step(session, b"\x1b[6~", *actions)
    finish(session)


def split_actions(session):
    session.expect("GitHub")
    # New project ends page one. Import starts page two alongside the Combobox.
    session.resize(80, 121, "[ New project ]", absent=("[ Import ]",))
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 1
    step(session, b"\x1b[B\x1b[6~", "[ Import ]", absent=("[ New project ]",))
    step(session, b" ", "[ Import ]")
    assert session.transcript.count(b"Empty: Import") == 1
    step(session, b"\x1b[5~", "[ New project ]", absent=("[ Import ]",))
    step(session, b"\x1b[A\r", "[ New project ]")
    assert session.transcript.count(b"Empty: New project") == 2
    assert session.transcript.count(b"Empty: ") == 3
    finish_with_focus_reporting(session)


if __name__ == "__main__":
    run(sys.argv[1], (), empty)
    run(sys.argv[1], (), short_pages)
    run(sys.argv[1], (), split_actions)
