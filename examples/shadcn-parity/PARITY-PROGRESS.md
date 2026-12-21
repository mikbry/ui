# Issue #1279

## How to resume

Use the Miky CLI to inspect issue #1279 and [draft PR #1280](https://github.com/mikbry/ui/pull/1280). Work in the existing branch `issue-1279-parity-sidebar-button`. Use Sol for implementation and request an independent review of the PR head after substantive updates. Preserve unrelated edits. Keep the draft open while coverage is incomplete.

The sidebar follows the 65 pinned documentation pages. [viewer-examples.json](viewer-examples.json) has 491 example names in documentation order. [viewer.mjs](viewer.mjs) exports the list of pages with individual rows. Run these checks from the repository root.

```sh
examples/shadcn-parity/build.sh
node --test examples/shadcn-parity/*.test.mjs
cargo test --locked -p shadcn-parity --features webgpu-canvas --lib
VIEWER_OUT=/tmp/parity-viewer node examples/shadcn-parity/verify-viewer.mjs
VIEWER_OUT=/tmp/parity-viewer node examples/shadcn-parity/verify-documented.mjs
```

Open `/tmp/parity-viewer/coverage.json` for the latest per-page renderer status and missing example names. A passing load and matching source order only establish that an example is present. Verify behavior, visual differences, narrow layouts, theme switching and keyboard navigation before closing a gap. Keep the original capture fixture, computed-style comparisons and WebGPU smoke tests passing.

## Current batch

The 24 pages from Accordion through Direction have 194 row descriptors. Each row has a shared Rust recipe, a pinned React reference and a Code button that opens the real sources. Direction shares the localized Card used upstream. The three previews use the same row heights. Keep the sidebar alphabetical and Button Group inside Button.

- Chrome interaction checks have run on Accordion, Alert Dialog, Attachment, Avatar, Breadcrumb, Bubble, Button, Calendar, Card, Carousel, Chart, Checkbox, Code Block, Collapsible, Combobox, Command, Context Menu, Data Table, Date Picker, Dialog and Direction. Static checks in the viewer cover Alert, Badge and Aspect Ratio. Recheck all after changes to shared components.
- Drawer reference imports are prepared. The next pages are Drawer, Dropdown Menu, Empty and Field. Follow the remaining order in the pinned inventory.
- Attachment uses a browser-hosted dialog in the canvas pane. Verify touch dragging and loading shimmer. Bubble uses a monochrome emoji fallback. Calendar uses editable text for time on canvas and its outer border is missing. Carousel snaps without Embla easing.
- Code Block uses Rust tokenization instead of the reference's Shiki grammars. Check token colors, title icons, copied feedback, wrapped lines, code selection, horizontal scrolling, and the complete multi-block streaming and Markdown replay sequences. Preserve offline operation.
- Command uses substring matching. Compare fuzzy ranking against cmdk. Command dialogs and Date Picker calendars use the browser host over canvas. Date Picker supports common civil dates and phrases, with an editable text time field in WebGPU. Compare to the full chrono-node grammar.
- Check time and date parsing, modal focus and dismissal, popover clipping, and direction changes through actual inputs. Review Data Table on narrow screens including keyboard horizontal scrolling, cell widths, column selection and row menus.
- Before marking a page complete, ensure examples contain no CSS or coordinates added solely to imitate the reference. Put behavior and styling into production components, themes, and renderers. Only shared comparison geometry belongs in the viewer.

## Adding a page

1. Read the matching pinned MDX and TSX files. Preserve upstream licenses and document all adaptations in [viewer-reference/README.md](viewer-reference/README.md).
2. Add the row descriptor, shared Rust functions, real reference recipes, and registration in both renderers, including the language selector where needed. Remove obsolete preview and gap routes.
3. Include the relevant source in [build-viewer-sources.mjs](build-viewer-sources.mjs) and test its paths and order. Register a component interaction test in the browser runner.
4. Exercise each example in both Mik/ui panes against the live local reference. Fix production defects and add focused tests. Record remaining differences here and continue the loop.
