"""Actual PTY keys/resize for the isolated Date Picker; Python stdlib only.

Usage: python3 crates/console/tests/date_picker_pty.py BINARY [ARTIFACT_DIRECTORY]
Reuses only the established Console PTY process/screen helper. Input is written
to the PTY master, decoded by crossterm in the real executable, never injected
as recipe/model events. An allocation failure fails this script.
"""
import datetime
import os
from pathlib import Path
import re
import sys
import termios
import time

from carousel_pty import Session


def idle(s):
    while s.read(timeout=0.01):
        pass
    before = bytes(s.transcript), s.text, s.clears, s.x, s.y
    deadline = time.monotonic() + 0.4
    while time.monotonic() < deadline:
        assert not s.read(timeout=0.05), "idle picker emitted terminal output"
        assert s.process.poll() is None, "idle picker exited"
    assert before == (bytes(s.transcript), s.text, s.clears, s.x, s.y)


def day_cursor(s, month, day):
    for y, row in enumerate(s.screen):
        match = re.search(rf"2024-{month:02}  Previous", "".join(row))
        if match:
            cell = datetime.date(2024, month, 1).weekday() + day - 1
            expected = match.start() + (cell % 7) * 6 + 1, y + cell // 7 + 3
            assert (s.x, s.y) == expected, ((s.x, s.y), expected, s.text)
            return
    raise AssertionError(f"month not painted: {s.text}")


def finish(s, failure=False):
    os.write(s.master, b"q")
    deadline = time.monotonic() + 5
    while s.process.poll() is None and time.monotonic() < deadline:
        s.read()
    status = s.process.wait(timeout=1)
    while s.read(timeout=0.01):
        pass
    assert (status != 0) == failure, (status, s.text)
    assert termios.tcgetattr(s.slave) == s.original, "termios was not restored"
    output = s.transcript[s.start_offset:]
    for mode in [b"\x1b[?25h", b"\x1b[?1004l", b"\x1b[?1049h", b"\x1b[?1049l"]:
        assert mode in output, f"missing terminal mode: {mode!r}"
    assert output.rfind(b"\x1b[?25h") > output.rfind(b"\x1b[?1049l")
    assert b"\x1b[?1000h" not in output, "unexpected mouse capture"
    if failure:
        assert b"Date Picker PTY failure control" in output


def navigation_selection(s):
    s.expect("Host:before Changes:0", "Value:none Disabled:false")
    assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
    idle(s)
    s.step(b"\r \x1b[B", "Host:before Changes:0", absent=("Active:",))
    s.step(b"\t\x1b[B", "Host:day Changes:0", "Active:2024-01-31", "Previous (off)")
    day_cursor(s, 1, 31)
    idle(s)
    s.step(b"\x1b[C", "Active:2024-02-01", "Value:none")
    day_cursor(s, 2, 1)
    s.step(b"o", "Active:2024-02-01", "Host:day Changes:0")  # same life
    s.step(b"\x1b[6~", "Active:2024-03-01", "Next (off)")
    s.step(b"\x1b[B\x1b[C\x1b[6~", "Active:2024-03-03", "Value:none")
    day_cursor(s, 3, 3)
    s.step(b"\x1b[H", "Active:2024-02-26")
    s.step(b"\x1b[F", "Active:2024-03-03")
    s.step(b"\x1b[5~\x1b[5~", "Active:2024-01-15", "Previous (off)")
    s.step(b"\x1b[D\x1b[A\x1b[5~", "Active:2024-01-15")
    s.step(b"\x1b[1;5C", "Active:2024-01-15")  # Ctrl+Right
    s.step(b"\r", "Host:trigger Changes:1", "Value:2024-01-15", absent=("Active:",))
    s.step(b" ", "Active:2024-01-15", "[15]")
    s.step(b"\x1b[C\x1b", "Host:trigger Changes:1", "Value:2024-01-15", absent=("Active:",))
    s.step(b"\r", "Active:2024-01-15")  # selected date restored
    s.step(b" ", "Host:trigger Changes:1", absent=("Active:",))  # same value dismisses
    finish(s)


def tab_clear_disable(s):
    s.expect("Host:before Changes:0")
    s.step(b"\td\r \x1b[Bo", "Host:trigger Changes:0", "Disabled:true", absent=("Active:",))
    s.step(b"d\r", "Active:2024-01-31", "Disabled:false")
    s.step(b"\x1b[Z", "Host:before Changes:0", absent=("Active:",))
    s.step(b"\to\t", "Host:next Changes:0")
    s.step(b"\r", "Host:next Changes:0", "Active:2024-02-29")
    s.step(b"\x1b[Z\x1b[6~\t", "Host:clear Changes:0", "Active:2024-03-03")
    s.step(b"\t", "Host:after Changes:0", absent=("Active:",))
    s.step(b"o\r", "Host:after Changes:1", "Value:2024-03-03", absent=("Active:",))
    s.step(b"o\t ", "Host:after Changes:2", "Value:none", absent=("Active:",))
    s.step(b"o\t\r", "Host:after Changes:2", absent=("Active:",))  # clear empty
    s.step(b"od", "Host:after Changes:2", "Disabled:true", absent=("Active:",))
    s.step(b"d", "Disabled:false", absent=("Active:",))
    finish(s)


def outside_reentry_resize(s):
    s.expect("Host:before Changes:0")
    s.step(b"ro\r", "Host:day Changes:1", "Active:2024-01-31")  # deferred callback reopen
    s.step(b"o\x1b", "Host:before Changes:1", absent=("Active:",))  # exactly one life
    s.step(b"ro", "Reopen:false", "Active:2024-01-31")
    s.step(b"\x1b[O", "Host:none Changes:1", absent=("Active:",))
    s.step(b"\x1b[I\r \x1b[B", "Host:none Changes:1", absent=("Active:",))
    s.step(b"o\x1b", "Host:none Changes:1", absent=("Active:",))
    s.step(b"o\x1b[C", "Active:2024-02-01")
    s.resize(43, 16, "Active:2024-02-01", "Host:day Changes:1")
    day_cursor(s, 2, 1)
    idle(s)
    s.resize(60, 20, "Active:2024-02-01")
    day_cursor(s, 2, 1)
    s.resize(42, 16, "Need 43x16", "Host:none Changes:1", absent=("Active:",))
    s.step(b"o\r", "Host:none Changes:1", absent=("Active:",))
    s.resize(43, 15, "Need 43x16", absent=("Active:",))
    s.resize(1, 1, absent=("Active:", "Pick date"))
    s.resize(80, 24, "Value:2024-01-31", "Host:none Changes:1", absent=("Active:",))
    s.step(b"o", "Active:2024-01-31")
    s.step(b"\x1b", "Host:none Changes:1", absent=("Active:",))
    idle(s)
    finish(s)
    s.start()  # Same PTY, fresh state and a functioning input route.
    s.expect("Host:before Changes:0", "Value:none")
    s.step(b"o\r", "Host:before Changes:1", absent=("Active:",))
    finish(s)


def error_cleanup(s):
    s.expect("Host:before Changes:0")
    finish(s, failure=True)
    s.start()
    s.expect("Host:before Changes:0", "Value:none")
    s.step(b"\t \r", "Host:trigger Changes:1", absent=("Active:",))
    finish(s)


def run(binary, args, scenario):
    s = Session(binary, *args)
    try:
        s.expect("Need 43x16")  # Shared helper starts at 80x12.
        s.resize(80, 24, "Host:before Changes:0")
        scenario(s)
        print(f"PASS: {scenario.__name__}", flush=True)
    finally:
        if len(sys.argv) > 2:
            artifacts = Path(sys.argv[2])
            artifacts.mkdir(parents=True, exist_ok=True)
            (artifacts / f"{scenario.__name__}.ansi").write_bytes(s.transcript)
            (artifacts / f"{scenario.__name__}.txt").write_text(s.text)
        s.close()


if __name__ == "__main__":
    binary = os.path.abspath(sys.argv[1])
    run(binary, [], navigation_selection)
    run(binary, [], tab_clear_disable)
    run(binary, [], outside_reentry_resize)
    run(binary, ["--fail-after-input"], error_cleanup)
    print("PASS: real PTY keys, bounded dates, selection/dismissal, resize, idle output and terminal restoration")
