#!/usr/bin/env python3
"""Host PTY regression; pass the built retained-rows example executable.

No terminal emulator or renderer substitute: keys enter the normal Crossterm
loop. Captures check byte-level ANSI patches, callbacks and terminal cleanup.
Run after `cargo build --locked -p mikui-console --example retained-rows`.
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


def bounded_removal(data, rows):
    return (
        b"\x1b[2J" not in data
        and b"Stationary prefix" not in data
        and b"Remove keyed rows" not in data
        and re.findall(rb"\x1b\[(\d+);1H", data) == rows
        and "aé界".encode() in data
        and b"Surviving action" in data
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

    def check_removal(data, rows):
        if fresh:
            assert b"Stationary prefix" in data and not bounded_removal(data, rows)
        else:
            assert bounded_removal(data, rows), repr(data)

    def check_unchanged(data):
        if fresh:
            assert b"Stationary prefix" in data
        else:
            assert data == b"", repr(data)

    try:
        # A freshly linked binary can take more than 2 s to start drawing.
        initial = read(first=15)
        captures["initial"] = initial
        assert b"Stationary prefix" in initial and b"Remove keyed rows" in initial
        assert b"Removed control" in initial and b"Removed text" in initial
        assert not termios.tcgetattr(fd)[3] & termios.ICANON
        removed = step("remove-neighbors", b"\r")
        check_removal(removed, [b"6", b"7", b"9", b"10", b"13"])
        assert b"Removed control" not in removed and b"Removed text" not in removed
        check_unchanged(step("unchanged", b"x"))
        # Enter must still dispatch the surviving selected button, now removing
        # itself. Fallback selects the field but must wait for Enter to edit.
        removed_self = step("remove-selected", b"\r")
        check_removal(removed_self, [b"5", b"6", b"7", b"9", b"10"])
        check_unchanged(step("not-editing", b"x"))
        assert b"Done editing" in step("enter-field", b"\r")
        step("select-unicode", b"\x1b[1;2D")
        assert "aéλ".encode() in step("replace-unicode", "λ".encode())
        step("exit-field", b"\x1b")
        step("focus-survivor", b"\x1b[B")
        step("activate-survivor", b"\r")
        for size in [(12, 32), (24, 80)]:
            fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", *size, 0, 0))
            os.kill(pid, signal.SIGWINCH)
            resized = read()
            captures[f"resize-{size[1]}"] = resized
            assert b"\x1b[2J" in resized
            assert b"Surviving action" in resized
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
        assert b"removals=2 survivor_calls=1" in cleanup
        # Exact addressing rejects a full paint and damage on a wrong row.
        rows = [b"6", b"7", b"9", b"10", b"13"]
        assert not bounded_removal(initial, rows)
        assert not bounded_removal(b"\x1b[2J" + removed, rows)
        assert not bounded_removal(removed.replace(b"\x1b[7;1H", b"\x1b[8;1H"), rows)
        report = {name: len(data) for name, data in captures.items()}
        (destination / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print("PASS:", "fresh negative control" if fresh else "retained keyed removals",
              "selection, Unicode editing, surviving callback, resize, cleanup; output controls", report)
    finally:
        for name, data in captures.items():
            (destination / f"{name}.ansi").write_bytes(data)
        if not exited:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)
        os.close(fd)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: retained_rows_pty.py EXECUTABLE EVIDENCE_DIRECTORY")
    executable = str(Path(sys.argv[1]).resolve())
    destination = Path(sys.argv[2])
    run(executable, destination / "fresh", fresh=True)
    run(executable, destination / "retained")
