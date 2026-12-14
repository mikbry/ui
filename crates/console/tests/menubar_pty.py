"""Exercise Menubar in the grouped Console showcase with real terminal input.

Usage: python3 crates/console/tests/menubar_pty.py PATH_TO_CONSOLE_SHOWCASE
"""

import os
import sys

from carousel_pty import Session


def step(session, keys, *present, absent=()):
    os.write(session.master, keys)
    session.expect(*present, absent=absent)
    # Full repaint blanks rows before painting them. Check the completed
    # frame as well, since an absence can briefly hold during that repaint.
    while session.read(timeout=0.05):
        pass
    assert all(value in session.text for value in present), session.text
    assert all(value not in session.text for value in absent), session.text


def main(binary):
    session = Session(binary)
    try:
        session.expect("GitHub")
        session.resize(100, 26, "[File] [Edit] (Share) [View]")
        step(session, b"\x1b[B", "[> File] [Edit] (Share) [View]")
        step(session, b"\r", "[v File]", "> New", "- Save")
        step(session, b"\x1b[B", "> Open")
        step(session, b"\x1b[C", "[v Edit]", "> Undo", absent=("> Open",))
        step(session, b"\x1b[C", "[v View]", "> Zoom in", absent=("> Undo",))
        step(session, b" ", "[> View]", absent=("> Zoom in",))
        assert session.transcript.count(b"Menu 3, item 0") == 1
        step(session, b"\r", "> Zoom in")
        step(session, b"\x1b", "[> View]", absent=("> Zoom in",))
        step(session, b"\r", "[v View]", "> Zoom in")
        frame = session.text.splitlines()
        item_row = next(i for i, row in enumerate(frame, 1) if "> Zoom in" in row)
        item_col = frame[item_row - 1].index("> Zoom in") + 1
        session.resize(5, 26, absent=("[v View]", "> Zoom in"))

        # Send a click at the old coordinates followed by both activation keys.
        click = f"\x1b[<0;{item_col};{item_row}M\x1b[<0;{item_col};{item_row}m"
        before = len(session.transcript)
        step(session, click.encode() + b"\r ", absent=("[v View]", "> Zoom in"))
        assert len(session.transcript) > before, "the Console did not repaint after input"
        assert session.transcript.count(b"Menu 3, item 0") == 1

        session.resize(100, 26, "[> View]", absent=("> Zoom in",))

        step(session, b"\r", "[v View]", "> Zoom in")
        assert session.transcript.count(b"Menu 3, item 0") == 1
        step(session, b"\r", "[> View]", absent=("> Zoom in",))
        session.finish(focus_reporting=False)
        assert session.transcript.count(b"Menu 3, item 0") == 2
    finally:
        session.close()
    print("PASS: grouped Menubar navigation, disabled states, selection, Escape, resize clipping and terminal restoration")


if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]))
