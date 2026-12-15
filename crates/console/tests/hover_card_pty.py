"""Run both Hover Card routes in a real PTY, including resize and dismissal."""
import os
import sys

from carousel_pty import run


def exercise(session):
    session.expect("> @nextjs", "The React Framework", "  @vercel")
    os.write(session.master, b"\t")
    session.expect("> @vercel", "Creators of Next.js.", absent=("The React Framework",))
    session.resize(40, 8, "> @vercel", "Creators of Next.js.")
    os.write(session.master, b"\x1b[A")
    session.expect("> @nextjs", "The React Framework", absent=("Creators of",))
    session.resize(80, 12, "maintained by @vercel.")


def direct_hover_card(session):
    exercise(session)
    session.finish(focus_reporting=False)


def grouped_hover_card(session):
    session.expect("GitHub")
    session.resize(100, 26, "[File]", "Data display", "[ Item ]", "[ Hover Card ]")
    os.write(session.master, b"\x1b[B")
    session.expect("[> File]")
    os.write(session.master, b"\t" + b"\x1b[B" * 3 + b"\r")
    exercise(session)
    session.resize(100, 26, "> @nextjs")
    os.write(session.master, b"\x1b")
    session.expect("Data display", "[ Hover Card ]", absent=("Creators of", "The React Framework"))
    # Esc restores the Hover Card launcher. Move back one to open Item.
    os.write(session.master, b"\x1b[A\r")
    session.expect("Project files", "> [Open]", "No actions yet")
    os.write(session.master, b"\r")
    session.expect("Open (1)", absent=("The React Framework",))
    os.write(session.master, b"\x1b")
    session.expect("Data display", "[ Item ]", absent=("Project files",))
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], ("--hover-card",), direct_hover_card)
    run(sys.argv[1], (), grouped_hover_card)
