"""Actual generic Dialog PTY acceptance (stdlib only).

Usage: python3 crates/console/tests/generic_dialog_pty.py BINARY [ARTIFACT_DIR]
Reuses only the existing terminal transport/screen decoder. Input is terminal
bytes, including CSI-u repeat/release metadata, parsed by real crossterm.
"""
import os
from pathlib import Path
import sys
import termios
import time

from carousel_pty import Session


def idle(s):
    while s.read(timeout=0.01):
        pass
    before = bytes(s.transcript), s.text, s.clears
    deadline = time.monotonic() + 0.4
    while time.monotonic() < deadline:
        assert not s.read(timeout=0.05), "idle Dialog emitted output"
        assert s.process.poll() is None
    assert before == (bytes(s.transcript), s.text, s.clears)


def finish(s, unmounts=0, failure=False, panic=False):
    os.write(s.master, b"q")
    deadline = time.monotonic() + 5
    while s.process.poll() is None and time.monotonic() < deadline:
        s.read()
    status = s.process.wait(timeout=1)
    while s.read(timeout=0.01):
        pass
    output = s.transcript[s.start_offset:]
    assert (status != 0) == (failure or panic), (status, s.text)
    assert termios.tcgetattr(s.slave) == s.original, "termios was not restored"
    assert b"\x1b[?25h" in output, "cursor was not restored"
    assert b"\x1b[?1004l" in output, "focus reporting was not restored"
    assert f"Shutdown Unmount:{unmounts} Owned:0".encode() in output
    if failure:
        assert b"Generic Dialog PTY failure control" in output
    if panic:
        assert b"Generic Dialog PTY panic control" in output


def reasons_and_focus(s):
    s.expect("Host:before Opens:0 Actions:0 Closed:0 Last:None")
    assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
    idle(s)
    s.step(b"\t\r", "Host:dialog Opens:1", "> Edit (keep open)")
    idle(s)
    s.step(b"\r ", "Actions:0 Closed:0", "Edits:2")  # content is not Confirm
    s.step(b"\t\r", "Host:trigger", "Actions:0 Closed:1 Last:Cancel", absent=("Generic settings",))
    s.step(b"\r\t\t ", "Host:trigger Opens:2 Actions:1 Closed:2 Last:Confirm")
    s.step(b"\r\t\t\t\r", "Host:trigger Opens:3 Actions:1 Closed:3 Last:CloseControl")
    s.step(b"\to", "Host:dialog Opens:4")  # actual programmatic opener is AFTER
    s.step(b"\x1b", "Host:after Opens:4 Actions:1 Closed:4 Last:Escape", absent=("Generic settings",))
    s.step(b"op", "Host:after Opens:5 Actions:1 Closed:5 Last:Programmatic")
    finish(s)


def topmost_nested_foreign_and_covered_unmount(s):
    s.expect("Host:before")
    s.step(b"o\t\t\t\t\t\r", "Nested Dialog", "> Child edit", "Closed:0")
    s.step(b"\r", "Edits:1", "Actions:0 Closed:0")
    s.step(b"\x1b", "> Nested Dialog", "Closed:1 Last:Escape", absent=("Child edit",))
    s.step(b"\t\r", "Host:foreign", "FOREIGN:")
    s.step(b"\r", "Foreign:1", "Actions:0 Closed:1", absent=("Generic settings",))
    # One Escape uncovers the parent; it must not also dismiss that parent.
    s.step(b"\x1b", "Host:dialog", "> Foreign overlay", "Closed:1")
    s.step(b"\x1b", "Host:before", "Closed:2 Last:Escape", absent=("Generic settings",))
    s.step(b"o\x1b[Z\r", "Host:foreign", "Opens:2")
    s.step(b"u", "Host:foreign", "Closed:3 Last:Unmount", "FOREIGN:")
    s.step(b"\x1b", "Host:none", "Closed:3 Last:Unmount", absent=("FOREIGN:", "Generic settings"))
    finish(s)


def live_openers_empty_and_blur(s):
    s.expect("Host:before")
    s.step(b"\td\r ", "Host:trigger Opens:0", "Disabled:true", absent=("Generic settings",))
    s.step(b"o\x1b", "Host:none Opens:1 Actions:0 Closed:1 Last:Escape")
    s.step(b"d\t\t\r", "Host:dialog Opens:2", "Disabled:false")
    s.step(b"d\x1b", "Host:none", "Closed:2 Last:Escape", "Disabled:true")
    s.step(b"d\t\t\r", "Host:dialog Opens:3")
    s.step(b"v\x1b", "Host:none", "Closed:3 Last:Escape", "Removed:true")
    s.step(b"voe", "> Panel (empty)", "Host:dialog Opens:4")
    s.step(b"\t\x1b[Z\r ", "> Panel (empty)", "Actions:0 Closed:3", "Edits:0")
    s.step(b"\x1b[O", "Active:false", "Closed:3", "> Panel (empty)")
    s.step(b"\x1b[I", "Active:true", "Closed:3", "> Panel (empty)")
    s.step(b"\x1b", "Host:none", "Closed:4 Last:Escape")
    finish(s)


def reentry_key_metadata_and_resize(s):
    s.expect("Host:before")
    s.step(b"o\t\t\t\t\r", "Opens:2 Actions:1 Closed:1 Last:Confirm", "Stale:1", "> Edit")
    # Real crossterm decoding of Repeat/Release; old activation tails cannot
    # act on the callback's freshly reopened life, including Space/Enter.
    s.step(b"\x1b[13;1:2u\x1b[13;1:3u\x1b[32;1:2u\x1b[32;1:3u",
           "Edits:0", "Actions:1 Closed:1", "> Edit")
    s.step(b"\x1b[27;1:2u\x1b[27;1:3u\x1b[27;5u", "Actions:1 Closed:1", "> Edit")
    s.step(b"x\x1b", "Closed:1", "> Edit")  # descendant consumed Escape
    s.step(b"\x1b", "Host:before Opens:2 Actions:1 Closed:2 Last:Escape")
    s.step(b"\x1b[27;1:2u\x1b[27;1:3u", "Host:before", "Closed:2")
    s.step(b"o\t\t", "> Confirm", "Opens:3")
    s.resize(100, 18, "> Confirm", "Closed:2")
    s.resize(64, 12, "> Confirm", "Closed:2")
    s.resize(63, 11, "Need 64x12", "Last:Programmatic", absent=("Generic settings",))
    s.step(b"o\r", "Opens:3", absent=("Generic settings",))
    s.resize(1, 1, absent=("Generic",))
    s.resize(80, 12, "Host:before", "Closed:3 Last:Programmatic", absent=("Generic settings",))
    s.step(b"o", "Host:dialog Opens:4", "> Edit")
    finish(s, unmounts=1)  # process-level shutdown with an active Dialog
    s.start()
    s.expect("Host:before Opens:0 Actions:0 Closed:0 Last:None")
    s.step(b"o\x1b", "Host:before", "Closed:1 Last:Escape")
    finish(s)


def nested_shutdown(s):
    s.expect("Host:before")
    s.step(b"o\t\t\t\t\t\r", "> Child edit")
    finish(s, unmounts=2)


def error_cleanup(s):
    s.expect("Host:before")
    s.step(b"o", "Host:dialog Opens:1", "> Edit")
    finish(s, unmounts=1, failure=True)
    s.start()
    s.expect("Host:before Opens:0")
    s.step(b"o\x1b", "Host:before", "Last:Escape")
    finish(s)


def panic_cleanup(s):
    s.expect("Host:before")
    s.step(b"o", "Host:dialog Opens:1", "> Edit")
    finish(s, unmounts=1, panic=True)


def run(binary, args, scenario):
    s = Session(binary, *args)
    try:
        scenario(s)
        print(f"PASS: {scenario.__name__}", flush=True)
    finally:
        if len(sys.argv) > 2:
            path = Path(sys.argv[2])
            path.mkdir(parents=True, exist_ok=True)
            (path / f"{scenario.__name__}.ansi").write_bytes(s.transcript)
            (path / f"{scenario.__name__}.txt").write_text(s.text)
        s.close()


if __name__ == "__main__":
    binary = os.path.abspath(sys.argv[1])
    for scenario in [reasons_and_focus, topmost_nested_foreign_and_covered_unmount,
                     live_openers_empty_and_blur, reentry_key_metadata_and_resize,
                     nested_shutdown]:
        run(binary, [], scenario)
    run(binary, ["--fail-after-input"], error_cleanup)
    run(binary, ["--panic-after-input"], panic_cleanup)
    print("PASS: generic Dialog actual PTY lifecycle and terminal restoration")
