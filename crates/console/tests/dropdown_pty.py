"""Real PTY checks for the isolated dropdown example (Python stdlib only).

Usage: python3 crates/console/tests/dropdown_pty.py BINARY [ARTIFACT_DIRECTORY]
Reuses the Console Carousel's terminal screen decoder, never its input adapter.
"""
import os
from pathlib import Path
import sys
import termios
import time

from carousel_pty import Session


def idle(s):
    # This recipe has no worker/timer source: silence and unchanged selection/
    # action count are the appropriate no-input negative, not a wake-up claim.
    while s.read(timeout=0.01):
        pass
    before = bytes(s.transcript), s.text, s.clears
    deadline = time.monotonic() + 0.4
    while time.monotonic() < deadline:
        assert not s.read(timeout=0.05), "idle recipe emitted output"
        assert s.process.poll() is None, "idle recipe exited"
    assert before == (bytes(s.transcript), s.text, s.clears)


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
        assert b"Dropdown PTY failure control" in output


def selection(s):
    s.expect("Host:before Actions:0 Last:None", "Trigger disabled:false")
    assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
    idle(s)
    s.step(b"\r", "Host:before Actions:0", absent=("Duplicate",))
    s.step(b"\t\r", "> Duplicate", "Delete (disabled)", "Host:menu Actions:0")
    idle(s)
    s.step(b"dqo", "> Duplicate", "Trigger disabled:false")  # overlay owns host shortcuts
    s.step(b"\x1b[B", "> Reopen", absent=("> Delete",))
    s.step(b"\x1b[B", "> View >")
    s.step(b"\x1b[B", "> Duplicate")  # wrap, skip disabled
    s.step(b"\x1b[A", "> View >")
    s.step(b"\x1b[A", "> Reopen")
    s.step(b"\x1b[A", "> Duplicate")
    s.step(b"\x1b[1;5B", "> Duplicate")  # Ctrl+Down cannot move the highlight
    s.step(b"\r", "Host:trigger Actions:1 Last:Some(Root(0))", absent=("Duplicate", "Reopen"))
    s.step(b" \x1b", "Host:trigger Actions:1", absent=("Duplicate",))
    s.step(b"\t", "Host:after Actions:1")
    s.step(b"o", "> Duplicate")  # host open from a different host control
    s.step(b" ", "Host:after Actions:2 Last:Some(Root(0))", absent=("Duplicate",))
    finish(s)


def dismissal_and_disabled(s):
    s.expect("Host:before Actions:0")
    s.step(b"\td\r ", "Host:trigger Actions:0", "Trigger disabled:true", absent=("Duplicate",))
    s.step(b"o", "> Duplicate")  # disabled trigger does not prohibit explicit host opening
    s.step(b"\x1b", "Host:trigger Actions:0", absent=("Duplicate",))
    s.step(b"o\t", "Host:after Actions:0", absent=("Duplicate",))
    s.step(b"o\x1b[Z", "Host:trigger Actions:0", absent=("Duplicate",))
    s.step(b"d\r", "> Duplicate", "Trigger disabled:false")
    s.step(b"\x1b[O", "Host:none Actions:0", absent=("Duplicate",))
    s.step(b"\x1b[I\r", "Host:none Actions:0", absent=("Duplicate",))
    s.step(b"o\x1b", "Host:none Actions:0", absent=("Duplicate",))
    finish(s)


def reentry_resize(s):
    s.expect("Host:before Actions:0")
    s.step(b"o\x1b[B\r", "> Reopen", "Host:menu Actions:1 Last:Some(Root(2))")
    # A host callback reopened after cleanup; one Escape closes the new life.
    s.step(b"\x1b", "Host:before Actions:1", absent=("Reopen",))
    s.step(b"o", "> Reopen")
    s.resize(28, 9, "> Reopen", "Delete (disabled)")
    s.resize(60, 16, "> Reopen", "Host:menu Actions:1")
    s.resize(27, 8, "Host:before Actions:1", "Need 28x9", absent=("Reopen",))
    s.step(b"o\r", "Host:before Actions:1", absent=("Reopen",))
    s.resize(1, 1, absent=("Reopen", "Duplicate"))
    s.resize(80, 12, "Host:before Actions:1", absent=("Reopen",))
    s.step(b"o\x1b[A ", "Host:before Actions:2 Last:Some(Root(0))", absent=("Duplicate",))
    finish(s)
    # Reuse the same PTY and require fresh state and a functioning input route.
    s.start()
    s.expect("Host:before Actions:0")
    s.step(b"o\r", "Host:before Actions:1", absent=("Duplicate",))
    finish(s)


def error_cleanup(s):
    s.expect("Host:before Actions:0")
    finish(s, failure=True)
    s.start()
    s.expect("Host:before Actions:0")
    s.step(b"\t \r", "Host:trigger Actions:1", absent=("Duplicate",))
    finish(s)


def nested_navigation(s):
    s.expect("Host:before Actions:0")
    s.step(b"\t\r\x1b[A", "> View >", absent=("Details",))
    s.step(b"\x1b[C", "> View >", "> Details", "Preview (disabled)", "Actions:0")
    idle(s)
    s.step(b"\x1b[B", "> Compact", absent=("> Preview",))
    s.step(b"\x1b[B", "> Details")
    s.step(b"\x1b[A", "> Compact")
    s.resize(42, 9, "> View >", "> Compact", "Preview (disabled)")
    s.resize(28, 9, "View", "> Compact", "Preview (disabled)", absent=("Duplicate", "View >"))
    s.step(b"\x1b[D", "> View >", "Actions:0", absent=("Details", "Compact"))
    s.step(b"\x1b[C\x1b[B", "> Compact", absent=("Duplicate",))
    s.resize(60, 16, "> View >", "> Compact")
    s.step(b"\x1b[D", "> View >", "Actions:0", absent=("Details", "Compact"))
    s.step(b"\r", "> Details", "Actions:0")
    s.step(b"\x1b", "> View >", "Actions:0", absent=("Details", "Compact"))
    s.step(b"\x1b", "Host:trigger Actions:0", absent=("View >", "Details"))

    s.step(b"\r \x1b[B", "> Compact", "Actions:0")
    s.step(b" ", "Host:trigger Actions:1 Last:Some(View(2))", absent=("View >", "Compact"))
    s.step(b"\r\x1b[C", "> Details", "Actions:1")
    s.step(b"\t", "Host:after Actions:1", absent=("View >", "Details"))
    s.step(b"o\x1b[C", "> Details", "Actions:1")
    s.step(b"\x1b[O", "Host:none Actions:1", absent=("View >", "Details"))
    s.step(b"\x1b[Io\x1b[C", "> Details")
    s.resize(27, 9, "Host:none Actions:1", "Need 28x9", absent=("View >", "Details"))
    s.resize(80, 12, "Host:none Actions:1", absent=("View >", "Details"))
    s.step(b"o\x1b[C\r", "Host:none Actions:2 Last:Some(View(0))", absent=("View >", "Details"))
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
    run(binary, [], selection)
    run(binary, [], dismissal_and_disabled)
    run(binary, [], reentry_resize)
    run(binary, [], nested_navigation)
    run(binary, ["--fail-after-input"], error_cleanup)
    print("PASS: real PTY input, idle/no-input negative, resize, reentry and terminal restoration")
