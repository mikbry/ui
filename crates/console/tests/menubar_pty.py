"""Exercise Menubar in the grouped Console showcase with real terminal input.

Usage: python3 crates/console/tests/menubar_pty.py CONSOLE_SHOWCASE [RETAINED_MENUBAR]
Build the second executable with cargo build --locked -p mikui-console --example retained-menubar.
"""

import os
import sys
import termios
import time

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


def report(session, label, button, event):
    for y, line in enumerate(session.text.splitlines(), 1):
        if label in line:
            x = line.index(label) + 1
            return f"\x1b[<{button};{x};{y}{event}".encode()
    raise AssertionError((label, session.text))


def click(session, label, button=0):
    return report(session, label, button, "M") + report(session, label, button, "m")


def finish(session):
    session.finish(focus_reporting=False)
    check_mouse_restored(session)


def check_mouse_restored(session):
    for mode in (1000, 1002, 1003, 1015, 1006):
        enable = f"\x1b[?{mode}h".encode()
        disable = f"\x1b[?{mode}l".encode()
        assert session.transcript.count(enable) == session.transcript.count(disable) > 0
        assert session.transcript.rfind(enable) < session.transcript.rfind(disable)


def unwind(binary, *args):
    session = Session(binary, *args, "--panic-on-open")
    try:
        session.expect("[File]", "Opened 0")
        step(session, click(session, "File"), "[v File]", "> Open")
        os.write(session.master, click(session, "> Open"))
        deadline = time.monotonic() + 5
        while session.process.poll() is None and time.monotonic() < deadline:
            session.read()
        assert session.process.wait(timeout=1) != 0
        while session.read(timeout=0.01):
            pass
        assert b"Menubar PTY panic control" in session.transcript
        assert termios.tcgetattr(session.slave) == session.original
        assert b"\x1b[?25h" in session.transcript
        check_mouse_restored(session)
    finally:
        session.close()
    print("PASS: terminal restoration after callback panic", args or "retained")


def late_mount(binary, *args):
    session = Session(binary, *args, "--late-mount")
    try:
        session.expect("Before", "Waiting", absent=("[File]",))
        session.resize(80, 5, "Waiting")
        step(session, b"\r", "Opened 0", absent=("[File]",))
        assert b"\x1b[?1006h" not in session.transcript

        # Only the resize should wake the reader after the mount.
        session.resize(80, 12, "[File]", "Opened 0")
        assert session.transcript.count(b"\x1b[?1006h") == 1
        step(session, click(session, "File"), "[v File]", "> Open")
        step(session, click(session, "> Open"), "[> File]", "Opened 1")
        finish(session)
    finally:
        session.close()
    print("PASS: resize alone reveals a late-mounted Menubar", args or "retained")


def remote(binary, *args):
    session = Session(binary, *args)
    try:
        session.expect("Before", "[File]", "Opened 0")
        assert b"\x1b[?1006h" in session.transcript
        step(session, click(session, "File"), "[v File]", "- Save", "> Open")
        step(session, click(session, "Save"), "[v File]", "Opened 0")
        # A move, drag or orphaned release over the command must stay inert.
        before = len(session.transcript)
        step(session, report(session, "> Open", 35, "M") + report(session, "> Open", 32, "M")
             + report(session, "> Open", 0, "m"), "[v File]", "Opened 0")
        assert len(session.transcript) == before
        command = click(session, "> Open")
        step(session, command, "[> File]", "Opened 1", absent=("- Save",))
        step(session, command, "[> File]", "Opened 1")

        step(session, click(session, "File"), "[v File]", "> Open")
        session.resize(80, 5, "Opened 1", absent=("[v File]", "> Open"))
        # Clipping the only bar releases capture before the session ends.
        check_mouse_restored(session)
        clipped = len(session.transcript)
        step(session, command, "Opened 1", absent=("> Open",))
        session.resize(80, 12, "[> File]", "Opened 1", absent=("> Open",))
        assert session.transcript[clipped:].count(b"\x1b[?1006h") == 1
        step(session, click(session, "File"), "[v File]", "> Open")
        step(session, click(session, "> Open"), "[> File]", "Opened 2")

        # No stale click or key to wake the reader between these resizes.
        session.resize(5, 12, absent=("[> File]",))
        check_mouse_restored(session)
        clipped = len(session.transcript)
        session.resize(80, 12, "[> File]", "Opened 2")
        assert session.transcript[clipped:].count(b"\x1b[?1006h") == 1
        step(session, click(session, "File"), "[v File]", "> Open")
        step(session, click(session, "> Open"), "[> File]", "Opened 3")
        session.resize(80, 5, "Opened 3", absent=("[> File]",))
        check_mouse_restored(session)
        finish(session)
    finally:
        session.close()
    print("PASS: pointer-only remote dispatch, clipping and restoration", args or "retained")


def keyboard(binary, *args):
    session = Session(binary, *args)
    try:
        session.expect("Before", "[File]", "Opened 0")
        step(session, b"\x1b[B", "[> File]")
        step(session, b"\r", "[v File]", "- Save", "> Open")
        step(session, b"\x1b", "[> File]", "Opened 0", absent=("> Open",))
        step(session, b"\r ", "[> File]", "Opened 1", absent=("> Open",))
        step(session, b"\t", "[File]", "Opened 1")
        finish(session)
    finally:
        session.close()
    print("PASS: keyboard dispatch, Escape and Tab", args or "retained")


def coexistence(binary, *args):
    session = Session(binary, "--toast", *args)
    try:
        session.expect("Success Saved", "[File]", "Opened 0")
        step(session, click(session, "File"), "[v File]", "> Open", absent=("Saved",))
        step(session, b"bx", "[v File]", "> Open", absent=("Saved",))
        step(session, click(session, "> Open"), "[> File]", "Opened 1", "Success Saved")

        # Browsing owns arrows, Enter and Escape even on a focused trigger.
        step(session, b"b\x1b[B\r", "> Success Saved", "[> File]", absent=("> Open",))
        step(session, click(session, "File"), "> Success Saved", "[> File]")
        step(session, b"\x1b", "[> File]", "Saved", absent=("> Success",))
        # Opening a popup cancels a held press, even if the same control
        # returns at exactly the same coordinates.
        release = report(session, "Dismiss", 0, "m")
        step(session, report(session, "Dismiss", 0, "M") + b"\r", "> Open", absent=("Saved",))
        step(session, b"\x1b", "[> File]", "Success Saved")
        step(session, release, "Success Saved")
        step(session, click(session, "R Read"), "read  M Compact")

        # Tab leaves Toast and the bar in one step. The button forwards
        # Up through the controller channel before the next deadline.
        step(session, b"b\t\r", "[> File]", "Info Temporary", "Success Saved")
        os.write(session.master, report(session, "File", 35, "M"))
        session.expect("[> File]", "Success Saved", absent=("Temporary",))
        assert not session.read(timeout=0.15), "idle controller caused a repaint"

        step(session, b"\t\x1b[B\r", "Confirm deletion", absent=("Saved",))
        step(session, click(session, "File") + b"bx", "Confirm deletion",
             absent=("> Open", "Saved"))
        step(session, b"\x1b", "Success Saved", absent=("Confirm deletion",))
        step(session, click(session, "X Dismiss"), "[File]", absent=("Saved",))
        step(session, click(session, "File"), "[v File]", "> Open")
        step(session, b"\r", "[> File]", "Opened 2")
        session.finish()
        check_mouse_restored(session)
        for mode in (1004, 1006):
            for suffix in ("h", "l"):
                assert session.transcript.count(f"\x1b[?{mode}{suffix}".encode()) == 1
    finally:
        session.close()
    print("PASS: shared Menubar, controller, Toast and dialog ownership", args or "retained")


def main(binary):
    session = Session(binary)
    try:
        session.expect("GitHub")
        session.resize(100, 26, "[File] [Edit] (Share) [View]")
        assert b"\x1b[?1006h" in session.transcript
        step(session, click(session, "File", button=2), "[File]", absent=("> New",))
        step(session, click(session, "File"), "[v File]", "> New", "- Save")
        step(session, click(session, "Save"), "[v File]", "> New")
        step(session, click(session, "Open"), "[> File]", absent=("- Save",))
        assert session.transcript.count(b"Menu 0, item 1") == 1
        assert session.transcript.count(b"Menu ") == 1
        step(session, b"\x1b[Z", "[File] [Edit] (Share) [View]")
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
        stale = click(session, "> Zoom in")
        session.resize(5, 26, absent=("[v View]", "> Zoom in"))

        # Send a click at the old coordinates followed by both activation keys.
        before = len(session.transcript)
        step(session, stale + b"\r ", absent=("[v View]", "> Zoom in"))
        assert len(session.transcript) > before, "the Console did not repaint after input"
        assert session.transcript.count(b"Menu 3, item 0") == 1

        session.resize(100, 26, "[> View]", absent=("> Zoom in",))

        step(session, b"\r", "[v View]", "> Zoom in")
        assert session.transcript.count(b"Menu 3, item 0") == 1
        step(session, b"\r", "[> View]", absent=("> Zoom in",))

        # Match the grouped DOM preview's Edit → Redo selection. A disabled
        # trigger must leave the open menu and its command indices intact.
        step(session, click(session, "Edit"), "[v Edit]", "> Undo", "Redo")
        step(session, click(session, "(Share)"), "[v Edit]", "> Undo", absent=("Copy link",))
        step(session, click(session, "Redo"), "[> Edit]", absent=("> Undo",))
        finish(session)
        assert session.transcript.count(b"Menu 3, item 0") == 2
        assert session.transcript.count(b"Menu 1, item 1") == 1
        assert session.transcript.count(b"Menu ") == 4
    finally:
        session.close()
    print("PASS: grouped Menubar navigation, disabled states, selection, Escape, resize clipping and terminal restoration")


if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]))
    if len(sys.argv) > 2:
        fixture = os.path.abspath(sys.argv[2])
        keyboard(fixture)
        keyboard(fixture, "--fresh")
        coexistence(fixture)
        coexistence(fixture, "--fresh")
        late_mount(fixture)
        late_mount(fixture, "--fresh")
        remote(fixture)
        remote(fixture, "--fresh")
        unwind(fixture)
        unwind(fixture, "--fresh")
