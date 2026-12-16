"""Run with python3 crates/console/tests/context_menu_pty.py CONSOLE_SHOWCASE [evidence-dir]."""

from pathlib import Path
import sys

from menubar_pty import Session, check_mouse_restored, click, report, step


def run(binary, grouped):
    session = Session(binary, *([] if grouped else ["--context-menu"]))
    try:
        if grouped:
            session.expect("GitHub")
            session.resize(100, 100, "Document", "[File]")
            step(session, click(session, "File"), "[v File]", "> New")
            step(session, click(session, "Document", 2), "[v File]", absent=("Duplicate",))
            step(session, b"\x1b", "[> File]")
        session.expect("Document")
        step(session, click(session, "Document"), "Document", absent=("Duplicate",))
        step(session, click(session, "Document", 2), "- Cut", "Copy", "Duplicate", absent=("> Copy",))
        step(session, click(session, "Paste"), "Duplicate")
        step(session, b"\x1b[B", "> Copy")
        step(session, report(session, "Copy", 0, "M") + report(session, "Duplicate", 0, "m"), "> Copy")
        step(session, click(session, "Copy"), "Document", absent=("Duplicate",))
        assert session.transcript.count(b"Context command 1") == 1
        step(session, b"\x1b[21~", "Document", absent=("Duplicate",))
        step(session, b"\x1b[21;2~", "> Copy")
        step(session, b"\x1b[A", "> Duplicate")
        step(session, b"\r", "Document", absent=("Duplicate",))
        assert session.transcript.count(b"Context command 3") == 1
        # A CSI-u menu code is distinct from a terminal sending Shift+F10.
        step(session, b"\x1b[57363u", "> Copy")
        step(session, b"\x1b[<0;1;1M", "Document", absent=("Duplicate",))
        step(session, b"\x1b[21;2~", "> Copy")
        if not grouped:
            session.resize(30, 4, "> Copy")
            step(session, b"\x1b[B", "> Duplicate", absent=("> Copy",))
            session.resize(30, 12, "> Duplicate")
        step(session, b"\x1b", "Document", absent=("Duplicate",))
        assert session.transcript.count(b"Context command ") == 2
        session.finish()
        check_mouse_restored(session)
        print("PASS", "grouped" if grouped else "direct", "secondary click, Shift+F10, CSI-u Menu, actions, dismissal and restoration")
    finally:
        if len(sys.argv) > 2:
            path = Path(sys.argv[2]) / ("grouped.ansi" if grouped else "direct.ansi")
            path.write_bytes(session.transcript)
        session.close()


if __name__ == "__main__":
    for grouped in (False, True):
        run(sys.argv[1], grouped)
