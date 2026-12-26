# What a screen reader is given while an overlay is open

Measurement for [#1339](https://github.com/mikbry/ui/issues/1339), before its
product steps, after each of the first six, and after the last one.

The sections from "Table" to "Not measured" record the state **before** that
step, measured at `1d3775cc843bcc9e342ed19df107956b1be108d5` plus test-only
changes. Each of the six numbered "After" sections records what one step
changed, as it was then. "After the last step", at the end, holds the final
table and says what is so now.

## Reproduce

On macOS, from the repository root:

```sh
# shared tree and Windows/Linux owner snapshot
cargo test -p mikui-graphics --lib overlay_accessibility -- --nocapture

# the same, plus the AppKit nodes
cargo test -p mikui-graphics --no-default-features --features appkit-host \
  --lib overlay_accessibility -- --nocapture --test-threads=1
```

Before the step a pass meant only that each case reached the state it records
(open and painted, or not opened). The tests now also assert the shared tree of
the overlays of the step, and there are more of them.
The surface is 800x600 at scale 1 (400x600 for the mobile Sidebar).

The records do not come from one frame. After the overlay is open, one more
frame of the unchanged app gives the shared tree and AppKit nodes, and the owner
runs another for the Windows/Linux snapshot. The test asserts that the painted
text and popup rectangles of both are the same as at the open.

## What was measured and what was read

| Column | How |
|---|---|
| macOS | Measured: the nodes `plan` returns. The hand-off to NSAccessibility and VoiceOver was not exercised. |
| Windows, Linux | Measured: the `NativeSnapshot` that `Owner::turn` makes after its `retain`, run on macOS. Read: how UIA and AT-SPI map it. |
| WebGPU canvas | Read only; no cell in this column was run. |
| Console | Read only; no cell in this column was run. |

## Functions named in the table

| Key | File under `crates/`, function |
|---|---|
| A | `graphics/src/app/appkit_accessibility.rs`, `plan` and `native_nodes`, over `graphics/src/app/overlay_accessibility.rs`, `placed_tree` (which starts from `native_accessibility_tree` in `graphics/src/app.rs`) |
| AM | `graphics/src/app/menubar/accessibility.rs`, `resolve` and `Request::apply` (presses and focus of the menu bar's parts; at the first measurement this was `Projection::project`) |
| W | `graphics/src/app/retained_accessibility.rs`, `Owner::turn`, then `graphics/src/app/windows_accessibility/mapping.rs`, `update` |
| L | `graphics/src/app/retained_accessibility.rs`, `Owner::turn`, then `graphics/src/app/linux_accessibility/mapping.rs`, `nodes` |
| CL | `web/src/canvas_links.rs`, `CanvasApp::sync_native_links` |

"no (A)" means the path ran, or was read, and holds nothing of the overlay's
content. "no (read)", in the other three columns, was read and not run. "not
opened" means no input opens that form on this renderer. "n/a" means the form
does not exist for that host.

A canvas "no" is about the overlay itself: a link inside any overlay, including
an Alert Dialog description link, is still published as an `<a>` element.

## Table

| Overlay and form | macOS | Windows | Linux | WebGPU canvas | Console |
|---|---|---|---|---|---|
| Dropdown Menu | partly (A) | partly (W) | partly (L) | no | no |
| Dropdown Menu, submenu | partly (A) | partly (W) | partly (L) | no | no |
| Context Menu, `item` | no (A) | no (W) | no (L) | no | no |
| Context Menu, `entries` | not opened | not opened | not opened | no | no |
| Menubar, `menu(MenubarMenu)` | partly (A, AM) | no (W) | no (L) | no | no |
| Menubar, `dropdown(MenubarPanel)` | partly (A) | partly (W) | partly (L) | no | no |
| Navigation Menu, `NavigationMenu` | partly (A) | partly (W) | partly (L) | partly (CL) | no |
| Navigation Menu, `mount_navigation_menu` | partly (A) | no (W) | no (L) | n/a | no |
| Select, `Select::new().option` | no (A) | no (W) | no (L) | no | no |
| Select, `Select::native` | no (A) | no (W) | no (L) | no | no |
| Combobox, default | partly (A) | no (W) | no (L) | no | no |
| Combobox, `multiple` appearance | partly (A) | no (W) | no (L) | no | no |
| Combobox, `popup` appearance | partly (A) | no (W) | no (L) | no | no |
| Popover, `Popover::new` | partly (A) | partly (W) | partly (L) | no | no |
| Popover, `Popover::with_trigger` | partly (A) | partly (W) | partly (L) | no | no |
| Hover Card, `HoverCard::new` | no (A) | no (W) | no (L) | no | no |
| Hover Card, `with_trigger` with `open_on_press` | partly (A) | partly (W) | partly (L) | no | no |
| Hover Card, `with_trigger`, hover or focus | not opened | not opened | not opened | no | no |
| Tooltip, `description` | not opened | not opened | not opened | no | no |
| Tooltip, `shortcut` | not opened | not opened | not opened | no | no |
| Tooltip, `new().trigger` (walker paints it) | no (A) | no (W) | no (L) | no | no |
| Tooltip, host-controlled `visible` | no (A) | no (W) | no (L) | no | no |
| Dialog | partly (A) | partly (W) | partly (L) | no | no |
| Alert Dialog, no size | partly (A) | partly (W) | partly (L) | no | no |
| Alert Dialog, `size` | partly (A) | partly (W) | partly (L) | no | no |
| Sheet (`WgpuSheet`, host-driven; no tree builder) | no (read) | no (read) | no (read) | no | no |
| Drawer, modal | partly (A) | partly (W) | partly (L) | no | no |
| Drawer, not modal | partly (A) | partly (W) | partly (L) | no | no |
| Toast | no (A) | no (W) | no (L) | no | no |
| Mobile Sidebar | partly (A) | partly (W) | partly (L) | no | no |

## What each "partly" lacks

"Background" is the page behind a modal.

"expanded" and the relation between a popup and its trigger were missing on
Windows and Linux for every overlay: `AccessNode` (`a11y/src/lib.rs`) and
`NativeNode` (`a11y/src/native.rs`) had no field for either, and the tree did
not hold them elsewhere.

| Overlay | macOS | Windows and Linux |
|---|---|---|
| Dropdown Menu | role (items are plain text in an unnamed group), action, state (disabled, checked, expanded), focused item, relation to the trigger | role, name on items (only their child text), action, state, focused item (focus reports the window), relation |
| Submenu | as above; "Nested" is published inside the parent group, with no group for the submenu | as above; the submenu is nested under its row, with no role |
| Menubar, `MenubarMenu` | role (triggers are disclosures, rows are buttons in a group), relation between popup and trigger | |
| Menubar, `MenubarPanel` | role, action and state (including expanded) for triggers and items (all plain text), focus, relation | action (the trigger is a button without Press), role and action of items (plain text), state, focus (window), relation |
| Navigation Menu, component | role and action (trigger and links are only text), state (expanded), bounds and name of the panel, relation | action (no Press on trigger or links), state (expanded), relation; the Link role maps to a generic container (Windows) or a panel (Linux) |
| Navigation Menu, mounted | relation between trigger and links (no panel node) | |
| Navigation Menu, canvas | only the links are elements: no trigger, state or panel | |
| Combobox | children (no option rows), bounds of the list; the highlighted option is only in the help text | |
| Popover, `new` | role, name (title is a child text), relation, expanded | role, name, relation; the `popover` node is dropped and its card's children remain |
| Popover, `with_trigger` | role (a group, not a dialog), relation, expanded | the same |
| Hover Card, press | role, name, relation, expanded | the same |
| Dialog | role, name, relation (the trigger node is absent), background scope | the same |
| Alert Dialog | role, name, relation (trigger absent), background scope | the same |
| Drawer, modal | role, name, relation, background scope | the same |
| Drawer, not modal | role, name, state (expanded), relation | the same |
| Mobile Sidebar | role, name, relation (the trigger is out of scope while open) | role, name, background scope; the panel node is dropped and its children remain |

## Facts behind the cells

### The shared tree

`native_accessibility_tree` fed both owners. Its bounds were layout boxes, not
clipped; the Windows/Linux host bounds were clipped frames (a submenu row is
118x28 in the tree and 118x26 at the host). It already held the panel and
content for: Dropdown Menu and its
submenu, `MenubarPanel`, Navigation Menu (both forms), both Popover forms, the
`open_on_press` Hover Card, Dialog, both Alert Dialog forms, Drawer and mobile
Sidebar.

It did not hold:

- the popup of a Context Menu or of a `MenubarMenu` (painted from host state);
- the option rows of a Select or a Combobox;
- the card of `HoverCard::new`, the automatic or host-controlled Tooltip, or a
  Toast.

A Select was one `ComboBox` node with no name (not even the `Select::native`
label), no expanded state and no options. Its box was the trigger alone for
`Select::native`, whose list was painted outside it, and trigger plus rows for
`Select::new().option`. `walk.frames` had no frame for either.

Menu rows were `Generic` views without name, disabled state, checked state or
action. A Dialog or Drawer panel was `Generic` without a name. The Drawer
builder stored `role`, `aria-label` and `aria-modal` as `ElementAttributes`
(`core/src/components/drawer.rs`, `Drawer::lower_parts`), and
`runtime/src/semantics.rs`, `tree_access_semantics`, did not read those for a
View.

### Focus

`focus_order()` held only the overlay's controls for Dialog, both Alert
Dialog forms, the modal Drawer and the mobile Sidebar. It did not enter a
Context Menu or `MenubarMenu` popup: there it kept the trigger and the page's
controls, and the popup tracked its own highlight.

The shared tree's focus order did not match it, in both directions:

- in `focus_order()` but not focusable in the tree: Dropdown Menu rows, the
  submenu trigger row, the `MenubarMenu` bar, and the Context Menu and
  `HoverCard::new` triggers;
- numbered in the tree but not in `focus_order()`: the background controls of
  Dialog, both Alert Dialog forms and the modal Drawer (and of the mobile
  Sidebar when the root is the tree root), the group of `Popover::with_trigger`,
  and the Combobox, which had two stops (combo box and editor) for one.

With a `MenubarPanel` open the focused node was the panel, which was not in
`focus_order()`. The Windows/Linux snapshot reported the window as focused
whenever the focused node was not a `Button` with a press route.

### Values and host role mapping

The test printed the values `plan` attached to nodes: the heading level of a
title, and a Combobox marker on the Combobox node. Read from the host mappings:
Windows kept headings with their level and mapped Link and other unlisted roles
to a generic container (`mapping.rs`, `update`); Linux mapped headings to labels
without a level, and Link, Group and other unlisted roles to a panel
(`linux_accessibility.rs`, `nodes`).

### Background of a modal

- macOS: only the mobile Sidebar was scoped (`plan` passed `sidebar_modal()` as
  the root). For Dialog, Alert Dialog and Drawer the background was still
  published, without focus or press.
- Windows and Linux: the background was published for every modal, without
  actions.

### Windows and Linux `retain`

`Owner::turn` kept only View, Card, ScrollArea, Text, Image, Icon, Button and
`progress` nodes. So every other Custom node was dropped (Select, Combobox,
Menubar, Popover panel, sidebar panel, mounted Navigation Menu, the Context
Menu, Hover Card and dialog triggers), and so was every TextField, including the
Combobox editor, open or closed.

### Forms no input opens here

- Context Menu `entries`: a secondary press opened nothing.
  `core/src/components/context_menu.rs`, `read_trigger_state`, accepts only
  `context_menu_trigger`, not `rich_context_menu_trigger`.
- Hover-timed previews (`Tooltip::description`, `Tooltip::shortcut`,
  `HoverCard::with_trigger` without `open_on_press`): keyboard focus, pointer
  rest and a later clock left the panel without a frame.
  `grep -rn "update_preview\|update_hover_anchor" crates/graphics/src` found,
  at that time, only tests in `walker/fixed_layers.rs`; the callers are in
  `crates/web`.
  `core/src/components/overlay/hover.rs`, `activate`, opens on press only with
  `open_on_press`.

The `multiple` and `popup` Combobox appearances gave the same records as the
default on this renderer.

### WebGPU canvas (read)

Search:

```sh
grep -rnE '"(role|aria-[a-z]+)"|set_attribute\(|create_element\(' \
  crates/web/src/canvas.rs crates/web/src/canvas crates/web/src/canvas_links.rs
grep -rnic toast crates/web/src/canvas.rs crates/web/src/canvas
```

The canvas host does not use `mikui-a11y`. What it publishes is: `role`,
`aria-label` and `aria-multiline` on the canvas for a focused, explicitly named
text editor (`canvas/editor_semantics.rs`, `project_editor_semantics`; a
Combobox editor carries no explicit name from the component); file inputs
(`canvas/file_input.rs`); real `<a>` elements for links
(`canvas_links.rs`); and unnamed focus sentinels (`canvas.rs`,
`make_focus_sentinel`). Nothing else describes an overlay, and `canvas*` never
mentions a toast. The DOM components in `crates/web` are not this host.

The mounted Navigation Menu is "n/a" because only `crates/graphics` can mount
it: `grep -rn "mount_navigation_menu\|navigation_control" crates --include='*.rs'`
finds nothing outside that crate.

### Console (read)

Search:

```sh
grep -rnE 'mikui_a11y|accesskit|AccessSemantics|access_semantics|accessib|[Ss]creen.?[Rr]eader|\baria-' \
  crates/console/src crates/console/Cargo.toml
```

The console renderer does not depend on `mikui-a11y` and publishes no
accessibility tree. It uses runtime semantics and `aria-*` attributes to choose
the text it prints. "no" in its column means that nothing is published to an
accessibility API; what a terminal screen reader reads from the printed text was
not examined.

### Sheet (read)

`crates/graphics/src/sheet.rs` states that `WgpuSheet` owns no accessibility
tree. It paints into a host's `Scene` and is not part of the `AppTree`, so it
was not measured. Its header names native and WebGPU hosts; the console has its
own host-driven `ConsoleSheet` (`console/src/sheet.rs`).

## Not measured

- Bounds after the page or an overlay is scrolled, or after an overlay is moved
  to stay inside the window.
- UIA and AT-SPI on a real bus, and any screen reader.
- The canvas and Console at run time.
- `WgpuSheet`, and the Drawer, dialog and toast routes a host drives through
  `InputRouter`.
- A submenu of a `MenubarPanel`, nested modals, right-to-left layouts.
- The state after an overlay closes.

## After the first product step

The shared tree now describes Dropdown Menu and its submenu, Context Menu, both
Menubar forms, both Select forms and Tooltip, and it is scoped to the open
modal. AppKit publishes it. The listings are asserted in
`crates/graphics/src/app/overlay_accessibility_expected.rs`; relations, bounds
and presses in `overlay_accessibility_contract_tests.rs` and
`appkit_accessibility/overlay_tests.rs`.

"yes" means role, name, state, action and painted bounds are in the nodes
`plan` returns. `crates/native/tests/macos_window_owner.rs` reads the menu,
list, pop-up button and help tag roles back from a real window. No screen
reader was run. Rows not listed here are as before,
and so are the canvas and Console columns.

| Overlay and form | macOS before | macOS after | Windows and Linux before | Windows and Linux after |
|---|---|---|---|---|
| Dropdown Menu and submenu | partly | yes | partly | partly: rows are named labels without a menu role or action |
| Context Menu, `item` | no | yes | no | no |
| Context Menu, `entries` | not opened | not opened | not opened | not opened |
| Menubar, `menu(MenubarMenu)` | partly | yes | no | no |
| Menubar, `dropdown(MenubarPanel)` | partly | yes | partly | partly: as Dropdown Menu |
| Select, `Select::native` | no | yes | no | no |
| Select, `Select::new().option` | no | partly: no name, the builder has none | no | no |
| Tooltip, `new().trigger` | no | yes | no | partly: the control has the text as its description |
| Tooltip, host-controlled `visible` | no | yes; it has no control to describe | no | no |
| Tooltip, `description` and `shortcut` | not opened | not opened | not opened | not opened |
| Dialog, both Alert Dialog forms, modal Drawer | partly | partly: background left out; no dialog role or name | partly | partly: the same |
| Mobile Sidebar | partly | partly: no dialog role or name | partly | partly: background left out; the panel node is still dropped, no role or name |

Limits of this step:

- A row that a popup has scrolled out of view is absent from the tree. A
  trigger or menu bar with nothing painted stays in it, with empty bounds, so
  that the focus order holds; AppKit does not publish it.
- AppKit: the checked state of a menu item is its value (0 or 1), not a menu
  mark character. The controls relation has no AppKit attribute. A Select
  option is static text in a list, with its selected state.
- The keyboard focus order of the tree equals `focus_order()`. The highlighted
  row is the `active` element of its popup and trigger, and is reported as
  focus on AppKit.
- At this step, Windows and Linux did not publish painted rows and had no menu
  or tooltip roles.
- Not covered: Combobox, Hover Card, Toast, and the roles of Dialog, Alert
  Dialog, Drawer, Popover and Sidebar.

## After the second product step

The shared tree now also describes Combobox (all three appearances), Toast and
`HoverCard::new`, and AppKit publishes them. The listings are asserted in
`overlay_accessibility_expected.rs`; geometry, focus, clipping and hidden
owners in `overlay_accessibility_step_tests.rs` and
`overlay_accessibility_clip_tests.rs`; presses in
`appkit_accessibility/overlay_tests.rs`. The real-window test
`crates/native/tests/macos_window_owner.rs` reads back the combo box and its
value, and a group with its button. No screen reader was run. The canvas and
Console columns are as before.

| Overlay and form | macOS before | macOS after | Windows and Linux before | Windows and Linux after |
|---|---|---|---|---|
| Combobox, default | partly | yes | no | no |
| Combobox, `multiple` appearance | partly | yes; this renderer paints no chips | no | no |
| Combobox, `popup` appearance | partly | yes | no | no |
| Hover Card, `HoverCard::new` | no | yes | no | no |
| Toast | no | yes; no announcement | no | no |

What each one is:

- Combobox: one focus stop, the editor, with its value, expanded state and, when
  open, its list. The list holds the painted rows, or the empty message as text.
  The highlighted row is the `active` element; on AppKit the focus stays on the
  editor while it is on screen, and the editor's help names the row. With the
  editor clipped away, the row, or else the list, is reported as focused. Pressing a row runs the
  component's own selection.
- Hover Card: the trigger has the expanded state and controls a group that holds
  the painted text. The trigger cannot be pressed. The names come from the
  component's state, since it declares none on its elements. With the focused
  trigger clipped away, the card is reported as focused.
- Toast: a status named by its message, with the severity as its description and
  the painted buttons as children: "Mark read" (the row itself, while unread),
  "Minimise" or "Restore", and "Dismiss". These names and the severity words are
  derived by the graphics host. They take no focus. `role="alert"` on the
  viewport element makes it an alert; the viewport does not declare it itself.
  `role="alert"` changes a role only on a component's own element, so the
  Questionnaire error text is published as before.
- Behind a modal: the painted toasts take the pointer above a modal Drawer, so
  they are published there. A Dialog, an Alert Dialog and the mobile Sidebar
  paint no toast over themselves, so none is published.

Limits of this step:

- This renderer paints no chips, chip remove buttons, clear button, group
  headings or option descriptions for a Combobox, so none is published.
- A Combobox inside a Dialog is published closed: this renderer opens no list
  while a Dialog is open.
- AppKit has no announcement of a new toast. The native window class posts only
  layout, value and focus changes.
- At this step, Windows and Linux published none of the parts and had no roles
  for them.
- Not covered: the roles of Dialog, Alert Dialog, Drawer, Popover and Sidebar,
  Navigation Menu, and `HoverCard::with_trigger`.

## After the third product step

The panels made of nodes are now described: Dialog, both Alert Dialog forms,
Drawer, mobile Sidebar, both Popover forms, `HoverCard::with_trigger` with
`open_on_press` and both Navigation Menu forms. The listings are asserted in
`overlay_accessibility_expected.rs`; geometry, focus, clipping, hidden owners
and leaving in `overlay_accessibility_panel_tests.rs`; presses and refusals in
`appkit_accessibility/overlay_tests.rs`. The real-window test
`crates/native/tests/macos_window_owner.rs` reads back the dialog and alert
dialog groups. No screen reader was run. The canvas and Console columns are as
before.

| Overlay and form | macOS before | macOS after | Windows and Linux before | Windows and Linux after |
|---|---|---|---|---|
| Dialog | partly | yes | partly | partly: the shared tree has the role, name and description; relations are not mapped |
| Alert Dialog, both forms | partly | yes | partly | partly: the same |
| Drawer, modal and not | partly | yes | partly | partly: the same |
| Mobile Sidebar | partly | yes | partly | partly: the panel node is still dropped |
| Popover, `new` | partly | yes | partly | partly: the panel node is still dropped |
| Popover, `with_trigger` | partly | yes | partly | partly: as Dialog |
| Hover Card, `with_trigger` with `open_on_press` | partly | yes: a named group, not a dialog | partly | partly |
| Navigation Menu, component | partly | yes; its links have no press | partly | partly: unchanged roles for links |
| Navigation Menu, mounted | partly | yes; there is no panel node, so a trigger controls the menu | no | no |

What holds for them:

- A panel is named by its visible title and described by its visible
  description. A panel without a title has no name, except that a
  `Popover::with_trigger` without a title and a preview without a heading keep
  the label their component declares. Dialog and Alert Dialog declare no
  attributes, so the graphics host reads their role and texts from their state.
  The title stays a heading child, also in the Alert Dialog with no size, which
  draws it as plain text.
- A trigger says whether it is open and, while open, controls its panel. A
  trigger behind an open modal is out of scope, as the page is.
- A preview trigger whose button has no handler is pressable and, as before, is
  not a keyboard focus stop.
- Behind a modal the page is left out. Behind a Popover, a preview, a Navigation
  Menu or a Drawer that is not modal it stays.
- A panel whose trigger has left the screen stays published, and focus is still
  reported. `Popover::new` paints nothing once its trigger is off screen, so it
  publishes nothing then.
- A request made between a change of content and the next frame is refused as
  stale, and works from the next frame.
- A Dialog under an owner that is `hidden` is still painted by this renderer;
  the tree publishes nothing of it.
- A click on a Navigation Menu link does nothing on this renderer, so no press
  is offered.
- Inspection by position now returns the topmost painted element: the host
  passes the paint order with the nodes.

Limits of this step:

- At this step, Windows and Linux mapped neither the new relations nor painted
  rows.
- AppKit has no notification of a dialog appearing beyond the layout change the
  native window class already posts.
- At this step, a form that no input opens on this renderer was as before.

### Sheet

`WgpuSheet` paints into a `Scene` that a host drives. It has no node in the app
tree, so it publishes nothing, and this work does not change it. An application
tree that wants a panel on a side uses `Drawer::side` with `Edge::Left` or
`Edge::Right`, which is described as every other Drawer is.

## After the fourth product step

The owner that Windows and Linux share
(`graphics/src/app/retained_accessibility.rs` and its `publication.rs`) now
publishes every element of an open overlay from the shared tree, painted parts
included, and runs focus and press through `graphics/src/app/native_routes.rs`,
which the AppKit owner uses too. Each listing is compared with the owner's
snapshot (`overlay_accessibility_host_checks.rs`); states, actions, refusals and
handlers are asserted in `overlay_accessibility_host_tests.rs`. These are tests
of the portable owner, run on macOS. No UIA or AT-SPI bus and no screen reader
was run, and the Linux host was not compiled.

| Overlay and form | Windows and Linux before | Elements, painted bounds | Focus and actions | Own roles, states, relations |
|---|---|---|---|---|
| Dropdown Menu and submenu | partly: rows are named labels without a menu role or action | yes | yes | not yet |
| Context Menu, `item` | no | yes | yes | not yet |
| Menubar, `menu(MenubarMenu)` | no | yes | yes | not yet |
| Menubar, `dropdown(MenubarPanel)` | partly | yes | yes | not yet |
| Select, `Select::native` | no | yes | yes | not yet |
| Select, `Select::new().option` | no | yes | yes | not yet |
| Combobox, all three appearances | no | yes | yes | not yet |
| Popover, `new` | partly: the panel node was dropped | yes | yes | not yet |
| Popover, `with_trigger` | partly | yes | yes | not yet |
| Hover Card, `HoverCard::new` | no | yes | yes | not yet |
| Hover Card, `with_trigger` with `open_on_press` | partly | yes | yes | not yet |
| Tooltip, `new().trigger` | partly: only the description of its control | yes | yes; nothing to press or focus, as on macOS | not yet |
| Tooltip, host-controlled `visible` | no | yes | yes; nothing to press or focus, as on macOS | not yet |
| Dialog | partly | yes | yes | not yet |
| Alert Dialog, both forms | partly | yes | yes | not yet |
| Drawer, modal and not | partly | yes | yes | not yet |
| Mobile Sidebar | partly: the panel node was dropped | yes | yes | not yet |
| Toast | no | yes | yes; a toast takes no focus | not yet |
| Navigation Menu, component | partly | yes | yes; no press on its links, as on macOS | not yet |
| Navigation Menu, mounted | no | yes | yes; no press on its links, as on macOS | not yet |

What holds for them:

- Until the hosts had their own mappings (the next two steps), an element
  showed under a fallback role. Menu rows, options and tooltips were labels;
  buttons, links and the combo box were buttons; popups, dialogs, toasts and the
  rest were groups (Windows) or panels (Linux). Status and Alert did not
  announce by themselves.
- Expanded, checked, selected, the value of a combo box and the relations
  (controls, active, described-by) were in the snapshot or the shared tree and
  not mapped at this step.
- An element with nothing painted is published only if it holds the reported
  focus or something below it is published.
- As on macOS, the text below a button or link made of a view is left out, and
  so are the layout boxes inside a menu, the scroll area of a menu among them.
  Unlike on macOS, a submenu does not hang from the item that opens it: it
  follows that item inside the parent menu.
- Focus on a control with no element here is reported on the nearest published
  element that holds it, which offers no Focus action.
- A focus request can move a menu bar's Tab stop.
- Keys: these hosts route Tab, Enter, numpad Enter and Space to the app
  (`Owner::keyboard`). Arrow keys and Escape are not routed, so they do not
  move in or close an open menu or list there.
- Page controls without a mapping stay out, also inside a dialog, drawer or
  popover: text fields and text areas other than a Combobox editor, checkbox,
  switch, radio group, slider, chart, table and other custom controls.

## After the fifth product step

Windows now gives the elements of the fourth step their own UIA control types,
patterns, properties, relations and events. What each element says and what a
request on a pattern does is decided in
`graphics/src/app/retained_accessibility/elements.rs` and tested on every
platform: `overlay_accessibility_uia_tests.rs` compares each element of the
listed forms, open, with `overlay_accessibility_uia_expected.txt`. The AccessKit
nodes (`windows_accessibility/mapping_tests.rs`) and the COM providers
(`windows_accessibility/subclass/tests.rs`) are tested on Windows only, in the CI
job `windows-uia`. No screen reader was run. Linux and macOS are as before.

| Overlay and form | Windows before | Windows after |
|---|---|---|
| Dropdown Menu and submenu | fallback roles | Menu and MenuItem; a checkbox row is a CheckBox with Toggle, a radio row a RadioButton with SelectionItem; trigger and submenu row have ExpandCollapse and ControllerFor; MenuOpened and MenuClosed |
| Context Menu, `item` | fallback roles | Menu and MenuItem; the target says it is open and controls the menu; Expand and Collapse on it are not supported, as it has no press |
| Menubar, `menu(MenubarMenu)` | fallback roles | MenuBar, Menu and MenuItem; a trigger has ExpandCollapse and ControllerFor |
| Menubar, `dropdown(MenubarPanel)` | fallback roles | as Menubar, with rows as in Dropdown Menu |
| Select, `Select::native` | fallback roles | ComboBox with ExpandCollapse, a read-only Value and ControllerFor; List with Selection, ListItem with SelectionItem |
| Select, `Select::new().option` | fallback roles | the same; it still has no name |
| Combobox, all three appearances | fallback roles | ComboBox with ExpandCollapse state and a read-only Value; List and ListItem; focus is reported on the highlighted option (active descendant); Expand and Collapse are not supported, as the editor has no press |
| Popover, `new` and `with_trigger` | fallback roles | a dialog: Window control type and IsDialog; the trigger has ExpandCollapse and ControllerFor |
| Hover Card, `HoverCard::new` | fallback roles | Group; the trigger says it is open and controls it; Expand and Collapse are not supported |
| Hover Card, `with_trigger` with `open_on_press` | fallback roles | Group; the trigger has ExpandCollapse and ControllerFor |
| Tooltip, `new().trigger` and host-controlled `visible` | fallback roles | ToolTip; ToolTipOpened and ToolTipClosed; with a control, DescribedBy |
| Dialog and Alert Dialog, all forms | fallback roles | Window control type and IsDialog |
| Drawer, modal and not | fallback roles | the same; the trigger of a Drawer that is not modal refuses Collapse |
| Mobile Sidebar | fallback roles | the same; its trigger has ExpandCollapse |
| Toast | fallback roles | Status (StatusBar control type, polite) or Alert (assertive), announced when it appears and when its text changes |
| Navigation Menu, both forms | fallback roles | Group with the Navigation landmark; Hyperlink links; a trigger has ExpandCollapse and ControllerFor |

What holds for them:

- A pattern is offered only where the element has its state, and each of its
  methods checks the live element again. Invoke stays wherever there is a press.
- Expand and Collapse run the press only where that changes the state. Collapse
  refuses a submenu row, the trigger of a Drawer that is not modal and the
  trigger of a mounted Navigation Menu panel that only a hover opened, whose press does
  not close.
- Selected means chosen, never highlighted. Select, AddToSelection and
  RemoveFromSelection refuse what the control cannot do. Whether another option
  is chosen, and whether one must stay chosen, come from the component's
  committed choice, so an option with no element counts.
- A new choice raises a SelectionItem event on its row. When choosing closes
  the list, no row is left and no SelectionItem event is valid on a combo box,
  so only its Value change is raised. Opening or scrolling a list raises none.
- A Combobox with the `multiple` appearance says it can hold several choices;
  Select is refused while another option is chosen.
- A radio row has no selection container: which rows of a menu form one group
  is not known outside the component, so a menu has no Selection pattern.
- IsSelectionRequired is true of a list that holds one choice and has one.
- A closed menu or tooltip has no element left to raise from, so MenuClosed and
  ToolTipClosed are raised on the nearest element that held it, or the window.
- Inspection by position returns the topmost painted element, from the paint
  order of the published frame.
- A heading has its level from 1 to 9.

Limits of this step:

- Value is read-only: these hosts route no key or text input that changes a
  Combobox editor. This is a gap of the host, not of the component.
- There is no Window pattern: the shared tree has no route that closes a dialog
  and not every value of the pattern is known.
- A chosen option that its list has scrolled out of view has no element, so
  GetSelection does not return it.
- Linux mapped none of this at this step.

## After the sixth product step

Linux now gives the same elements their AT-SPI roles, states, relations,
selection and events. The decisions are those of Windows, taken once in
`retained_accessibility/elements.rs`; `linux_accessibility/mapping.rs`
translates them to AT-SPI and `linux_accessibility/bridge.c` serves them.
`overlay_accessibility_atspi_tests.rs` compares each element of the listed
forms, open, with `overlay_accessibility_atspi_expected.txt`, on every
platform. The D-Bus objects and signals are tested by
`linux_accessibility/bridge_tests.c`, which needs a D-Bus daemon and runs in CI.
No screen reader was run.

| Overlay and form | Linux before | Linux after |
|---|---|---|
| Dropdown Menu and submenu | fallback roles | menu and menu item; a checkbox row is a check menu item and a radio row a radio menu item, checkable and checked; trigger and submenu row are expandable, have a popup and are controller for their menu |
| Context Menu, `item` | fallback roles | menu and menu item; the target says it is open and controls the menu; it has no press |
| Menubar, `menu(MenubarMenu)` | fallback roles | menu bar, menu and menu item; a trigger is expandable and controller for its menu |
| Menubar, `dropdown(MenubarPanel)` | fallback roles | as Menubar, with rows as in Dropdown Menu |
| Select, `Select::native` | fallback roles | combo box, expandable, with `valuetext`, controller for its list box; list items are selectable and selected; the list box has Selection |
| Select, `Select::new().option` | fallback roles | the same; it still has no name |
| Combobox, all three appearances | fallback roles | combo box, expandable, with `valuetext`; list box and list items; focus is reported on the highlighted option, which is not selected by that |
| Popover, `new` and `with_trigger` | fallback roles | dialog; the trigger is expandable and controller for it |
| Hover Card, `HoverCard::new` | fallback roles | panel; the trigger says it is open and controls it |
| Hover Card, `with_trigger` with `open_on_press` | fallback roles | panel; the trigger is expandable and controller for it |
| Tooltip, `new().trigger` and host-controlled `visible` | fallback roles | tool tip; with a control, described by |
| Dialog | fallback roles | dialog, modal |
| Alert Dialog, both forms | fallback roles | alert, modal, as Core-AAM says |
| Drawer, modal and not | fallback roles | dialog, modal only when the page behind is left out |
| Mobile Sidebar | fallback roles | dialog, modal; its trigger is expandable |
| Toast | fallback roles | status bar (polite) or notification (assertive), with one announcement when it appears and when its text changes |
| Navigation Menu, both forms | fallback roles | landmark with `xml-roles` `navigation`, links; a trigger is expandable and controller for what it opened |

What holds for them:

- Headings have the heading role and a `level` attribute, and images the image
  role, inside overlays and on the page. Other page controls are as before.
- A trigger has a popup when what it expands is a menu, a list or a dialog. The
  triggers of a preview and of navigation links are expandable without that.
- `GetRelationSet` gives controller for and controlled by, described by and
  description for, and labelled by where the tree has it. A relation to an
  element that the frame does not publish is left out.
- A list box has the Selection interface. SelectChild runs the press of an
  unselected row. The deselecting methods and SelectAll returned false at this
  step (deselecting is decided since the last step). A menu has no Selection
  interface, as which radio rows form a group is not known.
- Changes of a state, of a role and of a choice are signalled for elements that
  stay. Nothing is announced for the first presented frame of a window, and a
  frame that failed and is tried again announces nothing twice.
- `GetAccessibleAtPoint` and `Contains` answer for window and parent
  coordinates, from the paint order of the published frame. Nothing below an
  open modal is published, so nothing there is returned.

Limits of this step:

- The Text interface is not served: the caret is not in the snapshot. The text
  of a Combobox and the choice of a Select are the `valuetext` attribute only.
- The Value interface is not served.
- There is no reliable screen origin, so a point in screen coordinates finds no
  element.
- Keys and text are routed as before: arrow keys, Escape and typing do not
  reach a menu, list or Combobox on these hosts.
- A chosen option that its list has scrolled or filtered out of view has no
  element. NSelectedChildren and GetSelectedChild count the published rows only.
- A component Navigation Menu, or a Hover Card with `open_on_press`, also opens
  on hover where a host drives its timer, which this renderer does not. Whether
  such a panel is pinned cannot be read outside the core, so a host that drives
  the timer itself would see Collapse offered on a trigger whose press pins the
  panel.

## After the last step

### Every form, by host

"yes" means that what the host publishes holds the elements of the overlay, with
the code of the key. It does not mean that everything about them is said: the
limits of the steps above still hold. "no" means that the host publishes nothing
of the form. "no tree" means that the renderer publishes no accessibility tree
at all, for the page or for overlays, so nothing of an overlay is told there.
"not opened" means that no input opens the form on this renderer. "n/a" means
the form does not exist for that host. The keys are under "Functions named in
the table".

"host-opened" marks a form that no input opens on this renderer: it is in the
tree when the host application opens it with
`mikui_core::components::overlay::update_preview`.

The native columns are asserted by tests that run on macOS. No UIA or AT-SPI bus
and no screen reader was used for this table.

| Overlay and form | macOS | Windows | Linux | WebGPU canvas | Console |
|---|---|---|---|---|---|
| Dropdown Menu | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Dropdown Menu, submenu | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Context Menu, `item` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Context Menu, `entries` | not opened | not opened | not opened | no tree | no tree |
| Menubar, `menu(MenubarMenu)` | yes (A, AM) | yes (W, AM) | yes (L, AM) | no tree | no tree |
| Menubar, `dropdown(MenubarPanel)` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Navigation Menu, `NavigationMenu` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Navigation Menu, `mount_navigation_menu` | yes (A) | yes (W) | yes (L) | n/a | no tree |
| Select, `Select::new().option` | yes (A), no name | yes (W), no name | yes (L), no name | no tree | no tree |
| Select, `Select::native` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Combobox, default | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Combobox, `multiple` appearance | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Combobox, `popup` appearance | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Popover, `Popover::new` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Popover, `Popover::with_trigger` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Hover Card, `HoverCard::new` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Hover Card, `with_trigger` with `open_on_press` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Hover Card, `with_trigger`, hover or focus | yes (A), host-opened | yes (W), host-opened | yes (L), host-opened | no tree | no tree |
| Tooltip, `description` | yes (A), host-opened | yes (W), host-opened | yes (L), host-opened | no tree | no tree |
| Tooltip, `shortcut` | yes (A), host-opened | yes (W), host-opened | yes (L), host-opened | no tree | no tree |
| Tooltip, `new().trigger` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Tooltip, host-controlled `visible` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Dialog | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Alert Dialog, no size | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Alert Dialog, `size` | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Sheet (`WgpuSheet`, host-driven; no tree builder) | no | no | no | no tree | no tree |
| Drawer, modal | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Drawer, not modal | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Toast | yes (A) | yes (W) | yes (L) | no tree | no tree |
| Mobile Sidebar | yes (A) | yes (W) | yes (L) | no tree | no tree |

The canvas host still writes the elements listed under "WebGPU canvas (read)".
Among them a link, inside an overlay or not, is a real `<a>` element (CL). Such
an element tells nothing of the overlay that holds it. The two searches of that
section and the one of "Console (read)" were run again for this table and what
they state holds.

### What this step corrected

- Linux, deselecting. `DeselectChild` and `DeselectSelectedChild` run the press
  of a chosen row where the list can hold several choices, refuse on a list of
  one choice, and answer true without a press where the row is not chosen.
  `SelectAll` and `ClearSelection` still return false.
- Linux, events. An element that stays emits `AttributesChanged` when its
  `valuetext` or `level` attribute changes, with an empty string for a value
  that went away. It emits `StateChanged` `focusable` when gaining or losing the
  focus changes that state.
- Windows and Linux, the choice of a Select. Whether it changed is told by the
  value of the option, where the option has one that no other option of that
  Select has, and by its index and label otherwise. Options that are reordered
  or translated are no new choice. Combobox options have no value, so theirs are
  told by index and label.
- Windows and Linux, the choices of a Combobox are read by index, in option
  order and without duplicates.
- Panels opened by hover or focus. The Hover Card had no role; it is now a group
  that its trigger controls and says is open. Its
  trigger says on Windows whether the card is open, and refuses Expand and
  Collapse, since its press does neither.
  The `description` Tooltip was already described. A `shortcut` Tooltip was
  named with its key repeated ("Saves it S S S") and is now named "Saves it S".
- macOS. Two parts of `appkit_accessibility.rs` that no element reached were
  removed: the check for an open Popover panel and the arm for the trigger of
  a mounted Navigation Menu, both decided earlier by what the shared tree holds.

The portable corrections are tested in `overlay_accessibility_panel_tests.rs`,
`overlay_accessibility_uia_tests.rs` and `overlay_accessibility_atspi_tests.rs`.
The D-Bus methods and signals are tested in
`linux_accessibility/bridge_tests.c`, which runs in CI only.

### What stays out

- The canvas and Console renderers publish no accessibility tree.
- `WgpuSheet` has no node in the app tree.
- Context Menu `entries` open by no input on this renderer.
- Previews open by no input on this renderer; only a host opens them.
- The tree of a `shortcut` Tooltip holds the key's text at three nested depths,
  as the key's elements declare it. Its name has it once.

### Host code that still knows about overlays

| Code, under `crates/graphics/src/app/` | What it does | Why it stays |
|---|---|---|
| `appkit_accessibility.rs`, `overlay_role` | gives a role of the shared tree its AppKit role and value; reads `data-slot` for navigation and the Select trigger's label | maps a role; the shared tree holds no Select value, and `elements.rs` reads the same label |
| `appkit_accessibility.rs`, `native_nodes` | a menu holds its items, not its layout boxes; a submenu hangs from its item; panel bounds and the arm for popover and sidebar panels; popups and help tags are not pressable; arms for navigation links | the AppKit hierarchy and its safety rules. The popover arm for a `Generic` node was not shown unreachable and is kept |
| `appkit_accessibility.rs`, `combobox_help` | puts the highlighted row in the help text | AppKit is given no active descendant |
| `appkit_accessibility.rs`, `plan` | routes through `native_routes` | routes a press |
| `menubar/accessibility.rs`, `resolve`, `Request::apply`; the test-only `Projection` | presses and focus of the menu bar's parts; a popup identity that tests observe | routes a press |
| `retained_accessibility/elements.rs` | which triggers open no popup, which presses leave a preview as it is, which drawers stay open, modality, committed choices, paint order | state the shared tree does not carry |
| `retained_accessibility/publication.rs`, `popup_container`, `mapped`, `left_out`, `identity` | no press on a popup; which nodes get an element; layout boxes of a menu and text a control already says are left out; what an element runs | keeps native identities and actions |
| `windows_accessibility/mapping.rs`, `role_of`, `describe` | roles and patterns | maps a role |
| `windows_accessibility/subclass/provider.rs`, `choice`, `chosen`, `one_of_several`, `patterns`, `is_list`, `is_dialog` | serve the UIA patterns; the other rows of a radio row are read from its siblings, as its group is not known | keeps native objects |
| `windows_accessibility/subclass/provider/events.rs`, `shown` | what the last frame showed, by the IDs of the AccessKit tree | its own form of `elements::shown` |
| `linux_accessibility/mapping.rs`; `bridge.c` | roles, states, what a selection request does; serves them | maps a role; keeps native objects |
| `native_routes.rs`, `routes`, `dispatch_of`, `dispatch_action`, `press_route`, `in_menu`, `is_panel_scroll_region`, `is_panel` | finds and runs what a press or focus does; panels are recognised by role and `data-slot`, as previews and navigation panels are only groups | routes a press |

`retained_accessibility.rs` and `linux_accessibility.rs` hold nothing about
overlays.

What each native host publishes is what the shared tree holds, for each form the
final table has in a tree. `every_overlay_form_is_published_as_the_shared_tree_holds_it` asserts it in
`overlay_accessibility_host_tests.rs` for the Windows and Linux publication, and
under the same name in `appkit_accessibility/overlay_tests.rs` (feature
`appkit-host`) for the AppKit plan: names and enabled state of its nodes, bounds
of the overlay elements, and no overlay element with a size missing other than
those the host leaves out by rule.
