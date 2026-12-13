# Half-resolution embedded backdrop blur

Pass `EmbeddedBackdropPolicy::HalfResolutionLargeRadius` to
`EmbeddedRenderer::render_into_with_backdrop_policy` with the host's immutable
snapshot and separate render destination. The existing snapshot validation
and scene ordering apply. The regular snapshot call uses full-resolution
blur. The Apple M4 Max / Metal 4K regional policy remains separately selectable.

The half-resolution policy accepts matching linear RGBA8 textures with even
physical dimensions from 1920×1080 through 3840×2160, tested independently
on each axis, and uniform DPR between 1 and 4. A visible, untransformed
screen-space pane is eligible at a physical radius of 64–128 pixels. The
first eligible pane whose bounds intersect its active scissor selects the
radius for the call.
Other eligible panes with the same physical radius share its filtered
snapshot. Other radii, exterior halos, panes in transform scopes, and valid
snapshot targets outside the tier's limits use the established full-frame
path.

One 2×2 box reduction and two nine-tap filter passes write to two reusable
half-resolution textures. The normalized offsets and Gaussian weights follow
the physical tap spacing and radius in the reference implementation. The
filter passes fill the complete reduced extent and clamp sampling to the
source edges. This supplies every tap needed at pane or clip boundaries
without reading unwritten scratch. Reconstruction uses the original
full-resolution geometry, clip, and premultiplied tint composition.

A call with `N` reduced panes and `M` fallback panes records
`3 + N + 2*M` blur passes when the reduced chain is used. It records
`2*M` when only fallback panes draw. These counts describe drawable panes
and exclude surrounding UI passes. Two half-size textures take two logical
bytes per original physical pixel. A mixed call can also retain the
full-resolution scratch at four bytes per pixel.
`backdrop_scratch_bytes()` includes both if allocated. A size change
discards the previous textures on the next backdrop call.
`release_backdrop_resources()` drops the retained textures and pipelines.

The [half-resolution study](downsample-study.md) measured the same filters
and found significant differences from the sparse full-resolution kernel
on periodic and high-contrast detail. The tier is an explicit quality and
work trade-off. The historical GPU timings were collected with its
test-only candidate and do not establish a frame budget for this policy.

## Run the host fixture

The [offscreen host fixture](../../../crates/wgpu/src/render/host_half_resolution.rs)
uploads separate live snapshots, calls the public renderer, submits the host
encoder, and reads back the result. It checks full-byte equality for
fallback, clip and foreground coverage, and a three-byte per-channel bound
on a smooth premultiplied ramp. That bound allows for UNORM rounding across
the extra stages and interpolation at the source edges. An alternating
one-pixel source has an analytic premultiplied 2×2 average, with a one-byte
quantization allowance. The fixture checks that the full-resolution response
retains phase on that source and that the reduced response averages it.

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib embedded_half_resolution -- --nocapture --test-threads=1
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib embedded_half_resolution -- --nocapture --test-threads=1
```

The fixture selects Metal on macOS and Vulkan elsewhere. Set
`VK_DRIVER_FILES` to the Lavapipe ICD manifest to reproduce using software
Vulkan on Linux.

## Production pass timing

The opt-in timing fixture asserts actual pass counts and measures the time
from the earliest blur pass start to the latest blur pass end. It alternates
policies over 30 warm samples at 3840×2160 with a radius of 128 and a constant
opaque snapshot. One Apple M4 Max / Metal run recorded the following times.

| Panes | Full-frame passes | Half-resolution passes | Full-frame median / p95 | Half-resolution median / p95 |
| --- | ---: | ---: | ---: | ---: |
| One full pane | 2 | 4 | 1.447 / 1.498 ms | 0.506 / 0.513 ms |
| Three overlapping panes | 6 | 6 | 2.696 / 2.769 ms | 0.508 / 0.583 ms |

These are offscreen GPU pass intervals. Host rendering, CPU encoding,
readback, and presentation are outside the measured interval.

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib profile_embedded_half_resolution -- --ignored --nocapture --test-threads=1
```
