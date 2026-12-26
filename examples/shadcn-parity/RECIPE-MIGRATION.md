# Recipe and behavior inventory for [#1279](https://github.com/mikbry/ui/issues/1279)

This inventory tracks the published baseline `8788c78a1` and the subsequent increments through all seven Radio Group rows. The paths below are relative to the repository root. The current build still uses Core builders and Style recipes. The proposed destinations describe follow-up work.

## Design selection

| Existing source | Current responsibility | Extraction |
| --- | --- | --- |
| `crates/core/src/components/{badge,checkbox,command}.rs` | `.nova()`, custom prop writes, Command matching | Move the appearance choice to Kit. Preserve action IDs and semantics in Core. |
| `crates/core/src/components/{combobox,conversation}.rs` | Combobox appearance serialization and readback, Bubble `.rhea()` and classes | Resolve presentation at composition time. |
| `examples/shadcn-parity/src/viewer_{badge,bubble,card,checkbox,code_block,combobox,data_table}.rs` | Direct builder calls and the local Combobox `nova()` helper | Select the pinned recipe through Kit. Retain the actual upstream style per example. |
| `crates/graphics/src/{bridge,walker}.rs`, `crates/web/src/{measure,render}.rs` | Read branded props for measurement or rendering | Supply typed element geometry and paint. Keep measurement consistent with drawing and hit testing. |
| `crates/web/src/render.rs`, `crates/graphics/src/walker.rs` | Both call Badge and Button recipes. DOM also calls Accordion and Alert recipes. | Resolve component recipes before rendering. Keep generic element presentation and platform behavior in each host. |
| `crates/graphics/src/walker/conversation.rs` | Reads `bubble-rhea-content` for legacy paint | Migrate the remaining fill choices to typed element paint. Both paths already use a generic edge overlay for reaction placement. |

## Ownership and regression checks

- **Core** keeps disclosure, carousel, selection, overlay, table and gesture state. Check the custom disclosure trigger and existing Calendar, Combobox and Command host paths before moving composition. Preserve application actions and accessibility.
- **Basic** can take shared element composition from `crates/core/src/components/{accordion,disclosure,carousel,code_block,data_table,drawer,dropdown_menu,empty,radio_cards}.rs`. Keep higher-level designs in Kit. Verify live child replacement, failed lowering, keyboard focus and selection using `crates/core/tests/retained_*.rs`.
- **Kit** can take concrete recipes from `crates/style/src/{accordion,alert,badge,button,card,carousel,code_block,collapsible,data_table,drawer,dropdown_menu,empty,choice}.rs`. Keep generic tokens, paint, shadow layers, stroke and panel geometry fields in Style. Capture the current outputs before each move.
- **Runtime** owns opaque binding lifetimes and generic element properties. Preserve deferred drops and rollback in `crates/runtime/src/tree.rs`. The two markers in `view_geometry.rs` describe separate layout and frame suppression. Layout consumes those properties without component knowledge.
- **Hosts** translate input through `crates/web/src/{canvas,render}/view_input.rs` and `overlay.rs`. Core computes the active layers and focus targets. Graphics consumes bounds for layout, drawing and hits in `crates/graphics/src/walker/fixed_layers.rs`. Recheck modal, non-modal and nested surfaces on every change.

## Shared element projection

Core lowers dialog and alert panels out of flow, Calendar cells to square dimensions and Avatar content to overlapping layers. Layout consumes those geometry values independently of class names. Move the concrete dimensions in `crates/style/src/{avatar,dialog}.rs` to Kit. Preserve the spacing on composed Card sections, Breadcrumb structure and Command option semantics when extracting the builders. Keep live selection order in the headless Radio Group model and the identity mapping in Core. Native Graphics and Console forward input through the same view bindings.

## Timed previews

Keep visibility, delays and Escape suppression in `crates/core/src/headless/preview.rs`. Preserve the existing text-only API. The rich trigger and panel in `crates/core/src/components/hover_card.rs` can move to Basic with the reusable anchoring logic in `components/overlay/{hover,anchor}.rs`. Keep browser clock scheduling, focus and pointer events in the web adapters. Move the recipe in `crates/style/src/hover_card.rs` to Kit. Preserve the [four example IDs](viewer-hover-card-rows.json) and the repeated profile example. Recheck logical sides and the handoff from trigger to panel with [the Chrome runner](verify-hover-card.mjs).

## Anchored menus

Keep navigation, typeahead, choice state and menu roles in `crates/core/src/headless/menu.rs`. The composition in `crates/core/src/components/dropdown_menu.rs` and `dropdown_menu/input.rs` maps rows to that model and projects the active choice. Keep anchor resolution and nested routing reusable in `crates/core/src/components/overlay/anchor.rs`. Preserve the legacy Dropdown component and its callers as a separate migration.

The width presets, elevations and highlighted surfaces in `crates/style/src/dropdown_menu.rs` can move together into Kit. Retain the neutral `Elevation` and `Surface` values in Style. Inline padding is a resolved element property in `crates/runtime/src/view_geometry.rs`. The DOM adapter and Flex layout consume that property. Both hosts place panels using the trigger bounds after scrolling. Check parent-row activation through a nested panel, disabled actions, focus return and clipping with `verify-dropdown-menu.mjs`.

## Empty and its children

Move the ordinary element composition and named parts in `crates/core/src/components/empty.rs` to Basic and the values in `crates/style/src/empty.rs` to Kit. The state belongs to the supplied controls. The 48 px size extends `crates/core/src/components/avatar.rs` and the passive shortcut uses the existing Kbd through `crates/core/src/components/input_group.rs`. Capture both before moving their current renderer defaults. The legacy input row in `crates/layout/src/flex/input_group.rs` now measures nonshrinking leaves using normal subtree measurement. Replace its remaining class-specific layout with ordinary composition when migrating Input Group. Keep `DashedBorder` in Style and reuse the rounded-stroke renderer in `crates/graphics/src/walker/dashed_border.rs`.

## Field and range selection

Keep the existing Field API and its validation updates in `crates/core/src/components/field.rs` while migrating slot composition to Basic. Move `crates/style/src/{field,slider,choice}.rs` to Kit. Preserve the existing role and description associations for wrapped inputs. The DOM path still uses `apply_field_part`, opt-in CSS, and the existing FieldSlot compatibility path. Layout retains a fallback for older responsive Field trees. New rows use allocated width and generic weighted flex sizing.

The two-handle range keeps ordered endpoints, snapping and keyboard movement in `crates/core/src/headless/range_slider.rs`. Its labels, handles and bars in `crates/core/src/components/slider/range.rs` use ordinary elements. Preserve normalized pointer input and focus routing through ViewInput. Existing single-value Slider, Toggle, Select, Textarea and RadioGroup still use custom leaves. The Field examples add no new branded selection methods.

## Input and Input Group

Keep validation order and submit ownership in `crates/core/src/headless/form.rs`. Keep toggle and copy request lifetimes in `crates/core/src/headless/button/feedback.rs`. Element commands project the pressed and copied states, while the browser owns native constraints, file selection and clipboard permission. Move Form, Field, Button Group and Input Group composition in `crates/core/src/components` together to Basic. Keep editor IDs, labels, descriptions, action ownership and logical order stable.

Move the concrete group recipe in `crates/style/src/input_group.rs` to Kit alongside Field and the textarea sizing defaults. Preserve the existing joined-edge and group layout behavior in `crates/graphics/src/walker/{button_group,input_group}.rs`, `crates/layout/src/flex/input_group.rs` and `crates/web/styles.css` until equivalent generic geometry and paint are available. These are legacy dependencies. Input and Input Group introduce no branded builder methods.

## Input OTP

The [10 documented rows](viewer-input-otp-rows.json) use a single editing element. Keep pattern acceptance, selection, editing and completion in `crates/core/src/headless/input_otp.rs`. Move the projected slot, group, separator and caption composition in `crates/core/src/components/input_otp/slots.rs` to Basic. Move `crates/style/src/input_otp.rs` to Kit. Preserve the ordinary inline corner and outline values in Style. The existing branded calls listed above are unchanged.

The browser uses `crates/web/src/render/live_view.rs` for native selection and composition events. WebGPU uses the same Core projections through `crates/web/src/canvas.rs`. Preserve the callback boundary after the tree borrow. The limited retained DOM API cannot insert a projected editor or patch its input and visible output independently. The older constructor without slot options still serves callers using the original custom node in Graphics, Console and Web. Migrate those callers only after those hosts can refresh the shared outputs and deliver callbacks. Keep the old standalone fixture and the one-time-code autocomplete semantics covered.

## Item and composed menu entries

Keep link behavior in `crates/core/src/headless/link.rs`. Keep named parts, passive content validation, link binding and responsive group visibility in `crates/core/src/components/{item,view_input,avatar,dropdown_menu}.rs`. These are the shared building blocks for Basic. Preserve native anchor navigation and hit order when moving the Web projections. The runtime reads generic element semantics and stores no Item state.

Move the Item, portrait group and menu recipes from `crates/style/src/{item,avatar,dropdown_menu}.rs` into Kit during extraction. Keep hover paint and surfaces neutral. The Web adapter no longer dispatches on Item class names for semantics. Retire fallback rules in `crates/web/styles.css` and the Console checks for `mikui-item` and `mikui-item-title` in `crates/console/src/components.rs` once they consume shared parts. The seven viewer files listed under Design selection still contain 17 direct branded method calls. Item adds none.

Preserve the [11 Item IDs](viewer-item-rows.json) and use [the Chrome script](verify-item.mjs) plus `node examples/dialog-dom/check.mjs --item` for responsive wrapping, focus and native links. Keep the local image attribution and upstream source in the reference.

## Keyboard hints and associated controls

Keep trigger timing in `crates/core/src/headless/preview.rs` and the overlay bindings in `crates/core/src/components/overlay/hover.rs`. The ordinary keyboard, description and label parts in `crates/core/src/components/{kbd,tooltip,label}.rs` and passive add-on associations in `input_group.rs` are candidates for Basic. Preserve document-order ID resolution and the native label target. Runtime only carries generic inline geometry. Keep existing custom Kbd and Tooltip callers working during migration.

Move `crates/style/src/{kbd,tooltip,label}.rs` with the Button and Input Group recipes into Kit. Keep the inherited foreground, surface tint and intrinsic overlay measurement neutral. The same 17 branded calls remain in the seven files above. Neither page adds one.

Keep [six Kbd IDs](viewer-kbd-rows.json) and [three Label IDs](viewer-label-rows.json), including the exact shared Field checkout. Run [keyboard hint checks](verify-kbd.mjs) and [label checks](verify-label.mjs) across all three hosts. Preserve the distinction between the reference checkbox's hidden native label target and its visible keyboard stop.

## Timeline markers

Keep announcement policy in `crates/core/src/headless/marker.rs` and button and link activation in the shared headless bindings. Move ordinary marker parts from `crates/core/src/components/marker.rs` to Basic and the marker recipe from `crates/style/src/marker.rs` to Kit. Preserve the existing conversation projection and its callers until their own measurements are captured. Keep foreground, underline and shimmer as element presentations. The browser supplies the animation clock and respects reduced motion.

Compare [all eight IDs](viewer-marker-rows.json) with [the Chrome runner](verify-marker.mjs). Preserve status announcements without duplicate spinner names, disabled-scope cancellation, the native fragment link and the Revert notification. No new branded builder calls are needed.

## Menubar and shared action menus

Keep horizontal focus movement in `crates/core/src/headless/menubar.rs` and shared navigation, selection and controlled checks in `crates/core/src/headless/menu.rs`. Preserve the flat `Menubar::menu` route for existing callers. The shared trigger and popup parts in `crates/core/src/components/menubar/shared.rs` and `crates/core/src/components/dropdown_menu{.rs,/input.rs}` can move into Basic together. Check the callback indices and disabled states before migrating existing callers.

Move the concrete recipes from `crates/style/src/{menubar,dropdown_menu}.rs` into Kit. Keep intrinsic sizing, cross-axis offsets and expanded paint generic. No new branded builder calls were added. Compare [the six rows](viewer-menubar-rows.json) with [the Chrome runner](verify-menubar.mjs), including trigger movement with panels closed and open, persistent and fixed selections, hover across nested menus, narrow wrapping and logical submenu placement.

## Message threads and their content

Keep reaction group names in `crates/core/src/headless/message.rs`, status announcements in `headless/marker.rs` and action dispatch on ordinary buttons. The row, group, avatar, header, content and footer builders in `crates/core/src/components/conversation/message.rs` and the bubble and media composition in `conversation/content.rs` can move to Basic. Retain the old Conversation slots for existing callers during migration. The existing seven viewer modules above still contain 17 direct branded calls. Message adds none.

The two recipe files `crates/style/src/{message,message_content}.rs` can move to Kit. Leave theme paint and paragraph metrics in Style. The generic `ReverseRow`, `FitContent` and `EdgeOverlay` properties in `crates/runtime/src/view_geometry.rs` describe sizing and position. Both DOM and Layout use them, including the previous Bubble reaction path. Preserve the [six Message rows](viewer-message-rows.json), named actions, avatar slots and logical alignment in [Chrome](verify-message.mjs).

## Stable comparison inputs

Keep the [15 Input row IDs](viewer-input-rows.json) and [14 Input Group row IDs](viewer-input-group-rows.json). Compare actual native file selection across redraws, validation focus order, async feedback for overlapping copy requests and RTL add-on placement. Check the joined input with both pointer and keyboard.

Keep the [13 Field IDs](viewer-field-rows.json), named checkout inputs, and the two slider handles. Verify the form and range scripts when moving controls, including narrow and wide layouts, both writing directions and pointer capture loss.

Keep the [seven Empty row IDs](viewer-empty-rows.json), upstream frame height and local avatar assets. Verify accessible links, editor input, and RTL reading order with `verify-empty.mjs`.

Keep the [13 Dropdown Menu row IDs](viewer-dropdown-menu-rows.json) in reference order. Compare nested and top-level menu roles, checkboxes and radio groups using accessible labels, checked state and disabled state. Preserve the RTL-specific upstream source and shared checkbox keys in Complex.

Keep the page ID `drawer` and the [seven row IDs](viewer-drawer-rows.json) in order. The root, trigger, content, handle, header, title, description, footer and close parts use `drawer` and `drawer-*` slots. Map the reference popup to the Mik/ui content surface and the reference swipe handle to `drawer-handle`. Compare the delivery group by its radio roles, accessible labels and checked state.

Update [the source extractor](build-viewer-sources.mjs) and [source tests](viewer.test.mjs) with each move. Run [the interaction checks](verify-documented.mjs) and the [viewer checks](verify-viewer.mjs). Preserve the pinned React sources and the standalone measurement fixture.

## Message Scroller

Keep the slider model, preset identity and elapsed time in `crates/core/src/headless/{slider.rs,message_scroller/motion.rs}`. Move `crates/core/src/components/message_scroller/{context,motion}.rs`, the shared composer and the menu's selected label projection into Basic. Preserve the initial exchange count, per-send preset capture, adjustable peek and keyboard behavior. The concrete inline slider values in `crates/style/src/slider.rs` and entry curves in `crates/style/src/message_scroller.rs` move to Kit. The original 17 branded calls remain unchanged.

Keep `PaintMotion` in `crates/style/src/element.rs` generic. DOM projects it on the moving child through `crates/web/src/render/view_geometry.rs`. Graphics translates that subtree and pointer targets after measuring scroll bounds in `crates/graphics/src/walker.rs`. The item wrapper stays put. Foreground blur still needs a Graphics compositor. Exercise all seven presets and reduced motion with `node examples/shadcn-parity/verify-message-scroller.mjs --motion` alongside the ordinary interaction checks.

Keep the scripted transport state and timing in `crates/core/src/headless/message_scroller/chat.rs`. Move the read-only composer in `crates/core/src/components/message_scroller/chat.rs` to Basic with the scroller. The transcript, action labels and assets remain application data. The composer measurements, prompt colors and scoped Empty recipe in `crates/style/src/message_scroller.rs` move to Kit. Preserve the shared Empty recipe parameter and dropdown placement above the trigger. Keep `Paint::InputTint` with token operations. Both browser hosts report elapsed time through generic delayed ticks. The DOM adapter retains managed button actions and avoids replacing unchanged text.

Keep the measurement and anchoring model in `crates/core/src/headless/message_scroller.rs`. Its initial position, requested jumps, visible IDs, scroll directions and current turn survive a change of recipe. Move the transcript slots and lowering in `crates/core/src/components/message_scroller.rs` to Basic and its card, menu and spacing recipe in `crates/style/src/message_scroller.rs` to Kit. Preserve the existing 17 branded calls pending the separate migration. This component adds none.

Keep history windows, the opening preference and directional tab navigation in Headless. Move `crates/core/src/components/message_scroller/controls.rs` to Basic with the scroller. The tab track, selected surface, history footer and notice styles belong in Kit with the rest of the recipe. Preserve the reusable description-only Tooltip and the generic one-shot timer in ViewInput. Check the real history prepend, reset, disabled labels, notification lifetime and last-anchor margin on both hosts when moving the recipe.

Keep `Paint::PrimaryTone` with the shared palette operations. The lightness and chroma choices in `crates/style/src/message_content.rs` move with the Bubble recipe to Kit. DOM and WebGPU resolve the paint using the active primary token.

Keep `TurnSequence`, `AnchorRole`, roving keyboard focus and the measured anchor policy in Headless. Move `crates/core/src/components/message_scroller/turns.rs` to Basic with the scroller. The selector, empty icon sizing and footer values in the Message Scroller recipe move to Kit. Keep the existing Empty, Marker, Message, Bubble and Button paths shared. The scroll reserve uses an ordinary sized view and visible item bounds. Verify its height shrinks as replies arrive and clears on reset. The DOM input adapter applies initial managed visibility before measuring, including when a flex utility would otherwise display hidden content.

The reusable binding in `crates/core/src/components/scroll_projection.rs` exchanges measured bounds and offsets with `crates/web/src/render/scroll_projection.rs` and `crates/web/src/canvas.rs`. Keep browser event handling and geometry sampling in those adapters. The generic `CenterInline` modifier on edge overlays belongs with ordinary layout properties. Recheck keyboard jumps, current outline selection, scrolling, RTL, resize and narrow panels with [the interaction test](verify-message-scroller.mjs).

## Native Select

The five examples in `examples/shadcn-parity/src/viewer_native_select.rs` use the shared Select builder. The viewer carries the selected status across locale navigation. It supplies option values and translated labels. The existing branded call sites above are unchanged.

- Keep disabled group semantics, selection and prefix matching in `crates/core/src/headless/select.rs`. Keep the native field, groups, options and callbacks in shared composition when moving `crates/core/src/components/select.rs` to Basic. Preserve Calendar's embedded field sizing.
- Extract `crates/style/src/native_select.rs` into Kit. Keep `ChoiceField`, `LabelBox` and paint order in neutral element presentation. The existing DOM and Graphics Select adapters project these values. The intrinsic sizing hook in Layout has no field names or recipe values.
- Test the platform picker and the canvas popup independently. Verify long lists, nested clipping and assistive technology before claiming platform parity.

## Navigation Menu

- Keep item selection, direction-aware navigation and dwell timing in `crates/core/src/headless/{navigation_menu,preview}.rs`. The existing stand-alone web adapter uses the original headless navigation API.
- Move the shared landmark, triggers, anchors and input bindings in `crates/core/src/components/navigation_menu.rs` and its `input.rs` to Basic. Preserve sequential focus across the entire group and native anchor activation. Keep popup geometry, focus scopes and visibility projection in shared overlay support.
- Move `crates/style/src/navigation_menu.rs` into Kit. Keep responsive anchor width and alignment in neutral element presentation. The examples share one builder with translated labels, destinations and icon documents. No new branded call sites were added. The viewer still has 17 calls in the seven files listed above.

## Pagination

- Preserve the existing computed range API alongside authored destinations, current status and accessible names in `crates/core/src/headless/pagination.rs`. Keep navigation native for destinations with an href.
- Move the shared landmark, item list, link and ellipsis parts in `crates/core/src/components/pagination/links.rs` to Basic. Keep the optional Field and Select composition in `page_size.rs` and the page-size value in caller state. The existing `Pagination` API remains available.
- Extract `crates/style/src/pagination.rs` with the Button metrics into Kit. Keep the shared `Paint::Themed` and `MirrorInRtl` values in `crates/style/src/element.rs`. Logical padding is ordinary view geometry. Keep hit-region projection in `crates/web/src/canvas/link_clip.rs` and icon projection in `crates/web/src/render/icon.rs` and `crates/graphics/src/walker/icon.rs`. No branded methods were added. The viewer still has 17 calls in the same seven files.

## Popover

- Preserve the original `Popover::new` and mounted-editor behavior for existing callers. The viewer uses `Popover::with_trigger` and opts into reset on reopen in Preview and Form. Keep activation, editor defaults, focus selection and semantics in `crates/core/src/headless/popover.rs`.
- Move the trigger, panel and header parts in `crates/core/src/components/popover/content.rs` to Basic with the ordinary Field and View compositions from `layout.rs`. Keep logical alignment, focus scopes and collision policy in the shared overlay code. Browser adapters project focus and edited values.
- Extract `crates/style/src/popover.rs` and `crates/style/src/popover_layout.rs` into Kit. They own typography, elevation, sizing, field columns and spacing. The existing 17 branded calls in seven viewer modules remain unchanged.

## Progress

- Keep range normalization, optional values, scheduled changes, slider input and accessibility in `crates/core/src/headless/{progress,slider}.rs`. The current `Progress` builder still accepts its original custom-node path, used by the standalone showcase. The new composition and `ControlledProgress` lower to ordinary elements.
- Move the named parts in `crates/core/src/components/progress/{composed,controlled}.rs` and `components/slider/rail.rs` to Basic. Message Scroller uses the same slider rail and headless interactions. Preserve the existing slider and range APIs, their call sites and the grouped control’s output bindings.
- Move the track surfaces, caption rhythm, fill timing and sizing in `crates/style/src/{progress,slider}.rs` to Kit. No branded methods were added. There are still 17 branded calls across seven viewer modules.
- Browser adapters in `crates/web/src/{render,canvas}/view_input.rs` schedule a pending view timer at mount. WebGPU also picks up tickets when new rows mount inside a windowed area. The DOM output adapter in `crates/web/src/render/live_view.rs` reconciles attributes owned by each view. Keep passive accessibility metadata and appearance in `crates/web/src/live_update.rs` when copying eligible static trees. These are shared platform services. Keep the existing host-specific paths for raw progress and slider nodes on the migration list.

## Questionnaire

- Keep answers, skip and reset rules, item visibility, validation, navigation requests, keyboard handling and accessibility in `crates/core/src/headless/questionnaire.rs` and its submodules. The controlled example supplies the current item and change handler from its host.
- Move the named form, question, choice, input, actions and dialog composition in `crates/core/src/components/questionnaire.rs` and `components/questionnaire/{parts,input}.rs` to Basic. Keep the application prompts and callbacks in the example. The inspector includes both the definitions and the actual recipe and input paths.
- Move `crates/style/src/questionnaire.rs` to Kit. This increment leaves the 17 existing branded calls across seven viewer files unchanged. The flex layout and DOM adapter consume generic geometry on buttons and editors. Neither needs a form-specific layout path.
- Keep the generic view response in Core. Both web adapters project focus and invoke the queued notification after releasing the host borrow. WebGPU captures callbacks at dispatch so retiring a windowed row cannot lose them. Negative-tabindex groups mark a navigation position without becoming permanent Tab stops. The DOM shares the live output cache between native input and view events, and synchronizes initialized outputs before opening a retained overlay. Check clearing fixed choices during freeform input, disabled activation, owner veto, cancel/reopen, submit and trigger focus in regression runs. Native Graphics still needs a corresponding focus and notification check.

## Radio Group

Keep the [seven row IDs](viewer-radio-group-rows.json) and the option values in [the viewer](src/viewer_radio_group.rs) stable. The RTL picker saves the current value for a pane reload. It has no styling or keyboard policy.

- Headless selection, disabled choices, wrapping, direction, roving Tab and semantics live in `crates/core/src/headless/radio_group.rs`. Group-level legacy navigation retains Home and End. Focused field navigation follows the pinned keyboard behavior.
- The future Basic composition can take `RadioGroup::fields`, `RadioFields` and `RadioItem` from `crates/core/src/components/radio_group/fields.rs`. These lower the legend, labels, descriptions, cards and indicators to ordinary elements. The existing `RadioGroup::new` fixture and `RadioCards` callers retain their APIs. Check these callers separately before migrating them.
- Keep the recipe in `crates/style/src/radio_group.rs` with the shared standalone Label recipe in `crates/style/src/label.rs`. Reuse the generic view input adapters. This increment adds no branded methods or calls.

## Resizable

- Split sizes, limits and keyboard steps stay in `crates/core/src/headless/resizable.rs`. `crates/web/src/resizable.rs` owns the DOM projection and `crates/graphics/src/components/resizable` the native painting.
- The four [viewer scenes](src/viewer_resizable.rs) describe their splits with plain views and mount `WebResizable` once. A shared composition could replace that step. This increment adds no recipe and no branded method.
- A browser canvas mount and a handle part are open library work.

## Scroll Area

- The [three scenes](src/viewer_scroll_area.rs) compose the public `ScrollArea`, `Separator`, `Image` and `Text`. They add no recipe and no branded method.
- A horizontal axis, a scrollbar part and caller spacing on `Separator` in the canvas host are open library work.

## Select

- The [seven scenes](src/viewer_select.rs) use the public `Select` with option values and groups, `Field` for the label and error, and `Toggle` for the authored switch. They add no recipe and no branded method.
- Positioned popup options, a separator part and caller width handling are open library work.

## Separator

- The [five scenes](src/viewer_separator.rs) use the public `Separator` with plain view and text elements. They add no recipe and no branded method.
- Cross-axis stretching in the canvas host is open library work.

## Sheet

- Open state, sides, extent and dismissal stay in `crates/core/src/headless/sheet.rs`, with the DOM projection in `crates/web/src/sheet.rs`.
- The [four scenes](src/viewer_sheet.rs) author plain views and hand them to `WebSheet`. The footer button calls its public `close`. They add no recipe and no branded method.
- A responsive Sheet recipe with header, title, description and footer parts, a browser canvas mount, an optional corner button and a close part are open library work.

## Sidebar

- Mode and open state stay in `crates/core/src/headless/sidebar.rs`, with the DOM projection in `crates/web/src/sidebar.rs`.
- The [scene](src/viewer_sidebar.rs) composes Button, Collapsible, Dropdown Menu and Avatar and hands them to `WebSidebar`. It adds no recipe and no branded method.
- Team selection uses `MenuEntry::on_select` and `DomMount::set_button_state` on a separately mounted navigation.
- Sidebar parts, an icon rail, retained updates for Buttons with icons and a browser canvas mount are open library work.

## Skeleton

- The [seven scenes](src/viewer_skeleton.rs) use `Skeleton::width`, `height` and `class`. They add no recipe and no branded method.
- Fluid WebGPU placeholders (percentage, `w-full`, `flex-1` and aspect classes) and Card header content are open library work.

## Slider

- The [seven scenes](src/viewer_slider.rs) use the shared `Slider` and, for Range and Controlled, `RangeSlider` with its `description` readout. They add no recipe and no branded method.
- A third thumb, vertical tracks, an untitled range, a `Slider` accessible name, and browser canvas `Slider` keys and RTL are open library work.

## Switch

- The [seven scenes](src/viewer_switch.rs) use `Toggle`, `Toggle::on_change` and `Field`. They add no recipe and no branded method.
- A web renderer switch recipe, sizes, a choice card and an invalid ring are open library work.

## Spinner

- The [eight scenes](src/viewer_spinner.rs) use `Spinner`, `Button::loading`, `Badge::spinner`, `InputGroup`, `Empty` and `Item`. They add no recipe and no branded method.
- A replaceable glyph, WebGPU spinner sizes and an Empty media tile for components are open library work.
