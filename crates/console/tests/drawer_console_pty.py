"""Trusted PTY/crossterm acceptance for drawer_console (stdlib only).

Usage: python3 crates/console/tests/drawer_console_pty.py BINARY EVIDENCE_DIR
Real PTY allocation failures fail; no fabricated transcript or event adapter.
The existing Console session decodes the actual terminal output.
"""
import hashlib
import json
import os
from pathlib import Path
import sys
import termios
import time

from carousel_pty import Session


def idle(s):
    before = len(s.transcript)
    deadline = time.monotonic() + 0.25
    while time.monotonic() < deadline:
        assert not s.read(0.03), "unexpected idle repaint"
        assert s.process.poll() is None
    assert len(s.transcript) == before


def finish(s, failure=False):
    os.write(s.master, b"q")
    deadline = time.monotonic() + 5
    while s.process.poll() is None and time.monotonic() < deadline:
        s.read()
    status = s.process.wait(timeout=1)
    while s.read(0.01):
        pass
    assert (status != 0) == failure, (status, s.text)
    assert termios.tcgetattr(s.slave) == s.original, "termios not restored"
    output = s.transcript[s.start_offset:]
    for sequence in [b"\x1b[?25h", b"\x1b[?1004l", b"\x1b[?1049l"]:
        assert sequence in output, ("missing cleanup", sequence)
    if failure:
        assert b"Drawer Console PTY failure control" in output


def keyboard(s):
    s.expect("Host:open1 Saves:0 Confirms:0 Closes:0")
    assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
    idle(s)
    s.step(b"\r", "> Close", "Drawer / settings")
    assert (s.x, s.y) == (0, 5), (s.x, s.y)
    idle(s)
    s.step(b"\t ", "> Save (keep open)", "Saves:1 Confirms:0 Closes:0")
    s.step(b"\x1bx", "> Save (keep open)", "Saves:1")  # modified content stays owned
    s.step(b"qod", "> Save (keep open)", "Disabled:false")  # no background shortcuts
    s.step(b"\x1b[Z ", "Host:open1", "Closes:1", absent=("Drawer /",))
    s.step(b"\r\x1b[Z", "> Cancel")
    s.step(b"\r", "Host:open1", "Confirms:0 Closes:2", absent=("Drawer /",))
    s.step(b"\t ", "> Close")  # actual second opener
    s.step(b"\x1b", "Host:open2", "Closes:3", absent=("Drawer /",))
    finish(s)


def disabled_empty_programmatic(s):
    s.expect("Host:open1")
    s.step(b"d\r", "Host:none", "Disabled:true", absent=("Drawer /",))
    s.step(b"\t\t\r", "> Close")  # disabled first opener skipped
    s.step(b"\x1b", "Host:open2", "Closes:1")
    s.step(b"eo", "Empty panel; Escape closes", "Empty:true")
    assert (s.x, s.y) == (0, 4)
    s.step(b"\t\x1b[Z\r ", "Empty panel; Escape closes", "Saves:0 Confirms:0 Closes:1")
    s.step(b"\x1b", "Host:none", "Closes:2", absent=("Drawer /",))
    s.step(b"e\t\tp", "> Close", "Empty:false")  # captured open2 focus
    s.step(b"\x1b", "Host:open2", "Closes:3")
    finish(s)


def reentry_resize_blur(s):
    s.expect("Host:open1")
    s.step(b"r\r\t\t\r", "> Close", "Confirms:1 Closes:1", "Reenter:true")
    s.step(b"\t", "> Save (keep open)")
    s.resize(96, 16, "> Save (keep open)", "Confirms:1")
    assert (s.x, s.y) == (0, 10)
    s.step(b"\x1b[O", "Drawer / settings", absent=("> Save", "> Close"))
    s.step(b"\r", "Confirms:1 Closes:1", absent=("> Save",))
    s.step(b"\x1b[I", "> Save (keep open)")
    s.resize(28, 9, "Need 64x12", absent=("Drawer /", "Save (keep open)"))
    s.resize(80, 12, "Host:none", "Confirms:1 Closes:2", absent=("Drawer /",))
    s.step(b"\r", "Host:none", absent=("Drawer /",))
    s.step(b"o", "> Close")
    s.step(b"\x1b", "Host:none", "Closes:3")
    finish(s)
    # A fresh owner on the same terminal cannot inherit cursor, stack or actions.
    s.start()
    s.expect("Host:open1 Saves:0 Confirms:0 Closes:0", "Reenter:false")
    finish(s)


def edges(s):
    s.expect("Host:open1")
    s.step(b"\r", "> Close", "Drawer / settings")
    expected = (46, 1) if "--right" in s.process.args else (0, 1)
    assert (s.x, s.y) == expected, ((s.x, s.y), expected)
    s.step(b"\x1b", "Host:open1", "Closes:1", absent=("Drawer /",))
    finish(s)


def error_cleanup(s):
    s.expect("Host:open1")
    s.step(b"\r", "> Close")
    finish(s, failure=True)  # I/O error while mounted, not just idle host exit
    s.start()
    s.expect("Host:open1 Saves:0 Confirms:0 Closes:0")
    s.step(b"\r", "> Close")
    s.step(b"\x1b", "Host:open1", "Closes:1")
    finish(s)


def main():
    binary = os.path.abspath(sys.argv[1])
    artifacts = Path(sys.argv[2])
    artifacts.mkdir(parents=True, exist_ok=True)
    hashes = {"binary": hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
              "harness": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}
    scenarios = [([], keyboard), ([], disabled_empty_programmatic),
                 ([], reentry_resize_blur), (["--left"], edges),
                 (["--right"], edges), (["--top"], edges),
                 (["--fail-after-open"], error_cleanup)]
    results = []
    for args, scenario in scenarios:
        name = scenario.__name__ + "".join(args)
        s = Session(binary, *args)
        try:
            scenario(s)
            results.append({"scenario": name, "status": "PASS"})
            print("PASS:", name, flush=True)
        finally:
            (artifacts / (name + ".ansi")).write_bytes(s.transcript)
            (artifacts / (name + ".txt")).write_text(s.text)
            s.close()
    assert hashes["binary"] == hashlib.sha256(Path(binary).read_bytes()).hexdigest()
    (artifacts / "report.json").write_text(json.dumps({"sha256": hashes, "results": results}, indent=2) + "\n")
    print("PASS: trusted PTY input, four edges, lifecycle, resize, reentry and terminal cleanup")


if __name__ == "__main__":
    main()
