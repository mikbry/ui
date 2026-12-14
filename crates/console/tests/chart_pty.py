"""Selection, signed values, paging and resize with the real terminal renderer."""

import os
import sys

from carousel_pty import run


def exercise(session):
    session.expect("> Desktop January 186", "> Mobile January 80")
    os.write(session.master, b"\x1b[C")
    session.expect("> Desktop February 305", "> Mobile February 200")
    os.write(session.master, b"\x1b[B\x1b[C\x1b[C")
    session.expect("> Visitors March -207", "Desktop February 305")
    assert "▅█▆▂▅▆".encode() in session.transcript or "[▅]█▆▂▅▆".encode() in session.transcript
    assert b"unrecognized class" not in session.transcript


def grouped_chart(session):
    session.expect("GitHub")
    session.resize(40, 26, "Data display", "[ Data Table ]")
    os.write(session.master, b"\x1b[6~")
    exercise(session)
    session.resize(40, 12, "> Visitors March -207")
    os.write(session.master, b"\x1b[C")
    session.expect("> Visitors April 173")
    session.finish(focus_reporting=False)


def direct_chart(session):
    exercise(session)
    session.resize(40, 22, "> Visitors March -207", "Line Chart", "Area Chart")
    os.write(session.master, b"\x1b[F")
    session.expect("> Visitors June 214")
    os.write(session.master, b"\x1b[H")
    session.expect("> Visitors January 186")
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--chart",), direct_chart)
    run(sys.argv[1], (), grouped_chart)
