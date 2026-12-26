# Every overlay form, opened in a native window

For [#1357](https://github.com/mikbry/ui/issues/1357): the overlay components
and constructors of the library, each opened in a native window, so that none is
missed. The forms are those of the last table of
[the overlay accessibility report](../overlay-accessibility-1339/README.md).

## Reproduce

From the repository root:

```sh
cargo test -p mikui-graphics --lib every_overlay_form_is_opened_by_input -- --nocapture
```

The test is in `crates/graphics/src/app/shell_overlay_forms_tests.rs`. It fails
if a form of that table is missing from its list, or if a row it prints is not
in the table below.

## How each was opened

Input goes through the window's own pointer handler and through what its key arm
calls, with a virtual clock. The host is the test platform: no operating system
window was shown, and nothing here was looked at. "opens" means that text of the
overlay, absent before the input, is painted one second after it.

The mounted Navigation Menu and the mobile Sidebar are added to the window by
its host before the input, as they are no components of a view. The test platform
delivers no redraw, so for the view-controlled Tooltip the test rebuilds the
scene as the redraw would, and for the Toast it updates the frame after
`push_toast` in the same way.

| Overlay and form | Input | Result |
|---|---|---|
| Dropdown Menu | click on the trigger | opens |
| Dropdown Menu, submenu | click on the trigger, then on the row of the submenu | opens |
| Context Menu, `item` | right button on the trigger | opens |
| Context Menu, `entries` | right button on the trigger | opens |
| Menubar, `menu(MenubarMenu)` | Tab to the bar, then Enter | opens |
| Menubar, `dropdown(MenubarPanel)` | click on the trigger | opens |
| Navigation Menu, `NavigationMenu` | click on the trigger | opens |
| Navigation Menu, `mount_navigation_menu` | click on the trigger | opens |
| Select, `Select::new().option` | click on the field | opens |
| Select, `Select::native` | click on the field | opens |
| Combobox, default | Tab to the editor, then ArrowDown | opens |
| Combobox, `multiple` appearance | Tab to the editor, then ArrowDown | opens |
| Combobox, `popup` appearance | Tab to the editor, then ArrowDown | opens |
| Popover, `Popover::new` | click on the trigger | opens |
| Popover, `Popover::with_trigger` | click on the trigger | opens |
| Hover Card, `HoverCard::new` | pointer at rest on the trigger | opens |
| Hover Card, `with_trigger` with `open_on_press` | click on the trigger | opens |
| Hover Card, `with_trigger`, hover or focus | pointer at rest on the trigger | opens |
| Tooltip, `description` | pointer at rest on the trigger | opens |
| Tooltip, `shortcut` | pointer at rest on the trigger | opens |
| Tooltip, `new().trigger` | Tab to the trigger | opens |
| Tooltip, host-controlled `visible` | click on a button whose view then sets `visible` | opens |
| Dialog | click on the trigger | opens |
| Alert Dialog, no size | click on the trigger | opens |
| Alert Dialog, `size` | click on the trigger | opens |
| Sheet (`WgpuSheet`, host-driven; no tree builder) | none: no component of a view makes one | not run |
| Drawer, modal | click on the trigger | opens |
| Drawer, not modal | click on the trigger | opens |
| Toast | click on a button; the host, told by its handler, calls `push_toast` | opens |
| Mobile Sidebar | click on its trigger | opens |

## The one that was not run

Sheet: `WgpuSheet` is painted by a host that drives it. No component of a view
makes one, and a window has no input that could open one, so nothing is said here
about whether it opens.

A toast is data of the host: a handler of a view cannot reach the window's
`push_toast`. For that row the button's handler records the click, and the test,
as the host, calls `push_toast`.
