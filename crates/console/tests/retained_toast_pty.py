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


def check_modes(s):
    output = s.transcript[s.start_offset:]
    for mode in (1004, 1000, 1002, 1003, 1015, 1006):
        prefix = f"\x1b[?{mode}".encode()
        assert output.count(prefix + b"h") == output.count(prefix + b"l") > 0, mode


def finish(s):
    s.finish()
    check_modes(s)


def covered_press(s):
    step(s, DOWN * 3 + ENTER, "Update 7")
    y = next(i for i, line in enumerate(s.text.splitlines()) if "Update 7" in line) + 1
    x = s.text.splitlines()[y].index("Dismiss")
    # Keep the button down while Save displaces Update 7 from the three cards.
    step(s, mouse(x, y) + UP * 3 + ENTER, "Success Saved", absent=("Update 7",))
    step(s, b"bx", "> Info Update 9", "Update 7")
    step(s, mouse(x, y, False), "Update 7", absent=("Update 6",))
    step(s, ESC, "Update 7", absent=("> Info",))
    click(s, "X Dismiss", y, "Update 6", absent=("Update 7",))


def menu_priority(s):
    s.resize(80, 16, "File menu")
    step(s, ENTER + DOWN * 4 + b"b", "> Success Saved", "File menu")
    step(s, ENTER, "> Success Saved", absent=("Copy",))
    step(s, ESC, "Success Saved", absent=("> Success",))
    step(s, ENTER, "Copy", absent=("Success Saved",))
    step(s, b"bx", "Copy", absent=("Success Saved",))
    step(s, ENTER, "Success Saved", absent=("Copy", "> Success"))


def blurred_input(s):
    step(s, ENTER + b"b", "> Success Saved")
    step(s, b"\x1b[O", "Success Saved", absent=("> Success",))
    s.resize(20, 6, absent=("Success Saved",))
    assert b"\x1b[?1004l" not in s.transcript, "lost focus reporting while blurred"
    s.resize(80, 12, "Success Saved")
    step(s, b"br", "R Read", absent=("> Success",))
    y = next(i for i, line in enumerate(s.text.splitlines()) if "X Dismiss" in line)
    click(s, "X Dismiss", y, "Success Saved")
    x = s.text.splitlines()[y].index("Dismiss")
    step(s, mouse(x, y) + b"\x1b[I" + mouse(x, y, False), "Success Saved",
         absent=("> Success",))
    step(s, b"br", "> Success Saved", absent=("R Read",))
    click(s, "X Dismiss", y, absent=("Success Saved",))


def unwind(binary):
    s = Session(binary, "--toast", "--panic-on-press")
    try:
        s.expect("[ Save ]")
        s.resize(80, 16, "Panic")
        step(s, ENTER, "Success Saved")
        os.write(s.master, DOWN * 4 + ENTER)
        deadline = time.monotonic() + 5
        while s.process.poll() is None and time.monotonic() < deadline:
            s.read()
        assert s.process.wait(timeout=1) != 0
        while s.read(timeout=0.01):
            pass
        assert b"Toast PTY panic control" in s.transcript
        assert termios.tcgetattr(s.slave) == s.original, "raw mode survived panic"
        assert b"\x1b[?25h" in s.transcript, "cursor was not restored"
        check_modes(s)
    finally:
        s.close()


def regressions(binary):
    for args in [(), ("--bottom-right",)]:
        for scenario in (covered_press, menu_priority, blurred_input):
            options = ("--context-menu",) if scenario == menu_priority else ()
            s = Session(binary, "--toast", *args, *options)
            try:
                s.expect("[ Save ]")
                scenario(s)
                finish(s)
            finally:
                s.close()
    unwind(binary)


def run(binary):
    regressions(binary)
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
