"""Run against the locked console-showcase binary in a real PTY."""

import sys

from carousel_pty import Session


def check(binary, right):
    args = ["--sidebar", "--right"] if right else ["--sidebar"]
    session = Session(binary, *args)
    try:
        session.expect("> Hide Sidebar", "Count 0")
        expected_edge = 55 if right else 0
        assert session.text.splitlines()[0].index(">") == expected_edge
        session.step(b"\t", "> Overview")
        session.step(b"\x1b[B", "> Settings")
        session.step(b"\r", "> Settings")
        content_column = 0 if right else 24
        assert session.text.splitlines()[1][content_column:content_column + 12].strip() == "Settings"
        session.step(b"\t\r", "Count 1")
        session.step(b"\t\r", "> Show Sidebar", "Count 1", absent=("[disabled] Reports",))
        session.step(b"\r", "> Hide Sidebar", "Count 1")

        session.resize(40, 10, "> Show Sidebar", "Count 1")
        session.step(b"\r", "> Overview", absent=("Count 1",))
        session.step(b"\x1b[Z\x1b[Z", "> Settings", absent=("Count 1",))
        session.step(b"q", "> Settings", absent=("Count 1",))
        session.resize(80, 12, "> Settings", "Count 1")
        session.resize(40, 10, "> Settings", absent=("Count 1",))
        session.step(b"\x1b", "> Show Sidebar", "Count 1")
        assert session.text.splitlines()[1].strip() == "Settings"
        session.resize(80, 12, "> Hide Sidebar", "Count 1")
        session.finish()
        assert b"\x1b[?1049l" in session.transcript, "alternate screen was not restored"
    finally:
        session.close()


if __name__ == "__main__":
    for right in (False, True):
        check(sys.argv[1], right)
        print(f"PASS: {'right' if right else 'left'} Console Sidebar", flush=True)
