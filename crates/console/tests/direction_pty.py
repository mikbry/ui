"""Run with the console-showcase binary and an optional output directory."""

import os
import sys

from carousel_pty import run
from menubar_pty import step


def check_rows(session):
    for label, margin in [("[ Edit order ]", 4), ("[ Confirm ]", 4), ("INV-2048", 2)]:
        rows = [line for line in session.text.splitlines() if label in line]
        assert len(rows) == 2, session.text
        assert rows[0].index(label) == margin, rows
        # The invoice stays inside an explicit LTR override.
        expected = 2 if label == "INV-2048" else session.columns - margin - len(label)
        assert rows[1].index(label) == expected, rows
    assert "RTL · طلب 2048".encode() in session.transcript


def grouped_direction(session):
    session.expect("GitHub")
    # Keep both order previews on one page after the Profile card.
    session.resize(40, 49, "Field", "Data Table")
    step(session, b"\x1b[6~", "Spinner")
    step(session, b"\x1b[6~", "Project framework")
    step(session, b"\x1b[6~", "Direction", "INV-2048", "[ Confirm ]")
    check_rows(session)
    # The page starts at Input Group's Send. Arrow navigation visits
    # both disabled archive controls before the first LTR action.
    down = b"\x1b[B"
    step(session, b"\r" + down * 3, "[ Send ]", "[archive]", "[ Edit order ]")
    assert session.transcript.count(b"Input Group: Send") == 1
    check_actions(session)
    assert session.transcript.count(b"Input Group:") == 1
    # Passing the Combobox page enables terminal focus reports.
    session.finish()


def direct_direction(session):
    session.expect("Direction")
    for width in (48, 24):
        session.resize(width, 30, "INV-2048", "[ Confirm ]")
        check_rows(session)
    check_actions(session)
    session.finish(focus_reporting=False)


def check_actions(session):
    for keys, label in [(b"\x1b[B\x1b[B\r", "Edit order"), (b"\x1b[B ", "Confirm"),
                        (b"\x1b[A\r", "Edit order")]:
        start = len(session.transcript)
        os.write(session.master, keys)
        session.expect("INV-2048", "[ Confirm ]")
        delta = session.transcript[start:]
        assert delta.count(b"Order 2048 / ") == 1, delta
        assert f"Order 2048 / rtl / {label}".encode() in delta, delta


if __name__ == "__main__":
    run(sys.argv[1], (), grouped_direction)
    run(sys.argv[1], ("--direction",), direct_direction)
