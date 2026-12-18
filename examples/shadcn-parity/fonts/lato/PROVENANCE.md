# Lato font-file provenance (shadcn-parity fixture copy)

Copied verbatim from `crates/text/tests/fixtures/lato/` — the exact same
font files `mikui-graphics`'s canvas pane already bundles via `include_bytes!`
(see `src/lib.rs`'s `canvas_demo` module). Copying rather than symlinking
keeps this example's own asset tree self-contained for the static HTTP
server this fixture is served from.

See `crates/text/tests/fixtures/lato/PROVENANCE.md` for full upstream
source/revision/integrity-hash details. License: SIL Open Font License 1.1
(`OFL.txt`, copied alongside).

## Why all three panes use Lato, not shadcn/ui's own system-font stack

Comparing the WebGPU canvas pane against shadcn.html's reference pane
with two different typefaces (Lato vs. whatever sans-serif the OS
supplies) made every text-related property comparison ambiguous — was a
difference real, or just the two fonts' own differing metrics? Pinning
all three panes (DOM `mikui.html`, WebGPU `webgpu.html`'s canvas, and the
`shadcn.html` reference) to the identical Lato files removes font shape
as a variable, so remaining differences in size/color/weight/spacing are
real and actionable. The reference font choice may change again once the
properties this isolates are settled — see the discussion before this
change for why Lato (not Geist or the system stack) was chosen for this
phase specifically.
