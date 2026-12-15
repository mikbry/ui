"""Run against the built console-showcase binary in a real PTY."""

import os
import re
import sys
import time

from carousel_pty import run


def grouped_showcase(session):
    session.expect("GitHub")
    session.resize(100, 100, "[File] [Edit] (Share) [View]", "Progress",
                   "Upload [", "] 60%", "Processing [", "] In progress",
                   "Download [", "] 40%", "Project framework", "Input Group",
                   "https://[Project name].dev", "[ Check ]", "Draft", "Message",
                   "Plain text", "[ Send ]", "@[archive]", "[ Edit ]")
    # The visible Combobox enables focus reporting. Its Tab dismisses
    # the popup and hands off to the first editor without selecting a row.
    assert b"\x1b[?1004h" in session.transcript
    row = next(i for i, line in enumerate(session.text.splitlines(), 1)
               if "Project framework" in line)
    os.write(session.master, f"\x1b[<0;7;{row}M\x1b[<0;7;{row}m".encode())
    session.expect("Leptos", "Dioxus", "Yew")
    os.write(session.master, b"ye\t\rtest")
    session.expect("https://[test].dev", absent=("Esc: Cancel", "Project framework [Yew]"))
    os.write(session.master, b"\r")
    session.expect("https://[test].dev", absent=("Type to edit",))
    session.finish()


def paged_showcase(session):
    session.expect("GitHub")
    session.resize(40, 20, "[File]")
    page_down, page_up, down = b"\x1b[6~", b"\x1b[5~", b"\x1b[B"

    def send(keys, *wanted, absent=()):
        os.write(session.master, keys)
        session.expect(*wanted, absent=absent)

    send(page_down, "[ Item ]", "Loading...", "Saving changes...")
    send(page_down, "Progress", "Processing", "In progress")
    send(page_down, "[ Ghost ]", "[ Undo ][ Redo ][ Reset ]", "[ Send ][ Schedule ]")
    # Pass Ghost, Disabled, history and zoom to activate the split actions.
    send(down * 7 + b"\r" + down + b" ", "[ Send ][ Schedule ]")
    send(page_down, "Project framework", "https://[Project name].dev", "[ Check ]")
    # The three standalone fields and Combobox precede the project editor.
    send(down * 4 + b"\rtest\r", "https://[test].dev", absent=("Type to edit",))
    send(down + b"\r", "[ Check ]")
    send(page_down, "Plain text", "[ Send ]", absent=("[ Schedule ]",))
    send(down + b" ", "[ Send ]")
    send(page_up, "https://[test].dev", "[ Check ]")
    send(page_up, "[ Send ][ Schedule ]")
    send(page_down, "https://[test].dev", absent=("[ Schedule ]",))
    # The two Send buttons must each dispatch to their own group exactly once.
    assert re.findall(rb"(?:Button|Input) Group: [^\r\n]+", session.transcript) == [
        b"Button Group: Send", b"Button Group: Schedule",
        b"Input Group: Check", b"Input Group: Send",
    ]
    session.finish()


def input_group(session):
    session.expect("Input Group", "Draft", "[ Check ]")
    session.resize(80, 24, "https://[Project name].dev", "Plain text",
                   "[ Send ]", "@[archive]", "[ Edit ]")

    # Retained patches do not clear the screen. Check the actual changed
    # spans, including Unicode input and the editor's caret.
    def step(keys, *expected):
        start = len(session.transcript)
        os.write(session.master, keys.encode())
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            if not session.read() and len(session.transcript) > start:
                patch = bytes(session.transcript[start:])
                assert b"\x1b[2J" not in patch
                text = re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]", b"", patch).decode()
                if all(value in text for value in expected):
                    return
        raise AssertionError((keys, expected, session.transcript[start:]))

    session.resize(40, 20, "https://[Project name].dev", "[ Check ]", "[ Send ]")
    step("\r", "Type to edit")
    step("abcdefghijklmnopqrstuvwxyz0123456789", "https://[qrstuvwxyz0123456789█].dev")
    step("\x1b[H", "https://[█abcdefghijklmnopqrst].dev")
    step("\x1b[C" * 17, "https://[hijklmnopq█rstuvwxyz0].dev")
    step("\x1b[F", "https://[qrstuvwxyz0123456789█].dev")
    step("界", "https://[stuvwxyz0123456789界█].dev")
    step("\x01", "https://[stuvwxyz0123456789界█].dev")
    assert "[ Check ]" in session.text and "[ Send ]" in session.text
    step("café", "https://[café█].dev")
    step("\t", "[café]", "[ Check ]")
    step("\r\t", "Message")
    step("\rline1\rline2", "line1", "line2█")
    step("\t", "[ Send ]")
    step(" \t", "[café]")  # Send, then skip the disabled group.
    step("\x1b[Z", "[ Send ]")
    step("\x1b[B", "[archive]")
    step("\r\x1b[B", "[ Edit ]")  # Enter cannot start editing archive.
    os.write(session.master, b"\r")
    session.resize(80, 24, "line1", "line2", "[archive]")
    assert "https://[café].dev".encode() in re.sub(
        rb"\x1b\[[0-9;?]*[A-Za-z]", b"", session.transcript.split(b"\x1b[2J")[-1])
    session.finish(focus_reporting=False)
    assert re.findall(rb"Input Group: (\w+)", session.transcript) == [b"Check", b"Send"]


if __name__ == "__main__":
    run(sys.argv[1], (), grouped_showcase)
    run(sys.argv[1], (), paged_showcase)
    run(sys.argv[1], ("--input-group",), input_group)
