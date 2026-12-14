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

## WGPU and Console

`mikui_wgpu::components::WgpuNavigationMenu` paints into host-provided scene bounds. Route local focus, key, and pointer input through the owner. Use its typed activation to dispatch navigation in the host. The projection uses a row in wide bounds and stacks controls in compact bounds. The scene projection leaves retained AppTree and macOS accessibility integration for the WGPU host.

`mikui_console::navigation_menu::ConsoleNavigationMenu` paints a vertical list in host-provided terminal cells. It scrolls the visible rows with focus, handles left-button input when the host enables mouse reporting, and returns typed link activations. The host owns raw mode, terminal restoration, and focus beyond the surface.

```sh
cargo run --locked -p native-showcase -- --navigation-menu
cargo run --locked -p console-showcase --bin console-showcase -- --navigation-menu
```

After building the Console Showcase, run its real PTY regression.

```sh
python3 crates/console/tests/navigation_menu_pty.py target/debug/console-showcase
```
