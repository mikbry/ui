"""Real macOS/Linux PTY proof for the isolated Console Toast recipe.

Usage: python3 crates/console/tests/toast_pty.py BINARY [ARTIFACT_DIRECTORY]
Reuses Console's real terminal decoder/session and idle/cleanup checks.
"""
import os
from pathlib import Path
import sys
import termios
import time

from carousel_pty import Session
from dropdown_pty import idle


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
    assert b"\x1b[?25h" in output, "cursor was not restored"
    assert b"\x1b[?1004l" in output, "focus reporting was not restored"
    if failure:
        assert b"Toast PTY failure control" in output


def browse_and_lifecycle(s):
    s.expect("Host:before Actions:0 Expired:0", "Active:0 Unread:0", "Announcements:0")
    assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
    idle(s)  # empty: no deadline, blocking read
    s.step(b"\tnn", "Host:trigger", "Active:2 Unread:2", "Announcements:2")
    idle(s)  # persistent active rows: also no polling/redraw
    s.step(b"b", "Host:browse", "> Info Persistent [unread]")
    idle(s)
    s.step(b"nqt", "Active:2 Unread:2", "Host:browse")  # local owner blocks host shortcuts
    s.step(b"r", "> Info Persistent [read]", "Unread:1", "Announcements:2")
    s.step(b"m", "> Info Persistent [read,compact]", "Announcements:2")
    s.step(b"\x1b[1;5B", "> Info Persistent [read,compact]")
    s.step(b"\x1b[Bx", "Active:1 Unread:0", "History:1", "Host:browse")
    # The terminal interprets ESC immediately followed by x as Alt-X.
    s.step(b"\x1b", "Host:trigger", "Active:1 Unread:0")
    os.write(s.master, b"x")  # X outside browse does nothing
    idle(s)
    s.step(b"b\r", "Host:trigger Actions:1", "Active:1 Unread:1", "Announcements:3", "Success Replacement")
    s.step(b"\r ", "Actions:1", "Active:1 Unread:1")  # old activation cannot address new life
    s.step(b"b\t", "Host:after Actions:1")
    s.step(b"b\x1b[Z", "Host:trigger Actions:1")
    s.step(b"bxh", "Host:trigger Actions:1", "Active:0 Unread:0", "History: Success Replacement", "Announcements:3")
    s.step(b"hc", "History:0", "Announcements:3", absent=("History: Success",))
    finish(s)


def expiry_without_input(s):
    s.expect("Host:before", "Active:0")
    # Actual host deadline, not a synthetic expiry key or test clock.
    s.step(b"\t\tt", "Host:after", "Active:1 Unread:1", "Announcements:1")
    s.expect("Host:after Actions:0 Expired:1", "Active:0 Unread:0", "History:1", absent=("Warning Timed [",))
    idle(s)  # after last expiry, deadline list is empty again
    s.step(b"tnb\x1b[Bm", "> Warning Timed [unread,compact]", "Host:browse")
    s.expect("Host:browse Actions:0 Expired:2", "> Info Persistent [unread]", "Active:1 Unread:1", "Announcements:3")
    s.step(b"x", "Host:after", "Active:0")
    # A replacement cancels the old deadline before creating its new life.
    s.step(b"tb ", "Host:after Actions:1", "Success Replacement", "Announcements:5")
    before = bytes(s.transcript)
    deadline = time.monotonic() + 2.4
    while time.monotonic() < deadline:
        assert not s.read(timeout=0.05), "cancelled old deadline caused output"
        assert s.process.poll() is None
    assert before == bytes(s.transcript)
    s.step(b"\x1b[O", "Host:none", "Active:1")
    s.step(b"\x1b[I", "Host:none", "Active:1")
    finish(s)


def stacking_resize_reentry(s):
    s.expect("Host:before")
    s.step(b"v", "Active:8 Unread:8 Hidden:5 History:1", "Announcements:9", "Burst 9", "Burst 8", "Burst 7", absent=("Burst 6",))
    rows = s.text.splitlines()
    assert next(i for i, row in enumerate(rows) if "Info Burst 9 [" in row) < next(i for i, row in enumerate(rows) if "Info Burst 8 [" in row)
    s.step(b"b\x1b[B", "> Info Burst 8")
    s.resize(28, 9, "Host:before", "Info Burst 9", absent=("Info Burst 8",))
    s.resize(1, 1, absent=("Burst",))
    s.resize(80, 12, "Host:before", "Active:8", "Announcements:9", absent=("> Info",))
    s.step(b"tb", "Host:browse", "> Warning Timed")
    s.resize(20, 7, "Host:before", "Need 28x9", absent=("> Warning",))
    # Expiry still runs while the row cannot paint or receive input.
    s.expect("Host:before", after=s.clears)  # expiry redraw; full status checked after resize
    s.resize(80, 12, "Host:before Actions:0 Expired:1", "Active:7", "Announcements:10", absent=("Warning Timed [", "> Info"))
    finish(s)
    s.start()
    s.expect("Host:before Actions:0 Expired:0", "Active:0", "Announcements:0")
    s.step(b"nbx", "Active:0", "Host:before")
    finish(s)


def error_cleanup(s):
    s.expect("Host:before", "Active:0")
    finish(s, failure=True)
    s.start()
    s.expect("Host:before Actions:0", "Announcements:0")
    s.step(b"tb\r", "Actions:1", "Success Replacement")
    finish(s)


def run(binary, args, scenario):
    session = Session(binary, *args)
    try:
        scenario(session)
        print(f"PASS: {scenario.__name__}", flush=True)
    finally:
        if len(sys.argv) > 2:
            artifacts = Path(sys.argv[2])
            artifacts.mkdir(parents=True, exist_ok=True)
            (artifacts / f"{scenario.__name__}.ansi").write_bytes(session.transcript)
            (artifacts / f"{scenario.__name__}.txt").write_text(session.text)
        session.close()


if __name__ == "__main__":
    binary = os.path.abspath(sys.argv[1])
    run(binary, [], browse_and_lifecycle)
    run(binary, [], expiry_without_input)
    run(binary, [], stacking_resize_reentry)
    run(binary, ["--fail-after-input"], error_cleanup)
    print("PASS: real PTY lifecycle, deadline wake/idle silence, stacking, resize, reentry and terminal restoration")
