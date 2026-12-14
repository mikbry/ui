"""Real PTY acceptance; run explicitly with the built carousel example path.

No simulated input adapter or canned transcript. Allocation errors fail the run.
Only Python's standard library is needed. Tests inspect the terminal screen and
termios restoration on both success and the deliberate error-exit control.
"""

import fcntl
import os
from pathlib import Path
import re
import select
import signal
import struct
import subprocess
import sys
import termios
import time


class Session:
    def __init__(self, binary, *args):
        self.binary = binary
        self.master, self.slave = os.openpty()
        self.original = termios.tcgetattr(self.slave)
        self.columns, self.rows = 80, 12
        self.screen = [list(" " * self.columns) for _ in range(self.rows)]
        self.x = self.y = 0
        self.pending = b""
        self.transcript = bytearray()
        self.clears = 0
        self.set_size()
        self.start(*args)

    def start(self, *args):
        self.start_offset = len(self.transcript)
        self.process = subprocess.Popen(
            [self.binary, *args],
            stdin=self.slave,
            stdout=self.slave,
            stderr=self.slave,
            start_new_session=True,
            # Darwin revokes the slave when its controlling session leader
            # exits, so keep its termios available to verify and reopen.
            preexec_fn=None if sys.platform == "darwin" else self.attach_tty,
            env={**os.environ, "TERM": "xterm-256color"},
        )

    @staticmethod
    def attach_tty():
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)

    def set_size(self):
        fcntl.ioctl(
            self.slave, termios.TIOCSWINSZ,
            struct.pack("HHHH", self.rows, self.columns, 0, 0),
        )

    def read(self, timeout=0.05):
        if not select.select([self.master], [], [], timeout)[0]:
            return False
        data = os.read(self.master, 65536)
        if not data:
            return False
        self.transcript.extend(data)
        self.pending += data
        while self.pending:
            if self.pending.startswith(b"\x1b"):
                match = re.match(rb"\x1b\[([0-9;?]*)([A-Za-z])", self.pending)
                if not match:
                    # The example emits CSI sequences only; retain partial CSI.
                    assert re.match(rb"\x1b(?:\[[0-9;?]*)?$", self.pending), self.pending
                    break
                params, command = match.groups()
                self.pending = self.pending[match.end():]
                if command == b"H":
                    values = params.split(b";")
                    self.y = int(values[0] or b"1") - 1
                    self.x = int(values[1] or b"1") - 1 if len(values) > 1 else 0
                elif command == b"K" and params == b"2" and 0 <= self.y < self.rows:
                    # Retained presenters clear only the damaged line.
                    self.screen[self.y] = list(" " * self.columns)
                elif command == b"J" and params in (b"2", b"3"):
                    self.screen = [list(" " * self.columns) for _ in range(self.rows)]
                    self.clears += 1
                continue
            byte = self.pending[0]
            self.pending = self.pending[1:]
            if byte == 13:
                self.x = 0
            elif byte == 10:
                self.y += 1
            elif 32 <= byte < 127:
                if 0 <= self.y < self.rows and 0 <= self.x < self.columns:
                    self.screen[self.y][self.x] = chr(byte)
                self.x += 1
        return True

    @property
    def text(self):
        return "\n".join("".join(row).rstrip() for row in self.screen)

    def expect(self, *contains, absent=(), after=-1):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            activity = self.read()
            if (not activity and self.clears > after
                    and all(value in self.text for value in contains)
                    and all(value not in self.text for value in absent)):
                return
            if self.process.poll() is not None:
                break
        raise AssertionError(f"Expected {contains}, absent {absent}; screen:\n{self.text}")

    def step(self, data, *contains, absent=()):
        before = self.clears
        os.write(self.master, data)
        self.expect(*contains, absent=absent, after=before)

    def resize(self, columns, rows, *contains, absent=()):
        before = self.clears
        self.columns, self.rows = columns, rows
        self.screen = [list(" " * columns) for _ in range(rows)]
        self.set_size()
        if sys.platform == "darwin":
            # Without a controlling session the kernel does not notify the child.
            self.process.send_signal(signal.SIGWINCH)
        self.expect(*contains, absent=absent, after=before)

    def finish(self, failure=False, *, focus_reporting=True):
        os.write(self.master, b"q")
        deadline = time.monotonic() + 5
        while self.process.poll() is None and time.monotonic() < deadline:
            self.read()
        status = self.process.wait(timeout=1)
        while self.read(timeout=0.01):
            pass
        assert (status != 0) == failure, (status, self.text)
        assert termios.tcgetattr(self.slave) == self.original, "termios was not restored"
        run_output = self.transcript[self.start_offset:]
        assert b"\x1b[?25h" in run_output, "cursor was not restored"
        if focus_reporting:
            assert b"\x1b[?1004l" in run_output, "focus reporting was not restored"
        else:
            assert (b"\x1b[?1004h" not in run_output
                    and b"\x1b[?1004l" not in run_output), "focus reporting was changed"
        if failure:
            assert b"Carousel PTY failure control" in run_output

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()
        os.close(self.master)
        os.close(self.slave)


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


def horizontal(s):
    s.expect("Slide 1 of 3", "Item 1", "Host:before", "Actions:0")
    assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
    s.step(b"\t", "> Slide 1 of 3")
    s.step(b"\r ", "> Slide 1 of 3", "Actions:0")  # navigation is not an action
    s.step(b"\x1b[B", "> Slide 1 of 3")  # other axis stays host-owned
    s.step(b"\x1b[1;5C", "> Slide 1 of 3")  # modified navigation stays host-owned
    s.step(b"\x1b[D", "> Slide 1 of 3")  # clamp and retain focus
    s.step(b"\x1b[C", "> Slide 2 of 3", "Item 2", absent=("Item 1",))
    s.step(b"\x1b[F", "> Slide 3 of 3", "Next (disabled)")
    s.step(b"\t\t", "> Next (disabled)")
    s.step(b"\r ", "> Next (disabled)", "Actions:0")
    s.step(b"\t", "> Use item 3")
    s.step(b"\x1b[D", "> Use item 3", "Slide 3 of 3")  # descendant isolation
    s.step(b"\r", "> Use item 3", "Actions:1")
    s.step(b"\t", "Host:after", absent=("> Use",))
    s.step(b"\x1b[Z", "> Use item 3")
    s.step(b"e", "> No slides", absent=("Item 3", "Use item 3"))
    s.step(b"\r", "> No slides", "Actions:1")
    s.step(b"e", "> Slide 1 of 3", "Item 1")
    s.step(b"d", "> Slide 1 of 3", "Previous (disabled)", "Next (disabled)")
    s.step(b"\x1b[F", "> Slide 1 of 3")
    s.step(b"\t\t\r", "> Next (disabled)", "Slide 1 of 3")
    s.step(b"d", "> Next", "Slide 1 of 3")
    s.step(b"\r", "> Next", "Slide 2 of 3")
    s.step(b"\t", "> Use item 2")
    s.step(b"s", "> Slide 3 of 3", absent=("Item 2",))  # host selection recovery
    s.step(b"h", "Host:before", absent=("Slide 3", "Use item 3"))
    s.step(b"\r", "Actions:1", absent=("Slide 3",))
    s.step(b"h", "Slide 3 of 3", absent=("> Slide",))
    s.step(b"\t", "> Slide 3 of 3")
    s.resize(20, 5, "Host:before", absent=("Slide", "Use item"))
    s.step(b"\r", "Host:before", absent=("Slide",))
    s.resize(80, 12, "Slide 3 of 3", "Actions:1", absent=("> Slide",))
    s.step(b"\t", "> Slide 3 of 3")
    s.step(b"\x1b[O", "Host:before", absent=("> Slide",))  # terminal focus lost
    s.step(b"\x1b[I", "Host:before", absent=("> Slide",))  # gain cannot steal focus
    s.step(b"\r", "Actions:1", absent=("> Slide",))
    s.step(b"\t", "> Slide 3 of 3")
    s.step(b"\x1b[H", "> Slide 1 of 3")
    s.finish()


def vertical(s):
    s.expect("Up/Down", "Slide 1 of 3")
    s.step(b"\t\x1b[A", "> Slide 3 of 3")
    s.step(b"\x1b[B", "> Slide 1 of 3")
    s.step(b"\x1b[C", "> Slide 1 of 3")
    s.step(b"\t\r", "> Previous", "Slide 3 of 3")
    s.step(b"\t ", "> Next", "Slide 1 of 3")
    s.step(b"\x1b[Z\x1b[Z\x1b[Z", "Host:before", absent=("> Slide",))
    s.finish()


def failure_control(s):
    s.expect("Slide 1 of 3")
    s.finish(failure=True)
    # Reuse the same PTY after the error, not merely a newly allocated terminal.
    s.start()
    s.expect("Slide 1 of 3", "Actions:0")
    s.finish()


def fresh_session(s):
    s.expect("Slide 1 of 3")
    s.finish()


if __name__ == "__main__":
    binary = os.path.abspath(sys.argv[1])
    run(binary, [], horizontal)
    run(binary, ["--vertical", "--loop"], vertical)
    run(binary, ["--fail-after-input"], failure_control)
    # A fresh normal session after error exit verifies safe terminal reentry.
    run(binary, [], fresh_session)
    print("PASS: horizontal clamp, vertical wrap, focus, descendants, host updates, resize, reentry, error-exit negative control and terminal restoration")
