"""Loading status, idle output and terminal restoration in console-showcase."""

import os
import sys

from carousel_pty import run


def grouped_spinner(session):
    session.expect("GitHub")
    session.resize(
        100, 130, "Document", "Native Select", "Open popover", "Choose a fruit",
        "Feedback", "Spinner", "Loading...", "Saving changes...",
        "Empty", "[ New project ]", "[ Import ]",
        "Progress", "Upload", "60%", "Processing", "In progress", "Download", "40%",
    )
    session.finish(focus_reporting=False)


def spinner(session):
    session.expect("Feedback", "Spinner", "Loading...", "Saving changes (deliberately broken)")
    session.resize(40, 16, "Loading...", "Saving changes...")
    session.resize(12, 16, "Loading", "Saving", absent=("Loading...",))
    assert not session.read(timeout=0.25), session.text
    session.resize(20, 16, "Loading...", "Saving changes")
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], (), grouped_spinner)
    run(sys.argv[1], ("--spinner",), spinner)
