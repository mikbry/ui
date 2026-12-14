"""Run against the retained Resizable selector of the Console Showcase."""

import os
import sys

from carousel_pty import run


def resizable(session):
    session.expect("Resizable panels", "Left pane", "Right pane", "Edit within the pane")
    initial = session.clears
    before = session.text.index("Right pane") - session.text.index("Left pane")
    os.write(session.master, b"\x1b[B")
    session.expect("Home/End: Limits")
    os.write(session.master, b"\x1b[F")
    session.expect("Right pane")
    assert session.text.index("Right pane") - session.text.index("Left pane") > before
    os.write(session.master, b"\x1b[B\x1b[H")
    session.expect("Bottom pane", absent=("Top pane",))
    assert session.clears == initial, "divider input cleared the screen"
    session.resize(72, 20, "Left pane", "Right pane", "Top pane", "Bottom pane")
    session.finish(focus_reporting=False)
    assert b"\x1b[?1006h" not in session.transcript, "unexpected mouse capture"


if __name__ == "__main__":
    run(sys.argv[1], ("--resizable",), resizable)
