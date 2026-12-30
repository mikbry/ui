# Windowed collections (#275)

Use `ScrollArea::windowed(count, row_height, build_row)` with a bounded
vertical viewport. The row height is a `NonZeroU32` in logical pixels.

```rust
use std::num::NonZeroU32;
use mikui_core::components::{Mikui, ScrollArea, Text};

let app = Mikui::new().child(
    ScrollArea::windowed(10_000, NonZeroU32::new(24).unwrap(), |index| {
        Text::new(format!("Row {index}"))
    })
    .class("w-80 h-48"),
);
```

The pixel backends mount the viewport and up to two extra rows on each
side. The console mounts one page. Shared geometry computes the extent from
the logical count and row height. Flex sizes the viewport before measuring
its mounted rows. The DOM gives the browser a full-height element for
native scrolling, inside the area's viewport unless it is a built-in
panel's. The console derives the page count from the logical row
count. Row indices are stable keys while mounted. A row that leaves the
window is freed and rebuilt if it enters again. Keep durable row state in
the data source. WGPU and the console use the regular tree setters for
mounted row edits. DOM controls keep their existing event-driven updates.

The WGPU app and WebGPU canvas use `walk_app_tree_windowed`. Low-level
WGPU hosts can use that entry point with their existing `WalkOptions` and
optional cache. DOM hosts using `render_tree` can call
`refresh_windowed_collections` after changing the logical count with
`AppTree::set_windowed_count`.

Tab and Shift+Tab traverse controls in row order and reveal the destination
row when it lies outside the mounted window. For sparse interactive rows,
pass their indices to `ScrollArea::with_focusable_rows`. If those indices
change, update them with `AppTree::set_windowed_focusable_rows`. Without
an index, keyboard traversal checks intervening rows one at a time.

Low-level DOM hosts should call `dispose_windowed_collections(&wrapper)`
before discarding a detached `render_tree` result. Low-level console hosts
should call `materialize_windowed_page` with the same `ScrollWindow` they
pass to `walk_tree` or `walk_tree_with_width`.

For an owned `AppTree`, use `tree.sync_windowed_rows(area, range)` or
`materialize_windowed_page(&mut tree, &scroll)`. If a `RefCell` owns the
tree, use `Retired::with_borrow` and pass `retired.scope(tree)` to the row
sync method or `materialize_windowed_page_scoped`. Keep the retirement
owner outside every enclosing renderer and tree borrow so discarded
callbacks can safely access the host. End each focus probe's borrow before
building the next candidate.

## Selecting text

Text in a native window is not selectable unless it is set. Put the setting on a
View around a table or a list, not on each text:

```rust
View::new().selectable(true).child(table)
```

A drag, a double or triple click and Shift with a click select, and the copy
shortcut copies, with a tab between the cells of a row. Buttons, links and
fields are left out. A row with an action still acts on a click. The first click
of a double click is a click too: the row acts on it, and the second click, which
takes the word, does not act again. The panel of a popover is selected and copied
only while it is open. An empty table row between two others keeps its place in
the copy, as a line of tabs.
In an owned AppKit window, menu items made with `MenuItem::copy` and
`MenuItem::select_all` do the same as the two shortcuts.

A selection can reach rows that are not mounted, and a copy has all of it. Only
the copy does work for them: it calls the row factory once for each selected row
that is not mounted, and once for each row of a collection inside a selected
row, reads the text and removes the row again. A mounted row is read as it is.
The mounted rows, scroll offsets and focus stay as they were.

What this means for a factory:

- A row is read as the factory builds it at the time of the copy, which may not
  be what was on screen when it was selected. No view event runs for it, so a
  responsive view in it is read as built.
- A factory with side effects, such as one that counts calls or starts a
  request, has them once for every such row. Handlers and builders that the row
  held are dropped after its turn, while the tree is free.
- When a factory or a destructor edits the tree outside its row (the row count
  included), or a row cannot be built, nothing is copied and the error is
  printed. Data outside the tree that changes during the copy is not detected.
- A copy is one pass on the thread of the window, which waits for it.

One case is not copied: a row that is out of view and holds a collection of its
own, with an end of the selection part of the way through that collection or
after it. The texts before the collection can be placed. Scroll the row back into
view.

The window needs a `PlatformHost` with a clipboard, as for a text field. The
AppKit host has one; a winit window copies nothing until it is given one.

`InteractionState::complete_copy` is this copy for a host of your own, which
gives it up when `AppTree::epoch` or the root's `subtree_revision` moves between
two steps; `copied_text` covers the mounted rows only. Dragging above or below a collection
reaches its first or last mounted text; there is no automatic scrolling.

## Fixed-height gap

Variable and measured row heights are outside #275's initial scope.
Size each row's content to fit its slot. Pixel viewport sizing is
independent of row width and height, so provide a width where the
surrounding flex layout would normally derive one from its children.
The console supports collections outside other scroll areas and expects
one printable line per item. Visual scrolling is subject to the browser's
maximum CSS element height and WGPU's floating-point coordinate precision.

## Verification

The tests named `issue_275` count row construction and measurement,
check overlapping row identity, and exercise the WGPU scene walker,
console paginator, and native browser DOM scrolling. The browser test
also resizes the viewport and shrinks the data set while mounted.
