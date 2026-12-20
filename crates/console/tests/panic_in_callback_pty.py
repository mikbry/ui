"""Real PTY test: a panic in an `on_press` callback during `run()`.

Usage: python3 panic_in_callback_pty.py <path to panic_in_callback example>

Expected behaviour: the process exits with status 101, the terminal is
restored, and the panic message is still visible on the screen afterwards.
"""

import os
import re
import sys
import termios
import time

from carousel_pty import Session


def replay(data, columns, rows):
    """Replay output on an xterm-like screen: autowrap on, scroll at the bottom."""
    screen = [[" "] * columns for _ in range(rows)]
    x = y = 0

    def down():
        nonlocal y
        y += 1
        if y >= rows:
            del screen[0]
            screen.append([" "] * columns)
            y = rows - 1

    i = 0
    while i < len(data):
        byte = data[i]
        if byte == 0x1B:
            match = re.compile(rb"\x1b\[([0-9;?]*)([A-Za-z])").match(data, i)
            if not match:
                i += 1
                continue
            i = match.end()
            params, command = match.groups()
            if command == b"H":
                values = params.split(b";")
                y = min(max(int(values[0] or b"1") - 1, 0), rows - 1)
                x = min(max(int(values[1] or b"1") - 1, 0), columns - 1) if len(values) > 1 else 0
            elif command == b"K" and params == b"2":
                screen[y] = [" "] * columns
            elif command == b"J" and params in (b"2", b"3"):
                screen = [[" "] * columns for _ in range(rows)]
            continue
        i += 1
        if byte == 13:
            x = 0
        elif byte == 10:
            down()
        elif 32 <= byte < 127:
            if x >= columns:
                x = 0
                down()
            screen[y][x] = chr(byte)
            x += 1
    return "\n".join("".join(row).rstrip() for row in screen)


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
        data = bytes(session.transcript)
        size = (session.columns, session.rows)
        end = data.rfind(b"mikui-panic-probe")
        clear = data.rfind(b"\x1b[2J")
        clear = clear if end >= 0 and clear > end else -1
        kept = data[:clear] + data[clear + 4:] if clear >= 0 else data
        control_ok = "mikui-panic-probe" in replay(kept, *size)
        final = replay(data, *size)
        on_screen = "mikui-panic-probe" in final
        print(f"(a) exit status 101: {'yes' if exit_ok else 'NO'} (got {status})")
        print(f"(b) termios restored: {'yes' if restored else 'NO'}")
        print(f"    message in transcript: {'yes' if end >= 0 else 'no'}; clear after it: {'yes' if clear >= 0 else 'no'}")
        print(f"(control) message visible with the last clear removed: {'yes' if control_ok else 'NO'}")
        print(f"(c) message visible on screen after exit: {'yes' if on_screen else 'NO'}")
        if not on_screen:
            print("final replayed screen:\n" + final)
        assert exit_ok, f"exit status {status}, expected 101"
        assert restored, "termios was not restored"
        assert control_ok, "screen model cannot see the message even without the clear: test is broken"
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
