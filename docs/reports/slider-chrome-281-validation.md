# Slider chrome qualification (#281)

The WGPU Slider uses the shared rounded chrome emitter introduced for Slider
and ProgressBar in [#691](https://github.com/mikbry/ui/pull/691). Slug paints
the eligible track, filled segment, and thumb in that order, using the
existing inset border path for the track and thumb. Slider has no shadow.

The three shapes select their paint path independently. A square fill with
no border keeps the Quad's hard edge. Finite bounds with a side under one
logical pixel or a degenerate extent, and shapes with nonfinite radius or
stroke width, keep their authored Quads. The Slug build discards shapes with
nonfinite bounds before selecting a paint path. A zero-width filled segment
contributes no pixels. Fractional positions and ordinary fractional lengths
are supported.

The [retained Slider](../../examples/shadcn-parity/README.md#slider-recipe)
now has a Tab stop and a thumb halo (#276). The hit rectangle covers the
allocated box. The value rectangle follows the thumb center between its
inset endpoints. The immediate-mode widget keeps its original track mapping.

The tests compare the retained renderer against independently positioned
Quads in light, dark and high contrast. They exercise Tab focus, keyboard
adjustments, press and drag, and disabled hit behavior.

GPU tests compare exact no-Slug frames, check Slug interior, border and
exterior pixels, and bound total alpha coverage. Isolated subpixel and square
fills compare byte-for-byte to the legacy frame in both configurations.
The existing rounded component GPU suite also checks paint order.

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib app::slider_chrome_tests
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,winit --lib app::slider_chrome_tests
cargo test --locked -p mikui-wgpu --features gpu-tests --test rounded_component_chrome_gpu
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --test rounded_component_chrome_gpu
```

The original #281 runs passed on Apple M4 Max Metal. The tests use Vulkan with a CPU
adapter on Linux. That adapter was unavailable for this local run.
