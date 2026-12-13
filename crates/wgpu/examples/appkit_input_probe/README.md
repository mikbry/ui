# Owned AppKit input regression (#676)

This process-main-thread fixture exercises production `AppKitWindow::input_session`
and `mikui_wgpu::input_router::appkit::AppKitInputRouter`. Run the same
checks as an integration test or an example.

```sh
cargo test --locked -p mikui-wgpu --test macos_appkit_input_probe
cargo run --locked -p mikui-wgpu --example appkit_input_probe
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
The test leaves native dispatch and physical input alone. The interactive
host example is in the [AppKit surface probe](../../../../examples/appkit-surface-probe/README.md).
