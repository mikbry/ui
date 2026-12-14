"""Run against the built console-showcase binary in a real PTY."""

import os
import sys

from carousel_pty import run


def navigation_menu(session, retained=False):
    def step(keys, *present, absent=()):
        before = session.clears
        os.write(session.master, keys)
        session.expect(*present, absent=absent, after=-1 if retained else before)
        if retained:
            assert session.clears == before, "navigation unexpectedly repainted the whole screen"

    session.expect("Navigation Menu", "Learn [+]", "Components [+]", absent=("Overview",))
    step(b"\t", "> Learn [+]")
    step(b"\x1b[C", "Learn [-]", ">   Overview")
    step(b"\x1b[B", ">   Getting started")
    session.resize(32, 4, ">   Getting started", absent=("Showcase",))
    step(b"\x1b", "> Learn [+]", absent=("Overview", "Getting started"))
    session.resize(80, 12, "> Learn [+]", "Showcase")
    step(b"\r", "> Learn [-]", "Overview (current)")
    # SGR left-button press and release on the first visible panel link.
    step(b"\x1b[<0;7;3M\x1b[<0;7;3m", "Selected Overview", "> Learn [+]")
    step(b"\x1b[F\r", "Selected Showcase", "> Showcase")
    # Reserve the last column for autowrap, including the host title.
    session.resize(26, 12, "Selected Showcase", absent=("Navigation Menu",))
    session.resize(27, 12, "Navigation Menu  (q quits)", "> Showcase")
    session.finish(focus_reporting=False)
    assert b"\x1b[?1006l" in session.transcript, "mouse reporting was not restored"
    assert b"\x1b[?1049l" in session.transcript, "alternate screen was not restored"


def retained_navigation_menu(session):
    navigation_menu(session, retained=True)


if __name__ == "__main__":
    run(sys.argv[1], ("--navigation-menu",), navigation_menu)
    run(sys.argv[1], ("--navigation-menu", "--retained"), retained_navigation_menu)
