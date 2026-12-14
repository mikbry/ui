"""Run with the console-showcase binary. No screen captures are written."""

import os
from pathlib import Path
import sys
import termios
import time

from carousel_pty import Session
from menubar_pty import click, report, step
from retained_toast_pty import check_modes


def check(binary, *args):
    s = Session(binary, "--combobox", *args)
    try:
        s.expect("Framework [Search frameworks]", "(disabled) Locked", "Empty", "Quit")
        assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
        assert b"\x1b[?1006h" in s.transcript and b"\x1b[?1004h" in s.transcript

        def step(data, *expected, absent=()):
            start = len(s.transcript)
            before = s.clears
            os.write(s.master, data)
            s.expect(*expected, absent=absent)
            if "--fresh" not in args:
                assert s.clears == before, "retained interaction cleared the screen"
                assert b"Combobox - press" not in s.transcript[start:], "repainted heading"

        def click(text):
            row = next(i for i, line in enumerate(s.text.splitlines(), 1) if text in line)
            return f"\x1b[<0;8;{row}M\x1b[<0;8;{row}m".encode()

        step(b"\r", ">  Leptos", "Dioxus", "Svelte", absent=("Vue",))
        step(b"\x1b[A", ">  Vue", absent=("Leptos",))
        step(b"q", "No matching frameworks", "Framework [q|]")
        step(b"\r", "No matching frameworks", "Esc: Cancel")
        step(b"\x7f", ">  Leptos")
        step(b"\x1b[B", ">  Yew")
        step(b"\r", "Framework [Yew]", "Locked", absent=("Esc: Cancel",))
        step(click("Framework"), ">* Yew", "Dioxus")
        step(click("Dioxus"), ">* Yew", "Esc: Cancel")
        step(b"sv", ">  Svelte", absent=("Dioxus",))
        step(b"\x1b", "Framework [Yew]", "Quit")
        step(b"\r", "Framework [sv|]", ">  Svelte")
        step(b"\x1b[O", "Framework [Yew]", "Quit")
        step(b"\x1b[I" + click("Framework"), ">  Svelte")
        step(click("Svelte"), "Framework [Svelte]", "Quit")
        step(click("Locked"), "Quit", absent=("Esc: Cancel",))
        step(click("Empty"), "No results found.")
        step(b"\x1b[<0;1;1M\x1b[<0;1;1m", "Quit", absent=("No results found.",))
        step(click("Framework"), ">* Svelte", "Esc: Cancel")
        step(report(s, "Svelte", 0, "M"), ">* Svelte")
        release = report(s, "Svelte", 0, "m")
        s.resize(32, 10, "Framework [Svelte]", "Locked", absent=(">* Svelte",))
        step(release + b" ", "Framework [sv|]", ">* Svelte")
        # The PTY screen helper only decodes ASCII. Check the actual UTF-8
        # field bytes to verify insertion in the middle of the restored query.
        start = len(s.transcript)
        step(b"\x1b[D" + "界".encode(), "No matching frameworks")
        assert "Framework [s界|v]".encode() in s.transcript[start:]
        step(b"\x7f", "Framework [s|v]", ">* Svelte")
        step(b"\x1b", "Framework [Svelte]", "Locked", absent=(">* Svelte",))
        s.finish()
        check_modes(s)
        assert b"Selected indices: [2, 4]" in s.transcript, s.text
        print("PASS Combobox keyboard=2 pointer=4, resize, focus, terminal restored", args or "retained")
    finally:
        s.close()


def overlays(binary, *args):
    s = Session(binary, "--combobox", "--overlays", *args)
    try:
        s.expect("Framework [Search frameworks]", "[File]", "Open popover")
        s.resize(80, 24, "Open popover")
        step(s, click(s, "Open popover"), "Dimensions", "100%", "Framework")
        # An exposed field cannot steal the panel's dismissal gesture.
        step(s, click(s, "Framework"), "Open popover", absent=("Dimensions", "Esc: Cancel"))
        s.resize(80, 12, "Framework", "[File]")
        # An exposed field takes focus from an open bar. Its third result
        # covers the trigger, so the press must never fall through to File.
        step(s, click(s, "File"), "[v File]", "> Notify")
        step(s, click(s, "Framework"), ">  Leptos", "Yew", absent=("Notify",))
        step(s, click(s, "Yew"), "Framework [Yew]", "[File]", absent=("Notify",))
        step(s, click(s, "File"), "> Notify")
        step(s, click(s, "Notify"), "Temporary", "X Dismiss")
        # A visible Toast can expire between the two halves of a field click.
        down = report(s, "Framework", 0, "M")
        up = report(s, "Framework", 0, "m")
        step(s, down, "Temporary", "Framework [Yew]")
        s.expect("Framework [Yew]", absent=("Temporary", "X Dismiss"))
        step(s, up, ">* Yew", "Esc: Cancel")
        step(s, b"brmxq", "Framework [brmxq|]", "No matching frameworks")
        step(s, b"\x7f" * 5 + b"\x1b", "Framework [Yew]", "[File]")

        # Keep a result pressed while a suspended card expires. It must
        # commit exactly once and the expired card must not reappear.
        step(s, click(s, "File"), "> Notify")
        step(s, click(s, "Notify"), "Temporary")
        step(s, b"b", "> Info Temporary")
        step(s, click(s, "Framework"), ">* Yew", absent=("Temporary",))
        step(s, report(s, "Svelte", 0, "M"), "Svelte")
        time.sleep(2.1)
        step(s, report(s, "Svelte", 0, "m"), "Framework [Svelte]", "[File]",
             absent=("Temporary", "Notify", "Esc: Cancel"))
        s.finish()
        check_modes(s)
        assert b"Selected indices: [2, 4]" in s.transcript, s.text
        print("PASS Combobox, Menubar and Toast press ownership and expiry", args or "retained")
    finally:
        s.close()


def grouped(binary):
    s = Session(str(Path(binary).resolve()))
    try:
        s.expect("Mik/ui", "PgUp/PgDn")
        pages = int(s.text.split(" [1/")[1].split("]")[0])
        for page in range(2, pages + 1):
            if "Project framework" in s.text:
                break
            os.write(s.master, b"\x1b[6~")
            s.expect(f"[{page}/{pages}]")
        s.expect("Project framework")
        row = next(i for i, line in enumerate(s.text.splitlines(), 1) if "Project framework" in line)
        os.write(s.master, f"\x1b[<0;7;{row}M\x1b[<0;7;{row}m".encode())
        s.expect("Leptos", "Dioxus", "Yew")
        os.write(s.master, b"ye\r")
        s.expect("Project framework [Yew]", absent=("Esc: Cancel",))
        s.finish()
        print("PASS grouped Console Showcase: Project framework [Yew]")
    finally:
        s.close()


if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    for args in [(), ("--fresh",)]:
        check(binary, *args)
        overlays(binary, *args)
    grouped(binary)
