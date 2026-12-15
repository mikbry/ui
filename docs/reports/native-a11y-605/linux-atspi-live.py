"""Live-region check for the Linux AT-SPI bridge. Run it inside the isolated
Sway/D-Bus session that already has Orca running against the `linux_atspi`
example and writing `--debug-file` output (see linux-atspi.md).

    python3 linux-atspi-live.py ORCA_DEBUG_LOG [--expect speech|silence]

It performs one real Action.DoAction(0) on "Increment", which makes the example
change its retained status label ("Count N") and the bridge emit an
`object:announcement` for it. It then reports three separate observations:

  1. system AT-SPI event: an independent libatspi listener received the event;
  2. Orca receipt: the new part of Orca's debug log mentions the announcement;
  3. Orca submission: a new `SPEECH OUTPUT:` line of Orca's debug log contains
     the status text (what Orca handed to its speech layer).

None of these is audible output. Exit status follows --expect: `speech`
(default) needs 1 and 3; `silence` needs 1 and no 3, which records the known Orca 43 gap (its default
script has no handler for the event); it is not an acceptance result.
"""

import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


def pump(seconds):
    end = time.monotonic() + seconds
    context = GLib.MainContext.default()
    while time.monotonic() < end:
        while context.iteration(False):
            pass
        time.sleep(0.03)


def find(node, name):
    for i in range(node.get_child_count()):
        child = node.get_child_at_index(i)
        found = child if (child.get_name() or "").startswith(name) else find(child, name)
        if found:
            return found
    return None


def tail(path, start):
    with open(path, "rb") as file:
        file.seek(start)
        return file.read().decode("utf-8", "replace")


def size(path):
    try:
        with open(path, "rb") as file:
            return file.seek(0, 2)
    except FileNotFoundError:
        return 0


def main():
    debug_log = sys.argv[1]
    expect = sys.argv[sys.argv.index("--expect") + 1] if "--expect" in sys.argv else "speech"
    desktop = Atspi.get_desktop(0)
    app = next(desktop.get_child_at_index(i) for i in range(desktop.get_child_count())
               if desktop.get_child_at_index(i).get_name() == "Mikui AT-SPI")
    button, status = find(app, "Increment"), find(app, "Count")
    before = status.get_name()
    heard = []
    listener = Atspi.EventListener.new(
        lambda event: heard.append((event.source.get_path() if hasattr(event.source, "get_path")
                                    else None, event.type, event.any_data)))
    listener.register("object:announcement")
    debug_at = size(debug_log)
    assert button.do_action(0), "Increment refused the action"
    deadline = time.monotonic() + 10
    while status.get_name() == before and time.monotonic() < deadline:
        pump(0.1)
    after = status.get_name()
    assert after != before, "status label did not change"
    pump(4)  # Orca batches live messages for roughly 100 ms; allow for speech latency
    event = any(after in str(item[2]) for item in heard)
    new = tail(debug_log, debug_at)
    receipt = "announcement" in new.lower()
    submitted = any("SPEECH OUTPUT:" in line and after in line for line in new.splitlines())
    print(f"status {before!r} -> {after!r}")
    print(f"system AT-SPI object:announcement received by an independent listener: {event}")
    print(f"Orca debug log mentions the announcement: {receipt}")
    print(f"Orca submitted {after!r} to its speech layer: {submitted}")
    print("audible output: not examined")
    ok = event and (submitted if expect == "speech" else not submitted)
    print("PASS" if ok else "FAIL", f"(expected {expect})")
    sys.exit(0 if ok else 1)


main()
