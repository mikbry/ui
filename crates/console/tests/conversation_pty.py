"""Exercise the shared thread and attachment callbacks in a real PTY."""

import os
import re
import sys

from carousel_pty import run
from retained_toast_pty import check_modes


def page_to(session, label):
    while label not in session.text:
        page, total = map(int, re.search(r"\[(\d+)/(\d+)\]", session.text).groups())
        assert page < total, (label, session.text)
        os.write(session.master, b"\x1b[6~")
        session.expect(f"[{page + 1}/{total}]")


def action(session, keys, event, count):
    os.write(session.master, keys)
    session.expect()
    assert session.transcript.count(event) == count, session.text


def actions(session, count):
    action(session, b"\r", b"Opened Route.pdf", count)
    action(session, b"\x1b[B\r", b"Saved Route.pdf", count)


def thread(session):
    page_to(session, "[ Open Route.pdf ]")
    action(session, b"\r", b"Opened Route.pdf", 1)
    # When Save starts the next page it receives focus on PageDown.
    same_page = "[ Save ]" in session.text
    page_to(session, "[ Save ]")
    session.expect("[ Save ]", "[processing] Swatches.png")
    action(session, b"\x1b[B\r" if same_page else b"\r", b"Saved Route.pdf", 1)
    # In the grouped showcase the attachment and its action can straddle a page break.
    page_to(session, "[error] Notes.txt")
    page_to(session, "[Retry] (disabled)")
    os.write(session.master, b"\r")
    session.expect("[Retry] (disabled)", "The notes could not be shared.")
    assert session.transcript.count(b"Opened Route.pdf") == 1
    assert session.transcript.count(b"Saved Route.pdf") == 1
    page_to(session, "End of conversation")


def grouped_conversation(session):
    session.expect("GitHub")
    session.resize(40, 14, "Mik/ui")
    # Only the intervening Combobox page needs terminal focus reporting.
    page_to(session, "Project framework")
    assert b"\x1b[?1004h" in session.transcript
    page_to(session, "Conversation")
    assert session.transcript.rfind(b"\x1b[?1004l") > session.transcript.rfind(b"\x1b[?1004h")
    thread(session)
    session.finish()
    check_modes(session)


def direct_conversation(session):
    session.expect("Today")
    session.resize(40, 14, "[done] Route.pdf")
    thread(session)
    session.finish(focus_reporting=False)


def narrow_actions(session):
    session.expect("Today")
    session.resize(18, 25, "[ Save ]")
    # The PTY screen helper tracks ASCII. Inspect the UTF-8 ellipsis directly.
    assert "[ Open Ro… ]".encode() in session.transcript
    actions(session, 1)
    session.resize(10, 46, "Open R", "Save")
    # Without space for button chrome, labels are read-only.
    os.write(session.master, b"\r\x1b[B\r")
    session.expect()
    assert session.transcript.count(b"Opened Route.pdf") == 1
    assert session.transcript.count(b"Saved Route.pdf") == 1
    session.resize(40, 21, "[ Open Route.pdf ]", "[ Save ]")
    actions(session, 2)
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], (), grouped_conversation)
    run(sys.argv[1], ("--conversation",), direct_conversation)
    run(sys.argv[1], ("--conversation",), narrow_actions)
