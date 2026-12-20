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
    session.expect("Display name", "[Ada]", "[ada]*", "Enter a domain.")
    if not grouped:
        session.expect("[Personal] (disabled)")
    step(session, b"\rSam\r", "[Sam]")
    if grouped:
        # The Data display launchers push Bio to the next page. Its label
        # must move with the editor, and the first visible control gets focus.
        step(session, PAGE_DOWN, "[Personal] (disabled)", "Bio", "| About you", "Language", "English")
    else:
        # Skip the disabled Plan on the way from Email to Bio.
        step(session, DOWN * 2, "Bio", "| About you")
    step(session, b"\rhi\rx", "| hi", "| x")
    step(session, b"\x1b", "| hi", "| x")
    step(session, DOWN if grouped else PAGE_DOWN, "Language", "English", "Weekly digest")
    step(session, RIGHT + DOWN + RIGHT + DOWN + b" ", "French", "[Private]", "[x]")
    step(session, PAGE_UP, "Display name", "[Sam]")
    if grouped:
        step(session, PAGE_UP, "Native Select", "Region")
    # The grouped page keeps the earlier cards above Display name.
    session.resize(90, 60, *(() if grouped else ("[Sam]",)), "| hi", "| x", "French", "[Private]", "[x]")
    session.finish(focus_reporting=False)


def grouped_field(session):
    session.expect("GitHub")
    session.resize(40, 24, "Data display", "[ Data Table ]", "[ Kbd ]")
    # The Data display launchers and Native Select come first. Page down to
    # the Profile card; its first visible control takes focus.
    for _ in range(8):
        if "Profile" in session.text and "[Ada]" in session.text:
            break
        previous = session.text
        step(session, PAGE_DOWN)
        assert session.text != previous, session.text
    assert "Bio" not in session.text and "About you" not in session.text, session.text
    edit_profile(session, grouped=True)


def direct_field(session):
    session.expect("Profile")
    session.resize(40, 24, "Profile", "Bio", "| About you")
    edit_profile(session, grouped=False)


def short_profile(session, *, grouped):
    session.expect("GitHub" if grouped else "Profile")
    session.resize(40, 7)
    # Find the first page with either half of the pair on both routes.
    while "Bio" not in session.text and "About you" not in session.text:
        previous = session.text
        step(session, PAGE_DOWN)
        assert session.text != previous, session.text
    assert "Bio\n    | About you" in session.text, session.text

    # Only one editor row fits. It follows the caret until Escape, then
    # Page Down exposes the continuation of the same editor. The screen
    # parser tracks ASCII, so check Unicode and the caret in the raw bytes.
    step(session, "\rcafé".encode(), "| caf", "Type to edit")
    assert "café█".encode() in session.transcript
    step(session, b"\rnext", "Bio", "| next")
    assert "next█".encode() in session.transcript
    step(session, b"\x1b", "Bio", "| caf", absent=("Type to edit",))
    step(session, PAGE_DOWN, "| next", "Write a short introduction.")
    step(session, b"\r!", "| next!", "Type to edit")
    assert "next!█".encode() in session.transcript
    step(session, b"\x1b", "| next!", absent=("Type to edit",))
    step(session, PAGE_UP, "Bio", "| caf")

    session.resize(24, 7)
    step(session, PAGE_DOWN, "Bio", "| caf")
    # Verify both lines survive a full repaint.
    before = len(session.transcript)
    session.resize(90, 60)
    if grouped:
        # Return through Conversation and the Combobox. Only the page with
        # the Combobox should enable terminal focus reporting.
        def page_up_until(*wanted, absent=()):
            for _ in range(12):
                if all(text in session.text for text in wanted) and not any(
                        text in session.text for text in absent):
                    return
                previous = session.text
                step(session, PAGE_UP)
                assert session.text != previous, session.text
            raise AssertionError((wanted, session.text))

        # The catalogue below Conversation is longer than one page.
        page_up_until("End of conversation")
        assert b"\x1b[?1004h" not in session.transcript[before:]
        page_up_until("Project framework")
        assert b"\x1b[?1004h" in session.transcript[before:]
        exposed = len(session.transcript)
        step(session, PAGE_UP, absent=("Project framework",))
        assert b"\x1b[?1004l" in session.transcript[exposed:]
        page_up_until("Bio", "| caf")
    session.expect("Bio", "| caf", "| next!")
    assert "café".encode() in session.transcript[before:]
    session.finish(focus_reporting=grouped)


def direct_short(session):
    short_profile(session, grouped=False)


def grouped_short(session):
    short_profile(session, grouped=True)


if __name__ == "__main__":
    run(sys.argv[1], ("--field",), direct_field)
    run(sys.argv[1], (), grouped_field)
    run(sys.argv[1], ("--field",), direct_short)
    run(sys.argv[1], (), grouped_short)
