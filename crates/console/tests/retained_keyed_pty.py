#!/usr/bin/env python3
"""Host PTY regression; pass the built retained-keyed example executable.

No terminal emulator or renderer substitute: keys enter the normal Crossterm
loop. Captures check byte-level ANSI patches, callbacks and terminal cleanup.
Run after `cargo build --locked -p mikui-console --example retained-keyed`.
"""

import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import sys
import termios
import time


def bounded_move(data):
    return (
        b"\x1b[2J" not in data
        and b"Stationary sibling" not in data
        and b"Quit" not in data
        and re.findall(rb"\x1b\[(\d+);1H", data) == [b"3", b"4", b"5"]
        and all(label in data for label in [b"Select A", b"Radio A", b"Move stable key"])
    )


def run(executable, destination, fresh=False):
    destination.mkdir(parents=True, exist_ok=True)
    pid, fd = pty.fork()
    if pid == 0:
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        os.environ["TERM"] = "xterm-256color"
        os.execv(executable, [executable] + (["--fresh"] if fresh else []))

    captures = {}
    exited = False

    def read(first=2):
        result = bytearray()
        # Leave a drain window after a slow first frame.
        deadline = time.monotonic() + max(10, first + 5)
        while time.monotonic() < deadline:
            ready, _, _ = select.select([fd], [], [], 0.2 if result else first)
            if not ready:
                break
            try:
                chunk = os.read(fd, 65536)
            except OSError as error:
                if error.errno == errno.EIO:
                    break
                raise
            if not chunk:
                break
            result.extend(chunk)
        return bytes(result)

    def step(name, key):
        os.write(fd, key)
        data = read()
        captures[name] = data
        return data

    def check_move(data):
        if fresh:
            assert b"Stationary sibling" in data and not bounded_move(data)
        else:
            assert bounded_move(data), repr(data)

    def check_unchanged(data):
        if fresh:
            assert b"Stationary sibling" in data
        else:
            assert data == b"", repr(data)

    try:
        # A freshly linked binary can take more than 2 s to start drawing.
        initial = read(first=15)
        captures["initial"] = initial
        assert b"Stationary sibling" in initial and b"Move stable key" in initial
        assert not termios.tcgetattr(fd)[3] & termios.ICANON
        moved = step("move", b"\r")
        check_move(moved)
        # A second Enter must still activate the moved button, rather than
        # whatever picker now occupies its former positional index.
        back = step("move-back", b"\r")
        check_move(back)
        check_unchanged(step("unchanged", b"x"))
        step("focus-select", b"\x1b[B")
        assert b"Select B" in step("adjust-select", b"\x1b[C")
        step("focus-radio", b"\x1b[B")
        assert b"[Radio B]" in step("adjust-radio", b"\x1b[C")
        step("focus-segment", b"\x1b[B")
        assert b"[Segment B]" in step("adjust-segment", b"\x1b[C")
        for size in [(12, 32), (24, 80)]:
            fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", *size, 0, 0))
            os.kill(pid, signal.SIGWINCH)
            resized = read()
            captures[f"resize-{size[1]}"] = resized
            assert b"\x1b[2J" in resized
            assert b"Segment" in resized
        check_unchanged(step("unchanged-after-resize", b"x"))
        cleanup = step("quit", b"q")
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            waited, status = os.waitpid(pid, os.WNOHANG)
            if waited:
                exited = True
                assert os.waitstatus_to_exitcode(status) == 0
                break
            time.sleep(0.05)
        assert exited, "normal quit timed out"
        assert termios.tcgetattr(fd)[3] & termios.ICANON
        assert b"\x1b[?25h" in cleanup
        assert b"moves=2 picker_changes=3" in cleanup
        # Negative output controls: this matcher must reject a full paint
        # and a move omitting one affected row, even with correct labels.
        assert not bounded_move(initial)
        assert not bounded_move(b"\x1b[2J" + moved)
        assert not bounded_move(moved.replace(b"\x1b[4;1H", b"\x1b[6;1H"))
        report = {name: len(data) for name, data in captures.items()}
        (destination / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print("PASS:", "fresh negative control" if fresh else "retained keyed moves",
              "selection, three picker callbacks, resize, cleanup; output controls", report)
    finally:
        for name, data in captures.items():
            (destination / f"{name}.ansi").write_bytes(data)
        if not exited:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)
        os.close(fd)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: retained_keyed_pty.py EXECUTABLE EVIDENCE_DIRECTORY")
    executable = str(Path(sys.argv[1]).resolve())
    destination = Path(sys.argv[2])
    run(executable, destination / "fresh", fresh=True)
    run(executable, destination / "retained")
