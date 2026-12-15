"""Run inside an isolated Sway and D-Bus session with python3-gi and libatspi."""

import subprocess
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib


def children(node):
    return [node.get_child_at_index(i) for i in range(node.get_child_count())]


def wait_for(description, check):
    deadline = time.monotonic() + 10
    context = GLib.MainContext.default()
    while time.monotonic() < deadline:
        while context.iteration(False):
            pass
        result = check()
        if result:
            return result
        time.sleep(0.03)
    raise AssertionError(f"Timed out waiting for {description}")


def retired(node):
    for action in (node.grab_focus, lambda: node.do_action(0)):
        try:
            assert not action()
        except GLib.Error:
            pass
    try:
        node.clear_cache()
        assert not node.get_name()
    except GLib.Error:
        pass


def check_application_id(app):
    session = Gio.bus_get_sync(Gio.BusType.SESSION)
    address, = session.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress",
        None, None, Gio.DBusCallFlags.NONE, 2000, None
    ).unpack()
    flags = Gio.DBusConnectionFlags
    client = Gio.DBusConnection.new_for_address_sync(
        address, flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None
    )

    def properties(method, args):
        return client.call_sync(
            app.app.bus_name, app.path, "org.freedesktop.DBus.Properties", method,
            args, None, Gio.DBusCallFlags.NONE, 2000, None
        ).unpack()

    key = ("org.a11y.atspi.Application", "Id")
    try:
        original, = properties("Get", GLib.Variant("(ss)", key))
        try:
            properties("Set", GLib.Variant("(ssv)", (*key, GLib.Variant("i", original ^ 1))))
        except GLib.Error as error:
            assert error.matches(Gio.dbus_error_quark(), Gio.DBusError.ACCESS_DENIED), error
        else:
            raise AssertionError("Non-registry peer changed Application.Id")
        assert properties("Get", GLib.Variant("(ss)", key)) == (original,)
        print("Peer read Application.Id", original, "and was denied write access")
        return original
    finally:
        client.close_sync(None)


def exercise(process, desktop, events):
    def application(pid=process.pid):
        return next((a for a in children(desktop) if a.get_process_id() == pid), None)

    app = wait_for("registry Embed", application)
    assert app.get_role() == Atspi.Role.APPLICATION
    assert app.get_name() == "Mikui AT-SPI"
    assert app.get_toolkit_name() == "mikui"
    app_id = check_application_id(app)
    frame, = wait_for("first presentation", lambda: children(app))
    assert frame.get_role() == Atspi.Role.FRAME and frame.get_name() == app.get_name()
    group, = children(frame)
    assert group.get_role() == Atspi.Role.PANEL
    button, toggle, disabled, rebind, status = children(group)
    assert [n.get_name() for n in children(group)] == [
        "Increment", "Toggle counter", "Unavailable", "Rebind increment", "Count 0"
    ]
    assert status.get_role() == Atspi.Role.LABEL
    assert button.get_role() == Atspi.Role.PUSH_BUTTON
    assert button.get_parent().path == group.path and button.get_index_in_parent() == 0
    assert button.get_application().path == app.path
    assert button.get_n_actions() == 1 and button.get_localized_name(0) == "press"
    assert not button.do_action(1) and not button.do_action(-1)
    assert "Action" not in disabled.get_interfaces() and not disabled.grab_focus()
    assert not disabled.get_state_set().contains(Atspi.StateType.ENABLED)
    assert button.get_state_set().contains(Atspi.StateType.FOCUSABLE)
    rect = button.get_extents(Atspi.CoordType.WINDOW)
    assert rect.x >= 0 and rect.y >= 0 and rect.width > 0 and rect.height > 0
    local = toggle.get_extents(Atspi.CoordType.PARENT)
    assert local.y >= rect.height
    screen = button.get_extents(Atspi.CoordType.SCREEN)
    assert screen.x == screen.y == -(2**31)
    print("Discovered", app.get_name(), button.path, rect.x, rect.y, rect.width, rect.height)

    assert button.grab_focus()
    wait_for("focus", lambda: button.get_state_set().contains(Atspi.StateType.FOCUSED))
    wait_for("focus event", lambda: ("object:state-changed:focused", button.path, 1) in events)
    assert button.do_action(0)
    wait_for("increment", lambda: status.get_name() == "Count 1")
    wait_for("announcement", lambda: ("object:announcement", status.path, "Count 1") in events)
    assert children(group)[0].path == button.path
    assert rebind.do_action(0)
    wait_for("replacement", lambda: children(group)[0].path != button.path)
    replacement = children(group)[0]
    retired(button)
    assert replacement.do_action(0)
    wait_for("new handler", lambda: status.get_name() == "Count 3")
    assert toggle.do_action(0)
    wait_for("removal", lambda: group.get_child_count() == 4)
    retired(replacement)
    assert toggle.do_action(0)
    wait_for("reinsertion", lambda: group.get_child_count() == 5)
    restored = children(group)[0]
    assert restored.path not in (button.path, replacement.path)
    assert restored.get_name() == "Increment"
    assert ("object:children-changed:remove", group.path, button.path) in events
    assert ("object:children-changed:add", group.path, restored.path) in events
    print("Focus, Press, announcement, replacement and retirement passed")

    # The first registry assignment can be zero, the bridge's initial value.
    # Check two simultaneous applications so a setter that always denies fails.
    other = subprocess.Popen([sys.argv[1]])
    try:
        second = wait_for("second Embed", lambda: application(other.pid))
        assert check_application_id(second) != app_id
        subprocess.run(["swaymsg", f"[pid={other.pid}]", "kill"], check=True)
        assert other.wait(timeout=10) == 0
        wait_for("second registry removal", lambda: not application(other.pid))
    finally:
        if other.poll() is None:
            other.terminate()
            other.wait(timeout=5)

    subprocess.run(["swaymsg", f"[pid={process.pid}]", "kill"], check=True)
    assert process.wait(timeout=10) == 0
    wait_for("registry removal", lambda: not application())
    retired(restored)
    print("Clean shutdown and registry removal passed")


def main():
    Atspi.init()
    events = []

    def record(event, *_):
        if event.type.startswith("object:children-changed"):
            detail = event.any_data.path
        elif event.type == "object:state-changed:focused":
            detail = event.detail1
        else:
            detail = event.any_data
        events.append((event.type, event.source.path, detail))

    listener = Atspi.EventListener.new(record)
    for kind in ("object:announcement", "object:state-changed:focused", "object:children-changed"):
        assert listener.register(kind)
    desktop = Atspi.get_desktop(0)
    process = subprocess.Popen([sys.argv[1]])
    try:
        exercise(process, desktop, events)
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=5)
        Atspi.exit()


if __name__ == "__main__":
    main()
