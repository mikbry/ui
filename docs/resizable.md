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

The shadcn/ui recipe supports arbitrary panel groups and additional options.
Mikui's bounded API covers two panes with percentage sizing. Automatic
persistence, collapsible panels, multiple dividers in a group, and native
WGPU or Console projections are outside this delivery.

Both orientations are available in the normal
[web showcase](../examples/web-showcase/README.md).
