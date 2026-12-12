# Manual Carousel

Run `cargo run -p headless-showcase --bin carousel --locked`. Enter commands
one per line: `tab`, `backtab`, `right`, `left`, `home`, `end`, `enter`,
`previous`, `next`, `quit`. For example, `tab`, `right`, `tab`, `enter` opens
Forest. This is a line-command host, so type the command names and press Return.

The example consumes `mikui_core::headless::Carousel`. It rebuilds an ordinary
View/Text/Button tree, projects it through the existing console walker, and
dispatches the lowered button actions. Only the active slide is lowered.
Previous and Next reflect the headless boundary state and cannot activate when
disabled. The status includes the slide number, total and title.

The local focus sequence is Before → Navigation → SlideAction → After. Arrows,
Home and End affect selection only at Navigation. Tab and backtab leave the
carousel without wrapping; slide activation uses Enter at SlideAction. The
`previous` and `next` commands model direct control activation. Focus stays on
the same logical target after navigation. In a real host, navigation events
must be routed from that surface itself, never from an editing descendant.

The core supports clamped navigation by default, optional looping, horizontal
or vertical arrows, disabled state, selection callbacks, and changing slide
counts. Empty selection is `None`; invalid indices clamp to the last slide.
Count changes normalize selection even while disabled. Callbacks run only
after a selection change, including transitions to/from an empty collection.

This contained increment does not provide renderer-wide Carousel registration,
DOM carousel semantics, native focus integration, dragging, animation or
automatic rotation. The example uses its own local focus model and does not
change shared input routing or rendering machinery.

Focused checks:

```sh
cargo test -p mikui-core --locked carousel
cargo test -p headless-showcase --locked --bin carousel
```
