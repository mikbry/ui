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

## Architecture and review

See the [recipe and behavior inventory](RECIPE-MIGRATION.md) for existing design-specific paths and proposed extraction boundaries.

Read [ADR 0018](../../docs/architecture/0018-vocabulary-and-layers.md) and [ADR 0014](../../docs/architecture/0014-mkui-layout-backend-neutral-flex-engine.md) before adding a page. Keep headless transitions and semantics in core, put each recipe in `mikui-style`, and lower named parts to ordinary elements. Runtime handles node lifetimes, local bindings and element properties. It must remain independent of the components using those bindings. Check both the recipe and the behavior in the source inspector. Keep layout independent of core and style. Avoid adding renderer dispatch by component name.

The first independent review of #1280 requested changes. The sidebar intentionally follows the newer requirement for alphabetical upstream pages with Button Group inside Button. Added coverage for hidden Collapsible labels and native focus in both stacked and wide layouts. Verify the complete inventory before requesting final approval.

Sol's independent reviews requested changes. Regression tests cover the following fixes.

- Core retains unvisited slides on failed lowering. Runtime defers the release of equal or stale attachment values until the borrow ends.
- Native Graphics projects responsive views when they mount and when their width or observed child list changes. Tests cover resizing, late mounts, preserving a disabled Next button across redraws and removing the visible slide.
- Code Block reserves room for actions on narrow screens. Only swipe surfaces suppress browser text selection.
- Data Table counts preselected rows across pages. Collapsible preserves live classes and gives caller backgrounds precedence.

The sixth review approved the focused Carousel child-list fix at `8788c78a1`. The seventh review requested changes on Drawer at `f883fb35d`. Regression tests now exercise hidden modal cleanup, native and console activation, touch scrolling and drag ownership, windowed DOM row lifetimes and WebGPU focus rings. The eighth independent review approved those five fixes at `1d1616017` by static inspection. Continue testing live tree edits and request a full review before approval.

Carousel, Code Block and Data Table now keep their models in core. Generic browser adapters forward control, swipe, resize and timer events to bindings in core. Code Block uses an in-flow header for untitled actions. Clipboard and download commands are connected in the browser. Native and console command support needs separate verification. The runtime still retains opaque bindings for the lifetime of a node. Their concrete types and transitions belong in core. Continue checking other components for direct renderer decisions before moving on. Audit the existing custom disclosure trigger and renderer-specific Calendar, Combobox and Command paths against ADR 0018.

## Current batch

The 31 pages from Accordion through Input Group have 267 row descriptors. The pin still has 224 missing examples across 34 pages. Each row has a shared Rust recipe, a pinned React reference and a Code button that opens the real sources. Direction shares the localized Card used upstream. The three previews use the same row heights. Keep the sidebar alphabetical and Button Group inside Button.

- Chrome interaction checks have run on Accordion, Alert Dialog, Attachment, Avatar, Breadcrumb, Bubble, Button, Calendar, Card, Carousel, Chart, Checkbox, Code Block, Collapsible, Combobox, Command, Context Menu, Data Table, Date Picker, Dialog, Direction, Drawer, Dropdown Menu, Empty, Field, Hover Card, Input and Input Group. Static checks in the viewer cover Alert, Badge and Aspect Ratio. Recheck all after changes to shared components.
- After `8788c78a1`, Drawer adds demo, sides, swipe-handle, nested, non-modal, snap-points and dialog. Chrome exercised all seven rows in all three panes, including delivery choice by pointer and keyboard, focus return, four nested layers, outside interaction, Escape and reopening after resize. The DOM and WebGPU checks also drag between snap points. Top placement has a Core test. The pinned side example opens on the left.
- Drawer still differs in backdrop blur and opacity, badge and type metrics, intrinsic height, nested animation and swipe physics. The responsive profile uses a centered surface on desktop and a local save action. Check the reference form submission, close affordance and focus behavior separately. Native Graphics and console tests cover opening, confinement, callback delivery and dismissal. Manual native and terminal interaction checks remain open.
- Dropdown Menu includes all [13 pinned rows](viewer-dropdown-menu-rows.json). Chrome exercised trigger and row activation, disabled actions, nested branches, persistent checks and radio groups, Arabic keyboard navigation and narrow layouts across the three panes. WebGPU also exercises touch. The Code tabs include the Rust composition, behavior, icon paths, recipe, placement, adapters and upstream TSX.
- At a 400 px pane width the demo, avatar, checkboxes with icons, complex and Arabic panels matched the reference dimensions. The Arabic panel still opens 4 px lower. Compare initial focus after pointer opening, separator insets, shortcut glyphs, destructive colors, dark theme and animations. Verify multi-character typeahead and manual native and terminal behavior before closing the page.
- Empty covers [seven examples](viewer-empty-rows.json) with real media, controls, links and the search editor. Chrome checked the desktop and 320 px layouts, Arabic, the Hebrew dark preview, four 48 px avatars, keyboard traversal, pointer focus, typing and support links. The 360 px DOM comparison still shows a 2 px outline-height difference, a 4 px input-row height difference and a 2 px RTL vertical offset. Check wider frame insets, button link colors and underlines, WebGPU text wrapping, media spacing, and the remaining dark states. The upstream buttons have no business actions. The links keep their upstream fragment targets.
- Field has [13 rows](viewer-field-rows.json) in the pinned order. The shared checkout includes the Arabic, Hebrew and English strings. Chrome checks cover the 840 px and 320 px layouts, dark Hebrew preview, editing, changing the department, disabled and enabled checkboxes, both radio presentations, switch, and keyboard and pointer changes to both price handles. See [the form checks](verify-field.mjs) and [the range checks](verify-field-slider.mjs).
- At 400 px the three panes give the cardholder input 384 px and the CVV control about 117 px. Input heights are 27 px in DOM, 32 px in the reference and 36 px in WebGPU. The feedback editors measure 86, 64 and 96 px respectively. Compare focus rings, textarea resizing, switch and checkbox indicators, choice card spacing, narrow WebGPU action widths and select popups. The Mik/ui action buttons do not submit or invoke browser constraint validation. Required fields and live error associations are tested separately. The new two-handle range still needs native and Console interaction work.
- The eleventh independent review identified five regressions. Checks now exercise coincident handles, keyboard input during capture, inherited disabled state for FieldSet content, DOM dropdown navigation after scrolling and breakpoint widths on Empty.
- Hover Card has [four rows](viewer-hover-card-rows.json). Both introductory embeds point to the same pinned example. [Chrome checks](verify-hover-card.mjs) cover hover and close delays, moving from trigger to panel, keyboard entry, Escape, four physical sides, Arabic inline start and end, and narrow placement at 360 px. At both 320 and 400 px the profile panel is 256 px wide with the same origin in all three panes. Heights are 103 px in DOM, 104 px in the reference and 108 px on WebGPU. Compare shadow, line height, animation, touch input and non-web hosts separately.
- After the twelfth independent review, [native link proxy checks](../../crates/web/tests/hover_card_canvas.rs) cover entering, holding and leaving nested previews. [DOM checks](../../crates/web/tests/hover_card_dom.rs) exercise panel naming, scrolling after repositioning and retained Button and TextField updates in a static scroll viewport. Graphics checks that a trailing action can scroll into view. [Range direction checks](../../crates/web/tests/range_slider_rtl.rs) exercise an inherited RTL parent and overlapping handles. FieldGroup accepts arbitrary components again, including nested Views.
- The [15 Input examples](viewer-input-rows.json) cover password, email, search, URL, telephone, file and ordinary text fields, required and invalid state, labels, badge, joined actions, group composition, form and RTL. [Chrome](verify-input.mjs) checks narrow and wide layouts, editing, disabled controls, country selection, real file selection and switching language and theme. [Form checks](verify-input-form.mjs) exercise pointer submission, Enter, required Name and malformed Email. Valid submissions stay in the viewer. The browser owns the file input on both surfaces. WebGPU places it over the measured control and preserves the FileList across redraws.
- The [14 Input Group examples](viewer-input-group-rows.json) use the four add-on positions, text and icons, shortcuts, buttons, spinners, menus, popover and textareas. [Chrome](verify-input-group.mjs) exercises Arabic placement, narrow layouts, editing, autosizing, copy acknowledgement and expiry, Favorite, both dropdowns and popover dismissal. The test intercepts the clipboard write. Actions with no application behavior upstream, including Run and Post, remain demonstrative.
- Input and Input Group still differ in height, radius, shadow, typography and some icon and action sizes. At 400 px the inline reference group is 32 px tall and both Mik/ui groups are 36 px tall. Check the code editor dividers and mono text, favorite color, RTL text alignment, native picker appearance and focus affordances. WebGPU grows the custom editor for explicit line breaks and scrolls long lines horizontally. The DOM also grows on soft wrap. Browser constraint errors have native messages in DOM and move focus in WebGPU. Manual native and terminal behavior remains open.
- The next pages are Input OTP, Item, Kbd and Label. Follow the remaining order in the pinned inventory.
- Attachment uses a browser-hosted dialog in the canvas pane. Verify touch dragging and loading shimmer. Bubble uses a monochrome emoji fallback. Calendar uses editable text for time on canvas and its outer border is missing. Carousel snaps without Embla easing.
- Code Block uses Rust tokenization instead of the reference's Shiki grammars. Check token colors, title icons, copied feedback, wrapped lines, code selection, horizontal scrolling, and the complete multi-block streaming and Markdown replay sequences. Preserve offline operation.
- Command uses substring matching. Compare fuzzy ranking against cmdk. Command dialogs and Date Picker calendars use the browser host over canvas. Date Picker supports common civil dates and phrases, with an editable text time field in WebGPU. Compare to the full chrono-node grammar.
- Check time and date parsing, modal focus and dismissal, popover clipping, and direction changes through actual inputs. Review Data Table on narrow screens including keyboard horizontal scrolling, cell widths, column selection and row menus.
- Before marking a page complete, ensure examples contain no CSS or coordinates added solely to imitate the reference. Put behavior and styling into production components, themes, and renderers. Only shared comparison geometry belongs in the viewer.

## Dropdown Menu and Empty validation

Sol’s ninth review requested changes at `7cb213b98`. The update defers DOM and native menu callbacks until the shared tree borrow is released. Clipped anchors now close their layers. The menu body uses a frameless scrolling viewport and Graphics supports distinct popover colors. Core routes terminal actions. Native input checks cover dismissal over an enclosing Drawer, Tab in both directions, key repeat and Navigation Menu placement in floating views.

The live DOM callback tests cover reentrant edits and held activation keys. Chrome exercised WebGPU wheel, touch and keyboard movement in a 350 px viewport, including clipping a submenu trigger while leaving its parent usable. The Console test exercises check state, disabled rows, a submenu action and focus return. The Combobox browser check now waits for the reference popup editor to receive focus and finish filtering before navigating.

Sol’s tenth review at `80366c0eb` confirmed the earlier high-priority fixes and requested five further changes. The follow-up covers dismissal of clipped DOM submenus, retaining a native parent scrollbar drag during submenu closure, Tab from disabled-only menus, paged terminal selection and key repeat, and preserving an explicit Empty width. Tests include a live DOM `w-64` override, 32 px icon tiles, and a Hebrew preview in all three panes using `?lang=he&theme=dark`. The reference popup hover checks wait for the opening transform to settle following the CI failure at `7cb213b98`.

## Drawer validation

- All 25 documented pages loaded in all three panes and the browser interaction runner completed. The expanded Drawer test also covers restoring the blue accent through dark and light changes, scrolling the delivery list with touch on a short viewport and dragging from Close without changing the snap position.
- Core tests cover four edges, overlay visibility, nested focus, choice retention and snapping. Web tests cover late row mounts, eviction, listener disposal and fallback focus. The WebGPU smoke suite and the live Checkbox and Text Field suites passed locally.
- The standalone computed-style gate still fails locally on 12 scrollbar comparisons. The native scrollbar leaves 307 px for the row against 318 px in the reference. The saved baseline reported the same differences. The existing allowlist covers a 308 px row. Keep the gate and allowance unchanged.

## Adding a page

1. Read the matching pinned MDX and TSX files. Preserve upstream licenses and document all adaptations in [viewer-reference/README.md](viewer-reference/README.md).
2. Add the row descriptor, shared Rust functions, real reference recipes, and registration in both renderers, including the language selector where needed. Remove obsolete preview and gap routes.
3. Include the relevant source in [build-viewer-sources.mjs](build-viewer-sources.mjs) and test its paths and order. Register a component interaction test in the browser runner.
4. Exercise each example in both Mik/ui panes against the live local reference. Fix production defects and add focused tests. Record remaining differences here and continue the loop.
