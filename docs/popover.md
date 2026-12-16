# Popover

`Popover::new(trigger, title)` creates an outline button and a non-modal
panel. Add ordinary components with `.child(...)`. The title is visible in
the panel and names its DOM dialog.

```rust
use mikui_core::components::{Label, Popover, TextField};

let settings = Popover::new("Open popover", "Dimensions")
    .child(Label::new("Width").for_id("layer-width"))
    .child(TextField::new("100%").id("layer-width"));
```

Open the **Actions → Popover** entry in `cargo run -p components`, or start
a preview directly.

```sh
cargo run --locked -p components -- popover
cargo run --locked -p components --no-default-features -- popover
cargo run --locked -p native-showcase -- --popover
cargo run --locked -p console-showcase -- --popover
```

The [web showcase](../examples/web-showcase/README.md#popover), native
showcase and Console showcase also include grouped previews.

Click the trigger or press Enter or Space. Focus enters the first enabled
control. Edit Width, toggle Keep proportions with Space, and open More
options. Escape returns to the nested trigger first. Closing and reopening
keeps edits for the lifetime of the mounted component. An outside press
dismisses the panel. In Console use arrows or Tab to move, Enter to start
or finish editing, and Escape to leave edit mode before dismissing.

Closing a panel keeps its controls and callbacks mounted. Removing the
Popover from the tree retires its callbacks, including those registered by
nested custom controls. A replacement preview starts with fresh state.

The opt-in AppKit accessibility owner routes a trigger press through the
native Popover. While the panel is open, its TextFields publish committed
values and focus. Marked text stays local to the editor. Closing the panel
removes those fields from the accessibility tree. The macOS catalogue smoke
uses `accessibilityPerformPress` to open the panel and invoke a child button.
It retains that button across preview replacement, then checks that AppKit
rejects the stale press and the callback count stays at one.

The [pinned component](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/popover.tsx)
centers content with a four-pixel offset. DOM and retained native WGPU
prefer the bottom, flip above when needed and clamp to the viewport.
The DOM panel uses the browser's manual Popover API to escape ancestor
transforms and clipping while preserving DOM ancestry. It follows the visual
viewport during zoom, pan, scroll and resize. Document client dimensions
exclude scrollbar space and supply the fallback when VisualViewport is absent.
A press outside nested DOM panels dismisses one layer at a time. For example,
three presses on a Dialog backdrop close an open Combobox, then its Popover,
then the Dialog. Ordinary outside controls still receive focus and clicks.
Console uses available whole rows and leaves the final column free. On short surfaces, native and Console
follow keyboard focus through clipped content. The catalogue adapts the
Dimensions form to exercise nesting and ordinary controls. Coverage excludes
WebGPU canvas, arbitrary portals, animated transitions and pixel comparison.

Run the terminal interaction test after building `console-showcase`.

```sh
python3 crates/console/tests/popover_pty.py target/debug/console-showcase
```
