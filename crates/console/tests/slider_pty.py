"""Check the real grouped and direct Slider routes at 40 columns."""
import os
import sys

from carousel_pty import run


def exercise(session):
    for keys, value in [(b"\x1b[C", 61), (b"\x1b[C", 62), (b"\x1b[D", 61)]:
        os.write(session.master, keys)
        session.expect(f"[######----] {value}", "[###-------] 30")
    # Moving to the disabled row cannot change either value. Confirm that
    # input has been processed by adjusting the enabled slider once more.
    os.write(session.master, b"\x1b[B\x1b[C\x1b[D")
    session.expect("[######----] 60", "[###-------] 30")
    session.finish(focus_reporting=False)


def direct_slider(session):
    session.expect("Slider", "[######----] 60")
    session.resize(40, 12, "Slider", "[######----] 60")
    exercise(session)


def grouped_slider(session):
    session.expect("GitHub")
    session.resize(40, 17, "GitHub")
    pages = int(session.text.split(" [1/")[1].split("]")[0])
    visited = [session.text]
    for page in range(2, pages + 1):
        os.write(session.master, b"\x1b[6~")
        session.expect(f"[{page}/{pages}]")
        visited.append(session.text)
        if "Slider" in session.text:
            break
    catalogue = "\n".join(visited)
    assert catalogue.index("Menubar") < catalogue.index("Data display") < catalogue.index("Inputs")
    session.expect("Slider", "[######----] 60", "[###-------] 30")
    exercise(session)


if __name__ == "__main__":
    run(sys.argv[1], ("--slider",), direct_slider)
    run(sys.argv[1], (), grouped_slider)
