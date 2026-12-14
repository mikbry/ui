"""Keyboard and retained output against the normal console-showcase binary."""

import os
import sys

from carousel_pty import run


def grouped_data_table(session):
    session.expect("GitHub")
    session.resize(100, 26, "[File]", "Data display", "[ Data Table ]")
    os.write(session.master, b"\x1b[B")
    session.expect("[> File]")
    # Tab leaves the Menubar for the next showcase control.
    os.write(session.master, b"\t\r")
    exercise(session)
    assert b"unrecognized class" not in session.transcript

    session.resize(100, 26, "Data Table", "2 of 5 rows selected")
    os.write(session.master, b"\x1b")
    session.expect("Data display", "[ Data Table ]", absent=("Filter:",))
    # Returning keeps the launcher selected and opens a fresh preview.
    os.write(session.master, b"\r")
    session.expect("ken99@example.com", "0 of 5 rows selected")
    os.write(session.master, b"q")
    session.expect("Data display", "[ Data Table ]", absent=("Filter:",))
    session.finish(focus_reporting=False)


def data_table(session):
    exercise(session)
    assert b"unrecognized class" not in session.transcript
    session.finish(focus_reporting=False)


def exercise(session):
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


if __name__ == "__main__":
    run(sys.argv[1], (), grouped_data_table)
    run(sys.argv[1], ("--data-table",), data_table)
