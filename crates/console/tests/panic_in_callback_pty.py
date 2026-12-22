"""Real PTY test: a panic in an `on_press` callback during `run()`.

Usage: python3 panic_in_callback_pty.py <path to panic_in_callback example>

Expected behaviour: the process exits with status 101, the terminal is
restored, and the panic message is on the screen afterwards, whole and
starting on its own line. A normal exit and a caught panic keep working.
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


MOUSE_ON, MOUSE_OFF = b"\x1b[?1000h", b"\x1b[?1000l"


def panic(binary, *flags):
    session = Session(binary, *flags)
    label = " ".join(flags) or "default"
    try:
        session.expect("Trigger")
        if "--mouse" in flags:
            deadline = time.monotonic() + 5
            while MOUSE_ON not in session.transcript and time.monotonic() < deadline:
                session.read()
            assert MOUSE_ON in session.transcript, "mouse capture was not turned on"
        os.write(session.master, b"\r")
        status = wait_for_exit(session)
        assert status == 101, f"{label}: exit status {status}, expected 101"
        assert termios.tcgetattr(session.slave) == session.original, f"{label}: termios"
        data = bytes(session.transcript)
        final = replay(data, session.columns, session.rows)
        lines = final.split("\n")
        # The default report is a header line, then the message on its own.
        heads = [i for i, line in enumerate(lines) if re.match(r"thread '.*panicked at ", line)]
        assert heads, f"{label}: no report starting at column 0:\n{final}"
        assert "mikui-panic-probe" in lines[heads[0] :], f"{label}: message:\n{final}"
        assert "Trigger" not in final, f"{label}: the frame is still there:\n{final}"
        message = data.rindex(b"mikui-panic-probe")
        assert data.rfind(b"\x1b[?25h", 0, message) > data.rfind(b"\x1b[?25l"), (
            f"{label}: cursor still hidden"
        )
        for mode in (b"\x1b[?1000", b"\x1b[?1004"):
            on, off = data.count(mode + b"h"), data.count(mode + b"l")
            assert on == off, f"{label}: {mode} enabled {on}, disabled {off}"
        if "--app-hook" in flags:
            assert data.count(b"application-hook") == 1, f"{label}: application hook"
            assert "application-hook" in lines, f"{label}: application hook:\n{final}"
        print(f"panic ({label}): message on screen, terminal restored")
    finally:
        session.close()


def caught(binary, *flags):
    session = Session(binary, "--caught", *flags)
    try:
        session.expect("Trigger")
        start = len(session.transcript)
        os.write(session.master, b"\r")
        # The next frame covers the report, with the session's modes back on.
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            session.read()
            after = bytes(session.transcript[start:])
            report = after.rfind(b"mikui-panic-probe")
            if report >= 0 and b"Trigger" in after[report:] and b"Quit" in after[report:]:
                break
        else:
            raise AssertionError(f"no repaint after a caught panic: {after!r}")
        assert termios.tcgetattr(session.slave) != session.original, "raw mode not back"
        if "--mouse" in flags:
            while session.read(timeout=0.2):
                pass
            assert MOUSE_OFF not in session.transcript[start:], "mouse capture was lost"
        screen = replay(bytes(session.transcript), session.columns, session.rows)
        assert "mikui-panic-probe" not in screen, f"report left over the frame:\n{screen}"
        os.write(session.master, b"q")
        status = wait_for_exit(session)
        assert status == 0, f"caught: exit status {status}"
        assert termios.tcgetattr(session.slave) == session.original
        print(f"caught panic ({' '.join(flags) or 'default'}): session goes on")
    finally:
        session.close()


def app_hook_after_normal_exit(binary):
    session = Session(binary, "--no-panic", "--app-hook")
    try:
        session.expect("Trigger")
        os.write(session.master, b"q")
        status = wait_for_exit(session)
        assert status == 101, f"after-run: exit status {status}"
        data = bytes(session.transcript)
        assert data.count(b"application-hook") == 1, "application hook not in place"
        # The session's hook is gone: nothing clears after the session ended.
        end = data.rindex(b"\x1b[0m")
        assert b"\x1b[2J" not in data[end:], "the session's hook still ran"
        assert data.index(b"application-hook") > end
        print("normal exit: the application's hook is back in place")
    finally:
        session.close()


if __name__ == "__main__":
    binary = os.path.abspath(sys.argv[1])
    control(binary)
    for flags in ([], ["--mouse"], ["--retained"], ["--app-hook"]):
        panic(binary, *flags)
    for flags in ([], ["--mouse"], ["--retained"]):
        caught(binary, *flags)
    app_hook_after_normal_exit(binary)
    print("PASS: panic in callback")
