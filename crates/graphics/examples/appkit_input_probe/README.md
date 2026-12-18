# Owned AppKit input regression (#676)

This process-main-thread fixture exercises production `AppKitWindow::input_session`
and `mikui_graphics::input_router::appkit::AppKitInputRouter`. Run the same
checks as an integration test or an example.

```sh
cargo test --locked -p mikui-graphics --test macos_appkit_input_probe
cargo run --locked -p mikui-graphics --example appkit_input_probe
```

The test constructs AppKit pointer and key events and CoreGraphics line and
precise scroll events. It supplies scroll target metadata in the fixture and
uses real hidden window numbers when the WindowServer assigns them. It checks
foreign-window rejection, queued events across focus loss and replacement,
capture-time geometry across resize, the two scroll units and axes, clicks,
drag cancellation, Shift+Tab, Escape, and physical key press/repeat/release.
Ordinary winit routing supplies a comparison for the shared router behavior.
An independent pointer sequence captures events using a fixture-provided 2x
backing scale and routes them with 1.5x host UI scale. It checks hover, press,
click and drag capture on either side of the same hit boundary.
The delivery sequence synchronizes the popover and updates the hit list even
when Tab is ignored. It also claims Escape's typed Dialog dismissal before
delivering key-up.
These snapshot checks leave native dispatch and physical input alone. The interactive
host example is in the [AppKit surface probe](../../../../examples/appkit-surface-probe/README.md).

## Owned text input

Call `AppKitInputRouter::focus_text_input` when a mounted editor gains focus.
Pass its current text, selection as UTF-8 bytes, and caret rectangle in
top-left AppKit content points. Multiply layout coordinates by host UI zoom
before supplying the caret. AppKit converts the rectangle to screen points
using the window's current geometry.

Continue routing the ingress snapshot and dispatching each original native
event once. After dispatch, read `pending_text_edit`, apply it to the indicated
node and acknowledge its version. The host can retry the same edit before
acknowledging it. Render marked edits as previews, persist committed edits
and restore the committed document on focus loss. `text_input().update`
synchronizes host-side document edits and selections against the current
version, and `set_caret` updates candidate geometry during composition.
The host owns navigation commands, widget layout and editing policy.
Use `blur_text_input` when the editor leaves focus, and keep calling
`focus_lost` and `focus_gained` for the host's window focus transitions.

The fixture uses the public router to test native responder installation and
retry, direct focus transfer, blur and refocus, window deactivation and close,
and late callbacks sent to retained views. It also exercises marked text,
cancellation, commit-only input, candidate coordinates, versioned delivery
and UTF-16 substring queries that intersect only part of a Unicode scalar.

The key checks dispatch synthetic events through `NSWindow.sendEvent:` and
compare the router's verdict with host callbacks and editor edits. A host
press keeps its original responder across editor changes and blur, even if
Command changes. Only the original editor generation can interpret repeats
of its own press. After it retires, the window consumes repeats and the
matching release even if the host becomes first responder. A fresh press
of the same key starts a new sequence if the old release never arrives.

Window resignation releases all held host targets. Router focus loss and
teardown release only targets belonging to that attachment. The fixture
checks overlapping and unused routers, then exercises a host responder that
calls back into the retiring editor from `dealloc`. Its attempted insertion
must be ignored and its selection query must return `NSNotFound`.

The fixture uses hidden windows and synthetic native input. Physical keyboard and
IME candidate interaction, Retina display transitions, foreground host
attachment, and physical Intel hardware remain manual checks under #676.
