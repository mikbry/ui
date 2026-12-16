"""Run with the built console-showcase binary. Uses a real terminal and SGR presses."""

import sys
from pathlib import Path

from menubar_pty import Session, click, finish, step


def check(binary, direct):
    session = Session(binary, *(["--popover"] if direct else []))
    try:
        if direct:
            session.expect("Open popover")
        else:
            session.expect("GitHub")
            session.resize(80, 101, "Open popover", "[File]")
        step(session, b"\r" if direct else click(session, "Open popover"),
             "Dimensions", "100%", "More options")
        session.resize(24, 12 if direct else 110, "100%")
        step(session, b"\r7\r", "100%7")
        step(session, b"\t ", "[x]")
        step(session, b"\t\r", "Height", "auto")
        step(session, b"\x1b", "100%7", "[x]", absent=("Height",))
        step(session, b"\x1b", "Open popover", absent=("Dimensions",))
        step(session, b" ", "100%7", "[x]")
        step(session, b"\x1b[<0;1;1M\x1b[<0;1;1m", "Open popover", absent=("Dimensions",))
        step(session, click(session, "Open popover"), "Dimensions")
        step(session, click(session, "More options"), "Height", "auto")
        step(session, b"\x1b", "100%7", absent=("Height",))
        step(session, b"\x1b", "Open popover", absent=("Dimensions",))
        finish(session)
        assert b"unrecognized class" not in session.transcript
        print("PASS Popover", "direct" if direct else "grouped", "at 24 columns")
    finally:
        session.close()


if __name__ == "__main__":
    for direct in (True, False):
        check(str(Path(sys.argv[1]).resolve()), direct)
