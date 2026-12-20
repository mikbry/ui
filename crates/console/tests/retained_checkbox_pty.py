#!/usr/bin/env python3
"""Actual Crossterm PTY acceptance; reuses the established capture helper.

Usage: retained_checkbox_pty.py EXECUTABLE EVIDENCE_DIRECTORY
Checks flat and nested rows. The fresh loop is an independent negative
control for retained row damage.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import termios
import time

from carousel_pty import Session


def bounded(data, row, mark):
    return (re.findall(rb"\x1b\[(\d+);1H", data) == [str(row).encode()]
            and mark in data and b"\x1b[2J" not in data
            and b"Stationary" not in data and b"Quit" not in data)


def run(binary, destination, fresh=False, nested=False):
    destination.mkdir(parents=True, exist_ok=True)
    args = (["--fresh"] if fresh else []) + (["--nested"] if nested else [])
    s = Session(binary, *args)
    captures = {}

    def capture(name, key=None):
        start = len(s.transcript)
        if key is not None:
            os.write(s.master, key)
        # A freshly linked binary can take more than 2 s to start drawing.
        deadline = time.monotonic() + (20 if name == "initial" else 5)
        while time.monotonic() < deadline:
            if not s.read(timeout=15 if name == "initial" and len(s.transcript) == start else 0.2):
                break
        data = bytes(s.transcript[start:])
        captures[name] = data
        return data

    def quiet(name, key):
        data = capture(name, key)
        if fresh:
            assert b"Stationary prefix" in data, repr(data)
        else:
            assert data == b"", repr(data)

    def changed(name, key, mark):
        data = capture(name, key)
        assert mark.decode() in "".join(s.screen[5]), s.text
        if fresh:
            assert b"Stationary prefix" in data and not bounded(data, 6, mark)
        else:
            assert bounded(data, 6, mark), repr(data)
        return data

    try:
        initial = capture("initial")
        assert b"Stationary prefix" in initial and b"Stationary suffix" in initial
        assert b"[~]" in initial and b"[x]" in initial
        assert not termios.tcgetattr(s.slave)[3] & (termios.ICANON | termios.ECHO)
        assert capture("idle-without-input") == b""
        quiet("unchanged", b"z")
        capture("select-checkbox", b"\x1b[B")
        quiet("enter-inert", b"\r")
        checked = changed("mixed-to-checked", b" ", b"[x]")
        changed("checked-to-unchecked", b" ", b"[ ]")
        capture("select-props", b"\x1b[A")
        changed("disable", b"\r", b"[ ]")
        capture("select-disabled", b"\x1b[B")
        quiet("disabled-space", b" ")
        quiet("disabled-enter", b"\r")
        capture("select-props-again", b"\x1b[A")
        changed("enable-mixed-checked", b"\r", b"[~]")
        capture("select-mixed", b"\x1b[B")
        changed("mixed-checked-to-unchecked", b" ", b"[ ]")
        capture("select-sibling", b"\x1b[B")
        sibling = capture("sibling-without-callback", b" ")
        assert "[ ]" in "".join(s.screen[6]), s.text
        if fresh:
            assert b"Stationary prefix" in sibling and not bounded(sibling, 7, b"[ ]")
        else:
            assert bounded(sibling, 7, b"[ ]"), repr(sibling)
        capture("select-field", b"\x1b[B")
        assert b"Done editing" in capture("enter-field", b"\r")
        capture("select-unicode", b"\x1b[1;2D")
        assert "aéλ".encode() in capture("replace-unicode", "λ".encode())
        capture("exit-field", b"\x1b")
        quiet("unchanged-after-edit", b"z")
        for width, height in [(32, 12), (80, 24)]:
            start = len(s.transcript)
            s.resize(width, height, "Stationary prefix", "Stationary suffix")
            data = bytes(s.transcript[start:])
            captures[f"resize-{width}"] = data
            assert b"\x1b[2J" in data and "aéλ".encode() in data
        quiet("unchanged-after-resize", b"z")
        # Inspect actual output cleanup and exact original termios via Session.
        start = len(s.transcript)
        s.finish(focus_reporting=False)
        cleanup = bytes(s.transcript[start:])
        captures["quit"] = cleanup
        assert b"mutations=2 changes=[true, false, false]" in cleanup, cleanup
        assert not bounded(initial, 6, b"[x]")
        assert not bounded(b"\x1b[2J" + checked, 6, b"[x]")
        assert not bounded(checked.replace(b"\x1b[6;1H", b"\x1b[7;1H"), 6, b"[x]")
        assert not bounded(checked, 6, b"[~]")
        report = {name: len(data) for name, data in captures.items()}
        report["termios_restored"] = termios.tcgetattr(s.slave) == s.original
        report["focus_reporting_unchanged"] = True
        report["executable_sha256"] = hashlib.sha256(Path(binary).read_bytes()).hexdigest()
        (destination / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print("PASS", "nested" if nested else "flat",
              "fresh negative control" if fresh else "retained Checkbox", report)
        return report
    finally:
        for name, data in captures.items():
            (destination / f"{name}.ansi").write_bytes(data)
        s.close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: retained_checkbox_pty.py EXECUTABLE EVIDENCE_DIRECTORY")
    binary = str(Path(sys.argv[1]).resolve())
    destination = Path(sys.argv[2])
    for nested, path in [(False, destination), (True, destination / "nested")]:
        fresh = run(binary, path / "fresh", fresh=True, nested=nested)
        retained = run(binary, path / "retained", nested=nested)
        for name in ["mixed-to-checked", "checked-to-unchecked", "disable",
                     "enable-mixed-checked", "mixed-checked-to-unchecked",
                     "sibling-without-callback"]:
            assert 0 < retained[name] < fresh[name], (name, retained[name], fresh[name])
        assert retained["executable_sha256"] == fresh["executable_sha256"]
    for mode in ["fresh", "retained"]:
        assert (destination / mode / "initial.ansi").read_bytes() == (
            destination / "nested" / mode / "initial.ansi").read_bytes()
