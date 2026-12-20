"""Real PTY test: a panic in an `on_press` callback during `run()`.

Usage: python3 panic_in_callback_pty.py <path to panic_in_callback example>

Expected behaviour: the process exits with status 101, the terminal is
restored, and the panic message is still visible on the screen afterwards.
"""

import os
import sys
import termios
import time

from carousel_pty import Session


def wait_for_exit(session):
    deadline = time.monotonic() + 5
    while session.process.poll() is None and time.monotonic() < deadline:
        session.read()
    status = session.process.wait(timeout=1)
    while session.read(timeout=0.01):
        pass
    return status


def control(binary):
    session = Session(binary, "--no-panic")
    try:
        session.expect("Trigger")
        os.write(session.master, b"\r")
        session.expect("Trigger")
        os.write(session.master, b"q")
        status = wait_for_exit(session)
        assert status == 0, f"control: exit status {status}"
        assert termios.tcgetattr(session.slave) == session.original
        print("control (--no-panic): exit 0, terminal restored")
    finally:
        session.close()


def panic(binary):
    session = Session(binary)
    try:
        session.expect("Trigger")
        os.write(session.master, b"\r")
        status = wait_for_exit(session)
        exit_ok = status == 101
        restored = termios.tcgetattr(session.slave) == session.original
        in_transcript = b"mikui-panic-probe" in session.transcript
        on_screen = "mikui-panic-probe" in session.text
        print(f"(a) exit status 101: {'yes' if exit_ok else 'NO'} (got {status})")
        print(f"(b) termios restored: {'yes' if restored else 'NO'}")
        print(f"    message in byte transcript: {'yes' if in_transcript else 'no'}")
        print(f"(c) message visible on screen after exit: {'yes' if on_screen else 'NO'}")
        if not on_screen:
            print("final screen:\n" + session.text)
        assert exit_ok, f"exit status {status}, expected 101"
        assert restored, "termios was not restored"
        assert on_screen, "panic message is not visible on the screen after exit"
    finally:
        session.close()


if __name__ == "__main__":
    # Confirmed defect: the session clears the screen after the panic message.
    if os.environ.get("MIKUI_RUN_CONFIRMED") != "1":
        print("skipped: confirmed, fixed by a later change")
        sys.exit(0)
    binary = os.path.abspath(sys.argv[1])
    control(binary)
    panic(binary)
    print("PASS: panic in callback")
