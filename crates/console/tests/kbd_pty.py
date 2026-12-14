"""Run against the built console-showcase binary in a real PTY."""
import os
import sys

from carousel_pty import run


def exercise(session):
    for width in (100, 40):
        start = len(session.transcript)
        session.resize(width, 12, "Kbd", "[Enter]", "[Ctrl] + [B]", "q/Esc Close")
        # The shared PTY screen parser tracks ASCII. Check the UTF-8 bytes too.
        assert "[⌘] + [⇧] + [⌥] + [⌃]".encode() in session.transcript[start:]
        os.write(session.master, b"\t\x02")
        assert not session.read(timeout=0.2), session.text


def grouped_kbd(session):
    session.expect("GitHub")
    session.resize(100, 26, "[File]", "Data display", "[ Data Table ]", "[ Kbd ]")
    os.write(session.master, b"\x1b[B")
    session.expect("[> File]")
    os.write(session.master, b"\t\x1b[B\r")
    session.expect("[Enter]", "[Ctrl] + [B]")
    exercise(session)
    session.resize(100, 26, "[Enter]")
    os.write(session.master, b"\x1b")
    session.expect("Data display", "[ Kbd ]", absent=("q/Esc Close",))
    session.finish(focus_reporting=False)


def direct_kbd(session):
    session.expect("[Enter]", "[Ctrl] + [B]")
    exercise(session)
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--kbd",), direct_kbd)
    run(sys.argv[1], (), grouped_kbd)
