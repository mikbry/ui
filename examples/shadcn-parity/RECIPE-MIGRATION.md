# Recipe and behavior inventory for [#1279](https://github.com/mikbry/ui/issues/1279)

This inventory tracks the published baseline `8788c78a1` and the Drawer and Dropdown Menu increments. The paths below are relative to the repository root. The current build still uses Core builders and Style recipes. The proposed destinations describe follow-up work.

## Design selection

| Existing source | Current responsibility | Extraction |
| --- | --- | --- |
| `crates/core/src/components/{badge,checkbox,command}.rs` | `.nova()`, custom prop writes, Command matching | Move the appearance choice to Kit. Preserve action IDs and semantics in Core. |
| `crates/core/src/components/{combobox,conversation}.rs` | Combobox appearance serialization and readback, Bubble `.rhea()` and classes | Resolve presentation at composition time. |
| `examples/shadcn-parity/src/viewer_{badge,bubble,card,checkbox,code_block,combobox,data_table}.rs` | Direct builder calls and the local Combobox `nova()` helper | Select the pinned recipe through Kit. Retain the actual upstream style per example. |
| `crates/graphics/src/{bridge,walker}.rs`, `crates/web/src/{measure,render}.rs` | Read branded props for measurement or rendering | Supply typed element geometry and paint. Keep measurement consistent with drawing and hit testing. |
| `crates/web/src/render.rs`, `crates/graphics/src/walker.rs` | Both call Badge and Button recipes. DOM also calls Accordion and Alert recipes. | Resolve component recipes before rendering. Keep generic element presentation and platform behavior in each host. |
| `crates/layout/src/flex.rs`, `crates/graphics/src/walker/conversation.rs` | Read `bubble-rhea` for reaction placement and `bubble-rhea-content` for paint | Move offsets and fill choices to the Bubble recipe and expose positioning and paint as generic element values. |

## Ownership and regression checks

- **Core** keeps disclosure, carousel, selection, overlay, table and gesture state. Check the custom disclosure trigger and existing Calendar, Combobox and Command host paths before moving composition. Preserve application actions and accessibility.
- **Basic** can take shared element composition from `crates/core/src/components/{accordion,disclosure,carousel,code_block,data_table,drawer,dropdown_menu,radio_cards}.rs`. Keep higher-level designs in Kit. Verify live child replacement, failed lowering, keyboard focus and selection using `crates/core/tests/retained_*.rs`.
- **Kit** can take concrete recipes from `crates/style/src/{accordion,alert,badge,button,card,carousel,code_block,collapsible,data_table,drawer,dropdown_menu,choice}.rs`. Keep generic tokens, paint, shadow layers, stroke and panel geometry fields in Style. Capture the current outputs before each move.
- **Runtime** owns opaque binding lifetimes and generic element properties. Preserve deferred drops and rollback in `crates/runtime/src/tree.rs`. The two markers in `view_geometry.rs` describe separate layout and frame suppression. Layout consumes those properties without component knowledge.
- **Hosts** translate input through `crates/web/src/{canvas,render}/view_input.rs` and `overlay.rs`. Core computes the active layers and focus targets. Graphics consumes bounds for layout, drawing and hits in `crates/graphics/src/walker/fixed_layers.rs`. Recheck modal, non-modal and nested surfaces on every change.

## Anchored menus

Keep navigation, typeahead, choice state and menu roles in `crates/core/src/headless/menu.rs`. The composition in `crates/core/src/components/dropdown_menu.rs` and `dropdown_menu/input.rs` maps rows to that model and projects the active choice. Keep anchor resolution and nested routing reusable in `crates/core/src/components/overlay/anchor.rs`. Preserve the legacy Dropdown component and its callers as a separate migration.

The width presets, elevations and highlighted surfaces in `crates/style/src/dropdown_menu.rs` can move together into Kit. Retain the neutral `Elevation` and `Surface` values in Style. Inline padding is a resolved element property in `crates/runtime/src/view_geometry.rs`. The DOM adapter and Flex layout consume that property. Both hosts place panels using the trigger bounds after scrolling. Check parent-row activation through a nested panel, disabled actions, focus return and clipping with `verify-dropdown-menu.mjs`.

## Stable comparison inputs

Keep the [13 Dropdown Menu row IDs](viewer-dropdown-menu-rows.json) in reference order. Compare nested and top-level menu roles, checkboxes and radio groups using accessible labels, checked state and disabled state. Preserve the RTL-specific upstream source and shared checkbox keys in Complex.

Keep the page ID `drawer` and the [seven row IDs](viewer-drawer-rows.json) in order. The root, trigger, content, handle, header, title, description, footer and close parts use `drawer` and `drawer-*` slots. Map the reference popup to the Mik/ui content surface and the reference swipe handle to `drawer-handle`. Compare the delivery group by its radio roles, accessible labels and checked state.

Update [the source extractor](build-viewer-sources.mjs) and [source tests](viewer.test.mjs) with each move. Run [the interaction checks](verify-documented.mjs) and the [viewer checks](verify-viewer.mjs). Preserve the pinned React sources and the standalone measurement fixture.
