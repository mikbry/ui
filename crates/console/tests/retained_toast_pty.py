"""Run with python3 crates/console/tests/retained_toast_pty.py target/debug/console-showcase."""
import os
import sys
import termios
import time

from carousel_pty import Session
from dropdown_pty import idle

DOWN = b"\x1b[B"
UP = b"\x1b[A"
ENTER = b"\r"
ESC = b"\x1b"


def step(s, keys, *present, absent=()):
    before = len(s.transcript)
    os.write(s.master, keys)
    s.expect(*present, absent=absent)
    assert b"\x1b[2J" not in s.transcript[before:], "unexpected full repaint"


def mouse(x, y, down=True):
    return f"\x1b[<0;{x+1};{y+1}".encode() + (b"M" if down else b"m")


def click(s, label, y, *present, absent=()):
    x = s.text.splitlines()[y].index(label)
    step(s, mouse(x, y) + mouse(x, y, False), *present, absent=absent)


def finish(s):
    s.finish()
    output = s.transcript[s.start_offset:]
    for mode in (1004, 1000, 1006):
        prefix = f"\x1b[?{mode}".encode()
        assert output.count(prefix + b"h") == output.count(prefix + b"l") > 0, mode


def run(binary):
    s = Session(binary, "--toast")
    try:
        s.expect("[ Save ]", "Edit while a toast expires")
        assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
        assert b"\x1b[?1000h" not in s.transcript
        idle(s)
        step(s, ENTER, "Success Saved", "R Read", absent=("> Success",))
        assert s.text.splitlines()[0].index("Success") == 41
        idle(s)
        step(s, b"br", "> Success Saved", "read  M Compact", absent=("R Read",))
        step(s, b"m", "[M] [X]", absent=("X Dismiss",))
        step(s, b"m", "read  M Compact")
        step(s, ESC, "Success Saved", absent=("> Success",))
        # The same control is still selected. A new row never enters browse.
        step(s, ENTER, "R Read", "read  M Compact", absent=("> Success",))
        click(s, "R Read", 1, "read  M Compact", absent=("R Read",))
        click(s, "M Compact", 1, "[M] [X]")
        click(s, "[X]", 0, "Success Saved", absent=("[M]",))
        step(s, b"bx", absent=("Success Saved",))
        idle(s)

        # Real deadline while the user is editing, with all toast keys literal.
        step(s, DOWN + ENTER + DOWN + ENTER + b"brmx", "Connection lost", "brmx", "Done editing")
        s.expect("brmx", "Done editing", absent=("Connection lost", "X Dismiss"))
        step(s, b"z", "brmxz")
        idle(s)
        step(s, ESC, "brmxz", absent=("Done editing",))
        step(s, DOWN + ENTER, "Update 9", "Update 8", "Update 7", absent=("Update 6",))
        step(s, b"b" + DOWN, "> Info Update 8")
        s.resize(28, 4, "Update 9", absent=("Update 8", "> Info"))
        s.resize(1, 1, absent=("Update",))
        s.resize(80, 12, "Update 8", absent=("> Info",))
        step(s, b"b", "> Info Update 9")
        step(s, b"\x1b[O", "Update 9", absent=("> Info",))
        step(s, b"\x1b[Ix", "Update 9", absent=("> Info",))
        finish(s)

        # Reuse the slave with a new mount. Bottom-right grows upwards.
        s.start("--toast", "--bottom-right")
        s.expect("Toast notifications", absent=("Update", "Success Saved"))
        step(s, ENTER + DOWN + ENTER + b"b", "> Warning Connection lost", "Success Saved")
        assert s.text.splitlines()[9].index("> Warning") == 39
        step(s, UP, "> Success Saved")
        step(s, DOWN, "> Warning Connection lost")
        # A captured press must not transfer to the older row after expiry.
        x = s.text.splitlines()[10].index("X Dismiss")
        os.write(s.master, mouse(x, 10))
        s.expect("> Success Saved", absent=("Connection lost",))
        step(s, mouse(x, 10, False), "> Success Saved")
        idle(s)
        step(s, b"x", absent=("Success Saved",))
        step(s, ENTER, "Connection lost")  # Still on the timed trigger
        s.resize(20, 6, absent=("Connection",))
        # No frame damage is expected while suspended.
        time.sleep(2.2)
        s.resize(80, 12, "Toast notifications", absent=("Connection lost",))
        finish(s)
    finally:
        s.close()
    print("PASS retained Toast placement, row controls, expiry, focus, resize, idle and teardown")


if __name__ == "__main__":
    run(sys.argv[1])
