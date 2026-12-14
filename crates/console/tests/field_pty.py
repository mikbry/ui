"""Exercise the Profile recipe through both Console showcase routes."""
import os
import sys

from carousel_pty import run


DOWN = b"\x1b[B"
RIGHT = b"\x1b[C"
PAGE_DOWN = b"\x1b[6~"
PAGE_UP = b"\x1b[5~"


def step(session, keys, *expected, absent=()):
    # Retained edits repaint individual rows without clearing the screen.
    os.write(session.master, keys)
    session.expect(*expected, absent=absent)


def edit_profile(session, *, grouped):
    session.expect("Display name", "[Ada]", "[ada]*", "Enter a domain.", "[Personal] (disabled)")
    step(session, b"\rSam\r", "[Sam]")
    if grouped:
        # The Data display launchers push Bio to the next page. Its label
        # must move with the editor, and the first visible control gets focus.
        step(session, PAGE_DOWN, "Bio", "| About you", "Language", "English")
    else:
        # Skip the disabled Plan on the way from Email to Bio.
        step(session, DOWN * 2, "Bio", "| About you")
    step(session, b"\rhi\rx", "| hi", "| x")
    step(session, b"\x1b", "| hi", "| x")
    step(session, DOWN if grouped else PAGE_DOWN, "Language", "English", "Weekly digest")
    step(session, RIGHT + DOWN + RIGHT + DOWN + b" ", "French", "[Private]", "[x]")
    step(session, PAGE_UP, "Display name", "[Sam]")
    if grouped:
        step(session, PAGE_UP, "Data display", "[ Kbd ]")
    session.resize(90, 60, "[Sam]", "| hi", "| x", "French", "[Private]", "[x]")
    session.finish(focus_reporting=False)


def grouped_field(session):
    session.expect("GitHub")
    session.resize(40, 24, "Data display", "[ Data Table ]", "[ Kbd ]")
    step(session, PAGE_DOWN, "Field", "Profile", absent=("Bio", "About you"))
    edit_profile(session, grouped=True)


def direct_field(session):
    session.expect("Profile")
    session.resize(40, 24, "Profile", "Bio", "| About you")
    edit_profile(session, grouped=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--field",), direct_field)
    run(sys.argv[1], (), grouped_field)
