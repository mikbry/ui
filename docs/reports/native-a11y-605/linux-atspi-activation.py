"""Run inside an isolated Sway and D-Bus session with python3-gi and libatspi.

Checks window activation on the same cached frame: state and event order on
gain and loss, deactivation when an active window closes, reopen, and no
activation churn while a resize withdraws and republishes the tree with
keyboard focus unchanged.
"""

import subprocess
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

ACTIVE = Atspi.StateType.ACTIVE
ACT = ("object:state-changed:active", "window:activate", "window:deactivate")
FOCUS = "object:state-changed:focused"
KINDS = ACT + (FOCUS,)


def wait_for(description, check, timeout=10):
    deadline = time.monotonic() + timeout
    context = GLib.MainContext.default()
    while time.monotonic() < deadline:
        while context.iteration(False):
            pass
        result = check()
        if result:
            return result
        time.sleep(0.03)
    raise AssertionError(f"Timed out waiting for {description}")


def settle(seconds=1.0):
    deadline = time.monotonic() + seconds
    context = GLib.MainContext.default()
    while time.monotonic() < deadline:
        while context.iteration(False):
            pass
        time.sleep(0.03)


def children(node):
    return [node.get_child_at_index(i) for i in range(node.get_child_count())]


class Session:
    def __init__(self):
        self.buses = {}
        self.events = []  # (type, bus name, detail1, path) in delivery order
        listener = Atspi.EventListener.new(self.record)
        for kind in KINDS:
            assert listener.register(kind), kind
        self.listener = listener
        self.desktop = Atspi.get_desktop(0)

    def record(self, event, *_):
        try:
            bus = event.source.app.bus_name
        except (AttributeError, GLib.Error):
            return
        self.events.append((event.type, bus, event.detail1, event.source.path))

    def application(self, pid):
        return next((a for a in children(self.desktop) if a.get_process_id() == pid), None)

    def frame(self, pid):
        app = wait_for("application", lambda: self.application(pid))
        return app, wait_for("frame", lambda: next(iter(children(app)), None))

    def bus(self, app):
        # Remembered while the application is alive; a closed one has no bus name.
        return self.buses.setdefault(id(app), app.app.bus_name if app.app else None)

    def of(self, app, *kinds):
        bus = self.bus(app)
        return [(i, e) for i, e in enumerate(self.events) if e[1] == bus and e[0] in kinds]


def focus(pid):
    subprocess.run(["swaymsg", f"[pid={pid}] focus"], check=True, stdout=subprocess.DEVNULL)


def expect_pair(session, app, frame, active, since):
    """After `since`, the state change reaches the cached frame before its window event.

    Only events delivered after the command that caused the change count, so an
    earlier activation cannot satisfy a later check.
    """
    state = "object:state-changed:active"
    window = "window:activate" if active else "window:deactivate"
    fresh = lambda: [(i, e) for i, e in session.of(app, state, window) if i >= since]
    wait_for(window, lambda: any(e[0] == window for _, e in fresh()))
    pairs = fresh()
    assert [(e[0], e[2]) for _, e in pairs] == [(state, int(active)), (window, 0)], pairs
    assert pairs[0][0] < pairs[1][0]
    assert frame.get_state_set().contains(ACTIVE) == active


def main():
    Atspi.init()
    session = Session()
    binary = sys.argv[1]
    first = subprocess.Popen([binary])
    second = reopened = None
    try:
        app, frame = session.frame(first.pid)
        session.bus(app)
        focus(first.pid)
        wait_for("first window active", lambda: frame.get_state_set().contains(ACTIVE))

        mark = len(session.events)
        second = subprocess.Popen([binary])
        other, other_frame = session.frame(second.pid)
        expect_pair(session, app, frame, False, mark)
        wait_for("second window active", lambda: other_frame.get_state_set().contains(ACTIVE))
        print("Loss reached the held frame in order")
        # Blur republishes the tree, and libatspi disposes the held accessible when
        # its cache entry goes away. Take a fresh reference for the gain check.
        settle(1.0)
        frame = wait_for("republished frame", lambda: next(iter(children(app)), None))

        # Queue focus on a control while the window is inactive, so the gain and
        # the control's focus arrive in one publication.
        button = children(children(frame)[0])[0]
        assert button.grab_focus(), "focus request on an inactive window was refused"
        mark = len(session.events)
        focus(first.pid)
        expect_pair(session, app, frame, True, mark)
        wait_for("control focus", lambda: any(
            e[0] == FOCUS and e[2] == 1 and e[3] == button.path
            for e in session.events[mark:] if e[1] == session.bus(app)))
        order = [e[0] for e in session.events[mark:] if e[1] == session.bus(app)]
        assert order.index("window:activate") < order.index(FOCUS), order
        print("Activation preceded control focus")
        print("Gain reached the same held frame in order")

        # A resize withdraws and republishes the tree while keyboard focus stays.
        before = len(session.of(app, *ACT))
        subprocess.run(["swaymsg", f"[pid={first.pid}] floating enable, resize set 640 420"],
                       check=True, stdout=subprocess.DEVNULL)
        settle(2.0)
        wait_for("republished frame", lambda: children(app) and children(app)[0].get_child_count())
        assert len(session.of(app, *ACT)) == before, session.of(app, *ACT)[before:]
        assert children(app)[0].get_state_set().contains(ACTIVE)
        print("Resize withdrawal left activation unchanged")

        # Closing the active window deactivates it before the registry drops it.
        closing = len(session.of(app, *ACT))
        subprocess.run(["swaymsg", f"[pid={first.pid}] kill"], check=True, stdout=subprocess.DEVNULL)
        assert first.wait(timeout=10) == 0
        wait_for("close deactivation", lambda: len(session.of(app, *ACT)) > closing)
        tail = [e[0] for _, e in session.of(app, *ACT)[closing:]]
        assert tail == ["object:state-changed:active", "window:deactivate"], tail
        print("Active close deactivated the frame")

        reopened = subprocess.Popen([binary])
        again, again_frame = session.frame(reopened.pid)
        focus(reopened.pid)
        wait_for("reopened window active", lambda: again_frame.get_state_set().contains(ACTIVE))
        settle(1.0)
        assert all(e[0] != "window:deactivate" for _, e in session.of(again, *KINDS))
        print("Reopened window reports active")

        # Close the reopened window with no resize or republish since it became active.
        closing = len(session.of(again, *ACT))
        subprocess.run(["swaymsg", f"[pid={reopened.pid}] kill"], check=True,
                       stdout=subprocess.DEVNULL)
        assert reopened.wait(timeout=10) == 0
        wait_for("plain close deactivation", lambda: len(session.of(again, *ACT)) > closing)
        tail = [e[0] for _, e in session.of(again, *ACT)[closing:]]
        assert tail == ["object:state-changed:active", "window:deactivate"], tail
        print("Close without a republish deactivated the frame")
    finally:
        for process in (first, second, reopened):
            if process is not None and process.poll() is None:
                process.terminate()
                process.wait(timeout=5)
        Atspi.exit()


if __name__ == "__main__":
    main()
