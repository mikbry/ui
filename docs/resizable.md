# Resizable panels

Resizable provides a two-panel split with one divider. The dependency-free
sizing policy lives in `mikui_core::headless::Resizable`. It exposes the main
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

Retain a `mikui_wgpu::components::WgpuResizable<P>` alongside the two
panel contents. `P` identifies the pointer for the lifetime of its gesture.
The host sets the group's logical bounds and effective ancestor clip, then
calls `paint` with a callback for the visible panels. The callback receives
the full panel bounds. Use `regions().panel_clips` to clip descendant hits
to the same visible area used by paint.

- Use the visible divider in the host's focus order. The focused divider
  handles its axis arrows, Home and End. The host handles Tab, modifiers,
  and ownership of matching key releases.
- Offer primary presses to the divider before overlapping descendant hits.
  An accepted pointer keeps moving the divider outside its hit region.
  Release commits the split. Cancellation, focus loss, a geometry change,
  or unmount rolls back an unfinished drag.
- Convert physical coordinates to logical pixels with the same OS and UI
  scale used by the scene. The divider takes 24 logical pixels along the
  main axis. The shared percentages divide the remaining space and persist
  across viewport resizes.
- Horizontal RTL reverses placement, drag direction and Left/Right. The
  content callback always receives primary then secondary in logical order.

Run both orientations in a native window using
`cargo run -p mikui-wgpu --locked --example resizable`. Pass `-- --rtl`
or `-- --ui-scale=1.25` to exercise those settings.

Test the example's real-adapter readback with
`cargo test -p mikui-wgpu --locked --example resizable --features offscreen -- --ignored`.
Add `--no-default-features` for the bitmap lane. On macOS, both tests
require Metal. Pass `-- --window-smoke` to the window example for its
redraw check.
