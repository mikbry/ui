"""Check the Typography document in the grouped and direct Console routes."""

import os
import sys

from carousel_pty import run


def exercise(session):
    session.expect("Typography", "# Taxing Laughter", "#### People stopped telling jokes")
    session.resize(40, 14, "# Taxing Laughter", "Chronicles", "repealed the joke tax.")
    os.write(session.master, b"\x1b[6~")
    session.expect('> "After all,"', "King's Treasury", "People's happiness", "Overflowing", "Ecstatic")
    os.write(session.master, b"\x1b[F")
    session.expect("@radix-ui/react-alert-dialog", "Are you absolutely sure?", "Email address",
                   "Enter your email address.", absent=("Chronicles",))
    os.write(session.master, b"\x1b[H")
    session.expect("# Taxing Laughter", absent=("Email address",))
    assert b"unrecognized class" not in session.transcript


def grouped(session):
    session.expect("GitHub")
    session.resize(100, 27, "[File]", "Data display", "[ Kbd ]", "[ Item ]", "[ Hover Card ]", "[ Typography ]")
    os.write(session.master, b"\x1b[B")
    session.expect("[> File]")
    os.write(session.master, b"\t" + b"\x1b[B" * 4 + b"\r")
    exercise(session)
    session.resize(100, 27, "Taxing Laughter")
    os.write(session.master, b"\x1b")
    session.expect("Data display", "[ Typography ]", absent=("Taxing Laughter",))
    os.write(session.master, b"\r")
    session.expect("Taxing Laughter")
    os.write(session.master, b"q")
    session.expect("[ Typography ]", absent=("Taxing Laughter",))
    session.finish(focus_reporting=False)


def direct(session):
    exercise(session)
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--typography",), direct)
    run(sys.argv[1], (), grouped)
