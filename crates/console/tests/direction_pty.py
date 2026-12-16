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
    session.resize(40, 148, "Context Menu", "Spinner", "Data Table")

    def page_until(key, *wanted, absent=()):
        # The Profile card moves page breaks, so page by landmark.
        for _ in range(12):
            if all(text in session.text for text in wanted) and not any(
                    text in session.text for text in absent):
                return
            step(session, key)
        raise AssertionError((wanted, session.text))

    page_down, page_up, down = b"\x1b[6~", b"\x1b[5~", b"\x1b[B"
    page_until(page_down, "Project framework")
    page_until(page_down, "Direction", "INV-2048", "[ Confirm ]")
    check_rows(session)
    # One tall page holds Input Group and Direction. Its first focus stop is
    # the Button Group's Send; eleven Down keys reach the Input Group's Send.
    # Then pass both disabled archive controls to the first LTR action.
    page_until(page_up, "Plain text", "[ Send ]")
    step(session, down * 11 + b"\r" + down * 5, "[ Edit order ]")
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
