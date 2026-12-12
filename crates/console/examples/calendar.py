"""Real PTY/crossterm acceptance, standard library only. Run after building
mikui-console's `calendar` example. Saves raw terminal bytes and a JSON report.
No mouse, screen-reader, external terminal emulator or OS keyboard claim.
"""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import termios
import time

root = Path(__file__).resolve().parents[3]
binary = Path(os.environ.get("CALENDAR_CONSOLE_BIN", root / "target/calendar-583/debug/examples/calendar"))
out = root / "target/calendar-console-acceptance"
out.mkdir(parents=True, exist_ok=True)
master, slave = pty.openpty()
before = termios.tcgetattr(slave)


def resize(width, height):
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))


resize(80, 24)
env = dict(os.environ, TERM="xterm-256color")
child = subprocess.Popen([str(binary)], stdin=slave, stdout=slave, stderr=slave, env=env, start_new_session=True)
transcript = bytearray()
steps = []


def expect(fragment, label, timeout=5):
    start = len(transcript)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        ready, _, _ = select.select([master], [], [], .05)
        if ready:
            transcript.extend(os.read(master, 65536))
            if fragment in transcript[start:]:
                steps.append(label)
                return
        if child.poll() is not None:
            break
    raise AssertionError(f"{label}: missing {fragment!r}; tail={transcript[-1000:]!r}")


try:
    expect(b"2024-01", "initial January")
    os.write(master, b"\x1b[C")
    expect(b"2024-02", "day crossing to February")
    os.write(master, b"\x1b[B")
    expect(b"\x1b[5;20H", "week movement cursor on February 8")
    os.write(master, b"\r")
    expect(b"[08]", "native Enter selects February 8")
    os.write(master, b"\x1b[6~")
    expect(b"2024-03", "PageDown clamps to range-end month")
    os.write(master, b"\r")
    expect(b"[03]", "range-end day selected")
    os.write(master, b"\x1b[C")
    expect(b"[03]", "right boundary stays selected")
    resize(20, 8)
    child.send_signal(signal.SIGWINCH)
    expect(b"Calendar needs 42 x 12", "small resize suppresses calendar")
    resize(80, 24)
    child.send_signal(signal.SIGWINCH)
    expect(b"2024-03", "restored size")
    os.write(master, b"\t\t")
    expect(b"\x1b[4;38H", "Tab restores day cursor at March 3")
    os.write(master, b"q")
    child.wait(timeout=5)
    assert child.returncode == 0
    assert termios.tcgetattr(slave) == before, "terminal attributes restored"
    # Drain teardown bytes after process exit.
    while select.select([master], [], [], .05)[0]:
        transcript.extend(os.read(master, 65536))
    assert b"\x1b[?1049h" in transcript and b"\x1b[?1049l" in transcript
    assert b"\x1b[?25h" in transcript
    steps.append("raw mode, cursor and alternate screen restored")
    (out / "terminal.bin").write_bytes(transcript)
    (out / "report.json").write_text(json.dumps({"checks": "PASS", "surface": "real PTY and crossterm", "steps": steps}, indent=2))
    print("PASS: real PTY/crossterm input, day/week/month, selection, resize, focus and terminal restoration")
finally:
    if child.poll() is None:
        child.terminate()
        child.wait(timeout=5)
    os.close(master)
    os.close(slave)
