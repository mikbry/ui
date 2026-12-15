"""Both Avatar routes in the actual Console showcase."""

import os
import sys

from carousel_pty import run


def exercise(session):
    session.expect("Avatar", "CN", "JD", "q/Esc Close", absent=("[image",))
    for width in (40, 3, 2, 1, 12):
        session.resize(width, 8)
        expected = ["Avatar", "CN", "JD", "q/Esc Close"]
        assert session.text.splitlines()[:4] == [
            row[:width - 1] for row in expected
        ], session.text
    os.write(session.master, b"\t\r")
    assert not session.read(timeout=0.2), session.text
    assert b"unrecognized class" not in session.transcript


def direct_avatar(session):
    exercise(session)
    session.finish(focus_reporting=False)


def grouped_avatar(session):
    session.expect("GitHub")
    session.resize(100, 30, "[File]", "Data display", "[ Avatar ]")
    down = b"\x1b[B"
    os.write(session.master, down)
    session.expect("[> File]")
    os.write(session.master, b"\t" + down * 4 + b"\r")
    exercise(session)
    session.resize(100, 30, "CN", "JD")
    os.write(session.master, b"\x1b")
    session.expect("Data display", "[ Avatar ]", absent=("q/Esc Close",))
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--avatar",), direct_avatar)
    run(sys.argv[1], (), grouped_avatar)
