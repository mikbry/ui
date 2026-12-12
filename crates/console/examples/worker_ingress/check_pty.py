#!/usr/bin/env python3
"""Real PTY acceptance. Pass the built worker_ingress binary as the sole argument.

No keys, resize, or tick is sent to the child. stderr carries observations;
stdout alone feeds the terminal emulator and byte comparisons.
"""
import errno
import fcntl
import json
import os
import re
import select
import struct
import subprocess
import sys
import termios
import time


def screen(data):
    cells = [[' '] * 80 for _ in range(24)]
    row = col = 0
    tokens = re.compile(rb'\x1b\[([0-9;?]*)([A-Za-z])|([^\x1b]+)')
    for token in tokens.finditer(data):
        params, command, plain = token.groups()
        if plain is not None:
            for char in plain.decode('utf-8'):
                if char == '\r':
                    col = 0
                elif char == '\n':
                    row = min(row + 1, 23)
                elif 0 <= row < 24 and col < 80:
                    cells[row][col] = char
                    col += 1
        elif command in (b'H', b'f'):
            values = [int(value or 1) for value in params.split(b';')]
            row, col = values[0] - 1, (values[1] if len(values) > 1 else 1) - 1
        elif command == b'J' and params == b'2':
            cells = [[' '] * 80 for _ in range(24)]
        elif command == b'K':
            start = 0 if params == b'2' else col
            for index in range(start, 80):
                cells[row][index] = ' '
    return [''.join(line).rstrip() for line in cells]


def run(binary, no_wake):
    master, slave = os.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, 80, 0, 0))
    before = termios.tcgetattr(slave)
    child = subprocess.Popen([binary] + (['--no-wake'] if no_wake else []),
                             stdin=slave, stdout=slave, stderr=subprocess.PIPE,
                             start_new_session=True,
                             env=dict(os.environ, TERM='xterm-256color'))
    output = bytearray()
    diagnostics = bytearray()
    deadline = time.monotonic() + 10
    streams = {master, child.stderr.fileno()}
    try:
        while streams:
            assert time.monotonic() < deadline, 'child failed to stop/join'
            ready, _, _ = select.select(list(streams), [], [], 0.1)
            for fd in ready:
                try:
                    data = os.read(fd, 65536)
                except OSError as error:
                    if error.errno != errno.EIO:
                        raise
                    data = b''
                if not data:
                    streams.remove(fd)
                elif fd == master:
                    output.extend(data)
                else:
                    diagnostics.extend(data)
            # Parent keeps slave open to inspect restored termios after exit.
            if child.poll() is not None and not ready:
                break
        assert child.wait(timeout=1) == 0, diagnostics.decode()
        after = termios.tcgetattr(slave)
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        child.stderr.close()
        os.close(master)
        os.close(slave)
    records = [json.loads(line) for line in diagnostics.splitlines()]
    result = next(record for record in records if record['event'] == 'result')
    teardown = next(record for record in records if record['event'] == 'teardown')
    assert all(teardown[key] for key in ('worker_joined', 'input_joined', 'watchdog_joined'))
    assert teardown['closed'] and teardown['pending_cleared']
    assert teardown['publishers'] == 0
    assert before == after, 'terminal attributes were not restored'
    assert b'\x1b[?25l' in output and b'\x1b[?25h' in output, 'cursor not restored'
    # Restoration clears the screen after showing the cursor. Measure the
    # actual rendered screen immediately before that cleanup.
    rendered = bytes(output).rsplit(b'\x1b[?25h', 1)[0]
    end_marker = b'\x1b[4;1H\x1b[0m\x1b[2K\x1b[0m'
    initial_end = rendered.index(end_marker) + len(end_marker)
    initial = rendered[:initial_end]
    updates = rendered[initial_end:]
    frame = screen(rendered)
    assert screen(initial)[0] == 'Worker: 0/48'
    assert frame[2] == 'Unrelated sibling'
    assert result['keys'] == result['resizes'] == result['retries'] == 0
    assert not result['dirty']
    if no_wake:
        assert result['accepted'] == result['pending'] == 16
        assert result['acknowledged'] == result['applied'] == result['worker_wakes'] == 0
        assert result['draws'] == 1
        assert len(updates) == 0
        assert frame == screen(initial)
    else:
        assert result['accepted'] == result['acknowledged'] == result['applied'] == 48
        assert result['pending'] is None
        assert result['worker_wakes'] >= 3
        assert result['idle_wakes'] == 3
        assert result['draws'] >= 4
        assert frame[0] == 'Worker: 48/48'
        assert len(updates) > 0
    print(json.dumps(dict(result, initial_bytes=len(initial), update_bytes=len(updates),
                          frame=[frame[0], frame[2]], termios_restored=before == after,
                          cursor_restored=True, **{k: v for k, v in teardown.items() if k != 'event'})))


if __name__ == '__main__':
    if len(sys.argv) != 2:
        raise SystemExit('usage: pty.py /path/to/target/debug/examples/worker_ingress')
    run(os.path.abspath(sys.argv[1]), False)
    run(os.path.abspath(sys.argv[1]), True)
