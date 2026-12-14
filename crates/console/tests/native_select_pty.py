"""Exercise the grouped Native Select with the normal Console keyboard loop."""

import os
import sys

from carousel_pty import run


def grouped_native_select(session):
    session.expect("GitHub")
    session.resize(100, 45, "[File]", "Native Select", "Choose a fruit", "Europe (disabled)")

    def step(data, *expected, absent=()):
        os.write(session.master, data)
        session.expect(*expected, absent=absent)

    step(b"\x1b[B", "[> File]")
    # Tab leaves the Menubar on Data Table. Down reaches the Fruit select.
    step(b"\t\x1b[B\r", "Orchard", "Pear (disabled)", "> Apple", "Citrus")
    step(b"\x1b[B", "> Plum", "Choose a fruit")
    step(b"\x1b", "Choose a fruit", absent=("Orchard",))
    step(b" \x1b[B\r", "Plum", absent=("Orchard", "Choose a fruit"))
    step(b"\x1b[D", "Apple", absent=("Plum",))
    step(b"\x1b[C", "Plum", absent=("Apple",))
    session.finish(focus_reporting=False)


if __name__ == "__main__":
    run(sys.argv[1], (), grouped_native_select)
