"""Exercise the shared thread and attachment callbacks in a real PTY."""

import os
import re
import sys

from carousel_pty import run


def page_to(session, label):
    while label not in session.text:
        page, total = map(int, re.search(r"\[(\d+)/(\d+)\]", session.text).groups())
        assert page < total, (label, session.text)
        os.write(session.master, b"\x1b[6~")
        session.expect(f"[{page + 1}/{total}]")


def actions(session, count):
    for key, event in [(b"\r", b"Opened Route.pdf"), (b"\x1b[B\r", b"Saved Route.pdf")]:
        os.write(session.master, key)
        session.expect()
        assert session.transcript.count(event) == count, session.text


def thread(session):
    page_to(session, "[ Open Route.pdf ]")
    session.expect("[ Save ]", "[processing] Swatches.png")
    actions(session, 1)
    page_to(session, "[Retry] (disabled)")
    os.write(session.master, b"\r")
    session.expect("[error] Notes.txt")
    assert session.transcript.count(b"Opened Route.pdf") == 1
    assert session.transcript.count(b"Saved Route.pdf") == 1
    page_to(session, "End of conversation")
    session.finish(focus_reporting=False)


def grouped_conversation(session):
    session.expect("GitHub")
    session.resize(40, 14, "Mik/ui")
    page_to(session, "Conversation")
    thread(session)


def direct_conversation(session):
    session.expect("Today")
    session.resize(40, 14, "[done] Route.pdf")
    thread(session)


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
