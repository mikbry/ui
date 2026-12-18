# Navigation Menu

`NavigationMenu` models a navigation landmark with top-level links and groups of links. Positions are stable while the model lives. `NavigationTarget` identifies either a top-level control or a link within a group. A group with no links has no focus or activation target.

Only one group opens at a time. Horizontal menus preview groups on mouse hover. Clicking a previewed trigger keeps it open, and clicking the trigger again closes it. A focused panel stays open when the pointer leaves. Escape closes the panel and returns focus to its trigger if focus was on a panel link. Focus leaving the menu closes it.

Tab follows the visible controls and continues into the surrounding application. Arrow keys move among top-level controls along the layout axis, with horizontal movement reversed in RTL. Home and End go to the ends of the current list. Down or Up enters a horizontal disclosure at the first or last link. In a vertical menu, the inline-forward arrow enters a disclosure and the inline-backward arrow returns to its trigger. Up and Down move within open panels.

## DOM

Mount `mikui_web::navigation_menu::WebNavigationMenu` under an existing element, give it an accessible label, and retain the owner. Include `mikui_web::DEFAULT_COMPONENT_CSS` for the default styling. The component uses native navigation, lists, buttons, and links. Links use the application's destinations and native browser actions. Set `NavigationLink::current(true)` to mark the current page. Compact viewports stack the triggers and expand groups inline without recreating the links. Dropping the owner removes the markup and listeners.

The grouped Web Showcase includes LTR and RTL menus. After building it, run the trusted Chrome check from the repository root.

```sh
node examples/dialog-dom/check.mjs --navigation-menu
```

## Native WGPU

Mount a `mikui_graphics::components::WgpuNavigationMenu` with `WgpuApp::mount_navigation_menu` under a retained AppTree node. Give it an accessible label and handle navigation in the callback, which receives the original `NavigationTarget` and `NavigationLink`. The app routes pointer, keyboard, and Tab focus alongside surrounding controls. Wide bounds use a row, and compact bounds stack controls. A height class can bound the number of visible rows, which then follow focus.

Each trigger and link has a stable AppTree node across disclosure and layout changes. Removing the returned menu node removes the whole subtree. The opt-in macOS `AppKitAccessibility` owner exposes the navigation landmark, disclosure buttons, and links, with Focus and Press on visible enabled controls.

Hosts that own a scene can still paint the menu into supplied bounds and route its local input directly.

```sh
cargo run --locked -p native-showcase -- --navigation-menu
```

Inside a ScrollArea, AppKit attaches the landmark to the nearest published group or the content view. Controls remain children of the landmark. Their frames are clipped to the scroll viewport, and fully clipped controls are omitted.

On macOS, run the AppKit smoke to check the published landmark and exercise Focus and Press on a partially visible link.

```sh
cargo run --locked -p appkit-surface-probe --features accessibility --example accessibility -- --smoke
```

## Console

`mikui_console::navigation_menu::ConsoleNavigationMenu` paints a vertical list in host-provided terminal cells. It scrolls the visible rows with focus, handles left-button input when the host enables mouse reporting, and returns typed link activations. The host owns raw mode, terminal restoration, and focus beyond the surface.

```sh
cargo run --locked -p console-showcase --bin console-showcase -- --navigation-menu
cargo run --locked -p console-showcase --bin console-showcase -- --navigation-menu --retained
```

The retained presenter uses the same fitted rows as direct painting through
`ConsoleNavigationMenu::rows`. Run the real PTY regression for both presenters
after building the Console Showcase.

```sh
python3 crates/console/tests/navigation_menu_pty.py target/debug/console-showcase
```
