"""Run against the retained Resizable selector of the Console Showcase."""

import os
import sys

from carousel_pty import run


def resizable(session):
    session.expect("Resizable panels", "Left pane", "Right pane", "Edit within the pane")
    initial = session.clears
    os.write(session.master, b"\x1b[B")
    session.expect("Home/End: Limits")
    # End repaints the divider in place. Both labels also exist in the old frame.
    before = next(line for line in session.text.splitlines() if "Left pane" in line)
    os.write(session.master, b"\x1b[F")
    session.expect("Left pane", "Right pane", absent=(before,))
    after = next(line for line in session.text.splitlines() if "Left pane" in line)
    assert after.index("Right pane") > before.index("Right pane")
    os.write(session.master, b"\x1b[B\x1b[H")
    session.expect("Bottom pane", absent=("Top pane",))
    assert session.clears == initial, "divider input cleared the screen"
    session.resize(72, 20, "Left pane", "Right pane", "Top pane", "Bottom pane")
    session.finish(focus_reporting=False)
    assert b"\x1b[?1006h" not in session.transcript, "unexpected mouse capture"


if __name__ == "__main__":
    run(sys.argv[1], ("--resizable",), resizable)
