"""Run against the built console-showcase binary in a real PTY."""

import sys

from carousel_pty import run


def navigation_menu(session):
    session.expect("Navigation Menu", "Learn [+]", "Components [+]", absent=("Overview",))
    session.step(b"\t", "> Learn [+]")
    session.step(b"\x1b[C", "Learn [-]", ">   Overview")
    session.step(b"\x1b[B", ">   Getting started")
    session.resize(32, 4, ">   Getting started", absent=("Showcase",))
    session.step(b"\x1b", "> Learn [+]", absent=("Overview", "Getting started"))
    session.resize(80, 12, "> Learn [+]", "Showcase")
    session.step(b"\r", "> Learn [-]", "Overview (current)")
    # SGR left-button press and release on the first visible panel link.
    session.step(b"\x1b[<0;7;3M\x1b[<0;7;3m", "Selected Overview", "> Learn [+]")
    session.step(b"\x1b[F\r", "Selected Showcase", "> Showcase")
    session.finish(focus_reporting=False)
    assert b"\x1b[?1006l" in session.transcript, "mouse reporting was not restored"
    assert b"\x1b[?1049l" in session.transcript, "alternate screen was not restored"


if __name__ == "__main__":
    run(sys.argv[1], ("--navigation-menu",), navigation_menu)
