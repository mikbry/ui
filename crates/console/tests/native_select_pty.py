"""Exercise grouped and direct Native Select with the normal Console keyboard loop."""

import sys

from carousel_pty import run
from menubar_pty import click, step


def grouped_native_select(session):
    session.expect("GitHub")
    session.resize(100, 49, "[File]", "Native Select", "Choose a fruit", "Europe (disabled)")

    step(session, b"\x1b[B", "[> File]")
    # Tab leaves the Menubar on Data Table. Move past Kbd, Item, Hover Card, Typography, Avatar and both Toggle previews to Fruit.
    open_fruit = b"\t" + b"\x1b[B" * 8 + b"\r"
    step(session, open_fruit, "Orchard", "Pear (disabled)", "> Apple", "Citrus")
    step(session, b"\x1b[B", "> Plum", "Choose a fruit")
    step(session, click(session, "File"), "[v File]", "> New", "Choose a fruit", absent=("Orchard", "Plum"))
    step(session, b"\x1b", "[> File]", absent=("Orchard", "Plum"))
    step(session, open_fruit, "> Apple", "Choose a fruit")
    exercise(session)


def narrow_grouped_native_select(session):
    session.expect("GitHub")
    session.resize(40, 24, "[ Data Table ]", "[ Kbd ]")
    step(session, b"\x1b[6~", "[ Item ]", "[ Typography ]", "Native Select", "Choose a fruit", "Region")
    step(session, b"\r", "Project files", "> [Open]", "No actions yet")
    step(session, b"\x1b", "[ Item ]", "Choose a fruit", absent=("Project files",))
    step(session, b"\x1b[B" * 6 + b"\r", "Orchard", "Pear (disabled)", "> Apple")  # Citrus is below this 24-row page.
    exercise(session)


def direct_native_select(session):
    session.expect("Native Select", "Choose a fruit")
    session.resize(40, 24, "Europe (disabled)")
    step(session, b"\r", "Orchard", "Pear (disabled)", "> Apple", "Citrus")
    exercise(session)


def exercise(session):
    step(session, b"\x1b[B", "> Plum", "Choose a fruit")
    step(session, b"\x1b", "Choose a fruit", absent=("Orchard",))
    step(session, b" \x1b[B\r", "Plum", absent=("Orchard", "Choose a fruit"))
    step(session, b"\x1b[D", "Apple", absent=("Plum",))
    step(session, b"\x1b[C", "Plum", absent=("Apple",))
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], (), grouped_native_select)
    run(sys.argv[1], (), narrow_grouped_native_select)
    run(sys.argv[1], ("--native-select",), direct_native_select)
