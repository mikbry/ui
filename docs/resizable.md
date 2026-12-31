# Resizable panels

Resizable provides a two-panel split with one divider. The dependency-free
sizing policy lives in `mikui_core::headless::Resizable`
(`HeadlessResizable` in the prelude). It exposes the main
axis through the shared `Layout` type, the effective primary bounds, both
panel shares, and keyboard resizing for backend projections.

Each panel takes inclusive minimum and maximum percentages of the space left
after the divider. `Resizable::new` rejects malformed limits and pairs whose
limits cannot fill 100%. It clamps a finite initial primary share to the
range allowed by both panels. A non-finite initial share requests 50% before
clamping. The secondary share always follows from the primary, so the two
sizes total 100%. A split with a single feasible size is valid.
The host can persist `sizes()` and supply the saved primary share when
constructing the model again.

Mikui's API covers two panes with percentage sizing. Automatic persistence,
collapsible panels, and multiple dividers in a group are outside this scope.

## DOM

Create a `mikui_web::resizable::WebResizable` from the model, a name for the
primary pane, and two independent DOM content elements. Append its
`element()` to your mount and keep the Rust owner alive. Give a vertical
split a definite height. The projection uses a 24 px separator hit area and
lets each panel scroll its own overflow.

- A focused separator resizes in five percentage-point steps. Horizontal
  splits use Left and Right, with the physical direction reversed in RTL.
  Vertical splits use Up and Down. Home and End go to the effective minimum
  and maximum. Tab and modified keys keep their native behavior.
- The separator's ARIA name identifies the primary pane. Its orientation
  describes the divider line, so a side-by-side split has a vertical
  separator. The controlled panel and its effective minimum, maximum, and
  current share are exposed through ARIA attributes.
- The divider captures one primary pointer during a drag, including touch.
  It measures movement against the panels' combined extent when the drag
  begins. Releasing commits the split. Cancellation or unexpected capture
  loss restores the starting size.
- Resizing only changes sizing and the separator value. The mounted content
  retains its DOM identity and native state. Dropping the owner releases
  capture, removes its event listeners and detaches the split.

Both orientations are available in the normal
[web showcase](../examples/web-showcase/README.md).

## Native WGPU

Mount a split with `WgpuApp::mount_resizable` under a parent in the
retained tree and give it a height through its layout class. The panel
callback receives each visible panel's full bounds and paints within its
clip. It can reuse content state across frames. Use `resizable_sizes` to
read the current shares, including a drag preview. Removing the node
releases its retained state.

The app's native window includes each divider in its Tab order. Drag with
a mouse or touch, or use the focused divider's axis arrows, Home and End.
A release commits the drag. Cancellation, focus loss and changes to
layout geometry roll back the preview. The divider takes 24 logical pixels
and the committed shares divide the space left over. Horizontal RTL
reverses placement, drag direction and Left/Right while keeping the
callback's panel order primary then secondary.

Open the horizontal, vertical and horizontal RTL previews from **Layout**
in the component catalogue or launch the selection directly.

```sh
cargo run --locked -p components -- resizable
cargo run --locked -p components -- --check resizable
cargo run --locked -p components -- --window-smoke resizable
```

The retained app has a real-adapter rendering regression test. On macOS
both the default and bitmap lanes require Metal.

```sh
cargo test --locked -p mikui-graphics --features offscreen --lib resizable_retained_real_adapter_readback -- --ignored
cargo test --locked -p mikui-graphics --no-default-features --features offscreen,winit --lib resizable_retained_real_adapter_readback -- --ignored
```

### Custom scene hosts

Retain a `mikui_graphics::components::WgpuResizable<P>` alongside the two
panel contents. `P` identifies the pointer for the lifetime of its gesture.
Set logical bounds and the effective ancestor clip before painting or
routing input. Use `regions().panel_clips` to clip descendant hits to
the same visible area used by paint.

Include the visible divider in the host's focus order and offer it
primary presses ahead of overlapping descendants. Keep delivering the
owner's moves and release outside the split and report capture
cancellation. Route unmodified keys while the divider has focus.

## Console

Use `ConsoleResizable::new(model, rows, primary, secondary)` in a
`mikui::Window`, or with the Console renderer's `Mikui`. In the `mikui` crate the
type is `mikui::console::ConsoleResizable`. Each pane accepts a component
subtree. The row count is a
preferred height, including the divider row in a vertical split. Console
rounds the model's percentages to terminal cells, then clips content to each
pane. Child nodes and edited values survive divider and terminal resizes.

- Select the divider with the ordinary Console navigation keys. A side-by-side
  split takes Left and Right when focused. A stacked split takes Up and Down.
  The other axis moves focus to the neighboring controls. Home and End reach
  the effective bounds from both panels.
- `.on_resize(callback)` runs after each keyboard change to the shares. A
  terminal resize reflows the panes with the existing shares. Hosts with tree
  access can read the shares with `ConsoleResizable::sizes(tree, node)`.
- Dividers use the same frame output in `run()` and `run_retained()`. Run
  `cargo run --locked -p console-showcase --bin console-showcase -- --resizable`
  for both orientations and an editable pane.
