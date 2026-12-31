# Responsive Sidebar

`mikui_core::headless::Sidebar` (`HeadlessSidebar` in the prelude) stores the physical edge and independent
desktop and mobile expansion values. It defaults to an expanded left desktop
panel and a closed mobile panel. Hosts select the current presentation with
`set_mode` and update its expansion with `set_open`.

`mikui_web::sidebar::WebSidebar` takes the document's shared
`WebDialogLayer`, a mounted scope, an HTML button inside that scope, a
navigation label, and caller-supplied content. Give the scope's main child
`flex: 1; min-width: 0` so it fills the space released by desktop collapse.
Set `--sidebar-width` and `--sidebar-width-mobile` on the scope to override
the default widths of 16rem and 18rem.

Below 768 CSS pixels, the Sidebar uses a labelled native modal with the
shared Dialog behavior for Tab, Escape, backdrop dismissal and focus return.
The same navigation element moves between desktop and mobile, and the button
keeps pointing to it via `aria-controls`. Its descendants retain their node
identity, values and listeners. Focus follows a moved control when it remains
available, or returns to the live button if the control becomes hidden.

Cmd+B or Ctrl+B toggles the Sidebar when focus is in its scope and the button
can act. Editable controls and other modal or Sidebar scopes retain the
keystroke. Keep the owner alive while mounted. Dropping it closes and removes
the modal, detaches the navigation, and restores the button's attributes.

See the [Web Showcase](../examples/web-showcase/README.md#sidebar-browser-check)
for left and right examples and the Chromium interaction probe.

## Native WGPU

Add a `mikui::graphics::WgpuSidebar` as a child of a `mikui::Window`. With the
Graphics renderer's own `Mikui`, install
`mikui_graphics::sidebar::WgpuSidebar` with `with_sidebar`.
Below 768 logical pixels, the panel opens as a modal drawer. Opening moves
focus to **Close sidebar**. When a nested Navigation Menu disclosure has
focus, Escape closes the disclosure and returns focus to its trigger.
The next Escape closes the drawer and restores focus to **Show sidebar**.

Menubar popups inside the drawer remain interactive beyond its edge.
While a popup is open, Cmd+B and Ctrl+B leave the Sidebar in place.
Ctrl, Cmd or Alt with Escape leaves the popup open and focus unchanged,
even if you release the modifier while holding Escape. Shift alone does
not change how Escape works. Selecting a command or pressing Escape closes
the popup and keeps focus on its trigger. Release Escape and press it again
to close the drawer. A press on the exposed backdrop closes the drawer
without activating the page underneath.

The opt-in macOS `AppKitAccessibility` owner routes Press on the toggle and
Close buttons through the same Sidebar state as keyboard and pointer input.
While the drawer is active, only the panel and its supported descendants
are published, including the visible commands of an open Menubar popup
where it extends beyond the panel. Run the foreground AppKit check on an
unlocked Mac to verify focus, Press, reopening and teardown on a presented
Metal surface.

```sh
cargo run --locked -p appkit-surface-probe --features accessibility --example accessibility -- --smoke
```

## Console

Run the Sidebar in the grouped Console Showcase. Add `--right` to dock it
on the right edge.

```sh
cargo run --locked -p console-showcase --bin console-showcase -- --sidebar
```

Tab, Shift+Tab and Up/Down move focus. Enter or Space toggles the Sidebar
or activates a destination. Escape closes an open panel and restores focus
to the trigger. Desktop focus can leave the Sidebar in either direction.
Below 56 terminal columns, the open panel covers the content, wraps focus
and closes on destination activation. Both presentations remember their
expansion independently. The same destinations and the host's content
survive collapse and resize.

`mikui_console::ConsoleSidebar` accepts stable destination IDs and a host
activation callback. Call `refresh` after resizing, paint host content in
`main_area`, then paint the Sidebar. Forward keyboard input with `key` or
controller input through `NavigationDelegate` when the Sidebar owns focus.
Use `focus_edge` to enter from an adjacent host control and `blur` when the
scope loses focus. An open narrow panel owns the background's input until
it closes. Call `suspend` when hiding the entire surface.

Run the terminal interaction test with the built showcase binary.

```sh
cargo build --locked -p console-showcase --bin console-showcase
python3 crates/console/tests/sidebar_pty.py target/debug/console-showcase
```
