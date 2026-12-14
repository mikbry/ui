"""Keyboard and retained output against the normal console-showcase binary."""

import os
import sys

from carousel_pty import run


def data_table(session):
    def step(keys, *expected):
        start = len(session.transcript)
        os.write(session.master, keys)
        session.expect(*expected)
        delta = session.transcript[start:]
        assert delta and b"\x1b[2J" not in delta and b"Data Table" not in delta, delta

    session.expect("Data Table", "ken99@example.com", "0 of 5 rows selected")
    step(b" ", "[~]", "> [x]", "1 of 5 rows selected")
    step(b"\x1b[C", "silas22@example.com", "[-]", "Failed")
    step(b"a", "> [x]", "2 of 5 rows selected")
    # Only one enabled row on this page. Neither Down nor Next moves it.
    os.write(session.master, b"\x1b[B\x1b[C")
    assert not session.read(timeout=0.2), session.text
    step(b"s", "Email ascending", "abe45@example.com", "2 of 5 rows selected")
    step(b"/KEN", "Filter: KEN|", "1 of 1 rows selected")
    step(b"z", "No results.", "0 of 0 rows selected")
    step(b"\x15\r", "2 of 5 rows selected", "Up/Down Move")
    step(b"s", "Email descending", "silas22@example.com")
    session.resize(64, 12, "Data Table", "2 of 5 rows selected")
    assert b"unrecognized class" not in session.transcript
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--data-table",), data_table)
