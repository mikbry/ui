# Console Carousel

Run the bounded keyboard recipe through the normal Console package:

```sh
cargo run --locked -p mikui-console --example carousel
cargo run --locked -p mikui-console --example carousel -- --vertical --loop
```

Tab enters navigation, Previous, Next, then the selected item's action.
Shift+Tab reverses direction; Tab at either end returns to the host. The
navigation surface uses Left/Right horizontally or Up/Down vertically, plus
Home/End. Enter/Space activate Previous, Next and the item action. They do
nothing on navigation. Other-axis keys, modified keys, release events and
descendant navigation keys stay with the host. Boundary and disabled controls
retain focus, with selection changes guarded by the shared headless Carousel.
Disabling the Carousel affects its navigation, not independently owned item
actions. The recipe's D/E/S/H shortcuts disable navigation, empty/restore the
items, select the last item, and hide/show the projection. Q exits.

`ConsoleCarousel`, `CarouselFocus`, `CarouselLine` and `CarouselKeyOutcome` are
available from both the crate root and `prelude`. The adapter owns the existing
headless model; hosts update it with `model_mut()` and supply selected content
with `refresh`. Refresh runs the content callback once for the selected index,
or never for an empty or too-small surface. Only visible action rows enter the
focus order; identities must be stable and unique within the selected item.
Paint clips graphemes to terminal cells, filters control characters and leaves
the final row/column for host output and autowrap clearance. Hosts clear old
bounds when hiding/resizing and flush output. The example uses the ordinary
`ConsoleRenderer` entry/exit methods and a drop guard for error cleanup.

Refresh preserves local focus. Removing/clipping a focused item action or
replacing its selected item returns focus to navigation. Previous/Next keep
focus across selection changes. `suspend` and terminals below 24 columns or
6 rows discard local focus/content. Reentry requires refresh and explicit host
focus; model selection survives. The adapter returns action identities without
executing host callbacks, so the host can update/hide/reenter after input returns.

This adds a bounded Console adapter and recipe for #583 using #735/#749's
existing headless contract. It does not add a Carousel tree-node schema or
change the general Console walker, retained layout, Sheet, DOM or WGPU.
Terminal screen-reader behavior and physical terminal/emulator differences
need separate acceptance.

The explicit PTY test uses actual crossterm input/output and checks termios,
cursor and focus-reporting restoration after normal and deliberate error exits:

```sh
cargo build --locked -p mikui-console --example carousel
python3 crates/console/tests/carousel_pty.py target/debug/examples/carousel
```

The `--fail-after-input` example flag deliberately returns an I/O error after
its first input; the PTY harness requires this negative control to exit with
failure and restore the terminal, then starts another normal session. PTY
allocation failures fail acceptance. They are never treated as a passing test.
