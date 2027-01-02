# Changelog

All notable changes to mikui will be documented in this file. The format is based
on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) (pre-1.0,
breaking changes can land on minor bumps).

## [Unreleased]

### Breaking changes
- **The window code reads neutral events, also on winit (#1166).** `InputRouter::route` and `route_with_toast` take `mikui_core::platform::window_event::WindowEvent`; `route_device_event` its `DeviceId`; `router_key_from_winit`, `dispatch_custom_key` its `PhysicalKey`; `PointerState::update_cursor` its `PhysicalPosition`; `left_button_state` its `MouseButton` and `ElementState`; `LinuxAccessibility::window_event` and `WindowsAccessibility::window_event` its `WindowEvent`. A host with a winit loop converts at its door with the new `mikui_native::winit_events` (`window_event`, `physical_key`, `device_id` and one function for each other type; feature `winit`): `router.route(&mikui_native::winit_events::window_event(&event), hits, scale)`. An event without a neutral form becomes `WindowEvent::Unnamed`, which is routed as before. `WgpuApp` as a winit `ApplicationHandler` is unchanged.
- **A vertical `Separator` stretches as the reference's does (#1369).** In a column without a height of its own it no longer fills it, and with `h-*` or `max-h-*` in an `items-center` row it stands at the start of the row. In the browser it now shows in a row of automatic height, where it was 0 px high.
- **The scene has a module of its own, `mikui_graphics::scene` (#1166).** `Scene`, `Primitive`, the scope values `NodeTransform`, `ActiveTransform`, `SelectionPass` and `DisabledLayerMarker`, and what a primitive carries (`Shadow`, `Quad`, `Backdrop`, `Stroke`, `Text`, `Icon`, `Scrim`, `ImageEncoding`, `ImageSource`, `PlacedImage`, `PlacedVectorPath`) move there from `mikui_graphics::types`; `mikui_graphics::render_command` is `mikui_graphics::scene::command`. The names at the root of the crate are unchanged. Replace `types::` with `scene::` for these names.
- **`mikui-vector2d-wgpu` is renamed `mikui-wgpu` (#1166).** The crate moves to `crates/wgpu` and its library is `mikui_wgpu`; its API is unchanged. Replace `mikui-vector2d-wgpu` with `mikui-wgpu` in `Cargo.toml` and `mikui_vector2d_wgpu::` with `mikui_wgpu::` in code. Older records keep the old name.
- **Three Tabs items are removed (#1369).** `mikui_graphics::bridge::builtins::TabsRenderer` and the `"tabs"` custom kind it drew, `WgpuTheme::tabs_list` and `mikui_web::render::recheck_tabs_panel_focusability_after_mount`. Tabs are now built from ordinary elements.
- **The Card is drawn from the reference's measured values, in the browser and in native windows (#1369).** Every `Card`, bare or composed, loses its border and shadow for a 1 px ring just outside the box, and its radius is 14 px. In the browser the radius is `--radius-xl`, or `--radius` times 1.4 where that is not set; `--border` no longer colours the edge. A theme's own `card_shadow`, transparent by default now, applies to every Card, composed ones too. A composed Card has `data-slot="card"` and `data-size`, takes the reference's spacing above and below as the spacing picker changes, sets its plain text at 14/20 unless the caller names a size, and keeps its look in a dialog. Its cover has the card's corners above and is square below. `CardHeader::new(title, "")` adds no description, and a header's action is as high as its content.
- **Three layout and image faults that the Card showed, on the canvas and in native windows (#1369).** A row with `items-start` no longer stretches its children. An image with `w-full` or a fraction such as `w-1/2` takes that share of its row or column. An image draws each corner with its own radius, not with the top left one's.
- **`mikui` opens a window by default (#1445).** `default` is now `wgpu` and `slug`, so `cargo add mikui` is enough for a native window. Cargo adds up the features of every crate in a program, so `web` and `console` each win over `wgpu` where two renderers used to be a compile error. A Web or a Console application must write:
  ```toml
  mikui = { version = "0.11", default-features = false, features = ["web"] }
  mikui = { version = "0.11", default-features = false, features = ["console"] }
  ```
  `web` with `console` is still refused. On wasm32 the only renderer is `web`: `wgpu` or `console` without it is refused. Effects to know:
  - When another crate of the program turns on `console` or `web`, the methods of the deprecated `Mikui` that only Graphics has are not there.
  - `mikui::graphics` and `mikui::console` are not there on wasm32.
  - On native, `console` or `web` without `default-features = false` still builds the Graphics crate.
- **In the prelude and `mikui::`, the plain name is the component (#1445).** The logic types keep their names in `mikui_core::headless`.

  | Old name | New name |
  | --- | --- |
  | `Dialog` (logic) | `HeadlessDialog` |
  | `Drawer` (logic) | `HeadlessDrawer` |
  | `NavigationMenu` (logic) | `HeadlessNavigationMenu` |
  | `Select` (logic) | `HeadlessSelect` |
  | `Combobox` (logic) | `HeadlessCombobox` |
  | `Dropdown` | `HeadlessDropdown` |
  | `Sheet` | `HeadlessSheet` |
  | `Sidebar` | `HeadlessSidebar` |
  | `Resizable` | `HeadlessResizable` |
  | `ButtonSize` (of `HeadlessButton`) | `HeadlessButtonSize` |
  | `SelectComponent` | `Select` |
  | `ComboboxComponent` | `Combobox` |

  `ButtonSize` is now the type that `Button::size` takes. The same names change in `mikui_console`, `mikui_web` and their preludes.
- **A number field (#1427).** `mikui_runtime::TextFieldKind` has a new variant, `Number`; a `match` that names every kind must add it. The DOM has `<input type="number">` and keeps the application's last value while the text is not a number. The canvas and native windows refuse what Chrome refuses, report the rest as typed (`"1-"`, `"1,5"`) and have no step arrows or keys.
- `mikui_text::LayoutSpec` and `mikui_graphics::TextStyle` gain the field `base_direction` (automatic by default); a literal that names every field must set it (#1427).
- **Text entries have the reference's text (#1427).** In the DOM, 16/24 below 768px and 14/20 from there, with a muted placeholder, whatever the size around them; a box whose height followed its line is taller, as is a canvas or native `Textarea` below 768px. On the canvas and in native windows the caret has the value's colour, a class's text colour reaches value and caret, a disabled field shows at 0.5, and the input among a Combobox's chips is 14/20. A `text-*` class of the caller still wins. `mikui_layout::LeafMeasure` has a new defaulted method, `measure_text_field_leaf`.
- **Text entries are right to left in a right-to-left page on the canvas and in native windows (#1427):** value, placeholder, caret and selection of fields, a `Textarea`, a one-time code and the text a canvas Combobox paints itself. A telephone field stays left to right, and in a left-to-right page a field is left to right whatever its text. Left and Right move as in a browser. A click beside a canvas Combobox's chips or icon finds the character under it, in both directions.
- **A single-line field's line stands where a browser puts it (#1427),** on the canvas and in native windows: value, placeholder, caret and selection can move by up to a pixel.
- **A line height in `Field::label_class` wins (#1427).** A `leading-*` class there replaces the label's own `leading-snug`; before, the page kept the label's own.
- **Translucent text is as strong as in a browser (#1427),** on the canvas and in native windows: dark text at half opacity on a light page was about a quarter too pale, light text on a dark page too bright. Opaque text, and a target that blends on sRGB-encoded channels, are unchanged.
- **In the DOM a `ScrollArea` is three parts (#1428):** `div.scroll-area` (the root) holds `div.scroll-area-viewport`, which scrolls and holds the children, and the bars. CSS or a script that expected `.scroll-area` to be the scrolling element finds the root; use the viewport. Classes that lay out children (`flex-row`, `gap-*`, `p-*`, ...) go to the viewport, the others stay on the root, and the role, name and Tab stop of the area are the viewport's. The areas inside built-in panels (`Frameless`) stay one element.
- `mikui_graphics::walker::WalkOutput` has two new fields, `scroll_offsets_x` and `scroll_content_widths`. Code that builds or destructures the struct must name them. (#1428)
- **An `icon-xs` button in an Input Group draws a 16 px icon (#1429),** as the reference's. A `span` of the class `font-medium` in `Text::from_markup` has the medium weight (`InlineStyle` gains the field `medium`), and `AppTree::set_rich_text` replaces inline text. In the DOM, a `justify-*` class of the caller wins for a button in a group, the calendar's weekday names state their weight, the Date Picker panel stands on the device's pixel grid, and a canvas draws a Button's icon on the device's pixel rows.
- **An icon button in an Input Group is its own square on a canvas (#1429),** 24 px for `ButtonSize::IconXs` in place of 16. The new `InputGroup::nova` gives a group the reference's 32 px height and insets; the default look does not change.
- **The Date Picker panel stands where the reference puts it (#1429).** It goes beside its trigger when there is no room above or below, follows a trigger painted on a canvas while the page or a scroll area moves, takes its direction from the page, and `WebDatePicker::set_align_offset` moves an aligned panel. An action button a picker adopted in an Input Group keeps its end margin.
- **A shortcut or description tooltip pads its caption as the reference (#1429),** 12 px in place of 6 (6 stays on an edge with keys), and `mikui_style::tooltip::TooltipRecipe` gains the field `caption_padding`. On the web canvas, a press on a canvas partly out of view no longer scrolls the page and closes the list it opened.
- **The Combobox panel stands and measures as the reference's (#1429).** It goes above its anchor when there is more room there, gives up list height in a short window, and opening it no longer scrolls the page. With the Nova look, in DOM and canvas, it stands against the input and is 28px wider than it, with 28px rows. On the Web its clear button draws the reference's 16px cross.
- **Popover, Hover Card and Dropdown Menu panels stand where the reference puts them (#1429).** One collision rule keeps 5 px to the window: a popup with no room above or below goes to a side at its full size and may pass the window's edge, a menu keeps its side and scrolls. Submenus and menubar-recipe menus are unchanged; the web projection of the retained Menubar follows the rule. `hover_card::placement` now returns `Placed` (rectangle, side and height left) instead of a `Rect`; `popover::place_popup` is new. On canvas and native, Popover and Hover Card panels are 2 px lower in height.
- **The Calendar's layout is the reference's (#1429).** It lays out its rows without utility classes, a border adds to its width, weekday names and week numbers are 0.8rem, the month and year pickers are as wide as their label, two months have one Previous and one Next, and days beyond the first or last reachable month are not drawn; `Calendar::wide_cell_size` sets larger cells from 768 px. A Date Picker's Calendar panel has the Popover's ring and shadow. `mikui_core::components::calendar::narrow_width` is replaced by `cell_sides`, and `mikui_runtime::ResolvedStyle` gains the field `text_rem_08`, so a struct literal of it must set it.
- **A `w-full` box in a row starts from the row's width, and a time field has the reference's padding and smallest width (#1429).** Such a box shrinks by that basis, or takes its own line when the row wraps; a time field has `px-2.5` in DOM and on a canvas. `LeafMeasure` gains `text_field_min_width`, with a default.
- **The Calendar's day notes, preset rows and card footers follow the reference (#1429).** A day with `weekday_annotations` has its number and note where the reference has them. The new `Calendar::preset_row` gives the presets as a `CalendarPresets` row that can stand outside the calendar, as in a `CardFooter`. A card's footer is filled with half of the muted colour on a canvas too, shows its top line there, and takes the caller's `bg-*`. On a canvas, an icon add-on of an Input Group is inset 8 px, as in DOM, and a card footer with `justify-end` puts its children at the end.
- **The Calendar's days and selects are painted as the reference's (#1429),** in DOM and on canvas. A selected day fills its whole 28 px cell and has no border, its corners follow its place (single, range end, first or last of a week), and a range's fill goes on behind its ends. Today and the middle of a range use the `muted` and `foreground` tokens instead of `accent`. A day marked unavailable is at half opacity, any other disabled day at a quarter. Right to left, the month and year selects keep the reference's insets. A range's ends carry the classes `calendar-range-start` and `calendar-range-end`. In DOM, a day that a click or a key selects or clears now takes its new colours; before, it kept the old ones.
- **A padding the caller gives a Card wins (#1429).** `p-*`, `px-*`, `py-*`, `pt-*` and `pb-*` on `Card` and `CardContent`, and `p-*` on `CardFooter`, replace the default for the sides they name, so `p-0` removes it, also over the `p-4` of `Card::header`; the top below a cover and the bottom above a footer stay flush. A footer's top border now takes 1 px, and the DOM draws it without a utility stylesheet.
- **Underlines and lines of fallback glyphs stand on a browser's pixel rows (#1429).** A host that walks a tree itself gives the surface's scale with `WgpuRendererRegistry::set_device_pixel_ratio` (1 until set); `mikui_text::TextSystem` gains `is_fallback_of`, with a default.
- `mikui_runtime::view_geometry::ViewGeometry` has a new field, `min_height`: a literal that names every field must add it (#1367).
- `mikui_graphics::render::SurfaceRenderer::device` and `queue` (also through `Renderer` and `AppKitRenderer`) return an `Option`, `None` while the graphics device is lost. A host makes its textures again on the new device and registers them; an old handle draws nothing. `RenderOutcome` gains `DeviceLost`; the enum is `#[non_exhaustive]`. (#1422)
- **`Slider` is built from elements (#1367).** It lowers to a root, control, track, range and thumbs instead of a `"slider"` custom node, so code that searched for that node reads the slider with `components::slider::read`. The DOM renderer, the canvas and native windows draw and drive them. The control is as thick as the track and the thumbs reach over its edges. A custom `"slider"` node pushed by hand is read and changed as before.
- **On Web a `Slider` is the reference's elements, not one native range (#1367).** Each thumb holds a visually hidden `<input type=range step="any">`, which has the role, name, value and tab stop. Keys and the pointer are handled by the Slider, so the browser reports no `input` event for them; an `input` event from assistive technology or a script is taken. Selectors and styles for the single `input.slider` no longer match it. A page that does not load `DEFAULT_COMPONENT_CSS` gets the Slider's own rules in the lowest cascade layer, `mikui-slider-fallback`, and so does a shadow root that holds a Slider. `DomMount::set_slider_value` and `DomMount::update_slider` change a mounted one.
- **Dragging a thumb of a `Slider` or `RangeSlider` pushes the others (#1367)** and leaves them where it pushed them, where it used to stop at them. Keys still stop. A press on a thumb or its hit area moves nothing. `headless::RangeSlider::drag` follows the same rules, and `ControlledProgress` shows the lowest value.
- A `RangeSlider` keeps the values a user set when its view runs again, where it used to go back to the view's; new start values are not taken (#1367).
- `ViewEvent::Drag` on a `VerticalDrag` surface runs from the bottom, with the height as `width`, and its fraction need not be clamped (#1367).
- `ViewEvent` has a new variant, `Value`, a value given to one control: an exhaustive `match` needs an arm for it (#1367).
- `mikui_native::appkit::AccessibilityAction` gains `Increment` and `Decrement`; the enum is not `#[non_exhaustive]`, so exhaustive matches need new arms (#1367).
- `mikui_style::slider` no longer has `ROOT`, `TRACK`, `THUMB`, `thumb()` and `rail()`; the values are in `mikui_style::measured::shadcn_nova::slider` (#1367).
- `mikui_graphics::types::ImageSource` gains `Pixels` and `mikui_graphics::slug_text::SlugRunResult` gains `pictures` (#1431), so an exhaustive `match` on the first and a struct literal of the second need them.
- `mikui_core::components::view_input::EditorInput` gains `Replace`, so exhaustive matches need a new arm. (#1394)
- `mikui_core::text_access::TextAccessRefusal` gains `OutOfRange`, so exhaustive matches need a new arm. (#1394)
- `mikui_core::text_access::TextAccess` gains `ReplaceRange`; the enum is not `#[non_exhaustive]`, so exhaustive matches need a new arm. (#1394)
- `mikui_core::text_access::select_range` takes whole characters: an end inside one moves outward, a caret to its start. A count in `TextUnit::Chars` past the end is now the end instead of `OutOfRange`, and a password counts its bullets whatever the unit. (#1394)
- `mikui_core::platform::cut_focused_selection` now returns `false` for a read-only field: it writes nothing to the clipboard and does not call `done`. `CutOutcome::ReadOnly` is left for a field that turns read-only while the clipboard is written. (#1394)
- `mikui_graphics::walk_app_tree_windowed_with_focus` takes the composition to paint, an `Option<Composing>`, as its last argument; pass `None` without one. (#1394)
- **A program write never breaks a text composition (#1393).** While a field composes, `AppTree::set_text_field_value`, `set_text_field_state` and `interact::set_value` no longer write at once: the text, caret and anchor are held until the composition ends, the last write wins, and the two setters return `false` for the text. A composition that leaves the text as it was shows the held text without a report; one that changes it reports what was typed, once, and drops the held text. A write no longer replaces the text that the composition started from, which gave a missing or a wrong report. To write at once, call `confirm_text_composition` or `cancel_text_composition` first. `set_custom_props` follows the same rule for the text of a composing textarea. A composing one-time code is normalised after the composition, not during it, and `on_complete` compares with the code at the start of the composition. Text that reads as that code again once normalised is no change: a held write then shows, with no report. `begin_text_composition` opens nothing on a field that is already read-only or disabled, and Cut deletes nothing from a field with an open composition.
- **A `Button` takes the width its classes author (#1368).** `w-N`, within `max-w-*` and at its breakpoint, was ignored on the shared layout engine, so the button stayed as wide as its label. `font-normal` gives its label the regular weight, and `Button::placeholder` writes the label in the muted colour while nothing is chosen; a chosen date on the canvas takes the colours of the variant. `w-full md:w-N` is as wide as its parent below the breakpoint and N from it on. `mikui_runtime::ResolvedStyle` gains the field `font_normal`, so a struct literal of it needs it.
- **One keyboard focus ring on both renderers, as in the reference (#1368).** Controls take a border in the `ring` colour and a 3 px halo of it at 50 %, mixed as a browser mixes it; links in a Breadcrumb or a text take a 2 px outline. A focused invalid radio, whose error ring shows at all times, takes a 2 px line in the `ring` colour round its row. A dark outline `Button` keeps its border on focus, and the default outline of focused controls in a mounted root is `ring` at 50 % instead of the browser's colour. The dark `destructive` token of the graphics theme is now opaque (it was at 92 %). On the canvas a button without a visible border no longer paints its fill under that border, so the fill is 1 px smaller on each side.
- **A `Separator` takes the size of its row or column on the shared layout engine (#1368).** Without a size of its own, a horizontal one is as wide as its parent and a vertical one as high as its row, instead of 100 px; a vertical one outside a row has no height unless its column has a definite one. `my-*` now sets the top and bottom margin, and `mt-*` and `mb-*` win over it.
- **`Select::new()` is a Select with a list of its own.** It lowers to a wrapper `View` that holds the `"select"` node, whose `kind` prop is `"list"`, and the list's nodes, so a select is no longer a direct child of where it was added. `item`, `group`, `disabled_group`, `placeholder`, `small`, `name`, `required` and `invalid` no longer make it native: use `Select::native(..)` for the browser's or system's menu. (#1367)
- **A real Select starts with no choice.** `Select::new().option(..)` chose the first option; it now shows the placeholder, its value is empty and nothing is submitted until one is chosen; choosing a `SelectOption::without_value` item is no choice either, while an option with an empty value is one and is submitted. A `required` Select stays invalid with either. Call `selected(0)` for the former behaviour. A chosen option that a new run of the view no longer has gives way to that view's `selected`, or to no choice without one. (#1367)
- **On Web `Select::new()` is the reference's Select, not the browser's `<select>`.** It is a `<button role="combobox">` that carries the node's class and `id`, with a list of its own and a hidden input for the form. Selectors, tests and scripts that looked for a `select` must look for the button, or the application uses `Select::native(..)`. (#1367)
- On Console, `Select::new()` now opens its list on Enter. In native windows and on the web canvas its options are elements of the tree, not rows painted from the Select's props, and the first press beside the open list only closes it. A host or test that pressed or read the rows must use the list's elements, or the application uses `Select::native(..)`, which keeps the former popup. (#1367)
- `mikui_core::components::field::FieldValidationUpdate::label` is an `Option<NodeId>`. (#1367)
- `mikui_style::field::FieldRecipe` gains the field `stacked_gap`, so a struct literal of it needs it. (#1367)
- `mikui_graphics::walker::WalkOutput` has a `select_lists` field: where each open list of a Select was put. Code that builds or destructures the struct must name it. (#1367)
- **A container passes its text size on to its plain texts (#1368).** A `Text` of the `Body` variant inside a `View`, `Card` or `ScrollArea` takes the nearest `text-*` size and `leading-*` of the nodes around it, as in a browser, so in a `text-sm` `View` it is 14 px on a 20 px line instead of 16 px on 24; headings, captions, labels, code and controls keep their own. On Web a sized container now sets its font size too, not only its line height; headings and fields in it keep the size they had.
- **Authored widths take effect in the shared layout engine (#1368).** `max-w-xs` to `max-w-3xl`, `w-full`, `w-a/b` and `aspect-video` were dropped as unknown, so boxes spanned their parent and a `Skeleton` stayed 100 x 16; `mikui_runtime::ResolvedStyle` gains the fields `width_fraction` and `aspect_video`, so a struct literal of it must set them.
- **A `Toggle` that is a switch has the reference's size, colours, ring and hit area, on Web and Graphics.** The element wrapper `mikui_web::components::WebToggle` is unchanged. A switch is 32 by 18.4 px, or 24 by 14 px at `SwitchSize::Sm`, with a ring when focused from the keyboard or invalid. Web no longer draws the browser's checkbox. In Graphics and on the web canvas the thumb slides and the colours and ring fade as the reference's do. (#1367)
- **An unlabelled `Toggle` has no wrapper element on Web, and the class `toggle-input` is gone.** The control is an `<input class="switch" role="switch">` that carries the node's class. With a label text it still sits in a `<label class="toggle">`. Rewrite selectors that reached the input through `.toggle` or `.toggle-input`. (#1367)
- `mikui_graphics::theme::ToggleStyle` loses `thumb_fill`, `thumb_stroke`, `thumb_inset` and `hit_padding`. `thumb_fill` is split into `off_thumb_fill` and `on_thumb_fill`, and `hit_padding` is replaced by `hit_outset`, a length for each side. New: `focus_stroke`, `invalid_stroke`, `focus_ring`, `invalid_ring`, `ring_width`, `width`, `height`, `thumb_size` and `disabled_opacity`. A struct literal of it needs them. (#1367)
- `mikui_core::components::field::FieldControl` gains the variant `Switch`, so exhaustive matches need a new arm. (#1367)
- **The card of `Field::checkbox_card` takes the reference's look.** It has a radius of 10 px, hovers over a checked card too, has its own tints in dark, colours its border while its control is focused from the keyboard, and on Web no longer shows a pointer cursor. It is always one row with the Checkbox first, whatever orientation the Field was given. Called on a Field with a Switch or an unpressed `Toggle`, where it did nothing, it now makes a card. (#1367)
- On Web the look of a choice card applies only under the `data-mikui-root` element, which mounting an application sets. Markup with the class `field-option` that an application writes itself needs that attribute on an ancestor. (#1367)
- In Graphics a press on a `Label` that names a switch toggles it, as it did for a Checkbox. This includes the caption of a Switch in a `Field`. (#1367)
- `mikui_runtime::ResolvedStyle` gains the field `rounded_full`, so a struct literal of it needs it. (#1367)
- **Skeleton has the reference's look and pulse (#1367).** Web gives it a fill, corners and an opacity pulse of two seconds, which an application drew itself before. Graphics rounds it by 8 px (was 6), honours `rounded-full`, `w-N` and `h-N`, and asks for frames while one is visible. Both stand still under reduced motion.
- `mikui_runtime::reconcile::Outcome` gains the field `panics` and `ReconcileError` the variant `Panicked`, so exhaustive patterns of them need it. (#1364)
- **A Drawer on the top or bottom edge, or centered, is as high as its content (#1319).** It was 630 px high or less. The viewport less 96 px bounds it, as does `PanelRecipe::height`, which `mikui_style::drawer::drawer()` now leaves unbounded; a smaller value you set is a maximum, not a fixed height. Drawers with snap points keep their stops. A side panel below 640 px takes 75 % of the window, not of the window less its inset. A renderer that lays panels out itself records the height with `mikui_core::components::overlay::record_extent`, or passes a measure to `layers_measured`.
- **The Drawer has the reference's spacing and frame (#1319).** `mikui_style::drawer::DrawerRecipe` gains the fields `frame` (a `mikui_style::element::PanelFrame`) and `spacing`, so a struct literal of it needs them. Its class strings no longer carry padding, gaps or text alignment, which now come from `spacing`: padding set by a class adds to it, and a `gap-*` class has no effect on Graphics. The panel has a 1 px border and two shadows, a header on the top or bottom edge is centered at any width, and from 768 px a Drawer that becomes a centered dialog has a dialog's padding, a ring and a close button. Console lays out as the widest window, so it shows that button, as "Close". `Drawer::placeholder_ratio` shapes the empty body, which is otherwise 320 px high on the top or bottom edge, or less in a window too short for the panel. A Drawer in another's footer has a full-width trigger.
- **`Dialog` takes the reference's widths (#1319).** `DialogWidth` is the maximum width of the panel from a 640 px wide window: `Small` 320 px (was 384), `Default` 384 px (was 512) and `Medium` 448 px (unchanged), and the constants of `mikui_style::dialog` have these values. Below 640 px there is no maximum: the panel keeps 16 px on each side. An application that wants the former default width has no name for it; `Medium` is the widest. The corner close button is an icon `Button` of 28 px (`ButtonSize::IconSm`, ghost) with the accessible name "Close", no longer a button whose label is "×". Its label is empty; on Console an icon-only button shows its accessible name.
- `mikui_runtime::AccessRole` gains `Menu`, `MenuBar`, `MenuItem`, `MenuItemCheckbox`, `MenuItemRadio`, `ListBox`, `ListBoxOption`, `Tooltip`, `Dialog`, `AlertDialog` and `Alert`, and `mikui_native::appkit::AccessibilityValue`, which is `#[non_exhaustive]`, gains the menu, list, pop-up button, help tag and combo box text values (#1339). `mikui_core::components::combobox::Interaction` gains `Highlight`. Exhaustive matches on `AccessRole` or `Interaction` need new arms.
- **`TextField::value` sets a text that the application decides (#1332).** It was a getter; the getter is now `TextField::value_text`, as `placeholder_text` is. `TextField::new` keeps its meaning, a start value.
- **The marker trait `mikui_core::state::State` is renamed `ComponentState` (#1332),** also in `mikui_core::prelude`. `State<T>` is now the handle of a value. Replace the name in `use` lines, `impl`s and bounds.
- `mikui_runtime::snapshot::KindSnapshot::TextField` gains the field `field_kind`, so exhaustive patterns and struct literals of it need it. (#1337)
- `mikui_style::code_block::CodeBlockRecipe` gains the fields `action`, `action_hover` and `action_hover_fill`, and `mikui_style::slider::Rail` gains `hover_ring`, so a struct literal of either needs them (#1318).
- **`mikui_style::element::Underline` describes an offset and a thickness (#1318).** It was `Underline(pub u32)`, an offset; it is now `Underline { offset, thickness }`, each a `DecorationLength` (`Auto` or `Px`). `Underline(3)` becomes `Underline::offset(3.)`. `mikui_style::accordion::AccordionRecipe` gains the field `hover_underline`.
- **A modal overlay's backdrop is a `Scrim`: a dim and a blur (#1317).** `mikui_style::element::PanelRecipe::backdrop_alpha` and `mikui_core::components::overlay::Layer::backdrop_alpha` are replaced by `scrim: mikui_style::element::Scrim` (`alpha` and `blur`, with the values `Scrim::MODAL`, `Scrim::FLOATING_PANEL` and `Scrim::NONE`). `mikui_graphics`'s `Primitive` gains `Scrim(mikui_graphics::types::Scrim)`; the enum is not `#[non_exhaustive]`, so exhaustive matches need a new arm. The Questionnaire dialog's backdrop goes from 50% black to the modal 10%, on every renderer that draws it.
- **Web text no longer takes the line height of the host page (#1305).** `text-xs` to `text-4xl` set the same 16, 20, 24, 28, 28, 32, 36 and 40 px lines as Graphics on any element inside the app, and `leading-none`, `-tight`, `-snug`, `-normal` and `-relaxed` override them, and the own line of a recipe such as `card-title`. Text without a size class has a line of 1.5 under a Mik/ui root and in `WebDialog`, `WebDrawer` and `WebSheet`; to choose another, set `line-height` on `[data-mikui-root]` or on the dialog. `text-lg` and `text-xl` now also set the size of a `Text`, and every size class that of a heading. On a table, row or cell, `text-xs` sets the size of its text; a larger size class there still needs the app's own rule, which reaches all text in it. A `text-sm` title written as `Heading4` has no browser margin, like `Heading3`, and a focused message scroller has the reference's 1 px line instead of a 3 px ring.
- **Graphics text takes the line height of its text style (#1304).** 12, 14, 16, 18, 20, 24, 30 and 36 px text gets a 16, 20, 24, 28, 28, 32, 36 and 40 px line (14 px text had 21, most other sizes 1.25 times the size), so layouts that hold text change height. `leading-tight`, `leading-snug`, `leading-normal` and `leading-relaxed` are followed besides `leading-none`, and an element's `Paragraph` rhythm wins over both. Plain text directly in a table cell takes the size and leading of its cell, row or table, and 14 px instead of 16 px without a size, as on the Web. `mikui_runtime::ResolvedStyle` gains `leading: Option<Leading>`, `mikui_style::field::FieldRecipe` gains `label_leading`, and `mikui_layout::LeafMeasure` a defaulted `measure_rich_text_leaf`.
- **Renderer-specific names leave the root and the prelude of `mikui` (#1238).** `mikui::CompositeTextSystem` and `mikui::prelude::CompositeTextSystem` are now `mikui::graphics::CompositeTextSystem`; `mikui::FontId` and `mikui::prelude::FontId` are now `mikui::graphics::FontId`; `mikui::WgpuSidebar` is now `mikui::graphics::WgpuSidebar` (not on `wasm32`, as before); `mikui::prelude::ConsoleResizable` is now `mikui::console::ConsoleResizable`. The features that gate them are unchanged, and the old paths are gone.
- `mikui_console::components::ScrollStats` gains the public fields `nested_page_rows` and `pane_rows`, so a struct literal of it needs `..Default::default()`. (#1245)
- **`mikui-core` takes vector data and parses no SVG (#1250).** `mikui-core` no longer depends on `mikui-svg` (it depends on `mikui-vector`). `Icon::svg(source, label) -> Result<Icon, SvgError>` is replaced by the infallible `Icon::from_document(document: mikui_vector::Document, label)`; turn SVG source into the document with `mikui_svg::icon_document(source)` (or `parse_svg`), and a file with `mikui_svg::read_icon_document(path)`. The `mikui_core::components::SvgError` re-export is removed (use `mikui_svg::SvgError`). `mikui_runtime::IconProps.source: String` is replaced by `image: IconImage`, either `IconImage::Document(IconDocument)` (an `Arc`-shared `mikui_vector::Document`, with bitwise `Eq` and a structured JSON form that is not SVG) or `IconImage::Status { halo }` for the built-in status icon; `KindSnapshot::Icon` carries the same `image` in place of `source`, so a snapshot of an icon changes shape. `mikui_core::components::icon::status_circles` now takes `&IconImage` and returns `Option<&'static [(f32, f32)]>` (it is `#[doc(hidden)]`, and now lives in `mikui_runtime`, which also gains `status_document(halo)`). The `fixture` module (`#[doc(hidden)]`) drops `CHECK_SVG` and `CROSS_SVG` for `check_document()` and `cross_document()`. `mikui-graphics` and `mikui-web` no longer depend on `mikui-svg` and no longer parse anything; a renderer draws what the icon carries, with the same output as before. The status icons are built from `mikui-vector` paths, bit for bit the data their former SVG sources parsed to.
- **`mikui-vector2d` is renamed `mikui-vector` (#1249).** The crate moves to `crates/vector` and its library is `mikui_vector`; its API is unchanged. Replace `mikui-vector2d` with `mikui-vector` in `Cargo.toml` and `mikui_vector2d::` with `mikui_vector::` in code. `mikui-vector2d-wgpu` keeps its name.
- **`mikui-vector2d-svg` is renamed `mikui-svg` (#1248).** The crate moves to `crates/svg` and its library is `mikui_svg`; its API is unchanged. Replace `mikui-vector2d-svg` with `mikui-svg` in `Cargo.toml` and `mikui_vector2d_svg::` with `mikui_svg::` in code.
- **The status dot is an `Icon` (#1200).** The `mikui_graphics::components::dot` scene function, `DotRenderer` and the `"dot"` custom kind registered by `WgpuRendererRegistry::with_defaults()` are removed, with `DotVariant`, `DotSize`, `DotStyle`, `WgpuTheme::dot_style` and the `dot_sm_diameter`/`dot_md_diameter` spacing tokens. Build a status icon with `mikui_core::components::Icon::status` instead (see Added). The dot's animation tag is dropped: nothing played it. `DotAnimation`, `DotAnimationInstance`, `Scene::animate` and the `Scene::animations` field are removed with it, since nothing else used them.
- `Empty::icon`, `Marker::icon` and `Attachment::icon` take an `Icon` instead of a text string (`Empty` shows it in its accent tile, a `Marker` before its label, an `Attachment` as its media). The string forms are removed.
- `mikui_runtime::ColorRole` gains `Success` and `Warning`. The enum is `#[non_exhaustive]`, so only code that listed every variant needs a wildcard arm; no style class selects them.
- `mikui_runtime::NodeKind` gains an `Icon(IconProps)` element (and `KindSnapshot` an `Icon` variant); neither enum is `#[non_exhaustive]`, so exhaustive matches need a new arm. `mikui_layout::LeafMeasure` gains a defaulted `measure_icon`. (#1199)
- `mikui_vector2d_svg::Paint` gains a `CurrentColor { opacity }` variant (and `PaintRef` a `CurrentColor` one); the enums are not `#[non_exhaustive]`, so exhaustive matches need a new arm. (#1198)
- `mikui-graphics` no longer has the legacy immediate-mode scene builder: `UiBuilder`, `NumberRow` and `ListRow` are removed from the crate root and the prelude, with the `builder` module. Nothing in the repository used them; paint with the `components` functions instead. (#1219)
- An open DOM `Drawer` panel's `data-edge` names the edge it is on, `data-past-breakpoint` marks it from the recipe's breakpoint up, and `data-wide-edge` is gone. The drawer recipe's `mobile_handle_row` no longer has `md:hidden`. Every `Drawer`'s tree now holds its corner close button, which `view_geometry::ShownAt` hides where it does not belong. (#1364)

### Changed
- **The keys of Tabs move the focus (#1369).** Arrows, Home and End move it. Enter or Space selects. With `activate_on_focus(true)`, a tab is selected as soon as it has the focus, as before. In a vertical list too, Left and Right move. Up and Down do nothing, also with `activate_on_focus`. This applies in the DOM, on canvas and in native windows. In the terminal, Left and Right still select.
- **The shown panel of Tabs is always a stop of the Tab key (#1369),** in the DOM, on canvas and in native windows.
- **Tabs look as the reference does (#1369),** in the DOM, on canvas and in native windows. In a row, each tab is as wide as its label: on canvas and in native windows they are no longer equal parts. There are 8 px between the list and the panel. A panel has small text. The cursor over a tab stays an arrow.
- **Screen readers know Tabs in native windows (#1369).** They are told of the list, of each tab and whether it is selected, and of the panel.
- **A `Button` with a size is drawn from the measured reference (#1369),** in the DOM, on a browser canvas and in native windows, where it now moves as the reference's does. Outline and ghost take the text colour around them, a link drawn as a Button has its own measures, and a fill stops inside its border.
- **A `Button` with a size stands on the text's baseline in the DOM (#1369),** as the reference's does, no longer at its middle.
- **A `Button` with a size is joined in a group only inside a mikui root or panel (#1369).** In the DOM, hand-written `data-slot="button-group"` markup outside one no longer joins it.
- **The Button values of `mikui-style` have new shapes, so literals and callers must change (#1369).** `button`, `sized` and `colors` take `link`; `ButtonMetrics` has `radius` and `group_radius` in place of `radius_cap`; its `line_height` and `ButtonPaint::text` are `Inheritable`; `ButtonColors::expanded` is no `Option`.
- **A `nova` Badge is drawn from the measured reference (#1369),** in the DOM, on a browser canvas and in native windows. A ghost Badge takes the text colour around it.
- **The Badge values of `mikui-style` have new shapes, so literals and callers must change (#1369).** `BadgeRecipe::paint` takes a `BadgeState` in place of `linked` and `hovered`; `BadgePaint::text` is an `Inheritable<Color>`, and its `ring` is transparent where there is none. A literal must add `BadgeRecipe::{outline_width, outline_offset}` and `BadgePaint::ring_width`.
- **In the DOM a `nova` Badge has its looks from `styles.css` (#1369),** not from inline variables: the `--badge-*` variables are gone, except those of a palette. The measured rules hold only inside a mikui root or one of its panels.
- **A Spinner is drawn from the measured reference (#1369),** in the DOM, on a browser canvas and in native windows. A loading Button's Spinner is 16 px in every size, no longer the size of its icons, except in the `inline` size and with a chosen icon size. A Badge's is 12 px.
- **In the DOM a Spinner has its looks from `styles.css` (#1369).** It is `display: block`, on its own it may shrink in a flex row, and its keyframes are called `mikui-spinner` (was `mikui-spin`). The measured rules hold inside a mikui root or one of its panels.
- **The default macOS window runs views, states, resources and tasks (#1444).** `mikui::run` and `Application::run` open the AppKit window for such an application too, with no feature or variable to set. A direct caller of `mikui_graphics::run_application` or `run_application_with_host` on macOS with the `appkit-host` and `winit` features got a winit window and now gets the AppKit one; `MIKUI_APPKIT=winit` (or `0`) asks for winit. Without `appkit-host`, as with the default features of `mikui-graphics`, it is still winit. Without a `PlatformHost`, the AppKit window uses the system pasteboard. There, a window width or height that is not above 0 and at most 9,900 points is an error.
- **The Scroll Area is the reference's (#1428),** in the DOM, on a browser canvas and in native windows. It scrolls both ways and draws the reference's 10 px bar while the content overflows, on the left in right-to-left text. In the DOM the classes `border` and `rounded-md` now take effect on it without utility CSS. The bar's thumb can be dragged and its track pressed; wheel, keys and touch scroll on both axes. New: `ScrollArea::horizontal_scrollbar()` draws the second bar, and `ScrollArea::label()` names the area, which is then a region. The areas inside built-in panels keep their bar.
- **Laid out text is kept from one frame to the next (#1424).** A redraw lays out only the text, font or width that changed. `CompositeTextSystem` keeps the results, frees what an application or canvas has not used in its last two walks, and holds at most 16 MiB of texts and glyphs. A width that is not finite is now read as no width by the alignment too, as the wrapping already did.
- **A redraw does not draw what a clip hides (#1424).** Native windows make no GPU buffer for text or shapes outside their clip, do not expand again a text that was hidden where it stands, share one buffer for small runs of glyphs, and make one clip mask for equal rounded clips. The picture is the same, pixel for pixel.

### Added
- **The keys of a Mac keyboard by their codes are `mikui_native::mac_keys` (#1166).** `mac_keys::physical_key` gives the neutral physical key for a virtual key code of AppKit: winit's table where winit is built in, else the table of the keys the shell reads. Graphics had both; it reads this one now and names no scancode of winit.
- **The loop of winit for an app with a window of its own is `mikui_native::winit_loop` (#1166).** `WgpuApp` no longer implements winit's `ApplicationHandler`: it answers the neutral trait `winit_loop::Hosted` (the window it wants, start, pause, its window, an event, the next deadline), and that module alone answers winit. `mikui_graphics::winit_loop` gives the same module. `Mikui::run` and `WgpuApp` behave as before. Changed calls, for a program that drove the app itself:
  - `event_loop.run_app(&mut app)` becomes `event_loop.run_app(&mut mikui_graphics::winit_loop::Handler(&mut app))`, or `mikui_graphics::winit_loop::run(&mut app)`.
  - `app.resumed(event_loop)`, `app.suspended(event_loop)`, `app.window_event(event_loop, id, event)` and `app.about_to_wait(event_loop)` are methods of the trait `mikui_graphics::winit_loop::WinitLoop`: import it, or write `WinitLoop::resumed(&mut app, event_loop)`.
- **What a device reports has a neutral type, and the router reads that (#1166).** `mikui_core::platform::window_event::DeviceEvent` says that a device came, went, or gave raw input; `mikui_native::winit_events::device_event` converts winit's. Changed call: `InputRouter::route_device_event` takes the neutral event, so a host on winit passes `&mikui_native::winit_events::device_event(&event)`. The function is there in every native build now, not only with winit.
- **`mikui_graphics::run_application_on` runs an application on a given platform with a given renderer maker (#1166).** `window_renderer::WindowRenderers`, which makes the renderer of a window given as `HostWindow`, is public. With `TestPlatform` and a renderer that keeps the scene, an application gets input and is drawn without a window system and without a GPU.
- **`TestPlatform` reports what a window system would, and gives a window (#1166).** `TestPlatform::push_report` queues a `WindowReport` (a press, a key, a resize, a request to draw or to close) that the handler takes with `Platform::take_window_report`; after `TestPlatform::with_windows`, `Platform::host_window` gives a `TestHostWindow`, which records the redraws, the cursor and the input-method settings asked of it. So what runs in a window can be tested without a window system.
- **A handler can end the loop of its platform: `Platform::stop` (#1166).** The default does nothing; the winit platform and `TestPlatform` end `run` after the event at hand. The function that runs an application in a window uses it for a window or a renderer that cannot start, and so takes any platform where it took winit's.
- **The retained app takes its window through `HostWindow` (#1166).** Theme, input-method system and redraw of the first frame are asked of the contract; the app no longer keeps winit's id of the window, and `mikui_native::winit_window::vibrancy_behind` installs the macOS vibrancy behind a window given as `HostWindow`. Nothing changes for an application.
- **A platform gives the full report of its window system and the window itself (#1166).** `Platform::take_window_report` gives what is behind the event being delivered as a `WindowReport` (a neutral `WindowEvent`, resumed, suspended, or typed text), and `Platform::host_window` the window as a `HostWindow`; both have defaults that give nothing. `HostWindow::ime_system` names the window system where the input method depends on it. The winit platform implements them, and the host that runs a core application in a window asks the platform instead of reading winit's own cell.
- **Opening a window of winit is in `mikui_native::winit_window` (#1166).** `WindowRequest` and `attributes` give winit's attributes for a title, a size, the embedded titlebar and vibrancy; `apply_embedded_titlebar` and `apply_vibrancy` are the two macOS steps that the retained app did itself. The app asks for the same window as before.
- **A window has a neutral contract, `mikui_core::platform::HostWindow` (#1166).** What the window code asks of its window: size, scale, light or dark, keyboard focus, one more frame, the cursor and the input method. `mikui_native::winit_window::WinitWindow` is a window of winit under it (feature `winit`); switching the input method off there also ends what it was composing, as the window code did itself before.
- **What a window reports has neutral types, `mikui_core::platform::window_event` (#1166).** `WindowEvent` and what it carries: sizes and positions in pixels of the screen, keys by the W3C names (`KeyCode`, `NamedKey`, `Key`, `KeyEvent`), mouse, wheel, touch, input method, modifiers and the light or dark setting. The names are those of the window code, which read winit's types or stand-ins of its own; a build without winit now reads these.
- **`mikui_graphics::window_renderer::OwnedWindowRenderer` (#1166).** A window renderer that an app can keep as a trait object and that whoever made it can ask for its type again. The retained app keeps the renderer of its winit window this way; `WgpuApp::renderer`, `register_texture` and `unregister_texture` answer as before.
- **A trait for the renderer of a window, `mikui_graphics::window_renderer::WindowRenderer` (#1166).** What the retained app asks of the renderer that draws its window: size, clear colour, fonts, one frame, and the state of its graphics device. It names no GPU type; `SurfaceRenderer` implements it.
- **The AppKit platform is in `mikui-native` (#1166).** `mikui_native::appkit_platform::AppKitPlatform`, with `AppKitHostOptions`. `mikui_graphics::appkit_platform` is the same module and `mikui_graphics::appkit_host::AppKitHostOptions` the same type.
- **The winit platform is in `mikui-native` (#1166).** `mikui_native::winit_platform::WinitPlatform`, behind the new feature `winit` of `mikui-native`, which now uses `mikui-core`. `mikui_graphics::winit_platform` is the same module, and the `winit` feature of `mikui-graphics` turns it on.
- **The frame probe is in `mikui_core::platform::frame_probe` (#1166).** A renderer reports there what a frame did (`drawable`, `frame`), and the loop of a platform reads it (`start`, `finish`, `FrameProbe`, `FrameOutcome`); neither names the other. `mikui_graphics::FrameOutcome` is the same type.
- **A backend trait, `mikui_graphics::scene::Backend` (#1166).** A backend draws a `Scene` into a frame that its caller owns and lends for one call; it submits and presents nothing. `EmbeddedRenderer` implements it with the new `EmbeddedFrame` (the host's device, queue, encoder and view); `render_into`, `render_into_readable`, `render_into_timed` and the backdrop and layer entry points stay and now go through it. `Scene` and `Primitive` are `Send + Sync`, checked when the crate is built.
- **More kinds of Tabs (#1369).** `Tabs::item` takes a `TabItem`: a tab with an icon, a disabled tab or a tab without a panel. `Tabs::variant(TabsVariant::Line)` marks the selected tab with a line. `Tabs::orientation(TabsOrientation::Vertical)` puts the tabs in a column beside the panel. `Tabs::activate_on_focus` selects a tab when it gets the focus. The terminal shows every list as one row.
- **The page's address (#1369).** `mikui::page_query` reads the query of the page and `mikui::replace_page_query` loads the page with another one. They act in the Web renderer; elsewhere the query is only kept.
- **Tabs move on canvas and native (#1369).** A trigger's colours, shadows, ring, outline width and opacity, and the underline, take the reference's 150 ms instead of jumping to the end. Reduced motion shows the end at once.
- **A Tabs list in DOM has the reference's shrink and border colour (#1369).** The DOM stylesheet no longer sets `flex-shrink: 0` on the list, and a border that a class adds to it takes `--border`.
- **A Button Group holds other groups and Dropdown Menus (#1369):** `ButtonGroup::child` takes a `Button`, a `ButtonGroup` or a `DropdownMenu` (`ButtonGroupChild`). A group that directly holds a group spaces its members 8 px apart and each inner group joins only its own controls, while a menu's trigger, or a link drawn as a Button directly in a group, is joined as a Button is.
- **A Button's icon can keep the text's padding (#1369):** `Button::keep_text_padding` leaves both sides with the padding of a text Button, in DOM and on canvas. `ButtonDetails` gains the field `keep_text_padding`, which a literal that names every field must add.
- **A `Button` can be invalid (#1369):** `Button::invalid` sets `aria-invalid` and gives a sized or adorned Button the invalid border and ring. An invalid action marks its Input Group invalid too.
- **New names for the measured Button (#1369):** in `mikui_style`, `element::{Corners, Inheritable, ScaledRadius}`, `button::{press_offset, MEASURED_RADIUS}`, `ButtonMetrics::{line_height_px, radius_px}`, the `ButtonColors` fields `invalid_border`, `invalid_ring` and `expanded_hover`, and the `measured::shadcn_nova` modules `button`, `button_link`, `button_size`, `button_link_size` and `button_group`. Elsewhere, `ButtonDetails::{tightens_start, tightens_end}`, `mikui_layout::LeafMeasure::{input_group_action, joined_border}` and `CanvasHandle::debug_painted_buttons`.
- **A `Badge` can be invalid (#1369):** `Badge::invalid` sets `aria-invalid` and gives the Badge the invalid border, and a focused link the invalid ring. It switches the Badge to the `nova` recipe, also with `false`.
- **A `nova` Badge on the canvas and in native windows (#1369)** moves its colours and ring as the reference's does, has its real width, no longer rounded up to a whole pixel, a focused link has the browser's thin outline over its ring, its box lies on whole device pixels, and a `ghost` or `link` one that is no link changes under the pointer.
- **A Spinner takes a glyph of its own (#1369):** `Spinner::icon` turns a decorative icon in place of the arc, in the DOM, on a canvas and in native windows. Without `slug`, a canvas and a native window keep the arc.
- **`size-N` sets width and height as a class on the canvas and in native windows (#1369),** in whole units. A `w-*` or `h-*` class wins over it for its own side, in either order.
- **New names for the measured Spinner (#1369):** in `mikui_style`, `measured::shadcn_nova::spinner` and `button::spinner_size`.
- **New names for the measured Badge (#1369):** in `mikui_style`, `badge::BadgeState`, `BadgeRecipe::radius_px` and the `measured::shadcn_nova` modules `badge` and `badge_size`; in `mikui_graphics`, `WgpuRendererRegistry::hover_passive`; on the Web, `CanvasHandle::debug_painted_badges`.
- `mikui` compiles for Android, and CI compiles it for iOS and Android in every pull request (#1477). On Android it does not run yet.
- On iOS `mikui::run` opens a UIKit window of our own, without winit (#1478): it follows the size, the rotation, the screen's scale and the light or dark setting, and draws nothing in the background. `scripts/ios-simulator.sh` runs an example in the iPhone Simulator, and [docs/ios.md](docs/ios.md) says what an application bundle needs. A tap presses a control as in the other native windows. The keyboard and the safe areas are still to come, so a control under the status bar cannot be tapped yet. `Mikui::run` and `run!(…, wgpu)`, which used winit on iOS, return an error there that names `mikui::run`, unless the `winit` feature of `mikui-graphics` is on.
- The `mikui` package brings a list of complete examples, `examples/examples.toml`, and their sources: `hello`, `counter`, `live_table`, `text_input` and `user` (#1482).
- In native windows a finger that taps presses the control under it, once and when it is lifted (#1479). A pan, a cancelled touch and a second finger press nothing, and no hover stays behind.
- `mikui-native` has a window for iPhone and iPad, `uikit::UIKitApplication` and `uikit::UIKitWindow` (#1478): one view with a Metal layer, its size, scale, light or dark setting and touches, on UIKit's own loop.
- **`mikui` exports `parse_svg` and `SvgError` (#1435),** at `mikui::` and in the prelude, with every renderer and on wasm32. An application that depends on `mikui` only can turn SVG text into the document of `Button::icon` and `Icon::from_document`. The parser takes the same limited subset of SVG as before.
- **The crates are ready for crates.io (#1445).** The 15 crates of the library have their description, README, licence files and package contents, and depend on each other by version. The bindings, the tool crates and the examples are not published. Both licence texts are in the repository: `LICENSE-MIT` (was `LICENSE`) and `LICENSE-APACHE`. The crates with style values of shadcn/ui carry its MIT licence.
- **[The public names](docs/public-names.md) of `mikui` (#1445):** which names 0.11.x keeps, which may change and what is not exported. CI compares the lists with the crate.
- **The prelude and `mikui::` export the missing components and the types that public functions take or return (#1445):** among them `Dialog`, `Drawer`, `NavigationMenu`, `Calendar`, `Carousel`, `CodeBlock`, `DropdownMenu`, `Questionnaire`, `RangeSlider` and `ToastViewport` with its `ToastStack`, `TextFieldKind`, `FieldWidth`, `VectorDocument` and `SliderOrientation`, and `AlertColors` and `BadgeColors`, from which an `AlertPalette` or a `BadgePalette` is built; in `mikui`, also `Scope`, `StateError`, `TaskError`, `Panicked`, `Blocking` and `BlockingError`.
- **A `Platform` over the standalone AppKit loop (#1444).** `mikui_graphics::appkit_platform::AppKitPlatform` (macOS, `appkit-host`) has one window; on macOS `mikui::run`, `Application::run` and `mikui_graphics::run_application` use it, and the deprecated `Mikui` keeps its own loop. `mikui-native` gains `AppKitWake::wake`, `AppKitWindow::wake_at`, `AppKitEventRef::retain` and `AppKitRetainedEvent`.
- `on_graphics_lost` on `mikui::Application`, `mikui_core::application::Application`, `WgpuApp`, `mikui_graphics`'s `Mikui` and `AppKitTextWindow`: be told why no graphics device can be had. Without a handler one line goes to stderr. Console and the DOM renderer never call it. (#1422)
- **Characters that the application's fonts lack are drawn with fonts of the system, on macOS, Windows and Linux (#1431).** `WgpuApp`, `Mikui` and the AppKit hosts attach them: Japanese, Chinese, Hindi, Thai, Arabic, emoji and others now show, in text, rich text and editors, where the caret, clicks and highlights go by grapheme cluster. `language("ja")` on `WgpuApp`, `Mikui` and `Application` picks the shapes of Chinese characters. A character that no font has is one box, named once in a development build; the browser canvas says with `console.warn` which script to register a font for. New public API: the `mikui_text::system_fonts` module; `TextSystem::attach_system_fonts`, `set_language`, `set_missing_glyph_hook`, `is_system_face`, `has_system_fonts`, `system_picture` and `system_line_breaks`; `mikui_graphics::attach_system_fonts`; `SlugBlobCache::get_with_units_per_em`, `remember_without_blob` and `without_blob`. The glyph outline store now keeps at most 8192 unhinted outlines, the least recently used out first. On Linux it takes fontconfig, FreeType and HarfBuzz (and libthai for the line breaks of Thai), loaded at run time, and installed fonts; without them such characters stay boxes.
- **Transitions on the clock of the host (#1367).** A walk shows measured transitions when the host calls `WgpuRendererRegistry::begin_frame` before it and `commit_frame` after the walk it shows, and draws again while `motion_running` is true; `settle_motion` ends them. A walk without them shows the end state, as before. `WgpuApp` and the web canvas do this, and `CanvasHandle::debug_set_motion_time` holds the canvas at a time for tests.
- `Slider` takes any number of thumbs with `values`, a `vertical` or horizontal `orientation`, `label`, `thumb_labels` and `large_step`. `components::slider` adds `read`, `focus_thumb`, `SliderReading`, `thumb` and `ThumbReading`, `headless` adds `SliderValues` and `SliderTrack`, and `RangeSlider` adds `large_step` and `output_beside_title`. A thumb takes shift with an arrow for the large step, under the names `view_input::shifted_key` gives (#1367).
- `mikui_runtime::view_geometry` adds `Along`, `AlongPart` and `OnTop`, by which the layout engine places a child along its parent, and `LeafMeasure` adds `measure_view_alternative` (#1367).
- `mikui_runtime::view_geometry` also adds `GroupOpacity`, `FullHeight`, `FullWidth` and `is_overlay` (#1367).
- **The reference's Slider on the canvas and in native windows (#1367).** It has the measured look and ring transition, takes pointer and keys, and each thumb is a slider to assistive technology: a range input on the canvas, and on macOS an element with increment and decrement, published as `mikui_native::appkit::AccessibilityValue::Thumb`. Linux and Windows read a thumb's value and cannot set it: Linux as a text, Windows as a number with its range. `mikui_graphics::slider_input` is the pointer geometry that the canvas and native hosts share.
- **Composition calls (#1393).** `AppTree::is_composing` is public. `confirm_text_composition` and `cancel_text_composition` end one; `held_text`, `withdraw_held_text` and `restore_held_text` read, remove and put back a held write; `take_shown_held_text` gives a component that reports its own changes the held text that an end showed; `show_dropped_held_text` and `has_dropped_held_text` are for a component that normalises its text and may find, after the end, that nothing changed; `set_text_composition_preedit` is for a host that keeps composing text outside the field, and takes the whole text and caret on screen; `set_text_field_presentation` changes a placeholder and disabled flag without writing the text. `Textarea::on_change` reports the user's changes, as on `TextField`, with `AppTree::edit_textarea` as the user's write. Text compositions now work on a `Textarea`. On the Web, `DomMount::confirm_text_composition` and `cancel_text_composition` end one and update the native element, for a TextField, Textarea, one-time code or Combobox, and `DomMount::is_composing` answers for them. A call from a `blur` handler that runs during one changes nothing. `mikui_core::components::input_otp::replace_composed_value` is `replace_value` for a confirmed composition.
- **Input methods and tools work in the canvas editors (#1394).** Every canvas editor has a transparent native `<input>` or `<textarea>`, and the focused one holds DOM focus: text composes at the caret, and dictation or a tool that writes a value is applied as the user's edit. The canvas element is no longer exposed as the textbox.
- **Tool writes into editors and scripted compositions (#1394).** `mikui_core::text_access::edit_text` is the entry point for assistive technology and automation; `PlatformEvent::Composition` and `apply_composition` script an input method on the test platform. Editors now move and delete by grapheme cluster. Where mikui edits the text itself, Backspace, Delete or Cut of a selection that ends inside one takes all of it; text put over a selection replaces exactly that range.
- **Assistive technology writes in text fields on macOS (#1394).** In an owned AppKit window a client can set a field's value, replace its selected text and set its selected range, textareas are published, as is an `InputOtp` with slots, as one field that can be written, and a moved caret or selection is announced. `mikui-native` gains `AccessibilityEditor`, `AccessibilityTextRequest`, `AccessibilityExtras`, `AccessibilityValue::TextArea` and, on `AccessibilityAttachment`, `publish_with_editors`, `take_text_requests` and `has_text_requests`. `mikui-core` gains `text_access::editor_state`, `select_range`, `EditorState`, `ShownText`, `TextUnit` and `view_input::EditorProjection::root`. A password replaced by another of the same length is announced too, by a count of its changes (`AppTree::text_field_changes`, `AccessibilityEditor::with_text_changes`).
- **Input methods compose in multi-line fields on the desktop (#1394).** A textarea composes in an owned AppKit window and, on macOS, in a winit window. A composition that is dropped without a commit is cancelled.
- **Input methods compose in winit windows on Windows (#1394).** Single-line and multi-line fields take composed text. A key press that the input method consumed, such as Enter or Backspace, no longer also acts on the editor. This is tested with winit's events, not with a real input method.
- **Assistive technology writes in text fields on Windows (#1394).** The `WindowsAccessibility` owner publishes text fields and textareas, a one-time code with slots as one field, with UI Automation's value and text patterns: a client can read and set a value, read and set the selection through text ranges, and is told of changes. A password shows bullets and cannot be read. UI Automation has no request that replaces the selected text. `mikui_core::text_access::EditorState` gains `caret`, the end of the selection that moves.
- **Assistive technology reads and writes text fields on Linux (#1394).** The `LinuxAccessibility` owner publishes text fields and textareas with the AT-SPI `Text` and `EditableText` interfaces: a client can read the text and selection, set a value, insert and delete text, and move the selection, and is told of changes. Offsets are code points, a password shows bullets and cannot be read, and the clipboard methods are refused. `mikui_core::text_access` gains `replace_range`, `select_clusters`, `add_selection` and `remove_selection`.
- **Input methods compose in winit windows on Linux (#1394).** Single-line and multi-line fields and a `Combobox` take composed text on X11 and Wayland. This is tested with winit's events, not with a real input method. `mikui_core::platform::Platform` gains `set_ime_password`, which does nothing by default: the window tells the input method that a field is a password, which only Wayland takes.
- **The reference's Select on Web (#1367).** The trigger, the list, its groups, headings, separators, check mark and scroll arrows have the measured styles and motion. The list is aligned with its chosen option or stands above or below the trigger; pointer, keys, typeahead, forms (`name`, `required`, reset, disabled), `Field`, `Label`, right to left, forced colours and views that run again work. A group with an empty name has no heading, and an option that is disabled can still be the chosen one. A form reset restores the choice the Select was built with at once, whatever later runs of the view choose, or their start value where that option is gone. A press on an option that a view replaces or moves before the release chooses nothing, and closing the list gives the page back its own overflow styles.
- **The real Select's model in core (#1367):** `separator`, `align_item_with_trigger`, `aria_label`, `SelectOption::without_value`, the list's nodes with their roles and states, the reference's keys and typeahead, and `select::{position, list_placement, set_list_metrics, ListMetrics, ListState, list_state, set_list_state, set_list_touch, list_touched, list_trigger, list_panel, list_items, resolve_list, hover, release_on_item, release_outside, ListItem, list_item, built_value, is_list, is_native, is_placeholder, anchor_option}`, and `select::set_align_item_with_trigger` for a mounted tree, with `DomMount::set_select_align_item` on Web and `CanvasHandle::set_select_align_item` on the canvas. The console still draws its own popup.
- **The reference's Select in native windows and on the web canvas (#1367).** `Select::new()` there has the measured trigger and list, with its groups, check mark, separators and scroll arrows, the same placement, pointer, key and typeahead behaviour as on Web, also inside dialogs, drawers, popovers and scroll areas, and is published to assistive technology from a native window. Its trigger's colours fade, a list beside its trigger opens and closes with the reference's motion, and the trigger is as wide as its label unless a width is set. The thumb of a list's scrollbar can be dragged. `mikui_runtime::view_geometry::Unbordered` marks a scrolling `View` that keeps no room for a border.
- **Shorter and clearer CI (#1378).** `ci-result` is the one check to look at: green only when every job succeeded or was switched off on purpose. The Rust tests share three machines per system. The parity checks run in parallel parts from one build, and a failing one no longer hides the others. A new push or label replaces the running run of a pull request, a change of documents only compiles nothing (unless the documents are built into a program, or the label `ci:scripts` asks for the script checks), and `rust-toolchain.toml` names the Rust version for CI and for your checkout.
- **Browser jobs of CI use one pinned Chrome (#1378),** with its chromedriver, named in `.github/chrome-version`, not the one of the runner image.
- **`mikui_core::components::Switch` with `SwitchSize`,** also in the prelude: a switch with a size, an id, an invalid state, an accessible name and `on_change`. `Toggle` without `pressed` is the same control at the default size. (#1367)
- `mikui_core::components::Label::disabled` dims a label beside a disabled control. (#1367)
- `Field::choice_card()` makes a Field with a Switch or a Checkbox a clickable card; `Field::checkbox_card()` is the same method. (#1367)
- `mikui_graphics::components::toggle_state` with `ToggleState` draws a switch that is checked, invalid, focused or right to left, and `WgpuTheme::toggle_sized` gives the style of one size. (#1367)
- `mikui_style::element::{Radius, Edges, Offset, Translation, Shadow}`, `mikui_style::motion::Transition` and the generated values in `mikui_style::measured::shadcn_nova::{switch, choice_card}`. (#1367)
- **One Context Menu with `entries` for the canvas and the native window (#1357).** `mikui_graphics::dropdowns` holds the menu that the canvas had for itself: `Dropdowns`, `CanvasDropdown` and `CanvasDropdownItem`. `mikui_web::canvas` still exports the last two.
- **One driver for timed previews (#1357).** `mikui_core::components::overlay` gains `Previews` and `PreviewInput`, which hold and run what opens and closes a preview by pointer and focus, and `preview_active` and `passive_preview`. The canvas and the native window use it. A preview no longer closes a card that a press holds open, on the Web and the canvas either. `mikui_core::platform::TestPlatform` gains `clock`, which reads its virtual time while the loop runs.
- **Text in a native window can be selected and copied (#1373).** `Text::selectable` and `View::selectable` say which text can be selected; text is not selectable unless set, so put `View::selectable(true)` around a table or a page of text. A drag selects, a double click takes a word, a triple click a line and Shift with a click extends. The copy shortcut writes the text through `PlatformHost`, with a tab between the cells of a table row, and Select all stays in the current container. A copy has every selected row of a collection that mounts only the rows in view: each row that is not mounted is built once for it and removed again (`InteractionState::complete_copy`), and nothing is copied if a row cannot be built or the tree changes on the way. A click on a row with an action still acts; a drag does not. This works on the AppKit host, which has the system's clipboard, and on winit, where copying needs a `PlatformHost` with a clipboard, as for a text field; for one line, wrapped, centred and right-to-left text. A password is never copied. In an owned AppKit window, the platform's Copy and Select all work too, for example from an Edit menu with `MenuItem::copy` and `MenuItem::select_all`, and assistive technology is given the selected part of each mounted text (`AccessibilityAttachment::publish_with_selection`; `AppKitWindow::attach_commands` is for other owners). `mikui_core::text_selection` and `InteractionState` hold one selection per window and give the copied text, `AppTree` gains `set_selectable`, `local_selectable` and `selectable_scope`, and `TextSystem::layout_with_clusters` gives the source clusters of right-to-left labels. Not done: pages rendered to a canvas, preformatted text such as code blocks, dragging by words after a double click, scrolling by itself when a drag reaches an edge, and finding text in a scroll area under a transformed element.
- `mikui_style::motion`: keyframe animations of one number as plain data, with their value at a given time. `mikui_style::measured` holds the style values generated from the measured reference, first for Skeleton. (#1367)
- **A view runs at most once for each frame on winit (#1333).** Changes that arrive faster than the window draws wait for its next redraw, where the view runs once and the frame shows the result; if no redraw comes within 250 ms, as for a window the system does not draw, the views run anyway. A host of its own does the same with `RunningWindow::wait_for_redraw`, `views_waiting`, `release_views` and `take_views_ran`; without them views run after each wake, as before.
- **State and view examples (#1333).** `counter`, `quotes`, `two_windows` and `user` are the four programs of ADR 0026 as `mikui` examples, and `live_table` shows 300 keyed rows that another thread updates ten times a second, with a filter field. CI compiles them with the other examples. No real window runs two windows yet. Tests run state, views, resources and tasks in real hidden winit windows on Linux, and on macOS when the full matrix runs.
- **The winit window runs through the platform trait (#1331).** With winit, `mikui::Application::run` now runs on `Application::run_on` and the new `mikui_graphics::winit_platform::WinitPlatform`; on macOS that is the `macos-winit` build with `MIKUI_APPKIT=winit` or `0`. The window's tree and interaction state are those of the core's `RunningWindow`, another thread can wake the window, `run` accepts views, states, resources and tasks there, and a renderer error is returned by `run` instead of only printed. On this path a press handler's panic in a view window is not contained, and a view's later errors are not reported. `mikui_graphics::run_application` does the same for a `mikui_core` application. `Platform` gains `request_redraw`, which does nothing by default, and `PlatformEvent`, which is `#[non_exhaustive]`, gains `Redraw`, `Native` and `Waiting`; `TestWindow` gains `redraw_requests`. On this path the window's clipboard, cursor, input method, redraw and timer calls go through the `Platform` trait, in the order made. The clipboard is the `PlatformHost` given to `mikui_graphics::run_application_with_host` (or `WinitPlatform::set_platform_host`); without one, as under `run_application` and `mikui::Application::run`, it is unsupported and the shortcuts do nothing. A read or write that ends later is applied on the loop, and only if the field, the focus and the tree are as they were. `WinitPlatform` reports share as unsupported and ignores menus. [Application settings](docs/application-settings.md) lists what replaces each setting of `Mikui`. `mikui_graphics::Mikui::run` and `mikui::Mikui` run as before.
- **Assistive technology is told about open menus, Select and Combobox lists, tooltips, hover cards, toasts and dialogs (#1339).** On macOS, Dropdown Menu and its submenus, Context Menu (`item`), both Menubar forms, both Select forms, Combobox, `HoverCard::new`, Toast and tooltips are published with their roles, names and states, at their painted bounds, and menu rows and options can be focused and pressed; an open modal hides the page behind it, though not the toasts painted above a modal Drawer. Toast buttons can be pressed; a new toast is not announced. `mikui_a11y::AccessTree` gains parts for rows painted without a node (`PartId`, `AccessTarget`, `add_part`), relations (controls, expanded, active, described-by), element values (`value`, `set_value`, `NativeSnapshot::value`) and `targets`; `iter` now yields parts too. `NativeProjection` gains `update_targets` and `resolve_target_request`, `AccessTree` gains `retain_elements`, and `mikui_runtime::ActionRegistry::owned` lists the actions a node was given. `mikui_core::components::menubar::focus_trigger` moves a menu bar's Tab stop to one of its triggers. Windows and Linux leave the page behind a modal out as well, publish the same overlay elements at their painted bounds, painted rows included, report the same focus and accept the same focus and press actions; on Windows each element also has its own UI Automation control type, its states, value and relations, the ExpandCollapse, Toggle, SelectionItem, Selection and read-only Value patterns, events for opening and closing menus and tooltips and for a new choice in an open list (a choice that closes its list raises the Value change alone), a single announcement of a new or changed toast, heading levels 1 to 9, and inspection by position that returns the topmost painted element. Linux gives them their AT-SPI roles (headings and images anywhere in the window among them), states, `valuetext` and `level` attributes, controller, description and label relations, the Selection interface on a list box, state, selection, role and announcement events, and `Contains` and `GetAccessibleAtPoint` in window and parent coordinates; the Value interface is not served, and the Text interface only for text fields. On Linux a row of a list that holds several choices can also be deselected (`DeselectChild`, `DeselectSelectedChild`), and an element that stays signals a changed `valuetext`, `level` or `focusable`. On Windows and Linux whether the choice of a Select changed is told by the value of its option, so reordered or translated options are no new choice. A focus request on a control taller than its scroll area no longer moves it back and forth. Dialog, both Alert Dialog forms, Drawer, the mobile Sidebar and both Popover forms are dialogs or alert dialogs named by their visible title; a Hover Card with a trigger is a group; the panel and links of a Navigation Menu are published; and their triggers say whether they are open. A link of a Navigation Menu has no press action, as a click does not follow it on this renderer. `mikui_native::appkit::AccessibilityValue` also gains `Dialog` and `AlertDialog`, `AccessibilityAttachment` gains `publish_in_paint_order`, so that inspection returns the topmost painted element, and `mikui_core::components::overlay::opens_on_press` says whether a press opens a preview. A `description` or `shortcut` Tooltip, and a Hover Card without `open_on_press`, open by no input on this renderer; they are published when a host opens them. The canvas and Console renderers publish no accessibility tree.
- `mikui_style::element::BalancedText` asks a renderer to balance a text's lines, always or below a viewport width, and `mikui_style::modal` holds the panel values of modals and the Alert Dialog's own (#1338).
- **Views with keys (#1332).** `Window::view(|cx| …)` shows a function that runs again after a state it read has changed, and changes only what differs; `Cx` declares its states (`cx.state`), resources (`cx.resource`) and keyed components (`cx.component`). Views run through `Application::run_on`, which the native windows of `mikui::run` use.
- **Table rows of a view (#1332).** `Table::rows(cx, records, key, row)` builds one body row for each record with the row's own `Cx`, so its states, resources, tasks and components, and the focus inside it, move with the key and end with the row.
- **Components keep their own state through a view (#1332).** Text being typed, open surfaces and chosen values of most components survive a run of the view. A starting value (`default_checked`, `default_open` and `default_selected` of the four components below, and `TextField::new`; `selected`, `checked`, `value` and `open` of the others) is read when the component is created; a later run of the view does not change it. Some composed components do not yet work inside a view; `crates/core/tests/views_every_component.rs` lists each one with its reason.
- **Values the application decides (#1332).** `Checkbox::checked`, `Collapsible::open`, `AccordionItem::open`, `Tabs::selected` and `TextField::value` show the value the view gives. A press reports the wanted value and changes nothing, so a report that is ignored leaves the control, its panels and the other items of its group as they are. One `AccordionItem::open` decides its whole Accordion. A text field differs: what the user types shows at once, and the next run of the view puts the given text back unless the application took it over. The caret and selection stay where the new text allows it, and an input method composition is not interrupted.
- **Resources (#1332).** `cx.resource(load)` and `cx.resource_for(key, load)` load data once the run that declares them is applied, and again when the key changes. `Application::resource(load)` does the same for data of the application, from the moment the loop runs until the application ends. `Resource` gives `loading()`, `value()`, `error()`, `reload()` and `cancel()`. A reload keeps the last value, also when it fails; a new key removes it at once, and a late result of an earlier request never shows.
- **Source line of an element (#1332).** In development builds, `AppTree::source(node)` gives the file, line and column of the application code that created a node's component. Release builds keep nothing.
- **State and async tasks in `mikui-core` (#1332).** `mikui_core::state` has typed values with an owner (`State<T>`, `Scope`), tasks that stop with their owner (`Task`), changes sent from other threads (`Remote<T>`), `spawn_blocking` outside the web, and the untyped `Engine` under them; `mikui_core::application::Application` runs them on a `Platform`. The C interface gains `mikui_app_state_new`, `_get` and `_set`.
- **State, resources and views from `mikui` (#1332).** `mikui::Application` gains `state`, `resource`, `spawn` and `spawn_named`; the root and the prelude gain `State`, `Resource`, `ResourceError`, `Task`, `Remote` and, outside the web, `spawn_blocking` and `Stop`. `mikui::run` also takes a view function; write the type of a closure's argument, `|cx: Cx|`. The native windows run views and serve states, resources and tasks; on Web and Console `run` returns an error for an application with any of them. The programs of ADR 0026 are compiled and run on the test platform.
- **`TextField::on_change` (#1332).** It receives the new text after each change the user makes, on Web, Graphics and Console: not for caret moves or program writes, and once at the end of an input method composition. An action can now carry a value (`mikui_runtime::ActionValue`, read with `RuntimeCtx::value`). A host written by an application calls `AppTree::edit_text_field` for user edits, then fires each report from `AppTree::take_action_report` with `fire_action_with`; `set_text_field_value` never reports. A remote (C or Python) action does not receive the value yet.
- **The README's Rust programs are `mikui` examples (#1239).** `run_view`, `hello` and `hello_root` (the same program with `use mikui::*;`) are compiled by CI for each renderer, and a test fails when the README and an example differ.
- **`Application` and `Window` (#1238).** `mikui::Application`, `mikui::Window` and the one-window form `mikui::run(view)`, in the crate root and the prelude, run on the current renderers: exactly one window for now. Graphics honours a window's title and size; Web sets `document.title` from a given title and leaves the size to the page; on Console neither has an effect yet. `mikui_core::application` holds the neutral `Application`, `Window` and `Application::run_on`, which runs several windows on a `Platform`. `mikui::Mikui`, `mikui::app()` and `mikui::run!` still work and are deprecated; the font, platform host, theme toggle and retained-run settings of `Mikui` have no replacement yet. `mikui_graphics::Mikui` gains `with_window_title` and `with_window_size`, and `WgpuApp::with_window_title` now also applies on the macOS AppKit window; `mikui_web::Mikui` gains `from_core` and `with_window_title`.
- **`mikui_svg::icon_document` and `read_icon_document` (#1250).** The application-side helper for `Icon::from_document`: `icon_document(source)` is `parse_svg` under the name an application looks for, and `read_icon_document(path)` reads a file first (`IconFileError` is `Io` or `Svg`). `mikui-svg` does not depend on `mikui-core`.
- **Vector data types move to `mikui-vector` (#1250).** `Color`, `Paint`, `Gradient`, `GradientKind`, `Stop`, `normalize_stops`, `Document`, `Shape`, `ViewBox`, `arc::arc_to_cubics` and `transform::compose` now live in `mikui-vector` (re-exported from its root where named) and `mikui-vector` still parses nothing and gains no dependency. `mikui-svg` keeps the parsing (`parse_svg`, `parse_color`, `parse_paint_ref`, `parse_transform_list`) and re-exports every moved item at its old root and module path, so existing code compiles unchanged. Values are bit-for-bit the same.
- **Status icon (#1200).** `Icon::status(IconStatus, IconLabel)` builds a filled circle painted with the colour token of its state (`IconStatus::Ok`, `Warn`, `Danger`, `Neutral`: the success, warning, destructive and muted foreground colours), 6 logical pixels wide, with `'●'` as its Console glyph; `Icon::status_with_halo` adds a ring at 1.5 times the diameter at 35 % opacity (9 pixels wide). The usual `size`, `fallback` and `class` setters apply. `mikui_runtime::ColorRole::Success` and `Warning` resolve to the theme's `success` and `warning` tokens on Graphics, to `var(--success)` and `var(--warning)` on Web (`styles.css`, with the light theme's token as the fallback) and to Green and Yellow on Console.
- **`Icon` element (#1199).** `mikui_core::components::Icon::svg(source, label)` builds one icon from SVG source in the `mikui-vector2d-svg` subset (anything else is a typed `SvgError`), with a `size`, a colour that follows the text (`IconColor::Text`, the default) or a token (`IconColor::Role`), an accessible name or `IconLabel::Decorative`, and the glyph the Console shows. Graphics draws vector paths (under the `slug` feature), Web an inline `<svg>` built from the parsed paths (never from the source text), Console the fallback glyph in one cell; a decorative icon is absent from the accessibility tree and `aria-hidden` on Web. Icons by name, and `Conversation`/`Empty` taking an `Icon`, are not part of this.
- **Stroked SVG icons (#1198).** `mikui-vector2d-svg` accepts `stroke-linecap` (`butt|round|square`) and `stroke-linejoin` (`miter|round|bevel`), inherited like `stroke-width` and carried in each shape's `Stroke`, and `currentColor` in `fill`/`stroke`, kept as `Paint::CurrentColor { opacity }`. Anything else stays a typed error. `mikui_vector2d_wgpu::svg_path_paints_with_color` resolves it to a given colour (`svg_path_paints` uses opaque black).
- **Default font (#1197).** A default `WgpuApp`, `Mikui` and AppKit text window start on Lato Regular, Medium and Bold (SIL OFL 1.1), shipped in `mikui-graphics` under `assets/fonts/lato/` and used through the Slug lane when the `slug` feature is on (the default). `mikui_graphics::default_fonts()` returns the text system and its three `FontId`s; `Mikui::with_bitmap_text()` keeps the bitmap face as an explicit choice, and `WgpuApp::set_text_system` now resets the Slug font ids of the system it replaces. `--no-default-features` still starts on the bitmap face. `examples/components` no longer registers a font and gains `--screenshot <component> <out.png>` (feature `screenshot`).
- `plan_wrapped_bidi_text` (opt-in `opentype-shaping`): width-driven wrapping that resolves the whole paragraph once, applies L1/L2 per line and keeps global logical cluster ranges, plus `bidi::CaretLine` for split carets, visual movement and discontiguous selection over the shaper's clusters. Not yet wired into native retained labels or text fields. (#276)
- `mikui_text::bidi`: owned UAX #9 resolver with tables generated from pinned Unicode 16.0.0 data, validated against the official `BidiTest.txt` and `BidiCharacterTest.txt` (small unmodified samples are checked in and always run; the full pinned files are fetched by `crates/text/tools/fetch_unicode_test_data.sh` into a cache outside the repository and run when present), and replaces `unicode-bidi` in the opt-in OpenType bidi planner (HarfRust shaping unchanged; planner output pinned by a snapshot). (#276)
- **Owned OpenType shaper (#276).** `mikui_text::shaping::owned::shape_span`
  shapes one Latin or Arabic directional span without HarfRust: cmap-aware
  normalization, Arabic joining, GSUB and GPOS lookups, GDEF classes and mark
  attachment, returning the existing `ClusterLine`. Whole-span failure covers
  any unimplemented lookup kind, legacy-kern or fallback-mark face. Output equals
  the pinned HarfBuzz oracles and HarfRust on the real Lato and Amiri fonts;
  no `TextSystem` path calls it and HarfRust remains the active provider.
- **Conversation display (#276).** Compose `Message`, `Bubble`, `Marker` and
  `Attachment` inside a `ScrollArea` on DOM, native WGPU and Console.
  Attachments display caller-supplied state and expose optional Button actions.
  Run `cargo run -p components -- conversation` to try the grouped preview.
- **Headless Drawer policy (#583).** `Drawer` composes Dialog lifecycle and Sheet geometry with the pinned Vaul default no-snap drag-settle thresholds. Shared ownership, topmost dismissal and live anchor restoration are retained. Public regressions cover normalized keyboard activation, disabled/stale controls, covered stacks and release boundaries; DOM, native and Console projections remain open. See `docs/drawer.md`.
- **Owned DOM Sheet responsive recipe (#276).** `WebSheet::set_extent` refreshes bounded panel and outside-press geometry without changing modal policy. The standalone Sheet fixture offers an optional responsive left/right presentation with measured shadcn widths, icon Close geometry and themed keyboard focus styling. Fixed public defaults, focus order/restoration and host body scrolling remain intact; paired full Chrome evidence records the remaining scroll and visual differences.
- **Owned DOM keyed removal (#296).** `DomMount::remove_child` and
  `DomKeyedChildren::remove` remove supported ordinary child subtrees after
  reorder, retaining surviving elements, focus, selection and handlers.
  Removed descendant bindings, Button registrations and listeners are
  released immediately. Stale keys, unsupported scopes and shared surviving
  Button actions reject before writes. Chrome controls cover lifetime,
  recovery, self-removal during dispatch and payload destructor reentrancy.
- **`crates/wgpu/tests/shadcn_token_parity.rs`: systematic `WgpuTheme` geometry-token vs shadcn ground-truth check (#407).** Reads the committed `examples/shadcn-parity/oracle/web-report.json` `shadcn_raw` snapshot (#406's single JSON source, not a hand-copy) and asserts `WgpuTheme::light()`/`dark()`'s corner radii, border widths, padding and fixed heights for Button, Input, Card and Badge against it, through one explicit `MAPPING` table of theme field ↔ shadcn target/property. Inset rows compare shadcn's border-box outer-edge inset (padding + border; vertical: text centered in the fixed-height box) against the quantity the native renderer actually lays out with (Input: resolved `padding.top`/`left`; Badge: `padding.left` and the centered label in the `ceil(line + padding)` layout height — stroke width is not layout space). Six real token-level deviations (outline Button radius floored at 10px, Input radius, Card radius 8 vs 14, Badge radius, compared by effective clamped radius (pill = 11px on the 22px badge), Badge border-box inset x/y) are pinned in `KNOWN_GAPS` by exact row, per theme, with the exact expected theme/shadcn values; growing, partially fixing, or fully fixing a gap fails the test, and non-finite values (including a NaN/inf radius reaching the pill clamp) never compare equal. `examples/shadcn-parity`'s wgpu conformance report also gains `fill`/`label`/`border` cases for all six captured badge variants (default, secondary, destructive, outline, ghost, link) against the same fixture, with the real dark-theme alpha deviations and the outline/ghost `muted_foreground` label color pinned as known gaps, and six new rows in `oracle/COVERAGE.md`; the geometry test also compares the badge's laid-out height (22px), read off the geometry the real renderer paints (`walk_app_tree`'s emitted badge `Quad`/label `Text`, not a copy of any layout formula; a separate test pins layout's reserved height to the painted one), the Button height/radius from the painted quad, Button and Badge horizontal insets measured per side (left and right independently) against the label's line box as laid out by the renderer's own bounded text layout (same boundary as the browser's padding + border), every geometry row checked at both captured viewport widths (1280 and 500; Input via `input_for_viewport`, painted rows walked at that viewport) in both themes, with Input font size/line height as extra responsive rows, a direct outline-Button height row, label extents measured with the renderer's exact layout configuration (line-height floor, `max_lines` from the label rect, every run), and right/bottom insets mapped for every box whose left/top is checked (Input, Button, Badge), vertical oracle insets computed per side from each side's own padding + border plus half the free content-box space (asymmetric padding moves them), plus Button top/bottom label-box insets (default and outline); the bitmap text lane's 0.4px off-center label is pinned as a gap (long Button label, past the min-width floor; outline 16px vs shadcn's 16+1px border pinned), radii clamped to the shorter painted side like the renderer, and the effective radius of all six badge variants (outline/secondary/destructive/ghost 6px and link 0px vs shadcn's pill are pinned gaps).
- **Platform trait in `mikui-core` (#1235).** `mikui_core::platform` gains `Platform` (ADR 0022) with its neutral types, a cross-thread `WakeHandle` with a latest-value mailbox, a Cut helper that deletes only after the clipboard write succeeds, and `TestPlatform`, which needs no window system. `MikuiError` gains a `Platform` variant. No host is ported yet: `PlatformHost` stays until the last one is.

### Fixed
- **A tap on the trigger of a `HoverCard` no longer opens its card in native windows (#1479).** The card opened after its delay although no pointer rested there. A mouse that rests, and the keyboard focus, open it as before.
- **`sm:gap-*` and `md:gap-*` apply in rows, columns and tables on the canvas and in native windows (#1369),** as rows and columns do in the browser; a table in the DOM takes no `gap`. Equal-width columns still take no gap from a class there.
- **A `Separator` that lies between two pixels is drawn on the one a browser chooses (#1369),** on the canvas and in native windows. It stood 1 px too high there.
- **A control that gets the focus in the browser canvas comes into view, through the page too (#1430).** Tab, the arrow keys, an assistive technology and `focus()` scroll the canvas's scroll areas, the page, its scrolling elements and a frame as far as the control and its ring need, and typing keeps the line of the caret in view; a click and a control already in view move nothing, and with reduced motion the page jumps instead of gliding.
- **An action in an Input Group is the reference's in the DOM (#1369):** it moves in 150 ms with its easing, border and label included, and a ghost one shows the focus on its one-pixel border. An `xs` one in a `nova` group has the reference's padding and corners.
- **An `xs` action in a `nova` Input Group has the reference's width and corners on the canvas and in native windows (#1369),** 2 px narrower, with its label at 14 px where it was 12 px. An icon beside the label is 14 px and is now counted in the width. An action of another size has room for its icon too.
- **An invalid Input Group has its ring without the focus (#1369),** as the reference's, in the DOM, on a canvas and in native windows.
- **A focus ring halfway in its motion leaves the border beside it alone on the canvas and in native windows (#1369).**
- **A click in a field joined in a Button Group puts the caret where it landed (#1369),** on the canvas and in native windows, and the system's own caret stands on the painted one: each was up to a pixel off.
- **A sized Button keeps its height in a Button Group that has a taller member (#1369),** on the canvas and in native windows. In the DOM an Input there keeps its height too.
- **Two theme colours are mixed in oklch on the canvas and in native windows (#1369),** as CSS mixes them, as for a hovered secondary Button.
- **An item of a `nova` Command has the reference's regular weight (#1369),** in the DOM, on the canvas and in native windows; it was medium.
- **A disabled Button's or accordion trigger's label has the reference's weight on a linear-light target (#1369),** as the web canvas by default: it was up to about 20 % too light on a light page and 30 % too heavy on a dark one. A filled Button whose label colour cannot be reached at half strength, as white on the primary fill, is drawn as before.
- **A disabled `Field` fades the Badge beside its label (#1369),** as the reference's, whose Badge is inside the label.
- **On the web canvas, a tap right after a quick swipe opens its link (#1424).** After a swipe that scrolled an open panel, a browser that saw a fling spent the next tap on stopping it, so the link under it did nothing. The canvas now claims such a swipe, except in WebKit; a pinch and a sideways pan stay with the browser.
- **Text stands on the browser's pixel rows (#1429).** On the web canvas and in native windows, text drawn from a font's outlines has its baseline where a browser paints ordinary text: ascent and descent rounded to device pixels, half-leading floored, at every size. It can move by a pixel; layout is unchanged. Wrapped right-to-left runs now report each line's top in `origin_y_px`.
- **Controls sit as high as in a browser on the canvas and in native windows (#1367).** A `border-t` or `border-b` View takes a pixel for its line and paints it. An Input Group with a block add-on has the reference's padding and editor height, with its border around the first and last row. A Questionnaire choice is at least 44 px high inside its border, and the Questionnaire footer has its top line.
- **Labels are as wide as in a browser (#1367).** Latin text in an outline face
  forms the face's default ligatures (`rlig`, `liga`, `clig`): the first
  character's glyph draws the ligature, each later one keeps a blank glyph, and
  each has an equal share of the advance. An intrinsic text width is rounded up
  to 1/64 px (`mikui_text::layout_width_px`).
- Text of 16 px and more stands on whole pixel rows on the web canvas and in native windows, as smaller text already did and as in a browser; a dialog's title was up to half a pixel off (#1367).
- A `RangeSlider` with its description under the title has the spacing and line height of the reference on the DOM, the canvas and in native windows (#1367).
- **A clipped `View` with a corner radius is cut to the inside of its border, with round corners (#1367),** for paint and for hits, on the canvas and in native windows, where it was cut to a rectangle. This also changes the Progress track, the Message scroller card, the Item image and the groups of an `InputOtp`.
- **Windows open on a GPU with lower limits than wgpu's defaults, and a window larger than the largest texture is drawn (#1475).** A native window asked for the default limits, so none opened on a Raspberry Pi 4, and a window or an offscreen target larger than the largest texture ended the application. The device now asks for the defaults lowered to what the adapter offers. Such a window is drawn at a lower resolution, and such an offscreen target is an error.
- **A native window survives the loss of the graphics device (#1422).** A driver update, sleep or another graphics card takes it away. The window never drew again and nothing said so, and opening another window panicked. The application now asks for one new device, after waits of 0, 500, 1000, 2000 and 4000 ms, and every window builds its resources again as it is drawn. `SurfaceRenderer::redraw_at` says when to draw again, and a window that is not drawn lets go of the old device. State, focus, typed text, compositions, selection, scroll offsets and open overlays are kept. When no device can be had, or a new one cannot serve a window, the application is told once and the window stays open with its last picture.
- Selecting ordinary text with the pointer in a native window (#1373):
  - The text of an open `Dialog`, `AlertDialog` or `Drawer` inside a `View::selectable(true)` can be selected, and neither a drag nor Select all reaches the page behind it. `mikui_core::text_selection::selection_container` returns the panel there.
  - Where selectable texts overlap, a drag starts and ends in the one on top.
  - A press or a Shift press no longer selects from an old position when the text it began in has changed; `InteractionState::extend` returns `false` then.
- On the web canvas a press on an open menu that lies over a real Select no longer opens the Select's list under it. (#1367)
- **The canvas survives the loss of the graphics device (#1409).** A browser takes it away on a driver update, sleep or a crashed graphics process. The canvas panicked and stayed dead until the page was loaded again. It now asks for a new device and draws the same picture, with state, focus, typed text, selection, scroll position and open overlays kept. It tries five times, after 0, 500, 1000, 2000 and 4000 ms, then dispatches a cancellable `mikui-graphics-lost` event from the canvas and, unless that is cancelled, shows a plain message. No buffer is mapped at creation on the web, the call that threw.
- **A read-only field turns no input method on in a desktop window and shows no composing text**; a composition open when it became read-only still finishes. In an owned AppKit window the input method can still open there. (#1394)
- **Searching the text of a field for Windows assistive technology no longer slows with the square of its length** on repeated text. (#1394)
- **A selection by a tool never splits a character** on the desktop and the browser canvas. (#1394)
- **Cut and Paste leave a read-only field alone.** On the desktop and in the browser canvas they no longer write or read the clipboard for a read-only `TextField` or textarea; Copy still works. (#1394)
- **A button gives up Enter and Space to a field that the program focuses.** After `AppTree::focus_text_field`, a button that had the keyboard focus before is no longer pressed by them, in a window or in an owner-drawn host. In an owner-drawn host the keyboard focus also moves to a textarea, as it did to a field, and a dialog that opens on a textarea gives it the text focus, so that typing goes there. (#1394)
- **A read-only textarea takes no typed text.** With the class `readonly` it refuses the user's changes by keys, input method, Paste and Cut, as a `TextField` does, and on the DOM it is a `readonly` element. The caret and selection still move, and a program's write still applies. (#1394)
- **A text field with a very long text no longer closes an owned AppKit window.** A `TextField` or textarea whose program sets more than the native text session takes is typed by its keys, without an input method. (#1394)
- **A disabled label is dimmed inside a view too (#1410).** A run of a view never wrote a node's `transform`, so the dimming that a disabled `Field`, `Label`, `InputOtp`, slider or pagination link declares, and that of a destructive `Alert`'s description, never reached the live tree. What a component declares (`AppTree::declare_transform` and `declare_opacity`, read with `declared_transform`) is now kept apart from what a host animates (`set_rotation`, `set_scale`, `set_opacity`, read with `animated_transform`): a run writes the first and keeps the second, and `Node::transform` is the two combined. So `set_opacity` on an element with a declared opacity now multiplies with it instead of replacing it, and the setters return whether the drawn value changed.
- **A key pressed right after an overlay opens or closes is no longer lost on the canvas (#1408).** The page's focus moved to the new control one frame after the canvas had moved its own, so on a slow frame Escape followed by an arrow key, or Enter on a link that had just opened, went nowhere. Both now move in the same event.
- **An open `Combobox` in a native window stays open while a view runs again (#1399).** The run removed the text field that the renderer had added, so the list closed and the focus was lost. A highlighted or chosen option now follows its option when others are added, removed or reordered (options of one label are told apart by their description, and one that cannot be told apart is not chosen); a highlighted option that is gone or disabled gives no choice on Enter. The canvas keeps its list and text field too, a press on an option, chip or toggle of a Combobox that changed since chooses nothing, and a disabled one closes its list and gives up the focus, also while its field composes. A composition goes on through a run; a cancel gives back the same chosen and highlighted options wherever the run put them. The page runs no views by itself; `DomMount::update_combobox` shows what a view returns now in the mounted input. The canvas runs none either; `CanvasHandle::update_combobox` does the same there. (`mikui_runtime::AppTree::set_added_by_renderer`)
- A `Field` with an empty label makes no label node and leaves no gap, and its control keeps its own name. (#1367)
- In a vertical `Field`, a Select with a list of its own stands 8 px from its label, as the reference's. (#1367)
- **A Switch with a label of its own in a `Field` is named by the caption alone on Web (#1367).** A browser joined both texts into its name.
- **A Context Menu made with `entries` opens in a native window (#1357).** The right mouse button, the Context Menu key, Shift+F10, Enter, Space and the up and down arrows open it on its trigger, which is now a Tab stop there. Its submenus, checkable rows, Escape, Tab and presses outside work as on the canvas, and the open menu is in the accessibility tree. On the canvas too, an existing trigger now takes entries that a view changed. An open menu keeps its highlight and submenu on the same entries when they move, and a release after such a change runs nothing. If the highlighted entry is gone or disabled, Enter and Space run nothing until the new highlight is drawn.
- **`Tooltip::description`, `Tooltip::shortcut` and `HoverCard::with_trigger` open in a native window (#1357).** The pointer and keyboard focus open them after the same delays as on the canvas; Escape, leaving and a press outside close them. Such a preview takes neither the focus nor a press. Inside a card, Escape closes an open list, menu or popover before the card. A trigger whose button has no handler is now a keyboard focus stop there, and a `NavigationMenu` component previews its panels on hover.
- **A shaped label takes a font for each character.** A label with Arabic or Hebrew was drawn in the one face that covered all of it, so its Latin letters and baseline came from the script font; each character now takes the first face of the primary and its fallback chain that has it, line metrics are the primary's, and such labels also accept U+066B, U+066C, Persian digits, geresh, gershayim and common dashes, quotes, the bullet and the ellipsis, and wrap after hyphens and dashes. (#1368)
- **The parity viewer draws Arabic and Hebrew in the same fonts in all three panes.** The browser panes took a system font and the canvas Amiri; all three now use Noto Sans Arabic and Noto Sans Hebrew in three weights, behind Lato, and a browser check compares their lines. (#1368)
- **An open `Select` closes when a view leaves nothing to choose.** With no option left, only disabled ones, or a disabled `Select` or `Field`, the list stayed open and Escape was used up without closing it, so a `Popover` around it could not be closed by key. `select::close` now also closes a list that cannot be used. (#1364)
- **The first closing swipe moves a `Drawer` whose active snap point a view removed.** (#1364)
- **A nested `Drawer` no longer makes its parent higher than the parent's own recipe allows.** A parent held at that limit stays on its edge of the window. (#1364)
- **A View as wide as its content takes the spacing of the window's width.** It was always measured with the narrow window's, so a fitted `Drawer` part with `Spacing` could be too wide or too narrow. (#1364)
- **In a winit window, a key that only reveals the focus ring draws it at once.** (#1364)
- **A panic while a view is compared ends only the part that holds it.** A panic in a hook of a component, or in the equality or `remap_ids` of what it attaches, left `run_on` and could leave the screen half written. The screen is now written whole, the innermost component or row that holds the node ends, and `ViewError::Panicked` is reported. A panic in `remap_ids` while ids are checked discards the run. A caller of `reconcile` gets the panics in `Outcome::panics`, or as `ReconcileError::Panicked`. (#1364)
- **Removing one of the buttons that share an action keeps its handler for the others.** The handler is freed when the last node that names it goes. This also holds for `AppTree::remove_node` and the C and Python `remove_node`. Writing `on_press` through `AppTree::get_mut` is not a way to share an action; use `set_button_props`. (#1364)
- **Long lists no longer cost the square of their length.** Keyed components and table rows, with resources or a `View` around each, mount and update in proportion to their number, and so does reversing or removing a long list, and comparing many buttons that share one action. (#1364)
- **A `Drawer`'s close button, narrow-window handle and centered padding follow `geometry.breakpoint`.** They stayed at 768 px when a recipe set another width. `side(Edge::Center)` now has the centered panel's padding and close button below the breakpoint. (#1364)
- **The DOM styles a `Drawer` by the edge its geometry resolved.** Beside a classic scrollbar, a window a few pixels past a breakpoint now has the centered or wide panel, as the media query it follows does, and an open panel that a later run moves takes the style of its new edge, with the close button if that is the center. (#1364)
- **The DOM renderer writes an element's attributes only when its view changes them.** Every update rewrote them all, over a value that the renderer or the browser had set since. (#1364)
- **A window that cannot present no longer spins (#1333).** While every frame was skipped, as with the display asleep and no occlusion reported, a winit window could ask for a redraw on every turn of the loop. Retries now wait, from 16 ms doubling to 1 s, until a frame is drawn, so the content appears when the display returns even if no event says so. The macOS AppKit window, which stopped after one retry, retries the same way. A skipped frame with nothing new to show after the first paint is not retried.
- **An open `Dialog` has the reference's panel, spacing and close button on the Web and Graphics renderers (#1319).** A 14 px radius, a 1 px ring outside the panel in place of a border and shadow, a 16 px title with 8 px to the description and 16 px between header, body and footer, a footer band across the panel, and a scrolling body across the panel. The values are `mikui_style::modal::DIALOG`; `mikui_style::modal::FRAME` holds what `Dialog` and `Alert Dialog` share.
- **The DOM backdrops of `Dialog`, `Drawer` and `WebDialog` have the colour and blur of their `Scrim` (#1319).** A native dialog was dimmed by 50 % black. `WebDialog::set_scrim` sets another backdrop, such as `Scrim::FLOATING_PANEL`.
- **An open Alert Dialog on the Graphics renderer has the reference's line breaks, geometry and outline (#1338).** The panel is 320 px wide, or 384 px from a 640 px window at the default size, with 14 px corners and a 1 px ring outside it; from 640 px the header is at the start side and the buttons are in a row at the end side. A browser check compares the canvas and the DOM pane with the reference. The differences it lists are in Arabic text and in the box of a one-line centred description.
- **The Graphics renderer balances lines (#1338).** A text whose `Paragraph` has `balance`, or that carries `BalancedText`, wraps at the narrowest width that keeps its number of lines, up to six, and is aligned in its full width. This applies to the Alert Dialog description below 768 px, to the descriptions of `Empty` (not the muted form, on Web too) and `Drawer`, and to a Message Scroller hint that asks for it with the new `MessageScroller::balance_hint`, as four of its examples do. In the DOM the Alert Dialog description uses `text-wrap: pretty` from 48rem.
- **A modal's backdrop on the Graphics canvas has the reference's colour on screen (#1338).** A browser mixes a translucent element with the page in the display's colour space, so a canvas that dimmed its own pixels differed on a display whose curve is not sRGB's. While a modal is open the canvas lowers its alpha and its element gets the scrim's colour as its `background`; the element's own inline background is put back when it closes. Native windows and hosts that embed the renderer paint as before; `EmbeddedRenderer::set_scrims_in_alpha` turns the same mixing on for a host that can show the target over a colour.
- **The Graphics focus ring follows the keyboard (#1338).** As CSS `:focus-visible`: focus moved by a pointer, or by the application after a pointer press, shows no ring; a text editor always does. `InteractionState` records the input with `pointer_input` and `keyboard_input`, and `ring_focus` gives the node to ring. The focus itself, keys and accessibility are unchanged.
- A modal panel on the Graphics renderer takes `popover_colors` (by default the card's), and on the canvas it is centred in its own window, not in the part that shows through the frames around it (#1338).
- DOM: surfaces that fell back to white without `--popover` now follow `--card`, then `--background`. The icon in an Alert Dialog's media is 24 px on both renderers unless `Icon::size` or a `size-` class sets it. A text with `BalancedText::ALWAYS` gets `text-wrap: balance` (#1338).
- **The text of a password field is no longer in tree snapshots, `Debug` output or `debug_dialogs` (#1337).** The JSON snapshot (Rust, C, Python and the Graphics conformance snapshot), the `Debug` form of `TextFieldProps` and the browser canvas's `debug_dialogs` show a bullet per character, with the caret and selection placed in that masked text. The snapshot marks the field with `"field_kind":"password"`; the snapshot of every other field is unchanged. Serializing `TextFieldProps` or the tree still keeps the value.
- **Controls in ten components change under the pointer as the reference does, in the DOM and canvas panes, from the shared style (#1318).** Ghost and input-group actions, Combobox buttons, description links, a trace's trigger, Message Scroller's position tabs, a slider thumb's ring and an Attachment card with a trigger. `mikui_style::element` gains `HoverRing` and `ActionHover`, and `HoverFill` also applies while the pointer is inside the element. `CodeBlock::ghost_actions` and `Collapsible::quiet_trigger` are new. `mikui_style::code_block::CodeBlockRecipe` gains `action`, `action_hover` and `action_hover_fill`, and `mikui_style::slider::Rail` gains `hover_ring`. A browser check compares the values with the reference and lists what still differs.
- **An underline on hover is described in the shared style (#1318).** `mikui_style::element::HoverUnderline` is followed by the Web and Graphics renderers: Accordion triggers and the collapsible preview's "Show more" trigger are now underlined under the pointer on Graphics too, and a disabled trigger has none. On Graphics, the lines of the link Button and the Nova link Badge are drawn from the text baseline, at the reference's offset.
- **A hover change in a native Graphics window no longer flushes the walk cache (#1318).** Unrelated cached subtrees are reused, and the tree is no longer marked dirty. Interactive elements (those with a hit region) with a `HoverFill` or `HoverForeground` now react to the native pointer.
- **The Graphics renderer dims and blurs the page behind an open modal as CSS does (#1317).** Alert Dialog, Dialog, Drawer and the Questionnaire dialog emit `Primitive::Scrim`: black at the reference's alpha over a Gaussian of the reference's radius, both computed on sRGB values. It is drawn by the windowed renderer, the browser canvas (both render modes) and a caller of the new `EmbeddedRenderer::render_into_readable` whose target can also be sampled. `render_into`, `render_into_with_backdrop`, `render_into_with_layers`, the headless capture and a canvas whose format cannot be sampled paint the dim in the right colour and leave the page sharp.
- A dialog returns focus to the control that opened it when that control was ineligible for a while (disabled, say) and is eligible again; one ineligible refresh of the parent dialog had dropped it for good. Enter on a closed headless `Dropdown` or `Combobox`, and Space on a closed `Dropdown`, no longer select the highlighted item, and `OverlayBinding` reports no confirmed item for a menu that was already closed. (#1243)
- **A windowed `ScrollArea` nested in a `ScrollArea` or a `ConsoleResizable` pane shows and pages its rows on the Console renderer (#1245).** It takes a page of its own, keyed by its own id; Tab moves between it and the enclosing area, whose pages include the nested page and its indicator. In a pane the page fits the pane's height. A plain nested `ScrollArea` still renders in full. A windowed area in a Popover panel or inside a windowed row still shows no rows.
- **The message of a panic during `run()` stays on the screen on the Console renderer (#1245).** The session sets a panic hook for its own length that restores the terminal before the message prints, calls the hook it found, and then puts that one back. A callback that catches its own panic leaves the session running, and the frame is repainted.
- **Text on the Graphics renderer has the reference's weight (#1271).** Glyph coverage was blended in linear light, which leaves about a quarter less ink for dark text on a light page and about a quarter more for light text on a dark page, at 14 px, on a native window and on the WebGPU canvas alike; the raster itself was exact (the summed coverage of the Card's title and body lines is within 1% of the outline area, and of the reference's ink). Text drawn on a linear-light target now takes a coverage curve that lands an antialiased edge pixel where the sRGB-space blend puts it (`mikui_color::text_coverage_for_linear_blend`, mirrored in `slug.wgsl`); on the Card page the ink of the body line and the title is within 1% of the reference in both themes. The curve applies to text only, through the new `fs_slug_text` fragment entry points, so icons, shapes, borders and shadows keep their pixels. A target that blends on sRGB-encoded channels (`EmbeddedColorSpace::EncodedUnorm`, the canvas's `direct` mode) and the 5x7 bitmap face, whose coverage is binary, draw as before. Glyph advances, line heights and outlines are unchanged.
- **Card radius and shadow on the Graphics renderer (#1270).** The Card is rounded 14 px (`rounded-xl`) instead of 8 px, and its `shadow-sm` shadow reads like the browser's on the native window and the WebGPU canvas alike (it was about half as strong: its alpha is solved for the target's blend space and its falloff matched to a Gaussian blur). The radius and the shadow layers are defined once, as `mikui_style::card()` (a plain `CardRecipe`), which the Graphics Card reads; list rows, images, inputs and scroll areas keep their radius.
- The browser tooltip binding ignores a `keydown` that is not a keyboard event and a `pointerdown` that is not a pointer or mouse event, instead of throwing, which had left the tooltip state borrowed so that the next focus panicked. (#1182)
- Calendar, Date Picker, Carousel and Sheet in the browser renderer notify change callbacks after releasing their state, so a callback can read the component back. (#1181)
- A Field re-marks its control invalid when the same errors are applied after the control was set valid directly. (#1180)
- **Panel, glass panel, and toast shadows are visible on the built-in dark theme (#463).** The dark palette supplies a subtle white halo, and the light palette supplies a black shadow. Both use the authored shadow token verbatim. Use `glass_panel_with_exterior_halo` to keep the halo out of the backdrop blur. The `glass_panel` entry point draws the shadow before sampling the backdrop.
- **`mikui_web::DEFAULT_COMPONENT_CSS` (`crates/web/styles.css`, library-level) never declared the CSS `color-scheme` property (#534).** A page rendering the dark theme (`.dark` toggled onto `<body>` by `WebApp`, or a consumer following the same convention) still got the browser's default *light* assumption for native UI chrome this library doesn't paint itself — text-selection highlight, native scrollbars wherever `scrollbar-color` isn't themed per-element, and native form-control chrome. Fixed with `:where(.dark) { color-scheme: dark; }`, keyed off the same `.dark` ancestor class every other theme-scoped rule in that file already uses (no light-mode counterpart — the browser's own un-annotated default already is light). **Review round 1** found this didn't reach the *viewport's own* scrollbar: `WebApp::apply_theme` only ever toggles `.dark` on `<body>`, never `<html>`, and the CSS Color Adjustment spec resolves the top-level viewport's used color-scheme from the document's root element specifically — added `:where(html:has(body.dark)) { color-scheme: dark; }` to reach it from the same body-only convention without changing where `WebApp` puts the class. Review also found the original `examples/shadcn-parity/verify-color-scheme.mjs` compared a single pixel between `mikui.html`'s real light/dark renders, which already differ in page background for reasons unrelated to `color-scheme` — it could pass even if selection were never painted. Rewritten to serve a synthetic fixture with every page color held fixed across both conditions (toggling only `.dark`, reading this crate's real CSS text from disk so it exercises the shipped rule, not a hand-copy): confirms an unselected reference pixel is identical across conditions (background held constant) while the selection-highlight pixel is not, and that `getComputedStyle` reports `"dark"` on *both* `<html>` and `<body>`.
- **Native text showed malformed colons/semicolons (#660) — root cause was composite-glyph decoding, not `pair_stems`.** `http://localhost:8000/` rendered with the two dots of its `:` visibly merged. The issue as filed blamed `hinting.rs`'s `pair_stems` for cross-contour false-pairing; that diagnosis didn't hold up (confirmed by instrumenting `pair_stems` directly against synthetic two-dot geometry built to mirror Lato's own real colon measurements — it always self-pairs each dot's own two edges, even at an artificially tiny gap; the real colon never reaches `pair_stems` at all, which is the actual bug) and the issue's title/body were corrected to match. The real cause: Lato's `:`/`;` (and most — not all; `Ç`/`ç`/`Ø`/`ø` are simple glyphs, and which accented letters are composite differs slightly between Regular/Medium/Bold — accented Latin-1 letters, and the layout-synthesized `…`) are **composite** `glyf` glyphs — built from component glyphs placed by an offset, e.g. `:` from two `period` references — which `crates/text/src/sfnt.rs`'s narrow decoder declined outright (`SfntError::CompositeGlyph`), degrading the whole glyph to the 5×7 bitmap-fallback lane (no hinting, a different weight/position than surrounding Slug text) before ever reaching the hinter. `SfntFace::glyph_outline` now decodes composite glyphs: each component is decoded (recursively, through nested composites up to a depth cap), transformed by its own `(a, b, c, d, dx, dy)` record (honoring `SCALED_COMPONENT_OFFSET`), and concatenated — proven point-for-point against `ttf-parser`'s independent composite-flattening (every on-curve anchor and quadratic control point, contour and close count) across every ASCII/Latin-1/`…` glyph in Lato Regular/Medium/Bold (`sfnt_oracle.rs`). The one composite shape still declined is a component placed by point-matching rather than an explicit offset (rare, real, meaningfully more machinery). New regression coverage: a hinting-level test asserting `:`/`;`/`=`'s stacked features stay separate, ordered, and within a grid-fit-sized tolerance of their unhinted position across every hinted mode and a spread of sizes (`hinting_lato_regression.rs`), and a render-level test asserting none of `http://localhost:8000/;=`'s characters fall back to the bitmap lane in Lato (`slug_text.rs`).
- **All 34 pre-existing shadcn-parity CSS gaps `compare-computed-styles.mjs` (#406) found, consolidated in #647.** `examples/shadcn-parity/known-gaps.mjs`'s allowlist is empty again. Three categories, each byte-for-byte matching the pinned shadcn/ui recipe now:
  - **`crates/web/styles.css` (`mikui_web::DEFAULT_COMPONENT_CSS`, library-level — affects every consumer):** `.text-field` gains a `shadow-xs` box-shadow (`0 1px 2px 0 rgb(0 0 0 / 0.05)`, previously `none`), listed after the focus/invalid ring in `box-shadow`'s layer order (painted beneath it) rather than before — matching Tailwind's own `--tw-ring-shadow`-before-`--tw-shadow` composite order; every ring-bearing `:focus-visible`/`aria-invalid` variant keeps this layer rather than dropping it. `.text-field`'s light-mode `background-color` changes from `var(--background)` to `transparent` (shadcn's own `bg-transparent` base), and a new `.dark .text-field` rule adds a `dark:bg-input/30`-equivalent fill, neither of which existed before. `.card`'s `border-radius` now reads `--radius-xl` instead of the flat `--radius`, matching shadcn's real `rounded-xl` Card — a consumer using the public recipe under a plain `@import "tailwindcss"` with no app-defined `--radius-xl` of its own now gets Tailwind's own default radius scale (`0.75rem`) instead of this recipe's neutral `14px` fallback, the same way `.text-field`'s `--radius-md` already behaves (see `crates/web/README.md`'s updated recipe docs). Downstream `card`/`card-header`/`card-description` height and `card-description`'s own `line-height` gaps (measurement effects of the button/description fixes below) are fixed as a result.
  - **`examples/shadcn-parity/mikui.css` (fixture-only, hand-matched to `button.tsx` — no library behavior change):** `.btn.parity-btn` now carries `line-height: calc(1.25/.875)` and `padding: 0.5rem 1rem` (was no vertical padding/`line-height: normal`, previously absorbed into the fixed `h-9` height instead).
- **`mikui-wgpu`'s `ScrollArea` content clip was a hard rectangular scissor, not rounded to match its own painted border (#511).** `render_scroll_area` painted a rounded border/background but opened its content clip via a plain `Scene::push_clip` — content scrolled near a rounded corner could visibly bleed past it. Adds a real rounded-clip primitive (`Primitive::PushClipRounded`) and a parallel mask stack, threaded through every primitive-paint path a `ScrollArea` can contain (triangles/quads, images, shadows, backdrop-blur, and `mikui-vector2d-wgpu`'s Slug glyph/vector-path lanes) via new clip-masked shader entry points and pipelines — purely additive everywhere except `backdrop.wgsl`'s one composite pass, which gained a mandatory second bind group. Covers both the native `Renderer` and the embedded `EmbeddedRenderer`/`capture.rs` dispatch paths.
  **Review round 2** found two more real clipping defects via GPU readback, both fixed: (1) the GPU-side mask was a fixed two-entry window, so a third nested `PushClipRounded` silently dropped the outermost active ancestor's own rounding — replaced with an `Arc<Vec<ClipMaskEntry>>` CPU-side and a storage buffer with a runtime-sized array GPU-side, so there is no cap for an ancestor to fall off of. (2) each entry's radius was scaled by `dpr_x.min(dpr_y)`, collapsing an anisotropically-scaled (`dpr_x != dpr_y`) circular logical radius into a smaller circular *physical* one instead of the true elliptical footprint — fixed by keeping every entry's own shape in logical pixels and dividing the fragment's physical position by `dpr_x`/`dpr_y` once per draw, in the same logical space the ordinary `Quad` border SDF already evaluates in.
  **Review round 3** found two further defects, both pre-existing gaps the above rounds didn't touch: (1) hit-testing only ever narrowed `clip_rect`, a plain rectangular bound, even though the render pass itself now clips to a genuinely rounded mask — a control scrolled near a `ScrollArea`'s own rounded corner could still receive a click outside its painted boundary. `HitTestEntry` gains a new `rounded_clip: Option<RoundedClipChain>` field (`RoundedClipChain = Arc<Vec<(Rect, CornerRadii)>>`) carrying every active `ScrollArea` ancestor's own rounded shape, tested as a conjunction in `crate::pointer::hit_entry` — kept as a list, not one collapsed intersection, for the same reason round 2's `ClipMask` fix needed one. **Breaking (pre-1.0):** `HitTestEntry` is no longer `Copy` (the new field's `Arc<Vec<_>>` isn't) — every external struct literal needs the new field, and a `*entry` copy needs `.clone()` instead. (2) `shadow.wgsl`'s clip-mask SDF reused `sd_round_box` unclamped, while every other clip-masked shader's own SDF helper clamps its radius to the box's own half-size — a small clip rect with an oversized radius (never clamped on this new data path the way `shadow_vertices` already clamps an ordinary `Shadow` primitive's own `corner_radii` before upload) rejected even the clip's own dead center. Fixed by clamping at the one new call site inside `clip_mask_coverage`, not inside `sd_round_box` itself (which would re-clamp the primary shadow path's already-CPU-clamped radii a second, looser way).
- A `WebSheet` stays open when a fixed-position popup inside it is pressed outside the panel's rectangle; only a press on the backdrop closes it. (#1244)
- **A password field no longer publishes its text through macOS accessibility (#1297).** A `TextFieldKind::Password` field was masked on screen, but its plain text was its `AXValue`. It is now a secure text field (`AXSecureTextField`) whose value is one bullet per character. `mikui_native::appkit::AccessibilityValue` gains a `SecureTextField { characters }` variant for it.

### Added
- **`examples/host-embed-bevy`: a mikui HUD rendered over a live Bevy scene via `EmbeddedRenderer::render_into` (#665).** A system in Bevy's `Core3d` render schedule, ordered after Bevy's own `upscaling`, records mikui's UI pass into Bevy's command encoder on the camera's output texture; pointer and keyboard state from Bevy's input resources drive an engine-independent `hud` module (layout, hit-testing, state, `Scene` building — unit-tested in a default build). Bevy 0.20.1 pins `wgpu ^30`, the same major as the workspace's `wgpu 30.0.1`, so no version bridge was needed. Bevy is a dependency of this example crate only, behind the opt-in `bevy` feature (`cargo run -p host-embed-bevy --features bevy --release`); no `mikui-*` library crate changed and no default workspace leg compiles the engine (a macOS CI step lints/builds/docs the `bevy` feature).
- **`Table` promoted into the shared `mikui-core` contract (#274), rendering on all three backends.** Four new `NodeKind` variants — `Table`, `TableSection` (`TableSectionKind::{Header,Body,Footer}`, shadcn's `<thead>`/`<tbody>`/`<tfoot>`), `TableRow`, and `TableCell` (`TableCellKind::{Data,ColumnHeader,RowHeader}`, shadcn's `TableHead`/`<th scope="col">`, a body row's own `<th scope="row">` label cell, and `TableCell`/`<td>`) — with cell content as **arbitrary child nodes**, not plain strings (`TableCell::text`/`header_text`/`row_header_text` are sugar for the common string case). `TableRow`'s cells lay out side by side intrinsically (`flex.rs`'s `direction()` treats the `NodeKind` as row-direction on its own, no `flex` class seeded into the row); `mkui-console` has no px-based layout budget to defer to at all, so `push_table_lines` does its own column-width negotiation from scratch against the real terminal width (natural per-column `unicode-width` measurement, then a greedy shrink-the-widest-column loop, with a whole-line clamp as a backstop) — the issue's AC #3 ("degrades sensibly, never overflows the terminal"). `mkui-wgpu` renders `Table`/`TableSection`/`TableCell` as plain containers (`render_view` pass-through) plus a themed per-row bottom-border hairline on `TableRow`; `mkui-web` renders the real DOM elements (`<table>`/`<thead>`/`<tbody>`/`<tfoot>`/`<tr>`/`<th>`/`<td>`) through a documented `.table`/`.table-row`/`.table-head`/`.table-cell` CSS recipe, including the real `tbody tr:last-child`/`tfoot` border-dropping `mkui-wgpu` doesn't attempt. Wired into `examples/shadcn-parity`'s `canvas_root()`/DOM fixture (and so `examples/native-showcase`, which consumes it directly) and `examples/showcase-common`'s component gallery. See ADR 0015's "Table: the seventh completed case" section for the full writeup. **Scope decision:** C/Python FFI constructors are deferred, following the exact same split Card/ScrollArea/Image's own FFI took (Image's own FFI didn't land until #320, well after #196 promoted the component) — Table's FFI surface is larger than any prior promotion (four node kinds, not one), making it an even better fit for a dedicated follow-up than new scope invented here.

  **Review round 2** found four defects: (1) the shared `shadcn-parity` table fixture applied no per-column width classes, misaligning columns on `mkui-wgpu`/`mkui-console` — fixed by applying the same width class to every row's matching cell. (2) `mkui-console`'s cell-flattening fallback only recursed into child nodes, so a `Badge`'s own `label` prop (not a `Text` child) rendered as an empty cell — fixed by reusing `push_badge_line`'s own extraction. (3) every `TableCell` header always got column-header semantics (`scope="col"`, `AccessRole::ColumnHeader`), even though `TableCell`'s own doc comment documented a row-header use case from the start — fixed by replacing the original `header: bool` with `TableCellKind::{Data,ColumnHeader,RowHeader}`, threaded through the builder, the runtime tree, `mikui-web`'s DOM output, and accessibility (`AccessRole::RowHeader`, ARIA `role="rowheader"`). (4) `mkui-console` tables ignored ancestor opacity entirely, rendering at full brightness under a faded ancestor while every sibling dimmed — fixed by threading `opacity` into `push_table_lines` and wrapping every pushed line in `dim_if_transparent` (the dimmed-rendering logic for every `Table*` line variant already existed; only the opacity argument was missing).

  **Review round 3** found that round 2's "same width class on every row" fixture discipline, while still necessary, was not sufficient: even with identical `w-24`/`flex-1` classes on the matching cell in every row, `mkui-wgpu`/`mkui-console` still misaligned columns the moment the table had to grow or shrink, because each row resolved its own cells independently of every other row's (the same reproduction a real CSS flexbox-as-table layout runs into, confirmed directly against `mikui-layout`'s own test measurer: identical `flex-1` cells landed a column at x=292 in one row and x=324 in another on a 600px table; identical `w-24` cells landed at x=50 vs. x=80 once shrunk below 100px). Fixed at the `mikui-layout` level — `mikui_layout::flex::layout_table` now negotiates every column's basis/min-content floor/grow flag once, across every row, through the same `distribute_main_axis` every other container's own growth/shrink already uses, before any row is laid out; `mkui-wgpu`/`mkui-web` need no changes of their own, since both already just read whatever rect `mikui-layout`/the DOM hands back. Two further defects in the same round: `mkui-console` cells containing a `Toggle`/`Slider`/`SegmentedSelect` (state lives in `props`, not a `Text` child) or an `Image` (not text-shaped at all) rendered blank — fixed by reusing each one's own standalone plain-text representation (new `crate::high_level::{toggle,slider,segmented_select}_plain_text` helpers, shared with their interactive `Line` rendering so the two can't drift; `Image` reuses the existing `[image WxH]` stub). And a cell's flattened text could carry an embedded newline/tab straight through to the terminal, moving the cursor and corrupting every row printed after it — fixed by mapping every control character to a plain space before width measurement.

  **Review round 4** found that `layout_table` itself (round 3's own fix) had four further gaps, all inside `mikui-layout`: (1) a `Table`'s *intrinsic* width (what an ancestor flex row asks for before deciding how much room to give it) still came from the generic container formula — the widest single *row*'s own sum, not the widest single *column*'s sum across every row — so a table with mismatched-but-same-total rows (`[80,8]`/`[8,80]`) reported 88px intrinsically while actually rendering 160px of columns, overlapping a sibling positioned from that wrong number even with ample space available overall. Fixed by giving `Table` its own `natural_width`/`min_content_width` arms (`table_natural_width`/`table_min_content_width`) built from the exact same per-column aggregation `layout_table` negotiates from (`TableColumnPlan`), so the two can't disagree. (2) Columns were negotiated against the table's entire inner width with no allowance for a row's own `px-*` padding, so a padded row's cells overflowed the table by exactly that padding. (3) Column widths were negotiated using the shared *maximum* gap across every row (correctly, to avoid clipping the widest-gapped row), but then placed using each row's own *individual* gap, desyncing a gap-less row's columns from a gapped row's. (4) `shrink-0` cells were shrunk like any other cell (floored at `min_content_width`) instead of never shrinking below their own basis. All four fixed inside `layout_table`'s column-width/placement/floor logic; `mkui-wgpu`/`mkui-web`/`mkui-console` needed no changes.

  **Review round 5** found three more defects, two still inside `layout_table`'s column negotiation and one in `mkui-console`'s own width accounting. (1) Round 4's P2 fix negotiated the column *budget* against the shared, max-across-rows padding, but *placement* still inset each row's/section's own cells by that row's/section's own actual padding — a less-padded row got "free" extra room the negotiation never budgeted for, shifting its columns relative to every other row's (a lone `px-4` row's second column landing 16px right of an unpadded row's). Fixed by placing every row's and section's cells from the same shared `plan.row_pad_x`/`plan.sec_pad_x` the budget already uses, not each one's own. (2) A column's resolved width came straight from its widest cell's own basis; its `ceiling` (the tightest `max-w-*` across every cell in that column) was only ever consulted while handing out extra free space to growers, never applied to the basis itself — a `w-20` cell's 80px basis in one row next to a `max-w-10` cell's 40px ceiling in another row's same column resolved the whole column at 80px, which the `max-w-10` cell then silently re-clamped itself back down to 40px for, desyncing its own rendered box from the column every other cell used. Fixed by clamping each column's basis to its own ceiling once, in `table_column_plan` itself, so every consumer (`layout_table`, `table_natural_width`, `table_min_content_width`) agrees. (3) `mkui-console`'s column-width negotiation, truncation, and whole-line clamp all measured text with plain per-codepoint `UnicodeWidthStr::width`, which counts a base glyph plus a trailing emoji variation selector (`U+FE0F`) as separate codepoints (1 + 0 = 1 column) — but every terminal this project targets paints that pair as one double-width emoji glyph once the selector forces emoji presentation, so a cell like `"♥️abc"` truncated to `"♥️…"` measured as exactly 2 columns internally while actually painting 3. Fixed with a shared `display_width` that treats a base-plus-selector pair as one double-width cluster, used consistently by every width check and by `fit_to_width`'s own cluster-aware truncation.

  **Review round 6** found three more defects: round 5's own basis/ceiling clamp went too far in one case, `layout_table`'s row/section stacking skipped an explicit-height class entirely, and round 5's variation-selector fix still wasn't general enough. (1) Round 5's "clamp basis to ceiling" fix didn't account for `shrink-0` (#374) — a `w-20 shrink-0` cell's own "never shrinks" contract is a *stronger*, independent constraint than another row's unrelated `max-w-*` cell sharing its column, but the clamp let that other cell's tighter ceiling drag the whole column (and the shrink-0 cell with it) down below the shrink-0 cell's own required width, overlapping the next column. Fixed by widening the effective ceiling up to the column's own `shrink_0_floor` (the max natural width across every `shrink-0` cell in that column) before clamping basis against it, so a `shrink-0` cell's floor always wins over a conflicting ceiling. (2) `layout_table`'s hand-rolled row/section stacking computed `row_height`/`section_height` purely from content, never consulting `explicit_height_px` the way every other container's own `own_height` does — an `h-16` row with short content rendered at its content's own much smaller height instead of the full 64px the class asked for. Fixed by resolving both the same way `layout_container` already does: `explicit_height_px(style).unwrap_or(content)`. (3) `mkui-console`'s round-5 `display_width` only special-cased a base glyph plus a trailing variation selector; a ZWJ-joined sequence (`👩‍💻`) or a skin-tone-modified emoji (`👍🏽`) still measured one codepoint at a time, and truncation could split either mid-sequence. Fixed by switching to real extended grapheme clusters (`unicode-segmentation`, already resolved transitively) — `display_width`/`fit_to_width` now measure and truncate whole clusters, scoring each by whether it's an emoji-forming join (variation selector, ZWJ, skin-tone modifier, regional-indicator flag pair) rather than an ordinary base-plus-combining-accent cluster.

  **Review round 7** found that round 6's own shrink-0 fix was too narrow, round 6's grapheme-width fix still undercounted some ordinary (non-emoji) scripts, and a required parameter had been added to an existing public `mikui-console` function. (1) Round 6's "widen the ceiling up to `shrink_0_floor`" fix only protected a cell explicitly marked `shrink-0` — but *any* cell's own `min_content_width` is just as real a floor when its content is unbreakable (a single word with no space to wrap on has `min_content_width == natural_width`, the same "can't shrink past this" contract `shrink-0` makes explicit, just without the class) — so a plain 80px unbreakable word in one row still got dragged down to another row's unrelated `max-w-10` cell's 40px ceiling, overlapping the next column. Fixed by generalizing the floor from "the column's `shrink-0` cells only" to "every cell in the column, `shrink-0` or not" (`column_content_floor`), computed only for a column whose ceiling actually conflicts with its basis, to avoid paying for a full subtree walk on every column unconditionally. (2) Round 6's `grapheme_width` treated any non-emoji multi-codepoint cluster as a base glyph plus a *zero-width* combining accent, keeping only the base codepoint's own width — true for a bare accent, but not for Thai's `"กำ"` or Devanagari's `"का"`, where the second codepoint still carries its own nonzero display width under `unicode-width`'s own tables, same as plain per-codepoint summing already reports for them. Undercounting either as 1 column instead of 2 could drift separators and let a fitted row exceed the terminal width. Fixed by summing every codepoint's own width for that branch instead of keeping only the first. (3) An earlier round added a required fifth `term_width` argument to the public `mikui_console::components::walk_tree`, breaking every downstream caller that doesn't render a `Table` at all — Rust has no way to default a new required parameter for an existing call site. Fixed by restoring `walk_tree`'s original four-argument signature (degrading to an effectively unconstrained `usize::MAX` column width, so a `Table` in such a caller's tree still renders, just without the terminal-width guarantee) and moving the five-argument behavior to a new `walk_tree_with_width`, which this crate's own `high_level.rs` now calls directly.

  **Review round 8** found a `mikui-console` blank-cell regression and closed the column-sizing acceptance criterion (AC #3) for real, across every backend. (1) A `MenuList` inside a `Table` cell rendered blank — `cell_display_text`'s fallback only ever walked child nodes, but `MenuList` stores its item labels in `props`, the same class of gap round 3 already fixed for `Toggle`/`Slider`/`SegmentedSelect`. Generalized: the five `props`-driven custom types' text extraction is now one shared `custom_node_plain_text` helper (a new `menu_list_plain_text` joins items with `", "`), called from both `cell_display_text` (rendering) and the new `ConsoleMeasure::measure_custom` (measuring) below, so the two can't drift apart again the way this bug happened in the first place. (2) The acceptance criterion itself: WGPU already routed column widths through `mikui-layout`'s shared negotiation (`compute_layout`'s own `layout_table` arm); Console ran an independent from-scratch algorithm, and Web left widths entirely to the browser's native `table-layout: auto` algorithm. Closed on all three:
    - **`mikui-layout`** gains a new `pub fn table_column_widths` (plus a private `table_box_and_budget` helper factored out of `layout_table`'s own inline box/budget math, shared by both so they can't disagree) — the one entry point a backend with no nested-box layout pass of its own calls directly, given its own `&dyn LeafMeasure` and available width. `LeafMeasure` also gains a new default method, `measure_image` (real `width` unchanged for WGPU/Web; a backend painting a text stub instead of real pixels, like Console's `"[image WxH]"`, overrides it) — a default method, not a new required parameter on an existing one, is additive and can't repeat round 7's `walk_tree` breaking-change finding.
    - **`mikui-console`** gets a new `ConsoleMeasure` (`crates/console/src/measure.rs`) implementing `LeafMeasure` over `display_width`, with `COLUMN_PX = 8.0` fixing the pixels-per-terminal-column scale; `push_table_lines` now calls `table_column_widths` instead of its own widest-content/greedy-shrink algorithm. An earlier version of this fix additionally took the max of F1's result against the old content-width floor to paper over two real gaps (`Image`'s real-pixel-vs-text-stub mismatch, and a multiline cell's raw `\n` measuring 2 columns narrower than its sanitized, actually-printed form) — caught in review as reversing the whole fix (any shrinking table, or any `max-w-*` cell, silently fell back to the pre-round-8 algorithm). Fixed at the source instead: `measure_image` (above) for the image gap, and `sanitize_cell_text` applied before measuring, not just before printing, for the multiline gap — no floor needed. `push_table_lines`'s own section/row/cell walk also gains the same `hidden`/responsive-viewport visibility filter `table_column_widths` applies internally, so a `hidden`/`md:table-cell` cell can't desync this function's own column index from F1's.
    - **`mikui-web`** gains a new `mikui-layout` dependency, a heuristic `WebMeasure` (`crates/web/src/measure.rs`, no real glyph shaping — a conservative average-character-advance estimate that deliberately errs wide, the safe direction against reintroducing round 7's overlap bug in a browser), and the pure (`web_sys`-free, natively testable) `table_column_pixel_widths`, which runs `compute_layout` once to find the table's own settled rect width (picking up ancestor padding/`w-*`/`max-w-*` the same way WGPU's real layout pass does) before calling `table_column_widths` against it. `render.rs`'s `NodeKind::Table` arm now emits an explicit `<colgroup>` of these pixel widths ahead of every row, and `styles.css`'s `.table` gains `table-layout: fixed` — without it, a `<col>` width is only a *minimum* under the browser's default algorithm, and real content still drives the final layout regardless. `.table-cell`/`.table-head` gain `overflow: hidden; text-overflow: ellipsis` as the fixed-layout backstop for a cell whose real content (or `WebMeasure`'s own estimate, if conservative) is wider than its negotiated column. An adversarial follow-up pass on this same round's own diff found one more instance of the measure-vs-render drift class that motivated fix (1) above: `WebMeasure::measure_custom`'s default reported zero width unconditionally, while `render.rs` hard-wires real, non-zero-width DOM rendering for `"badge"`/`"toggle"`/`"slider"`/`"segmented_select"` — under the new `table-layout: fixed`, that zero became the column's actual rendered width, clipping any of the four down to nothing. Fixed with a per-type estimate mirroring each one's own real DOM shape; `"menu_list"` (which this backend has no renderer for at all, independent of `Table`) correctly keeps the zero default. No resize-triggered re-render existed on this path at the time (confirmed: `render_tree` is called once per mount; the separate, opt-in `webgpu` `<canvas>` path's own resize machinery never calls it) — these widths were a one-time snapshot of `window().inner_width()` at mount, recorded then as a known limitation rather than engineered around. **Review round 9 (below) closes this gap for real**, along with three further defects this one-time, DOM-only snapshot never actually exercised.

  **Review round 10** found two further `mikui-web`-only defects, both in round 9's own dynamic-resize fix, and both traced to one root cause: round 9 used a single `viewport_width` value for two jobs that actually need two different inputs. (1) **Observer leak.** `observe_table_resize`'s `ResizeObserver` callback re-subscribed unconditionally whenever `table_el.parent_element().is_some()` — true both at the one legitimate "upgrade from watching the table itself to watching its real parent" transition *and* at every later steady-state firing against an already-correct parent observer, so every firing of any existing observer installed one more (reproduced: after mount plus a handful of real container resizes, the number of live `ResizeObserver` instances grew to 3808, each independently re-applying the plan and re-leaking again on its own next firing). Fixed by splitting the one function into `install_attachment_observer` (watches the table itself pre-attachment, `disconnect()`s itself and hands off exactly once) and `install_steady_state_observer` (watches the table's real parent, installed exactly once, never re-subscribes). (2) **Viewport/available-width conflation, two ways.** Round 9's `viewport_width` fed *both* `table_column_pixel_widths`'s whole-tree `compute_layout` run *and* every `hidden`/`md:*` breakpoint resolution (`at_viewport`) from the table's real DOM parent's `client_width` — wrong for both jobs. Sizing: that real measurement already reflects every tree-internal ancestor's own padding/`w-*`/`max-w-*` class once (the real browser already applied them), but feeding it back in as the *whole tree's own root budget* made `compute_layout`'s walk from the root apply the same ancestor's class a second time (reproduced, matching the review's own repro exactly: two `flex-1` cells inside a `px-8`-padded (32px/side) 400px outer container settled on 136px columns — `336 - 64`, `px-8` applied twice — instead of the correct ~168px). Breakpoints: `md:` is a real CSS media query (`@media (min-width: 768px)`), always resolved against the *viewport*, never a local container — round 9 had this backwards, hiding a `hidden md:block` cell whenever its *container* (not the real window) was under 768px, even on a wide real page. Fixed with a real split at the `mikui-layout` level — a new `pub fn compute_layout_with_viewport(tree, root: Size, viewport_width, measure)` takes the root's own available width and the real viewport width as two separate parameters (`compute_layout` is now defined in terms of it, passing the same value for both, preserving every existing caller's behavior unchanged) — and at the `mikui-web` level: `apply_table_plan`'s `viewport_width` is restored to always being `window().inner_width()`, used for breakpoints; a new `mikui_root_available_width_px`, found via a `data-mikui-root` marker `render_tree` now stamps on its own wrapper element (reachable from any `Table`, however deeply nested, via `Element::closest`), measures the *whole tree's own* outer boundary instead of the table's own immediate DOM parent — the one thing the tree genuinely cannot see for itself, so `compute_layout_with_viewport`'s walk still resolves every tree-internal ancestor exactly once, just against a real number instead of a guess. Breakpoints and sizing now needing different inputs also means they need different *triggers*: `install_steady_state_observer` additionally installs one `window` `"resize"` listener per table (via `add_event_listener_with_callback`, not a `window().set_onresize` assignment a second mounted `Table` would silently clobber) for a real window resize that crosses a breakpoint without the table's own container changing size at all. New regression coverage per finding: `mikui-web`'s `the_resize_observer_handoff_installs_exactly_one_steady_state_observer` (a monkey-patched counting `ResizeObserver` constructor proving the count stays at exactly 2 — attachment plus one steady-state — through several real resizes; confirmed to reach 3808 without the fix), `table_column_pixel_widths_with_root_width_applies_an_ancestors_padding_exactly_once` (native, reproducing the reviewer's exact 336-vs-272 numbers), and `a_hidden_md_block_cells_visibility_follows_the_viewport_not_its_container` (mocks `window.innerWidth` directly via a saved/restored property descriptor, rather than depending on the headless browser's own real, CI-vs-local-divergent window size, and dispatches a real `resize` `Event` to prove the new `window`-level listener alone picks up a viewport-only change). `a_resize_recomputes_the_column_plan_against_the_real_container` (round 9's own browser test) is reduced to its sizing-only half — its previous breakpoint-via-container-resize assertion encoded this round's own finding as the *expected* behavior, backwards from the fix above.

  Three new cross-backend equality tests, one per backend, each checked independently against `compute_layout` as the shared reference (not against each other, and not against `table_column_widths` called the same way the code under test calls it — an earlier version of the Console one did exactly that and passed right through the content-floor regression above): `mikui-layout`'s own `table_column_widths_agrees_with_compute_layouts_own_cell_rects`, `mikui-console`'s `console_table_column_widths_agree_with_compute_layouts_own_cell_widths` (rendered through the real `walk_tree_with_width` → `push_table_lines` path, not a direct call), and `mikui-web`'s `table_column_pixel_widths_agrees_with_compute_layouts_own_cell_rects` (native) plus a `wasm-bindgen-test` browser test asserting the rendered `<colgroup>` matches that same pure function's output exactly.

  **Review round 9** found five further defects, two of them real `usize`/CSS overflows round 8's own fix could actually trigger, not just gaps in its coverage. (1) Console's width-*unaware* `walk_tree` (restored four-argument, round 7) degrades `term_width` to `usize::MAX` as its "no real terminal width known" sentinel — round 8's own fix then handed that sentinel straight through to `table_column_widths` as the table's available width, so two `flex-1` cells each grew to roughly half of an (effectively) infinite budget; converting that back to terminal columns and summing overflowed a `usize` and panicked (reproduced directly). (2) Console's width-*aware* `push_table_lines` passed the terminal's own ambient budget to `table_column_widths` as if it were already the table's own resolved box width, ignoring any `w-*`/`max-w-*` class on the `Table` node itself — a `w-20` table on an 80-column terminal negotiated its columns against the full 80 columns instead of its own 20. Both fixed by a new `mikui_layout::table_outer_width(tree, measure, viewport_width, table_id, offered: Option<f32>)`, resolving the table's own outer box width before any column is negotiated inside it: `None` (Console's no-known-width case) delegates to the existing `table_natural_width` (shrink-to-fit, honoring the table's own explicit/max width), which makes a grower's free space resolve to exactly zero — eliminating (1)'s overflow at its root rather than capping the sentinel; `Some(offered)` (every other case) clamps `explicit_width_px` to the offered budget before negotiating, closing (2). (3) `mikui-web`: the browser's own CSS2.2 fixed-table-layout algorithm (§17.5.2.1) redistributes any leftover width — `.table`'s own `width: 100%` minus the `<colgroup>`'s column-width sum — proportionally across every column, silently overriding the very widths round 8's fix had just set, whenever the table's box was wider than their sum (reproduced: 40px/80px columns in a 400px container kept redistributing to larger, proportional ones). Fixed by pinning the table's own inline `width` to the exact sum of its columns, leaving nothing left over to redistribute. (4) `mikui-web`: a `hidden`/responsive `TableSection`/`TableRow`/`TableCell` — round 8 recorded this as a known, not-yet-exercised limitation — was still emitted as an ordinary DOM element, one column short of `table_column_pixel_widths`'s own F1-filtered plan, shifting every later column's width one `<col>` to the left of the `<td>` it was meant for. Fixed by setting `display: none` on exactly the elements F1 itself excludes (never omitting one, which would desync the two different ways), via a new `apply_table_plan` that walks the tree's own section/row/cell structure positionally against the table's live, isomorphic DOM children. (5) `mikui-web`: round 8's widths were a one-time snapshot of `window().inner_width()` at mount, which this round's own first attempt at fixing (3)/(4) turned into a real regression rather than a cosmetic one — pinning the table's width to F1's column-sum (fix (3)) removes the accidental clamp `.table { width: 100% }` used to provide, so a `Table` mounted inside any DOM container narrower than the full browser window now visibly overflowed it (confirmed: two `flex-1` cells in a 300px container rendered the `<table>` at ~750px). Caught by this round's own required adversarial self-review pass, not by the original review. Fixed by reading the table's real parent element's `client_width` (falling back to `window().inner_width()` only before the table has a parent at all, i.e. the one pre-attachment mount-time call) as the available width for both column sizing and `hidden`/`md:*` breakpoint resolution, and by a new `observe_table_resize`, which installs a `ResizeObserver` on the table's real parent (not the table itself, which `apply_table_plan` now resizes directly, so observing it would self-trigger) — upgrading from a transient attachment-detecting observer on the table itself before a parent exists. This closes round 8's own "no resize-triggered re-render" limitation for real, reacting to the container's own available space changing (a sidebar opening, a breakpoint-driven layout shift) rather than only the browser window, which a plain `resize` listener (this round's own first cut) would have missed. New regression coverage per finding: `mikui-console`'s `walk_tree_renders_two_flex_1_cells_without_overflowing_given_no_term_width` and `an_explicit_w_20_table_negotiates_its_columns_against_20_columns_not_the_terminal` (both asserting the exact rendered row, not just a loose bound); `mikui-web`'s `rendered_cell_widths_match_f1_not_the_browsers_fixed_layout_redistribution`, `a_hidden_cell_is_excluded_from_both_f1s_plan_and_the_rendered_column_count`, and `a_resize_recomputes_the_column_plan_against_the_real_container` (an `async` browser test — the only way to observe a `ResizeObserver`'s own asynchronous correction land — proving both the container-width fix and the dynamic-resize mechanism against a real, non-window container resize and a real breakpoint crossing, not a synthetic event dispatch that proves nothing changed). Each new test was confirmed to actually fail without its corresponding fix.
- **`mikui-c`/`mikui-py` FFI constructors for `Image` nodes (#320, follow-up of #196 deferred per ADR 0015 step 8).** #196 shipped `NodeKind::Image`/`mikui_core::components::Image` Rust-only — a C or Python host could not construct an `Image` node directly. Adds `mikui_app_image_child_from_bytes`/`_from_texture` to `mikui-c` (mirroring `Image::from_encoded`/`from_texture`'s own split: the bytes variant sniffs the format and decodes once to recover width/height, the texture variant takes the host's own `width`/`height` for a GPU texture already in VRAM) and `App.image_child_from_bytes`/`image_child_from_texture` to `mikui-py`, plus matching `bindings/cpp/mikui.hpp` wrapper methods. `ImageFit` gains the `from_ffi`/`to_ffi` stable-integer-code pair `ButtonVariant`/`TextVariant` already have (`MIKUI_IMAGE_FIT_CONTAIN`/`_COVER` for C, `mikui.IMAGE_FIT_CONTAIN`/`_COVER` for Python, `mikui::ImageFit` for C++). Byte-identical cross-binding parity test coverage (Rust/C/Python), a live-interpreter smoke test exercising real Python `bytes` marshalling, and C++ wrapper smoke coverage. Purely the FFI constructor surface — no new decode formats, fit-mode, or rounded-clip changes.
- **`examples/shadcn-parity` gains `measure-input-text.mjs`, a dark-theme-safe re-measurement of item 532's Input text fixes, and closes the ~2px run-width delta item 532's own report had left open (#534).** Item 532 verified its box-model/half-leading fixes only in light theme (via an absolute luma text/background threshold that doesn't work against a near-black background) and never touched glyph-advance/run-width math. The new script instead separates ink from background by diffing each screenshot against its own sampled interior background — correct in either theme by construction — and confirms dark theme reproduces the identical, already-understood ~2px vertical residual item 532's commit documented, not a new regression. Re-measured against `main` today, the 142-vs-140px run-width delta item 532's original report flagged is **not reproducible** (both panes land on an identical 142px ink bounding box in both themes) — most likely an artifact of the box-model/baseline bugs item 532 itself fixed, though the pre-fix pane is no longer available to confirm that mechanism directly. Chasing it did turn up one real, independently-confirmed gap: `crates/text/tests/sfnt_lato_kerning.rs` pins that `SfntFace::kerning` never parses `GPOS` (only the legacy `kern` table, which the shipped Lato fixture doesn't have), so this crate never kerns Lato text at all — but a real browser's own `GPOS`-driven kerning only closes "disabled@example.com" up by 0.22px, two orders of magnitude too small to be item 532's reported delta, and small enough to round away once text lands on whole device pixels. Named here as a real font-shaping gap, not a fix for this issue — a full OpenType `GPOS` parser is out of scope.
- **`mikui-wgpu`'s `EmbeddedRenderer::render_into` now wires up `Primitive::Image` (#321).** Closes the one host-embedded gap #196's own CHANGELOG entry called out as an explicit out-of-scope follow-up: `EmbeddedRenderer` previously silently skipped every `Image` primitive, the same no-op `Primitive::Backdrop` still gets there today. `EmbeddedRenderer` gains its own `ImageTextures` instance (decode/upload/cache for the decoded-bytes path, plus the host-texture registry) and `register_texture`/`unregister_texture` passthrough methods mirroring `Renderer`'s, and `render_into` drives the same per-primitive resolve-or-skip draw `Renderer::render`'s own `RenderCommand::Image` arm already does. `image.wgsl` gains `fs_image_encode_srgb`/`fs_image_clip_masked_encode_srgb` fragment entry points — the same dual-entry-point shape `fs_ui_triangles`/`fs_ui_triangles_encode_srgb` already use — so a host whose target has no automatic sRGB encode on write (`EmbeddedColorSpace::EncodedUnorm`) gets a manual linear-to-sRGB OETF applied before the direct, no-present-pass write; `EmbeddedColorSpace::Linear` keeps sampling through the existing pass-through entry points. `render::image`'s module (previously `#[cfg(not(target_arch = "wasm32"))]`, native-`Renderer`-only) is now cross-platform like `render::shadow` was promoted to in #481 round 8, since `EmbeddedRenderer` itself compiles for wasm32 (the `mikui-web` `webgpu-canvas` host) too.
- **shadcn/ui foundational components: Checkbox, Radio Group, Select,
  Textarea, Label, Separator, Tabs (#581).** All seven promoted into
  cross-platform `mikui_core::components` builders and wired into all
  three backends (`mikui-web`, `mikui-wgpu`, `mikui-console`) from day
  one. Checkbox, Radio Group, Select and Tabs are headless-first
  (`mikui_core::headless::{Checkbox, RadioGroup, Select, Tabs}` —
  logic-only state machines implementing `HeadlessComponent` plus
  `Focusable`/`KeyboardInteractable`); Textarea reuses the existing
  `mikui_core::headless::text_edit` caret/selection machinery
  (`TextareaEditState`) rather than a new headless type of its own;
  `Label` reuses the existing `TextVariant::Label` primitive rather than
  a new node schema, and `Separator` is a thin horizontal/vertical rule
  — neither has a headless layer at all. `Tabs`
  lowers to a `View` wrapper (a `Custom` "tabs" bar, then one panel
  `View` per tab, toggled by the bare `hidden` utility class) rather
  than owning real children directly — `mikui-layout` always treats a
  `Custom` node as a measured leaf. `Select` models open/highlighted/
  selected state exactly like native `<select>`/the W3C APG Listbox
  combo-box (opening seeds the highlight from the current selection,
  arrow keys browse only the highlight, confirm commits and closes);
  `mikui-web` renders it as a real native `<select>`/`<option>` pair,
  `mikui-wgpu` as an in-flow expansion (not a floating popover — the
  deliberate, self-contained choice ahead of #271/#619's still-unmerged
  shared overlay/dismissal contract, PR #651), and `mikui-console` as a
  single cycling row with no disclosure list at all. `RadioGroup`/
  `SegmentedSelect`/`Tabs`/`Select` are click-only on `mikui-wgpu` (no
  keyboard arrow dispatch on that backend yet, pre-existing parity, not
  a #581 regression).
- **Backend-neutral accessibility tree (#68).** `mikui_runtime::semantics`
  adds `AccessRole`/`AccessAction` and `access_semantics(&Node)`, deriving
  role/accessible-name/description/disabled/focusable/action metadata
  from a node's `kind` alone — built-in nodes get it for free, and a
  `Custom` node can provide its own via a reserved `"a11y"` key on its
  JSON props. A button is only `focusable`/given a `Press` action when it
  actually has an `on_press` handler, matching `mikui-wgpu`'s and
  `mikui-web`'s canvas backend's own focus rule. The new `mikui-a11y`
  crate pairs that with `mikui-layout::LayoutResult` into an `AccessTree`:
  computed bounds, hidden/overlay nodes omitted (reusing `mikui-layout`'s
  own rule), and a derived focus-traversal order over focusable nodes.
  Also ships `aria_attributes(&AccessNode)` and
  `aria_attributes_for_semantics(&AccessSemantics)`, mapping a node to the
  ARIA `role`/`aria-label`/`aria-disabled`/`tabindex` values a DOM adapter
  would set — and `mikui-web` actually sets them on every element it
  renders (`crates/web/src/render.rs`), not just a data-only mapping, with
  one deliberate exception: a `TextField`'s placeholder-derived name is
  never set as a real `aria-label` attribute, since HTML-AAM's own
  accessible-name computation for a text input already falls back to the
  native `placeholder` attribute, live, below any real `<label>` —
  letting the browser do that instead of this crate avoids depending on
  when or where this tree ends up mounted relative to the host's own
  markup. For a `NodeKind::Custom` node that opts into this derivation
  (an explicit `"a11y"` props hint), `apply_aria_attributes` fully
  reconciles `role`/`aria-label`/`aria-labelledby`/`aria-disabled`/
  `tabindex` — clearing one a `CustomWebRenderable` already set that the
  hint now contradicts (e.g. a stale `aria-disabled="true"` when the
  hint says `disabled: false`, or a stale `aria-label` once the role
  resolves to `generic`, which ARIA 1.2 prohibits naming), not just
  adding what the hint supplies. An unhinted `Custom` node never calls
  this reconciliation at all and stays fully untouched either way. See
  ADR 0016 for the shape, the dependency direction, and the wgpu/native
  `AccessKit` (#605, blocked on #56) + console adapters this issue
  defers as follow-ups.

- **macOS window vibrancy via hand-written AppKit FFI, no external crates (#558).** `mikui-native` (#555) gains `install_vibrancy`, `VibrancyMaterial`, and `VibrancyState` — a real `NSVisualEffectView` installed as a new sibling of a caller-supplied `NSView`, in that view's own `superview`, ordered directly behind it, so real rendering keeps landing on top of the blur. Informed by reading the `window-vibrancy` crate's own macOS source for the general shape of the recipe (not depended on), same approach as #555/#557 otherwise: raw `objc_msgSend`, `NSVisualEffectView.Material`/`.State` raw values confirmed against that source. A non-macOS stub makes it a documented no-op. `mikui-wgpu::Mikui` gains an opt-in `with_vibrancy(bool)` builder (threaded to `WgpuApp::set_vibrancy`, `false` by default, same "host decides" shape as `with_embedded_titlebar`); unlike that flag, vibrancy has no `WindowAttributesExtMacOS` equivalent, so `resumed` (private — the window-creation path) calls into `mikui_native::install_vibrancy` directly, right after the window exists, via a new `app::apply_vibrancy` — the crate's second `#[allow(unsafe_code)]` FFI seam (see `lib.rs`'s crate-root `deny` rationale). `VibrancyMaterial`'s own default, `UnderWindowBackground`, matches the issue's own description ("a translucent, frosted-glass background that samples and blurs whatever is behind the window"). Forward-looking note left in code comments, not implemented: the newer Liquid Glass material (macOS 26+, `NSGlassEffectView`, with prior art in the Rio terminal's winit fork) is separately-tracked, deferred work (the `SurfaceMaterial`/`PlatformHint` slot reserved in `mikui-style`, #548) — this issue is `NSVisualEffectView` (macOS 10.10+) only.
  **Review found three P1s, all fixed in the same PR**: (1) the first version of `install_vibrancy` replaced `window.contentView` outright (the `window-vibrancy` crate's own exact recipe), which is unsafe specifically for a winit-owned window — `winit` 0.30.13's own `WindowDelegate::view()` (`platform_impl::macos::window_delegate.rs:806`) casts `window.contentView()` back to its concrete `WinitView` type unchecked (`SAFETY: The view inside WinitWindow is always WinitView`), backing focus-loss handling (`windowDidResignKey:`), IME, and the `raw_window_handle` pointer itself — replacing `contentView` would have every one of those cast an `NSVisualEffectView*` as a `WinitView*`. Confirmed as a real, reproducible crash (not just theoretical): calling `windowDidResignKey:` directly against the old recipe aborts the process (`SIGABRT`, a non-unwinding panic inside `WindowDelegate::window_did_resign_key`). Fixed by never touching `contentView` at all — the sibling-insertion design above. (2) `with_vibrancy(true)` installed the blur layer, but the renderer still configured an opaque surface (`wgpu::CompositeAlphaMode::Opaque`) and forced every clear color's alpha to `1.0`, so no rendered frame could ever show the blur through. `Renderer::new` gained a `transparent: bool` parameter (**breaking, pre-1.0** — every caller must now pass one; `false` reproduces the old behavior exactly) that picks `CompositeAlphaMode::PostMultiplied` when a transparent surface is requested and the adapter advertises it, and `set_clear_color` stops forcing alpha to `1.0` once the renderer is transparent. `WgpuApp` wires `with_vibrancy`/macOS through both: `window_attributes()` requests `with_transparent(true)` and `resumed`'s `Renderer::new` call (plus every later `apply_theme` clear-color refresh, via a shared `clear_color_for_theme` helper so a theme change doesn't silently undo it) clears to fully transparent. (3) `install_vibrancy`'s one `NSRect`-returning AppKit call (`-frame`) used plain `objc_msgSend`, which is only correct for a 4-`f64` struct return on arm64 (a Homogeneous Floating-point Aggregate under AAPCS64) — on x86_64 that ABI instead needs the indirect-return `objc_msgSend_stret` entry point. Fixed with architecture-conditional dispatch (compiled and clippy-clean against `x86_64-apple-darwin` via `rustup target add`, since no x86_64 Mac CI runner exists to catch this any other way).
  Verified against real AppKit via two `harness = false` integration tests (libtest doesn't run on the real main thread AppKit requires), both rewritten for the sibling-insertion design and both confirmed (by temporarily reverting to the old `setContentView:` recipe) to actually catch the regression they're meant to catch: `mikui-native/tests/macos_vibrancy.rs` drives `install_vibrancy` directly against a bare `NSWindow` built via hand-written FFI (no winit dependency) and additionally exercises ordinary window operations (key status, resize) afterward; `mikui-wgpu/tests/macos_vibrancy.rs` drives a real winit event loop through the production `with_vibrancy`/`resumed` path and additionally calls `windowDidResignKey:` directly on the window's real `NSWindowDelegate` — the exact unchecked-cast call path above — and resizes via winit's own API, both confirming `contentView`'s identity (and the `raw_window_handle` pointer) survive untouched. **Correction (review round 4):** both tests *do* emit AppKit's `NSWindow warning: adding an unknown subview: <NSVisualEffectView ...>` diagnostic — the earlier "no warning observed" claim only checked captured stdout/stderr, not the macOS unified log (`log show`), where AppKit's own `NSLog`-backed warnings actually land; re-running both tests and querying `log show --predicate 'eventMessage CONTAINS "ubview"'` immediately afterward shows the warning firing from inside `install_vibrancy`'s own `addSubview:positioned:relativeTo:` call, every time. This is a known, inherent, harmless side effect of inserting a sibling into the window's root frame view (`NSThemeFrame`) instead of replacing `contentView` — AppKit's own internal subview bookkeeping for that private frame-view class doesn't expect a caller-added sibling there, but nothing about the window's actual behavior is affected (both tests' own assertions — ordinary window operations, resize, `contentView` identity — all still pass). The only way to silence it would be reverting to `setContentView:` replacement, which is precisely the round-1 memory-corruption risk (above) this design exists to avoid, so it is accepted rather than "fixed."
  **Review round 3 found one more P1**, in the same alpha-mode area: the transparent clear kept the theme's own (opaque-authored) RGB with only its alpha zeroed — `(theme_rgb, 0.0)`, not real `(0,0,0,0)` — and every lane drawing into the shared UI intermediate uses `wgpu::BlendState::ALPHA_BLENDING`, whose formula (`out.rgb = src.rgb*src.a + dst.rgb*(1-src.a)`) leaks a fraction of that leftover theme RGB into every later translucent draw: 50%-opacity black over a light theme's clear blended to mid-gray instead of black at 50% coverage. `set_clear_color` now premultiplies the clear's RGB by its own alpha via a new pure, unit-tested `premultiply_clear` helper, forcing it to genuine `(0,0,0,0)` whenever alpha is `0.0` — and, by induction, `ALPHA_BLENDING`'s own formula keeps that destination premultiplied-consistent through any number of further draws, so `present.wgsl` needed **no change**: it already passes the (now correctly premultiplied) intermediate straight through, which is exactly what `PostMultiplied` expects. That also retracts this PR's earlier, wrong justification for picking `PostMultiplied` over `PreMultiplied` ("the present pass writes straight alpha") — reading wgpu-hal 30.0.1's actual Metal backend (`src/metal/adapter.rs:468-470`, `src/metal/surface.rs:270-271`) shows Metal only ever *advertises* `[Opaque, PostMultiplied]` (`PreMultiplied` isn't an option on this platform at all) and `PostMultiplied` is nothing more than `CAMetalLayer.setOpaque(false)` — Core Animation's own non-opaque-layer contract is premultiplied alpha, which is what the now-correctly-zeroed intermediate already is. Every other lane writing the shared intermediate (`image.rs`, `shadow.rs`, `slug_gpu.rs`, `sfnt_slug_gpu.rs`, `vector2d-wgpu`) was grepped to confirm each uses the same `ALPHA_BLENDING` the induction argument depends on; at the time, `backdrop.rs`'s two `blend: None` passes were believed to always write alpha `1.0` (self-consistent regardless) — **round 4 (below) found that belief wrong for one of the two.** New GPU test `translucent_draw_over_transparent_clear_is_not_contaminated_by_clear_rgb` (`linear_blend_gpu.rs`, #135's existing real-UI-pipeline Lavapipe harness, extended rather than a new one since it already draws through the production blend pipeline and reads back raw bytes) exercises exactly the reviewer's scenario and additionally asserts the premultiplied invariant (`channel byte <= alpha byte`) on the result; `premultiply_clear`'s own 3 unit tests are mutation-tested (confirmed to fail against a reverted no-op version).
  New `pick_alpha_mode` and `premultiply_clear` (both unit-tested, no GPU needed) and a `gpu-tests`-gated `OffscreenRenderer` clear+readback test cover the clear-alpha chain; proving the AppKit compositor itself visually shows the blur through stays a visual-QA concern no pixel test can reach.
  **Review round 4 demanded a stop to incremental patching and a full systemic audit**, after finding two more deviations the same way rounds 2 and 3 did — the review's own framing: "making the surface transparent changes the colour contract for EVERY stage, and you are patching stages one at a time." **The one contract, written down**: the shared UI intermediate holds **premultiplied, linear-space RGBA**; a transparent clear is exactly `(0,0,0,0)`; every pipeline using `wgpu::BlendState::ALPHA_BLENDING` must emit *straight* (non-premultiplied) alpha from its fragment shader (the GPU blend equation itself premultiplies-on-the-fly against the already-premultiplied destination, preserving the invariant by induction); every pipeline using `blend: None` (a "replace" draw straight into the shared intermediate) must itself emit the already-correct premultiplied result, including at partial coverage; the present pass must either pass the premultiplied intermediate straight through (when the real surface's own convention is premultiplied, as Metal's `PostMultiplied`/`CAMetalLayer.setOpaque(false)` is) or explicitly convert — and gamma-encoding (the sRGB OETF) must operate on the *straight*, unpremultiplied color, never the premultiplied one directly, since multiplying by alpha and applying a gamma curve don't commute; every formula must reduce to exactly the pre-#558 opaque behavior once alpha is `1.0` everywhere.
  **Full audit against that contract** (every `.wgsl` file in the crate, confirmed via a dedicated read of each one's current fragment-shader body and its Rust pipeline's blend state/target, not assumed from memory):
  | Shader/pipeline | Target | Blend | Verdict before round 4 | Verdict after |
  |---|---|---|---|---|
  | `ui_triangles.wgsl` (`fs_ui_triangles*`) | shared intermediate | `ALPHA_BLENDING` | PASS | PASS (unchanged — already internally un-premultiplies its own fill+stroke compose before returning) |
  | `image.wgsl` (`fs_image*`) | shared intermediate | `ALPHA_BLENDING` | PASS | PASS (unchanged — straight `color.rgb`, alpha-only coverage) |
  | `shadow.wgsl` (`fs_shadow*`) | shared intermediate | `ALPHA_BLENDING` | PASS | PASS (unchanged — straight `color.rgb`, alpha-only coverage) |
  | `slug.wgsl` (`fs_slug*`) | shared intermediate | `ALPHA_BLENDING` | PASS | PASS (unchanged — straight `g.color.rgb`, alpha-only coverage) |
  | `backdrop.wgsl` `fs_blur_h` | own scratch texture | `blend: None` | PASS | PASS (unchanged — a linear weighted average of premultiplied samples stays premultiplied) |
  | `backdrop.wgsl` `fs_composite` | shared intermediate (direct or via MSAA resolve) | `blend: None` | **FAIL** — hardcoded `return vec4(rgb, 1.0)`, forcing a translucent-tint `Backdrop` fully opaque even over a transparent clear | **FIXED** — proper premultiplied-over formula (`out_rgb = tint.rgb*tint.a + blurred.rgb*(1-tint.a)`, `out_a = tint.a + blurred.a*(1-tint.a)`), algebraically identical to the old formula whenever `blurred.a == 1.0` |
  | `present.wgsl` `fs_present` (`encode_srgb == 1` branch) | real surface | `blend: None` | **FAIL** — applied the sRGB OETF directly to the still-premultiplied `c.rgb`, which only matches `encode(straight_rgb)*alpha` when `alpha == 1.0` | **FIXED** — un-premultiplies (`c.rgb / c.a`, guarded for `c.a == 0`), encodes the recovered straight color, re-premultiplies by the real alpha |
  | `present.wgsl` `fs_present` (sRGB attachment) | real surface | `blend: None` | Hardware applies the OETF to its input | Transparent output decodes the desired premultiplied sRGB bytes before the attachment re-encodes them. |
  | Surface format selection (`Renderer::new`) | n/a | n/a | **FAIL** — always preferred an sRGB-view format regardless of `transparent`, denying `fs_present` the control it needs | **FIXED** — new `pick_surface_format(formats, transparent)`, unit-tested |
  | `Renderer::set_clear_color`/`premultiply_clear` | n/a | n/a | PASS (round 3's own fix) | PASS (unchanged) |
  | `pick_alpha_mode` | n/a | n/a | PASS, `PostMultiplied` | PASS (unchanged — still the one real option on Metal) |
  | `capture.rs`'s own clear (`capture_scene_rgba_with_slug_weights`) | `EmbeddedRenderer`'s offscreen target | `ALPHA_BLENDING` (via `EmbeddedRenderer`) | latent **FAIL** — the exact same round-3 contamination risk, dormant because no real caller ever passes `clear_color` with `a < 1.0` | **FIXED** — the same premultiply-by-own-alpha treatment |
  | `capture.rs`'s `encode_srgb_in_place` | n/a (CPU-side PNG bytes) | n/a | latent gap, left undone in round 4 (wrongly reasoned to be unreachable — see round 5) | **FIXED in round 5** — un-premultiplies before encoding, left straight (not re-premultiplied, unlike `fs_present`) |
  | `embedded.rs` (`EmbeddedRenderer`) | host-owned target | `ALPHA_BLENDING` | N/A | N/A — never reads a premultiplied upstream buffer (no present pass of its own; emits straight alpha per-primitive exactly like the windowed UI pipeline, so the GPU blend equation's own on-the-fly premultiply is correct by the same induction regardless of what the host's own destination already holds) |
  | `offscreen.rs` (`OffscreenRenderer`) | n/a | n/a | N/A | N/A — a raw clear+readback harness with no alpha-mode/encode concept of its own (confirmed: zero hits grepping for `CompositeAlphaMode`/`alpha_mode`/`premultipl` outside test-comment citations) |
  | `mikui-web` (`crates/web/src/`) | n/a | n/a | N/A | N/A — no `wgpu` dependency at all, no `CompositeAlphaMode`/transparency/canvas-alpha concept anywhere in the crate (confirmed by grep); vibrancy is architecturally a native-window-only concept |
  New GPU tests prove the two real fixes on real hardware: `present_premultiply_gpu.rs` (new module) feeds known premultiplied pixels directly into a source texture and runs them through the *real* `build_present_pipeline`, covering white-at-50%-coverage, a non-white color at 25% coverage, full coverage (bit-identical to the opaque path), and the `alpha == 0` divide-by-zero guard; `backdrop.rs`'s existing GPU test module gains `transparent_tint_shows_the_live_backdrop_through_at_the_right_coverage`, compositing a 50%-black-tint `Backdrop` over a genuine `(0,0,0,0)` clear and asserting ~50% coverage, not the old bug's forced-opaque result. `pick_surface_format` gets its own 4 unit tests, mirroring `pick_alpha_mode`'s shape. The full existing test suite (unit + the `gpu-tests`-gated acceptance suite, compile-checked locally and run for real in CI's `gpu-offscreen` job) stays green, confirming the opaque path is unaffected — every new formula above was derived specifically to reduce to the pre-#558 behavior exactly whenever alpha is `1.0` everywhere.
  **Review round 5 found round 4's own `encode_srgb_in_place` deferral was wrong.** Round 4 reasoned "no caller in this repo ever passes `clear_color` with `a < 1.0`, so leaving it un-premultiplied is a latent, untriggered gap" — but `capture_scene_rgba_with_slug_weights` is a `pub`, crate-root-re-exported function; "no caller in this repo" isn't "unreachable," and round 4's own `capture.rs` clear-path fix (premultiplying the clear) made the bug *worse* for the simplest possible case rather than neutral: for an empty scene cleared to 50%-transparent white, the old (pre-round-4) code produced the *correct* `(255,255,255,128)` by accident (nothing premultiplied, nothing to unpremultiply), while round 4's premultiply-only fix produced a buffer `encode_srgb_in_place` then darkened to `(188,188,188,128)` — a real regression introduced by a half-applied fix, not a pre-existing or merely theoretical one. Fixed: `encode_srgb_in_place` now un-premultiplies (guarded against `a == 0`) before applying the OETF, exactly as round 4's own doc comment had predicted the correct shape would be, and leaves the result straight (PNG's own convention), not re-premultiplied like `fs_present`. 6 unit tests (2 renamed/kept for the `a == 1.0` fixed-point case, 3 new covering un-premultiply at 50%/25% coverage and the zero-alpha guard) plus a new end-to-end GPU regression test, `capture_scene_rgba_with_slug_weights_does_not_darken_a_translucent_clear`, exercising the reviewer's exact empty-scene/50%-white scenario through the real pipeline. Confirmed, by enumerating every `read_rgba()`/`write_png`/capture call site in the crate and both `examples/wgpu-screenshot` binaries, that `encode_srgb_in_place` is the sole CPU-side export-encode path — every other `read_rgba()` caller is an internal GPU-test assertion reading raw linear bytes directly, never exported — so this one fix closes the readback/export side of the contract completely; the web path stays N/A (no `wgpu` dependency, confirmed again by grep).
  **Review round 6 found the theme/walker layer still assumed an opaque backdrop.** Every prior round fixed another render-pipeline stage that assumed opacity; this one is the component layer, not a shader: `disabled_dim`/`composite_over` (`components/button.rs`) and the ambient `bg-*`/`Card` backdrop cascade (`walker.rs`'s `view_ambient_background`/`card_ambient_background`) resolve colors by compositing against `theme.tokens.surface`/`WalkOptions::root_backdrop`. Reproduced exactly as reported: a disabled Outline button's fill alpha jumped from `~0.0045` (enabled — near-invisible by design) to `1.0` (disabled), painting a solid patch over the live blur.
  **Root cause #1**: `composite_over`/`blend_channel` hardcoded the Porter-Duff "over" formula assuming the background is opaque (no `bg_a` term at all) and forced the output alpha to `1.0` unconditionally — correct for every pre-#558 caller (every background really was opaque), wrong the instant a vibrancy window's genuinely transparent backdrop reached it. Generalized to the real formula (`out_a = fg_a + bg_a*(1-fg_a)`, each channel divided back out of its own premultiplied form) — algebraically proven to reduce exactly to the old formula whenever `bg.a == 1.0`, so every opaque-window caller is bit-identical. `disabled_dim` routes through this unchanged, so CSS `opacity: 0.5` composited against a genuinely transparent backdrop now correctly lands at `0.5`, not `1.0`, with no redesign of `disabled_dim`'s own two-step bake.
  **Root cause #2**: `root_backdrop_for_window_state` (`app.rs`) forced its result's alpha to `1.0` regardless of what was passed in, and its call site passed `self.theme.tokens.surface` directly instead of `self.clear_color_for_theme()` (which already correctly zeroes alpha when vibrancy is armed). This was correct before #558 — every window really did clear to an opaque `surface` then — but was never updated when #558 made a transparent clear reachable, leaving `WalkOptions::root_backdrop` (and so every `composite_over`/`disabled_dim` call downstream via the ambient cascade) believing the window was still opaque. Fixed by trusting the caller's own already-correct clear color instead of re-forcing it.
  **Full audit** of every `tokens.surface`/backdrop/`composite_over`/`disabled_dim` use in `theme.rs`, `walker.rs`, `bridge.rs`, `components/button.rs`:

  | Site | Classification | Before | After |
  |---|---|---|---|
  | `components::button::composite_over`/`blend_channel` | Root cause #1 | **FAIL** — `bg_a` ignored, output forced to `a: 1.0` | **FIXED** — real Porter-Duff "over," bit-identical at `bg.a == 1.0` |
  | `components::button::disabled_dim` | Downstream of #1 | **FAIL** (via `composite_over`) | **round 6 claimed "fixed for free, no change needed" — round 7 found that wrong: its own final step still replaced `visible.a` with the flat factor instead of scaling it; see round 7 below** |
  | `app::root_backdrop_for_window_state` | Root cause #2 | **FAIL** — forced `a: 1.0`, call site passed the raw (always-opaque) theme token | **FIXED** — pass-through; call site now passes `clear_color_for_theme()` |
  | `walker::seed_ambient_background` | PASS (unaffected) | Forces `a: 1.0` only in its own `None` fallback (no window/unknown — never reachable in vibrancy mode, which always has a real window) | PASS (unchanged — correctly left opaque for the genuinely-unknown case) |
  | `walker::view_ambient_background` (`bg-*` cascade) | Downstream of #1 | **FAIL** (via `composite_over`) | **FIXED for free** |
  | `walker::card_ambient_background` (`Card` cascade) | Downstream of #1 | **FAIL** (via `composite_over`) | **FIXED for free** |
  | `walker::resolve_button_colors` (disabled fill/stroke/label) | Downstream of #1/#2 | **FAIL** | **FIXED for free** |
  | Hover/active state colors (`walker.rs`) | False positive | N/A — returns pre-authored `active_fill`/`active_label` tokens directly, never composites against a backdrop | N/A (unchanged) |
  | `theme::button_style_for_blend_space`'s Outline branch / `types::linear_alpha_for_srgb_blend` | False positive | N/A — solves for a nominal authored alpha using `bg`'s RGB as a reference color only; never reads `bg.a`; the real compositing against the live backdrop happens downstream through `composite_over`, which is now fixed | N/A (unchanged) |
  | `bridge::WgpuRenderCtx::current_background`'s doc comment | Doc-only | Stale claim: "Always fully opaque (alpha `1.0`)" | **FIXED** — corrected to describe the real cascade, including the transparent case |
  | `bridge.rs`'s three `#[cfg(test)]` `WgpuRenderCtx` builders | Test fixture | Hardcode `a: 1.0` deliberately (opaque-case fixtures) | PASS (unchanged — not exercising vibrancy) |

  Issue #533 also covers disabled-control compositing.
  New regression tests: `app.rs`'s `root_backdrop_for_window_state_preserves_a_genuinely_transparent_clear_color`; `walker.rs`'s `disabled_dim_preserves_group_opacity_alpha_over_a_transparent_root_backdrop` (the exact reviewer-reported scenario; **correction, round 7 below**: its original assertion — that the disabled fill lands on exactly the CSS `0.5` factor — was itself wrong); `button.rs`'s existing `disabled_dim_matches_group_opacity_from_first_principles` updated to use the real (non-`1.0`) `disabled_backdrop` alpha already present in the dark theme's `card_fill` token (`0.92`, authored at `theme.rs:1370`), rather than asserting the old alpha-discarding behavior.
  **Review round 7 found round 6's own fix (and its regression test) half-right.** `composite_over` was correctly generalized to carry real alpha, but `disabled_dim`'s own final group-opacity step still *replaced* the composited `visible` color's alpha with the flat `DISABLED_CSS_ALPHA_FACTOR` (`0.5`) instead of *scaling* `visible.a` by it — and round 6's own regression test asserted exactly that replaced value, enshrining the bug it was meant to catch. The two formulas are indistinguishable whenever `visible.a == 1.0` (true of every pre-#558 case: `1.0 * 0.5 == 0.5`, the same as replacing it with `0.5`), which is exactly why round 6's test passed despite being wrong. Reproduced exactly as reported: on a transparent (vibrancy) backdrop, a disabled dark-theme Outline button's fill alpha rose from `~0.0035` (enabled) to `0.5` (disabled) — *more* opaque, not half as visible, still painting a conspicuous panel over the live blur, just a different-looking one than round 6's own bug. CSS `opacity: 0.5` multiplies the whole already-rendered buffer's own alpha by the factor; it never replaces it with the factor. Fixed: `disabled_dim` now computes `dimmed_alpha = visible.a * DISABLED_CSS_ALPHA_FACTOR` before the final composite over `backdrop` — bit-identical whenever `visible.a == 1.0` (every real production caller going through the walker's own ambient-backdrop cascade whenever the window is opaque, since compositing anything over a fully opaque backdrop always yields alpha `1.0` by induction back to the opaque window root), so the opaque path stays unaffected. Corrected both tests that enshrined the old formula (`disabled_dim_matches_group_opacity_from_first_principles`'s own hand-rolled ground truth used a flat `k` instead of `visible_a * k`; the round-6 regression test's assertion is rewritten to expect `style.idle_fill.a * DISABLED_CSS_ALPHA_FACTOR`, not `DISABLED_CSS_ALPHA_FACTOR` itself) and added a new focused unit test, `disabled_dim_scales_visible_alpha_by_the_css_factor_instead_of_replacing_it`, isolating the "scale vs. replace" distinction directly on `disabled_dim` with values chosen so the two formulas land on unmistakably different numbers.
  **Review round 8 found a second, structurally different bug in the same area: per-primitive alpha for disabled/opacity double-counts where a control's own primitives overlap.** `resolve_button_colors`/`disabled_dim` (fixed by rounds 6/7 above) computes the *correct* dimmed color for each primitive in isolation, but `render_button` then paints the fill, then the label on top, as two independent GPU draws — the label's own alpha blend runs against whatever the fill's draw already left in the framebuffer, not against "nothing" the way CSS's own `opacity: k` model requires (render the whole subtree once, scale that *one* result's alpha by `k`, composite once). Two independently-dimmed overlapping layers compound instead of applying the group's opacity once: reproduced exactly as reported, a disabled button's fill and label each emitting alpha `0.5` compose to `0.75` coverage where they overlap, not the intended `0.5`. This is a second, independent mechanism from rounds 6/7's own backdrop-related bug — it manifests only when the real window backdrop is genuinely translucent (round 7's own fix forces every `disabled_dim` output to alpha exactly `1.0` whenever the backdrop is opaque, by induction back to the opaque root, so independent per-primitive blending there *replaces* rather than *compounds*, and the opaque path stayed correct through every earlier round) — but it is not the *same* bug as round 7's, and fixing round 7's alone could never have caught it.
  **The fix**: a disabled control's own chrome now renders into a transparent-cleared offscreen layer at its real, undimmed *enabled*-looking colors (`Scene::push_layer`/`pop_layer`, a new `RenderLane::Layer`/`RenderCommand::Layer` paired with the existing `Clip`/`Backdrop` lanes), where its own primitives compose correctly against each other via the GPU's ordinary blending (they all target the same initially-empty layer, never the real framebuffer). At `pop_layer`, the whole layer is composited back over a GPU-sampled snapshot of the real backdrop exactly once, scaled by the control's own group-opacity factor first — new `render::disabled_layer::DisabledLayerCompositor`/`disabled_layer.wgsl`. Gated on `ctx.supports_disabled_layers && backdrop.a < 1.0` (a new `WalkOptions`/`WgpuRenderCtx` field, `true` only for the real native windowed `Renderer`, which alone owns the offscreen-texture machinery this needs): the already-tested opaque-window path — the overwhelming majority of real usage — keeps using the existing, unmodified per-primitive `disabled_dim` bake unchanged, paying the new GPU render-to-texture cost only where it's actually needed. `resolve_button_colors` additionally returns the undimmed `base_fill`/`base_stroke`/`base_label` triple `render_button` paints inside the layer.
  The disabled-layer compositor uses both source and destination alpha for translucent windows. Rounded-clip coverage is applied while painting the layer children.
  **Decision, also recorded in PR #657's own description: `TextField`'s disabled styling gets the identical treatment, in this PR, not deferred.** Auditing every disabled-dimming call site for the same overlap-compounding shape (per the review's own "design hint," generalized beyond `Button`) found `resolve_text_field_style`'s disabled branch has the same bug — fill/stroke/value-text/caret each independently `multiply_alpha`'d — but it is a *different*, strictly pre-existing bug: `multiply_alpha` has never once composited against a real backdrop (unlike `Button`'s `disabled_dim`), so `TextField`'s own overlap-compounding isn't backdrop-dependent — it's present on every opaque window too, predating #558/vibrancy entirely (#245/#270/#506/#589). Fixed with the same `Scene::push_layer`/`pop_layer` mechanism, gated identically (`ctx.supports_disabled_layers && backdrop.a < 1.0`) — deliberately, so an ordinary opaque-window disabled `TextField`'s already-shipped look stays byte-for-byte unchanged by this PR, which is scoped to vibrancy; the opaque-window overlap bug remains a real, separate, narrower pre-existing defect, intentionally left as future work rather than silently expanding this PR's own blast radius into every already-tested opaque-window screenshot/conformance baseline. `resolve_text_field_style`/`resolve_text_field_placeholder_color` now each return `(dimmed, base)`.
  New regression tests: `walker.rs`'s `disabled_button_over_a_transparent_backdrop_brackets_its_chrome_in_a_layer_at_enabled_colors` and `disabled_text_field_over_a_transparent_backdrop_brackets_its_chrome_in_a_layer_at_enabled_colors` prove the scene actually carries a matched `PushLayer`/`PopLayer` pair with the real per-control opacity factor (`DISABLED_CSS_ALPHA_FACTOR` for `Button`, `DISABLED_ALPHA_FACTOR` for `TextField` — proving the marker threads the real, distinct constant through rather than a shared/hardcoded one) and that the bracketed primitives carry the undimmed enabled-look colors, not the pre-dimmed ones; `render_command.rs`'s 4 new tests mirror the existing `Clip`-lane tests for the new `Layer` lane (classification, paint-order preservation, adjacent-marker coalescing, lane/primitive-accessor agreement); `disabled_layer.rs`'s `disabled_layer_wgsl_parses_and_validates` (naga parse+validate, no GPU needed) and a `gpu-tests`-gated `composite_scales_layer_alpha_by_opacity_over_a_transparent_backdrop`, run for real against CI's Lavapipe runner, asserting the composited alpha is `visible.a * opacity` and not the old replace-bug's value. The full existing suite (unit + `gpu-tests`-gated, compile-checked locally and run for real in CI's `gpu-offscreen` job) stays green.
  **Correction, found by CI's own `gpu-offscreen` job, not by local testing: `disabled_layer.wgsl`'s `LayerParams` uniform struct was a real 32 bytes, not the 16 bytes its Rust-side counterpart is.** `naga`'s validator can confirm a WGSL module is internally self-consistent, but has no way to check a WGSL struct's size against an unrelated Rust type, and `gpu-tests`-gated tests only *execute* (rather than merely compile-check) on a GPU adapter — Lavapipe in CI's own `gpu-offscreen` job was the first real execution of this path at all, and it failed with a `wgpu` validation error (`"the buffer bound at binding index 3 is bound with size 16 where the shader expects 32"`). Root cause: the WGSL struct padded with a single `_pad: vec3<f32>` field, and `vec3<f32>` has a 16-byte WGSL alignment, forcing it to start at offset 16 (after `opacity`'s own 4 bytes plus 12 bytes of alignment padding) and rounding the whole struct up to 32 bytes — not the 16 the Rust-side `[f32; 3]` padding (four plain `f32`s, each only 4-byte aligned, packing contiguously with no gap) actually produces. Fixed by padding with three scalar `_pad0`/`_pad1`/`_pad2: f32` fields instead, matching the Rust side exactly. New permanent regression test, `disabled_layer.rs`'s `layer_params_wgsl_size_matches_the_rust_sides_16_bytes`, uses `naga::proc::Layouter` directly (no GPU needed) to pin both sides' sizes at 16 bytes, so a future edit to either side's padding fails fast locally instead of only on CI's GPU runner — also merged in `origin/main`'s own #654 (hit-testing/hover widening), which added three more `WalkOptions` literal construction sites predating this PR's `supports_disabled_layers` field; all three are threaded through the same way as every pre-existing site.
  **Review round 9 found two more bugs in round 8's own offscreen-layer mechanism: a scaled/rotated disabled control's own layer gets clipped back to its pre-transform bounds, and every native window pays for the layer's scratch textures whether it ever draws one or not.**
  **Finding 1 — the composite scissor ignored the active transform.** A disabled control's own children render into the scratch layer with whatever `Primitive::PushTransform` scope is active, their vertices already baking in any scale/rotation — same as every other primitive. But `RenderCommand::Layer`'s own handling pushed `marker.rect` straight into `LaneDraw::PushLayer` with no such adjustment, so `layer_scissor` (and the backdrop-snapshot copy inside `DisabledLayerCompositor::composite`) narrowed to the control's *original*, untransformed box. Reproduced directly: a disabled control scaled to twice its width lost everything past its original, unscaled right edge. **Fixed** with a new `transform_layer_rect` function — the `Layer` lane's own counterpart to `apply_clip_primitive`'s existing `transform_rect` closure for `PushClip`/`PushClipRounded`/`PushSelectionPass` — applying `transform_stack.last()`'s `Affine2::transform_rect_bounds` (exact under a pure scale, the documented axis-aligned-bounding-box fallback under rotation, same as every other scissor-bound lane) to `marker.rect` before it reaches `LaneDraw::PushLayer`. New unit tests, `render/mod.rs`'s `transform_layer_rect_passes_the_rect_through_unchanged_with_no_active_transform` and `transform_layer_rect_applies_an_active_scale_around_its_own_pivot`, pin the fixed function directly (no GPU needed — extracting it as a named function, rather than leaving the fix as an inline match arm, is what makes this testable without building a full offscreen `Renderer`, which no existing test harness does).
  **Finding 2 — every native window allocated the layer's scratch textures eagerly, whether it ever drew one or not.** `DisabledLayerCompositor::new`/`resize` used to build the layer's own scratch target, its MSAA attachment, and the backdrop snapshot immediately, at full window resolution — at 3840×2160 with 4×MSAA, roughly 190 MiB per window before allocator overhead, paid by every window regardless of whether it ever renders a single disabled control under vibrancy (the overwhelming majority of real frames never do). **Fixed** by splitting those three textures into a new `LayerResources` struct, held as `Option<LayerResources>`, allocated lazily by `DisabledLayerCompositor::ensure_resources` on the first `PushLayer` this instance ever actually draws (`resize` still rebuilds them in place at the new size if they already exist, but no longer allocates anything if they don't yet) — the pipeline/bind-group-layout/sampler stay eagerly built as before, since those don't scale with window size. `composite`'s own backdrop-snapshot `copy_texture_to_texture` is additionally narrowed from the whole target to just the composite's own scissor rect (a disabled control is typically a small fraction of the window, so the full-target copy wasted most of its work on pixels `fs_composite` never samples anyway). New `gpu-tests`-gated tests in `disabled_layer.rs`: `new_does_not_allocate_scratch_resources_eagerly` (fresh instance, resources absent), `layer_views_allocates_lazily_on_first_use_and_stays_allocated` (first real use allocates, a second call doesn't re-allocate or panic), and `composite_with_a_scissor_smaller_than_the_canvas_still_scales_correctly_inside_it` (an 8×8 canvas composited through only a 4×4 corner scissor still lands on the correct `layer.a * opacity` inside it, confirming the narrowed copy didn't break correctness).
  **Review round 10 found a themed vibrancy window turning solid black on a surface that fell back to opaque, plus a renderer panic reachable through the public `Scene` layer API.**
  **Finding 1 — the opaque fallback could turn a themed window black.** `Renderer::new` stored the *requested* `transparent` flag even when `pick_alpha_mode` had to fall back to `wgpu::CompositeAlphaMode::Opaque` (the surface never advertised `PostMultiplied`). `WgpuApp::clear_color_for_theme` independently decided transparency from `wants_transparent_surface()` — the same raw *request* — and forced the clear's alpha to `0.0` whenever vibrancy was armed, regardless of what the surface actually negotiated. On the fallback surface, `Renderer::set_clear_color`'s own premultiply then saw `self.transparent == true` (wrongly) and zeroed the clear's RGB to match that `0.0` alpha — `(theme_rgb, 0.0)` became a stored `(0, 0, 0, 0)` — which an `Opaque` compositor displays as solid black, since it ignores alpha and paints the RGB verbatim. **Fixed** by deriving one single effective-transparency value and threading it everywhere both the renderer's own clear and the walker's `root_backdrop` need it, instead of letting each decide independently from the raw request: a new pure `effective_transparent(requested, alpha_mode)` function (`requested && alpha_mode == PostMultiplied`) is what `Renderer::new` now actually stores in `self.transparent`, exposed read-only via a new `Renderer::is_transparent()`; `WgpuApp::clear_color_for_theme` gained an explicit `transparent: bool` parameter instead of re-deriving its own answer, and every call site now passes the real renderer's `is_transparent()` once one exists (the freshly-constructed one in `resumed`, `state.renderer.is_transparent()` elsewhere), falling back to the pre-window intent only where no renderer exists yet to ask (a value every such caller already discards). New tests: `render/mod.rs`'s `effective_transparent_is_false_when_the_alpha_mode_fell_back_to_opaque`/`effective_transparent_is_true_only_when_requested_and_post_multiplied`/`effective_transparent_stays_false_when_not_requested_even_on_post_multiplied` pin the pure function directly; `app.rs`'s new `clear_color_for_theme_honors_the_passed_effective_transparency_not_vibrancy_armed` pins that vibrancy being armed is no longer sufficient by itself to get a transparent clear.
  **Finding 2 — a nested `Scene::push_layer` span, or a `Scene::backdrop` inside one, panicked deep in the renderer with no useful diagnostic.** The renderer finds a `PushLayer`'s own matching `PopLayer` by scanning forward for the *next* one and renders everything in between through a single, non-recursive pass — so a nested inner `PushLayer`/`PopLayer` pair got mistaken for an ordinary draw and reached `LaneDraw::clip`'s own `unreachable!()`, and a `Backdrop` inside a layer span hit the same class of panic (the scratch layer has nothing of its own painted yet for a `Backdrop` to sample). Both were constructible through ordinary, public `Scene` API calls, with nothing to stop a caller from doing it. **Scope decision:** genuinely *supporting* arbitrary nesting would need a stack of per-depth GPU scratch resources and recursive pass-segment dispatch for a composition no real caller (both of this crate's own two call sites — a disabled `Button`'s and a disabled `TextField`'s own flat fill/stroke/label span) ever produces or needs — so this is fixed by *restricting* the API instead: `Scene` gains a private `in_layer` guard, and `Scene::push_layer`/`Scene::pop_layer`/`Scene::backdrop` now `assert!` the "exactly one span, never nested, never containing a `Backdrop`" contract immediately, at the actual misuse site, with a message naming the violated rule — turning a confusing, context-free panic deep in GPU encoding code into an immediate, actionable one at the scene-construction call that caused it. `DisabledLayerMarker`'s own doc is updated to state the contract explicitly. New tests in `types.rs`: `push_layer_panics_on_a_nested_layer_span`, `pop_layer_panics_with_no_open_layer_span`, `backdrop_panics_inside_an_open_layer_span`, plus two confirming the legal, non-nested shapes (`push_layer`→`pop_layer`→`push_layer` again, and `backdrop` before/after a layer span) stay panic-free.
  **Review round 11 found three more defects: a stale-cache replay, an opaque window still reporting a translucent backdrop, and the native vibrancy view drifting off a fixed-width target on resize.**
  **Finding 1 — a cached scene could render disabled controls at full opacity.** `walker.rs`'s `CacheKey` (the per-node incremental-walk cache key `walk_app_tree_cached` threads through `WalkCache`) omitted `WalkOptions::supports_disabled_layers`, even though that flag changes which primitives a disabled control over a translucent backdrop emits — `render_button`/`render_text_field`'s own `use_layer` gate chooses between a `Primitive::PushLayer`/`PopLayer` span (at enabled colors, dimmed only by the GPU compositor at `pop_layer`) when `true`, and independently CPU-dimmed primitives when `false`. A caller that reused a `WalkCache` built with the flag `true` after flipping it to `false` — e.g. switching from a native windowed `Renderer` to an `EmbeddedRenderer`, which has no offscreen-layer capability at all (see `DisabledLayerMarker`'s own doc) — would get back the stale `PushLayer`/`PopLayer` markers from the earlier walk; the new renderer skips both as a no-op and draws the children at their real *enabled* colors, with none of the CPU dimming the `false` path depends on ever having been applied when the subtree was actually walked. **Fixed** by adding `supports_disabled_layers: bool` to `CacheKey` and threading it through the key's one construction site — confirmed via grep as the only `CacheKey { .. }` literal in the file besides the struct definition, so no other call site needed updating. This is a different invalidation path from the `theme`/`viewport`/`AppTree::epoch` "whole-cache flush" `WalkCache::invalidate_if_stale` already performs (see that method's own doc) and from `hovered_node`/`armed_node`/`focused_node`'s documented "epoch escape hatch" (every real host already calls `AppTree::mark_dirty` when those change): `supports_disabled_layers` is a caller-level `WalkOptions` flip with no corresponding `mark_dirty`/epoch-bump call anywhere, so a per-key field is the only mechanism that actually protects it, mirroring `blend_space`'s pre-existing field in the same struct for the identical reason. New regression test, `walker.rs`'s `walk_app_tree_cached_repaints_a_disabled_button_after_supports_disabled_layers_changes_not_a_stale_frame`: two consecutive `walk_app_tree_cached` calls on the *same* unchanged tree, differing only in this one `WalkOptions` field, assert the second walk does not replay the first's `PushLayer` marker.
  **Finding 2 — an opaque window could report a translucent backdrop to the scene walker.** `WgpuApp::clear_color_for_theme(transparent: bool)` (round 10's own fix, above) returned `self.theme.tokens.surface` verbatim in its `false` (non-transparent) branch — but a *custom* theme's `surface` token isn't contractually opaque the way the library default's is (it can carry any alpha the theme author chose), while `Renderer::set_clear_color`'s own `premultiply_clear` already forces the *real* GPU clear to alpha `1.0` whenever `self.transparent` is `false`, regardless of what alpha the input color carries. With a custom theme whose `surface.a` was `0.5`, this meant `clear_color_for_theme(false)` told `WalkOptions::root_backdrop` (and so every `disabled_dim`/`composite_over` call downstream, transitively, via the ambient `bg-*`/`Card` cascade round 6 built) the window was genuinely translucent, routing disabled controls through the (unneeded) layer-compositing path round 8 added and keeping `DisabledLayerCompositor`'s scratch textures allocated, for a window whose real clear — what the GPU actually painted — stayed fully opaque throughout. **Fixed** by forcing the non-transparent branch's result to `self.theme.tokens.surface.with_alpha(1.0)` too, so both of this function's consumers (the renderer's own clear, and the walker's `root_backdrop`) agree on the one real answer. The library default theme's own `surface.a` is already `1.0` by convention, so this is a no-op for every existing test/caller using it — confirmed by re-running round 10's own `clear_color_for_theme_honors_the_passed_effective_transparency_not_vibrancy_armed` unmodified. New regression test, `app.rs`'s `clear_color_for_theme_forces_alpha_to_one_when_not_transparent_even_with_a_custom_translucent_surface_token`, using a theme with `surface.a: 0.5` to force the two branches apart. (Audited for the same class of defect: `root_backdrop_for_window_state`, `seed_ambient_background`'s own `theme.tokens.surface` fallback, and `premultiply_clear`'s one real call site were all re-checked and found already single-sourced/already forcing the same opaque invariant — no further instance found.)
  **Finding 3 — the native effect view could drift outside its target after a resize.** `mikui-native`'s `install_vibrancy` captured `ns_view`'s frame once (`initWithFrame:`) and then gave the new `NSVisualEffectView` sibling an `NSAutoresizingMaskOptions` of width+height both flexible — which AppKit resizes *relative to the common superview*, not relative to `ns_view` itself. That's only equivalent to tracking `ns_view` when `ns_view` itself always fills its superview; a `ns_view` with its own fixed-width autoresizing mask or Auto Layout constraints (e.g. a fixed-width sidebar in a window that otherwise grows) desyncs: the effect view keeps stretching with the superview while `ns_view` stays put, so the blur drifts into whatever content sits next to it. **Fixed** by replacing the autoresizing-mask recipe with real Auto Layout: a new `pin_edges_to_target` function sets `effect_view.setTranslatesAutoresizingMaskIntoConstraints(false)` (opting out of the legacy autoresizing-mask-to-constraints bridge, which would otherwise raise a conflicting, auto-generated constraint set alongside these explicit ones) and pins all four edges directly to `ns_view`'s own anchors (`leadingAnchor`/`trailingAnchor`/`topAnchor`/`bottomAnchor`, each via `constraintEqualToAnchor:` + `setActive:YES`) — constraints AppKit's layout engine re-evaluates against `ns_view`'s real, current frame on every layout pass, regardless of *how* `ns_view` itself got resized. The now-unused `NS_VIEW_WIDTH_SIZABLE`/`NS_VIEW_HEIGHT_SIZABLE` constants were deleted. New regression test, `crates/native/tests/macos_vibrancy.rs`'s extended real-`NSWindow` scenario: installs vibrancy against a sidebar-sized child view (height-flexible but *not* width-flexible, so it keeps its own fixed width as the window grows), widens the window, forces a synchronous `layoutSubtreeIfNeeded`, and asserts the installed effect view's frame width still matches the sidebar's real (unchanged) width rather than the window's new, wider one — confirmed to fail against the pre-fix autoresizing-mask recipe (reverted locally to verify) and pass with the fix. (Audited for the same class of defect: grepped `macos.rs` for every other `setAutoresizingMask:`/`setFrame:`/`initWithFrame:` call — `install_vibrancy`'s was the only one in the file; `install_menu_bar`/`install_status_item` never touch view frames at all.)
  **Review round 12 found a macOS-availability gap in round 11's own fix, and a disabled button built through the public scene API that still hides the blur.**
  **Finding 1 — vibrancy installation could crash on macOS 10.10, which this crate's own doc advertises as the floor.** Round 11's `pin_edges_to_target` sent `leadingAnchor`/`trailingAnchor`/`topAnchor`/`bottomAnchor` and `constraintEqualToAnchor:` unconditionally — `NSLayoutAnchor`'s own anchor properties were only introduced in macOS 10.11, one point release after this module's own documented 10.10+ floor, so installing vibrancy on 10.10 itself raised an unrecognized-selector exception. Separately, this crate's own `#[default]` `VibrancyMaterial::UnderWindowBackground` needs macOS 10.14 — any caller that left the material at its default (or picked `Menu`/`Popover`, 10.11+) hit the identical class of gap, just via a different selector/raw value. **Fixed** two ways: `pin_edges_to_target` now builds its constraints through `NSLayoutConstraint`'s pre-anchor class-method constructor (`constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:`, macOS 10.7+, well under the crate's own floor) instead of the newer anchor convenience API — `setActive:`/`setTranslatesAutoresizingMaskIntoConstraints:` (both 10.7/10.10+) are unaffected and kept as-is. A new `effective_material` function (backed by a pure `select_available_material` substitution and a real `os_at_least` check via `NSProcessInfo.isOperatingSystemAtLeastVersion:`, itself 10.10+) substitutes `VibrancyMaterial::Sidebar` (10.10+, this crate's own floor) for any material the running OS predates, so `install_vibrancy` can never pass `setMaterial:` a raw value the OS doesn't support. New tests: `ns_layout_attribute_constants_match_appkit_raw_values` (pins the `NSLayoutAttribute`/`NSLayoutRelation` raw values `pin_edges_to_target` now sends directly, with no `match`-exhaustiveness check to catch a typo the way `material_raw_value` has); `material_min_macos_version_matches_apples_documented_floors` (every `VibrancyMaterial` variant's own real minimum, cross-checked against AppKit's docs); `select_available_material_substitutes_sidebar_only_when_unsupported` (the pure decision logic, exercised with an injected bool so both branches are reachable regardless of which macOS version runs the test); `effective_material_never_substitutes_a_material_already_at_the_crates_own_floor` (the one test that makes a real `NSProcessInfo` call, pinned against `Sidebar` itself so it can never spuriously fail on any macOS this crate actually runs on). The existing `crates/native/tests/macos_vibrancy.rs` integration test (round 11's own sidebar-resize scenario) continues to pass unmodified, confirming the pre-anchor constraint constructor produces the identical real resize-tracking behavior.
  **Finding 2 — a disabled button built through the public scene API still hid the blur.** `Mikui::with_scene(scene).with_vibrancy(true)` enables a genuinely transparent window, but `components::button`/`button_with` — the low-level, context-free escape hatch `with_scene` is built on — always baked its disabled-state dimming against `ButtonStyle::disabled_backdrop`, an **opaque** best-guess fallback (`card_fill`), since this function has no `WgpuRenderCtx` to ask for the real ambient backdrop the way `walker::render_button` does. Compositing a group-opacity-scaled result back over an opaque guess is itself opaque by construction (compositing anything "over" full opacity cannot produce translucency), so a disabled button built this way painted a solid, opaque panel over the live blur instead of dimming through it — reproduced exactly as reported: an ordinarily fully-opaque enabled fill (`idle_fill.a == 1.0`, the common case) stayed at alpha `1.0` when disabled, rather than scaling down by the group-opacity factor. **Fixed** by giving `button`/`button_with` a new `supports_disabled_layers: bool` parameter (mirroring `WalkOptions::supports_disabled_layers`, `#[allow(clippy::too_many_arguments)]`, same "param-struct would diverge from every other themed widget" reasoning `button`'s own pre-existing allow already documents) — `true` only when the caller knows, for a fact, which renderer will draw the resulting `Scene` and that it supports GPU offscreen-layer compositing (today: the real native windowed `Renderer` only, which is also the *only* renderer vibrancy can ever be armed on at all, so `with_scene(...).with_vibrancy(true)` callers can always pass `true` safely). When `disabled && supports_disabled_layers`, the chrome and label now paint at their real, undimmed *enabled* colors inside a `Scene::push_layer`/`pop_layer` span instead of going through `disabled_dim` at all — the real renderer's own GPU compositor samples the *actual* backdrop at render time, correct whether it turns out opaque or translucent, with no guessing on this function's part. `false` (every pre-existing call site: `builder.rs`'s stepper buttons, `chip_group.rs`'s chips, `confirm_dialog.rs`'s OK/Cancel — none ever disabled, so the new flag is moot there either way) keeps the exact pre-round-12 CPU-baked behavior, bit-identical. This also sidesteps the separate overlap-compounding defect round 8 fixed for the walker's own path (the fill and label here are two independently alpha-blended primitives; the `push_layer` span composites the whole bracketed subtree against the backdrop exactly once, rather than letting two independently-dimmed primitives double-count their overlap). New tests: `button.rs`'s own `disabled_button_with_layer_support_brackets_undimmed_chrome_in_a_push_pop_layer_pair` (a plain, feature-agnostic unit test — runs under `slug` on *and* off — asserting the `use_layer` branch paints real, undimmed enabled colors inside a genuine `PushLayer`/`PopLayer` pair and still returns no hit rect); a new `gpu-tests`-gated pixel test in `disabled_layer.rs`, `disabled_scene_built_button_composites_translucent_over_a_transparent_clear`, builds a real `Scene` through the public `button_with` API with an ordinary fully-opaque enabled fill, pulls the exact fill color it painted back out of the scene (handling either a `Quad` or, under `slug`, a `VectorPath` — this job runs both `gpu-tests` and `gpu-tests,slug`), composites it for real (via `DisabledLayerCompositor`, the same harness round 8/9's own tests use) over a genuinely transparent target, and confirms the readback alpha lands on the group-opacity factor — not the opaque `1.0` the old CPU-baked path produced. (Audited for the same class of defect: Finding 1's — grepped every selector `macos.rs` sends and cross-checked each against its own real AppKit minimum version; `setActive:`, `isOperatingSystemAtLeastVersion:`, and `NSStatusItem`'s own `button` property all sit exactly at the crate's 10.10 floor, all correct, nothing newer found. Finding 2's — grepped every `components::` builder function for the same "takes `disabled` as a parameter and bakes its own CPU dimming against a guessed backdrop" shape; `button`/`button_with` is the only one with it — `toggle`/`toggle_with_label`/`slider`/`slider_with_label`/`segmented_select` take no `disabled` parameter at all and apply no dimming internally, so this specific bug class cannot occur in them; whatever pre-dims their styles for a disabled walker node lives in `bridge.rs`, which already has the walker's own real backdrop context and isn't the "bypasses the walker" shape Finding 2 is about.)
  **Review round 13 found round 12's own material-availability fix had picked an unsupported fallback, and a disabled+focused button's layer clipped its own focus ring.**
  **Finding 1 — the macOS 10.10 fallback material was itself unsupported on macOS 10.10.** Round 12 substituted `VibrancyMaterial::Sidebar` for any material the running OS predates, on the assumption `Sidebar` was available since 10.10 — wrong, checked directly against AppKit's real SDK header (`AppKit.framework/.../NSVisualEffectView.h`): `NSVisualEffectMaterialSidebar` carries its own `API_AVAILABLE(macos(10.11))` annotation, one point release past the floor round 12 assumed. A real macOS 10.10 system requesting this crate's own default material would have been handed `Sidebar` by round 12's own fallback — itself unsupported there, reproducing the exact crash class round 12 set out to fix. Only `NSVisualEffectMaterialTitlebar`/`Selection` lack their own `API_AVAILABLE` annotation and so inherit just the enum's blanket 10.10 one. **Fixed** by moving `Sidebar` into the `Menu`/`Popover` 10.11+ group in `material_min_macos_version`, and changing `select_available_material`'s fallback target from `Sidebar` to `Titlebar` — the material the real SDK header actually places at this crate's declared 10.10 floor. Re-verified every other `VibrancyMaterial` variant's own floor directly against the same header while fixing this (all already correct) — and, since round 12's own self-review of this *same* area had been sourced from recollection rather than the installed SDK, re-checked every other macOS-version claim this PR has made across all three rounds that touched it (`NSLayoutConstraint`'s class (10.7), its `active` property (10.10), `NSStatusItem.button` (10.10), `NSProcessInfo.isOperatingSystemAtLeastVersion:` (10.10)) directly against the real `NSLayoutConstraint.h`/`NSStatusItem.h`/`NSProcessInfo.h` headers too — all check out exactly as claimed; only the `Sidebar` material claim was wrong. Tests corrected: `material_min_macos_version_matches_apples_documented_floors` now places `Sidebar` at `(10, 11)`; `select_available_material_substitutes_sidebar_only_when_unsupported` renamed `..._substitutes_titlebar_only_when_unsupported` and extended to also assert `Sidebar` itself gets substituted away (not used as a fallback) when unsupported — pinning the exact bug this round fixes; `effective_material_never_substitutes_a_material_already_at_the_crates_own_floor` switched from `Sidebar` to `Titlebar`.
  **Finding 2 — a disabled+focused button's own focus ring was clipped by its own layer.** `button_with`'s `use_layer` path (round 12) pushes a GPU compositor layer at the plain button `rect`, but a focused button additionally paints `emit_focus_ring`'s halo `FOCUS_RING_HALO_WIDTH_PX` (3) *logical* pixels past that rect on every side. `DisabledLayerMarker::rect`'s own doc is explicit it "must contain every primitive pushed between the two markers," and `layer_scissor`'s composite-time scissor only pads the layer's bounds by a single *physical* pixel — sized for ordinary AA/rounded-rect edge coverage, not a whole extra primitive painted this far past the layer's own rect. At 2x Retina scale, the ring's 3-logical-pixel halo is 6 physical pixels, far past that 1px pad, so the composite step clipped away most of the ring. `walker::render_button`/`render_text_field` never hit this: both structurally forbid a disabled+focused combination (`ctx.focused_node == Some(node.id)` is gated by `!button.disabled`, and `render_text_field`'s own `focused` likewise requires `!field.disabled`) — but `button_with`'s own low-level, context-free API takes `disabled`/`focused` as two independent booleans with no such guard, so the combination is directly reachable through it. **Fixed** by growing the pushed layer's own rect to the focus ring's real outer edge (`rect.expand(FOCUS_RING_HALO_WIDTH_PX)`) whenever the button is both disabled and focused — an unfocused disabled button keeps the plain `rect` as its layer bounds, unchanged from round 12. New tests: `disabled_and_focused_button_with_layer_support_grows_the_layer_rect_to_the_focus_ring` (`button.rs`) pins the exact fix formula directly, *and* separately asserts the broader documented invariant (`DisabledLayerMarker::rect` "must contain every primitive pushed between the two markers") against the real `Quad` `emit_focus_ring` actually emitted into the scene — not a second copy of the ring rect reconstructed from the same `FOCUS_RING_HALO_WIDTH_PX` constant the fix itself uses, which couldn't have caught the ring's own geometry drifting from that constant. `layer_scissor_at_2x_must_cover_a_focused_disabled_buttons_real_focus_ring` (`render/mod.rs`) likewise drives a real `button_with` call (not an independently-reconstructed ring rect) and reproduces the reported clip at the scissor level at a real 2x device pixel ratio, proving the *fixed* (ring-expanded) layer rect's scissor covers the real emitted ring while the *pre-fix* (bare button rect) scissor does not — so this test would actually have caught the regression. (Audited for the same class of defect: Finding 1's — see the real-SDK-header re-check above, covering every macOS-version claim this PR has made, not just `Sidebar`. Finding 2's — grepped every production `push_layer` call site in the crate; `walker::render_button`/`render_text_field` both structurally forbid their own disabled+focused combination, so neither has this bug, and no other public component builder both takes an independent `focused` parameter and emits its own disabled-state layer, so `button_with` was the only reachable instance. Separately checked whether the *label* inside `button_with`'s own layer span could overflow its own `rect` the same way the ring deliberately does: `label_rect`'s width always equals the button `rect`'s own width, and `slug_text.rs`'s `max_lines = (text.rect.size.height / line_height).floor().max(1)` derives the line cap directly from that same `rect`'s height — one line here, since `label_rect`'s height is exactly one line tall — so long content wraps/ellipsizes within `rect`, it cannot paint past it; no fix needed, unlike the ring, which is an intentionally-oversized primitive by design.) **Scope decision:** the review's own "wasm test build failed to compile, including on unresolved `wgpu::naga` imports" note is a pre-existing, already-out-of-scope limitation, not a regression this PR introduced — verified against `origin/main` (`2be8889d`, the same SHA the review cites), which already has 32 `--all-targets`-on-wasm32 compile errors, 6 already `wgpu::naga`-related, matching `ci.yml`'s own documented policy that this crate's test targets were "never meant to compile for wasm32" at all (its wasm32 jobs only ever build `--lib`).
  **Review round 14 found a `Scene` layer-state flag that could desync from the real primitive stream, a vibrancy installer with no way to ever remove what it installed, and two integration tests that hardcoded a raw material value the real fallback can legitimately substitute away.**
  **Finding 1 — `Scene`'s own layer-open tracking could desync from the real primitive stream.** `push_layer`/`pop_layer`/`backdrop` enforced `DisabledLayerMarker`'s "exactly one span, never nested" contract against a separately tracked `in_layer: bool` field — but `Scene::push` (and the `pub primitives: Vec<Primitive>` field it's just a thin wrapper over) is just as reachable as the dedicated methods: a caller that paired `push_layer` with a raw `push(Primitive::PopLayer)` (or mutated `primitives` directly) produced a genuinely *balanced* primitive stream while leaving `in_layer` stuck at `true` — the very next `push_layer` call then panicked incorrectly, rejecting a scene that was actually fine. **Fixed** by deleting the field entirely and deriving the open/closed state directly from `self.primitives` itself (scanning backward for the most recent `PushLayer`/`PopLayer` marker) — with the primitive stream as the only state, there is nothing left to desync from it, regardless of which API built it. New tests pin both the reviewer's exact raw-`push` repro and the equivalent direct-`primitives`-mutation one. (Audited for the same class of defect: no other `Scene` method tracks a separate flag mirroring `primitives` — `push_clip`/`push_transform`/`push_selection_pass` and their `pop_*` counterparts enforce nothing at all, so none of them share this bug; `ConfirmDialogController::is_open` tracks its own *private* modal stack, not a publicly mutable field, so it isn't exposed to the same bypass. Separately confirmed this fix doesn't change the renderer's own tolerance for a *genuinely* malformed stream built by bypassing `push_layer` entirely via direct `primitives` mutation — unchanged either way by this fix, and pre-existing: two sequential un-popped `PushLayer`s hit a clear, diagnostic `.expect()` panic in `render::mod`'s own `PushLayer` handling ("every LaneDraw::PushLayer must have a matching LaneDraw::PopLayer"); a `PushLayer` nested *inside* another layer's own span this way could still reach the less-diagnostic `LaneDraw::clip` `unreachable!()` — a pre-existing gap shared by every other push/pop primitive pair in the stream (`PushClip`/`PushTransform` have no validation either), reachable only by building a stream the public `Scene` API itself can never produce, and out of scope for this fix.)
  **Finding 2 — vibrancy installation had no way to ever remove what it installed.** `install_vibrancy` added the `NSVisualEffectView` as the target's sibling and then released its own `alloc`/`init` ownership immediately, leaving the superview's `subviews` array as the view's *only* owner and returning the caller nothing to act on — removing a view vibrancy had been installed against (e.g. tearing down a sidebar while keeping its window open) orphaned the effect view forever, and reinstalling against a recreated one stacked a second view on top of the first. **Fixed** by returning a `VibrancyHandle` (mirroring the existing `StatusItemHandle`/`StatusItemHandleImpl` precedent exactly — same crate, same problem shape, already solved once) whose `Drop` removes the view from its superview and releases it; callers (`mikui-wgpu`'s `WgpuApp::resumed`, both integration tests) now keep the handle alive in `WgpuAppState`/their own local bindings for as long as the effect should stay installed. `install_vibrancy`/`apply_vibrancy`/`__debug_apply_vibrancy` and `VibrancyHandle` itself are all `#[must_use]` — the old call-as-a-bare-statement shape still compiles, but now removes the view immediately, so the lint surfaces that silent behavior flip at every call site rather than leaving it to be discovered at runtime. `WgpuAppState`'s new `_vibrancy_handle` field (leading underscore: kept alive only for its `Drop` side effect, never otherwise read — `rustc`'s own `dead_code` convention for an unused local, applied here to a field) is declared *first*, since Rust drops fields in declaration order and removing the view needs `window`'s real `NSWindow` still intact, not already torn down by `window`/`renderer` dropping first. New native-level regression test reproduces the reviewer's *exact* scenario, not just an easier version of it: installs vibrancy against a sidebar, removes the **sidebar itself** from its superview (not just drops the handle against a still-attached target — exercises constraint teardown with the constrained target gone too), then drops the handle and confirms no crash and zero leaked effect views; then creates a **new** sidebar, adds it, and reinstalls, confirming exactly one effect view (not two) — the reviewer's own "recreating the sidebar... adds another effect view" complaint, reproduced and fixed. (Self-review: considered tying the effect view's lifetime to the target view itself instead of a separate handle — AppKit has no removal hook on an arbitrary `NSView` short of associated objects or method swizzling, both heavier and less idiomatic than mirroring this crate's own already-accepted `StatusItemHandle` shape, so the handle was kept. Checked whether adding a raw `Id`-holding field changed `WgpuApp`'s `Send`/`Sync` auto-traits: it did not — `WgpuApp` was already `!Send` before this round, for an unrelated pre-existing reason (a `Box<dyn Fn()>` action handler inside `mikui_core::headless::button::Button`), confirmed by compiling an `assert_send::<WgpuApp>()` probe against both this round's HEAD and the pre-round-14 commit.)
  **Finding 3 — the integration tests hardcoded a raw material value the real fallback can legitimately substitute away.** `crates/native/tests/macos_vibrancy.rs` asserted `VibrancyMaterial::Sidebar` always round-trips as raw `7`, and `crates/wgpu/tests/macos_vibrancy.rs` asserted the production default (`UnderWindowBackground`) always round-trips as raw `21` — both silently assumed `effective_material`'s own fallback (round 12/13) never fires, which is false on any macOS older than each material's own floor (10.11 for `Sidebar`, 10.14 for `UnderWindowBackground`). **Fixed** by computing the expected raw value from the real production pipeline instead of a literal: a new `#[doc(hidden)] __debug_effective_material_raw_value` seam (`material_raw_value(effective_material(material))`) lets both tests assert "whatever the real fallback resolves to on this OS," which is correct on every macOS version rather than only the one the original author happened to be running. Self-review caught this alone would reintroduce round 13's own tautology pattern one level down — if `material_raw_value` itself mapped a variant to the wrong number, routing both the test's expectation *and* the value under test through the same function could never catch it — so a new unit test, `material_raw_value_matches_the_sdk_headers_literal_enum_values`, independently pins every `VibrancyMaterial` variant against AppKit's own `NSVisualEffectView.h` literal enum values, leaving the two integration tests free to legitimately check only the real AppKit round-trip.
  **Review round 15 found three more defects: an unconditional Metal alpha-mode convention applied to every backend, a disabled control's clip boundary losing (and then, this PR's own first attempt at the fix, double-applying) its antialiasing, and a `Scene::backdrop` call made quadratic by round 14's own fix.**
  **Finding 1 — native surface alpha mode.** The renderer sends premultiplied sRGB output. Metal uses its `PostMultiplied` mode to enable a non-opaque CAMetalLayer. Other backends prefer `PreMultiplied`. The transparent clear and alpha-aware present path use the effective mode. The present GPU regression compares output bytes from UNORM and sRGB attachment views.
  **Finding 2 — a disabled control crossing a rounded `ScrollArea` clip lost its antialiased edge; this PR's own first fix then double-applied it instead.** `disabled_layer.wgsl`'s composite pass re-clipped its own draw against whichever rounded clip mask was active when the layer's `Scene::push_layer` marker was recorded, via a hard `discard` on the fragment's pixel *center* alone — a boundary pixel whose center fell just outside the arc was discarded outright, even though the layer's own children (whatever mix of `ui_triangles.wgsl`/`image.wgsl`/`shadow.wgsl`/`slug.wgsl` drew them) had already baked correct, fractional AA coverage for that exact pixel into `layer_tex` while painting it. This PR's own first fix replaced the hard `discard` with a fractional `clip_mask_coverage` ramp — mirroring the exact ramp every child lane already applies — and `mix`ed it into the composite. That fix was itself wrong, caught before push by reading every child lane directly: each one already applies that *exact same* clip, with that *exact same* ramp, against that *exact same* `ClipMask`, while filling `layer_tex` in the first place (confirmed: the `LaneDraw::PushLayer` marker's own `mask` field and each child's own `mask_bind_group` are captured from the identical `mask_stack.last()` snapshot). Re-applying the identical ramp a second time at composite time squared the coverage at the boundary — a pixel genuinely at ~38% coverage would land at ~0.38² ≈ 14%, visibly *thinner* than an enabled sibling's own edge, not merely discarded. **Fixed, correctly this time, by removing clip-mask handling from the composite step entirely** — proven algebraically that it was never needed there: `layer_tex` is a scratch target cleared to `(0,0,0,0)` before its children draw, so any pixel the clip (or the children's own geometry) never touched is already fully transparent, and `fs_composite`'s own compositing math already reduces to exactly the untouched backdrop wherever the layer's premultiplied alpha is `0.0`, with no explicit clip test needed to make that happen. `disabled_layer.wgsl` loses its `ClipMask`/`ClipMaskEntry` struct, its `clip_mask` storage binding, and every clip-SDF helper; `DisabledLayerCompositor::new`/`composite` drop their now-unused clip-mask-layout/bind-group parameters (one bind group instead of two); `LaneDraw::PushLayer` drops its now-dead `ClipMask` field, down to `(Rect, f32, ActiveClip)`. New `gpu-tests`-gated regression test, `disabled_layer.rs`'s `composite_preserves_the_childrens_own_fractional_clip_coverage_exactly_once`: renders the same rounded-clip-plus-quad `Scene` twice through the real production clip-mask pipeline (`EmbeddedRenderer::render_into`, the only mechanism that can run this headless — `EmbeddedRenderer` itself has no `PushLayer` support of its own, so it is only ever used here to produce a realistic *child* draw) — once straight into the real target for a ground-truth coverage reading, once into the layer's own scratch texture and then through the fixed `composite` at `DISABLED_CSS_ALPHA_FACTOR` — and asserts the disabled boundary pixel's alpha lands on the enabled reading times that factor, not on `0` (the original bug) and not on the reference squared times that factor (this fix's own first, wrong attempt), without ever needing to hand-derive what the real coverage ramp's numeric value is. The now-structurally-invalid first draft of this test (which fed a real `ClipMaskEntry` straight to the isolated compositor over a *flat*-cleared layer, so it could never have exercised the double-application bug it was meant to catch) was deleted along with the `noop_clip_mask` test helper every pre-existing test in the module used to satisfy the now-removed parameter.
  **Finding 3 — round 14's own `Scene::in_layer` fix made `Scene::backdrop` quadratic.** Round 14 replaced a separately-tracked, desync-prone `in_layer: bool` with a function that scans `self.primitives` backward from the end on every call — correct, but `O(n)` per call, so `N` consecutive `Scene::backdrop` calls on a scene with no layer markers at all (the overwhelming common case) cost `O(n²)` total, a real regression on the ordinary opaque-rendering path this whole mechanism exists to stay out of the way of. **Fixed** with an amortized suffix-scan cache: `Scene` gains private `in_layer: bool`/`in_layer_scanned_len: usize` fields, and `in_layer()` now only scans `primitives[in_layer_scanned_len..]` — the *new* suffix since the last check — making every primitive get scanned at most once over the scene's lifetime (`O(1)` amortized per call), with a shrink check that falls back to a full rescan if `primitives` ever gets smaller than what was already scanned (reachable only by bypassing every `Scene` method and calling `primitives.truncate`/`.remove`/`.drain` directly, same residual gap `PushClip`/`PushTransform` already have). `Scene`'s `#[derive(PartialEq)]` is replaced with a hand-written impl comparing only `viewport`/`primitives`/`animations` — the new fields are a pure internal cache with no semantic meaning, so two scenes with identical rendered content but different cache-priming history must still compare equal. An `advisor()` review of this fix, before push, caught that the shrink check alone does not fully close round 14's own bug class: it only catches a `primitives` *smaller* than the last recorded `scanned_len`, so a direct `primitives.clear()` followed by a refill back up to the same or greater length never trips it, leaving the suffix scan resuming from the middle of content with no relation to the stale cached answer — concretely, `push_layer`→`quad`→`pop_layer`→`primitives.clear()`→three unrelated `quad` calls→`backdrop()` wrongly panics, because the cache's stale `true` survives the clear untouched. **Fixed** with a new `Scene::in_layer_rescan` helper that resets the cache and forces a full scan from the start, called only from the three `assert!` sites (`push_layer`/`pop_layer`/`backdrop`), and only on the branch where the cheap cached answer would otherwise panic (`assert!(!self.in_layer() || !self.in_layer_rescan(), ...)` and its `pop_layer` mirror) — so a stale cache can never cause a *spurious panic*, a valid call rejected only because the cache happened to be stale. **This is not a complete fix for the direct-mutation bypass, and the record must say so precisely**: because of the `||` short-circuit, `in_layer_rescan` only ever runs when the cheap answer already *disagrees* with what the caller's `assert!` wants; if a direct `primitives` mutation instead leaves the cheap answer *agreeing* with the assert (even though a full rescan would disagree), the rescan branch never fires and the stale cache goes undetected — e.g. three `backdrop()` calls, then `primitives.clear()`, then a bypassed `push(PushLayer)` plus two `quad()` calls, then a fourth `backdrop()`: the cheap suffix scan only looks at the one new primitive since the last check, stays stale at `false`, and the assert's first disjunct already passes before `in_layer_rescan` is ever reached — a real `Backdrop` now sits inside an unclosed layer span undetected. Confirmed by grep (`primitives\.(clear|truncate|drain|retain|remove|swap_remove|insert|splice|pop)\b|primitives *= `) that no production call site in this workspace mutates `primitives` any way but appending — this gap needs the exact same direct bypass of every `Scene` method that `PushClip`/`PushTransform` already have no protection against either, one layer further down the same stack, so it is accepted on the same terms rather than fixed further. New tests: `many_consecutive_backdrops_on_a_scene_with_no_layer_markers_stays_fast` (100,000 calls under a 5-second wall-clock budget — no cheaper deterministic proxy for "not quadratic" was available) and `in_layer_cache_stays_correct_across_many_interleaved_layer_spans` pin the amortized-cache fix itself; `push_layer_then_clear_then_refill_then_backdrop_does_not_panic` and `push_layer_then_reassign_primitives_then_backdrop_does_not_panic` reproduce the advisor-caught spurious-panic repro exactly (the direction this fix *does* close), mirroring round 14's own two bypass tests. (Audited for the same class of defect: `backdrop.wgsl`'s own still-hard `discard` `clip_mask_excludes` — confirmed via `git diff origin/main -- crates/wgpu/src/render/backdrop.wgsl` to be untouched by this PR at all — is pre-existing from #511 and intentional, documented in its own file: that pass never samples the destination, so only `discard` can leave the real pixel underneath untouched; no `Scene { .. }` struct literal exists anywhere outside `types.rs` itself, including `mikui-web`'s wasm-only code, so the new private fields break no external construction site.)
- **macOS embedded traffic lights via winit flags, empirically verified against real `NSWindow`s — no AppKit FFI needed (#557).** `mikui-wgpu::Mikui` gains an opt-in `with_embedded_titlebar(bool)` builder (threaded to `WgpuApp::set_embedded_titlebar`, `false` by default, same "host decides" shape as `with_platform_host`/`with_theme_toggle`); on macOS, `window_attributes` (private — the window-creation builder) then applies winit's `WindowAttributesExtMacOS::with_fullsize_content_view` + `with_titlebar_transparent` + `with_title_hidden` together, so the window's close/minimize/zoom buttons sit directly in the content view instead of a separate opaque titlebar bar — the "modern Mac app" look; issue #557's own research (a tao PR comment) found any single one of these flags alone insufficient. Deliberately **not** `with_titlebar_hidden`: winit's own macOS backend (`window_delegate.rs`) drops `NSWindowStyleMask::Titled`/`Closable` for that flag, which removes the traffic-light buttons entirely rather than just embedding them. `window_attributes` never calls `with_decorations` at all, leaving it at winit's own `true` default — reading winit 0.30.13's actual implementation shows this is a *value* constraint (`platform_impl::macos::window_delegate` reads `attrs.decorations` at window-creation time), not an ordering one, despite winit's own doc note that `with_decorations` "overwrites" titlebar properties. New `crates/wgpu/tests/macos_embedded_titlebar.rs` (`harness = false`, same real-main-thread shape as `mikui-native`'s own #555 AppKit test) drives a real winit event loop and inspects four real `NSWindow`s with hand-written Objective-C FFI: the production recipe (`styleMask` keeps `Titled`/`Closable` and gains `FullSizeContentView`, `titlebarAppearsTransparent` is `YES`, `titleVisibility` is `NSWindowTitleHidden`, all three traffic-light buttons exist and stay visible, and the content view genuinely extends past `contentLayoutRect`), plus three controls — `with_titlebar_hidden(true)` alone (confirms `Titled` and the close button are actually gone, reproducing the documented failure mode for real rather than trusting the source reading), the recipe plus a trailing `with_decorations(false)` (confirms the value-not-order claim: `Titled` is gone here too), and the recipe plus a trailing `with_decorations(true)` (confirms the no-op case: nothing is undone). All four pass on real Apple Silicon hardware, so no AppKit FFI fallback was needed. `mikui-native` needed none either — its module doc is updated to point at this flag instead of claiming the look is unimplemented.
- **`mikui-native`: native macOS menu bar + tray icon via hand-written Objective-C FFI (#555).** New crate, zero external dependencies (no `muda`, no `tray-icon`, no `objc2`, no `cacao`) — raw `objc_msgSend` (transmuted per call site to the exact signature needed, never called as a Rust variadic, which would be wrong on arm64), manual `objc_getClass`/`sel_registerName` lookup, and explicit retain/release. A platform-agnostic model (`MenuBar`/`Menu`/`MenuEntry`/`MenuItem`/`StatusItem`, fully unit-tested on every target) is turned into real `NSMenu`/`NSMenuItem`/`NSStatusBar`/`NSStatusItem` objects by `install_menu_bar`/`install_status_item`; a non-macOS stub backend makes both documented no-ops so caller code never needs its own `cfg(target_os = "macos")`. One hand-registered Objective-C class, shared as every menu's `delegate` and every item's `target`/`action`, routes clicks (`tag` → id) into a process-wide queue `poll_actions` drains — not host callbacks reached directly from AppKit's own dispatch stack. A top-level menu titled exactly `"Window"` is additionally wired via `NSApplication.setWindowsMenu:` so macOS auto-populates the live open-window list. Traffic-light buttons (close/minimize/zoom) needed no work at all — any real `NSWindow` already gets them for free; custom inset repositioning stays out of scope pending upstream winit support (#4466). Verified against real AppKit via a `harness = false` integration test (libtest doesn't run on the real main thread AppKit requires): real `NSMenu`/`NSMenuItem` structure, title round-trips, delegate identity, `windowsMenu` wiring, and a real `performActionForItemAtIndex:` dispatch landing in `poll_actions` end to end. New `examples/native-menu-tray` demonstrates the crate against a plain `winit` window (disabling winit's own default menu via `EventLoopBuilderExtMacOS::with_default_menu(false)` first, since it would otherwise install itself from `applicationDidFinishLaunching:` and silently replace this crate's own menu the moment it runs).
- **`ThemeMode::System` now follows the real macOS appearance in `mikui-wgpu` (#555).** `mikui_core::theme::ThemeMode::resolve_dark` is a new pure resolver (`Light`/`Dark` ignore the platform signal; `System` reads it, falling back to light with no signal — matching #549/#550's light-first default) that each backend's own platform event can funnel through instead of duplicating the fallback logic (`mikui-web`'s existing `matchMedia` resolution already matched this shape). `mikui-wgpu::WgpuApp` gains a `theme_mode` field (`Light` by default, never `System` — an unasked-for OS-follow on launch would silently flip every existing app on a dark Mac) and `theme_mode()`/`set_theme_mode()`: `System` resolves immediately from the real window's `winit::window::Window::theme()` and then stays in sync via `WindowEvent::ThemeChanged` for as long as `System` stays active. An explicit `set_theme`/`toggle_theme` (the existing F6 keybinding) leaves `System`, so the next OS appearance change can't silently clobber a user's explicit pick — mirroring `mikui-web`'s `WebApp::set_theme_mode`'s own explicit-choice-wins contract.

- **Independent per-area console scroll focus for nested/sibling `ScrollArea`s (#345).** #337 routed PageUp/PageDown to a single global page cursor every top-level `ScrollArea` in the tree paged through in lockstep — fine for the common one-`ScrollArea` case, wrong once a tree has more than one: two siblings used to advance together, with no way to reach a later page of one without also paging every other. `ConsoleApp` now tracks one page per top-level `ScrollArea` (`scroll_pages`, keyed by that area's own runtime tree `NodeId`) plus a `focused_scroll_area: Option<NodeId>` PageUp/PageDown route to exclusively; `ConsoleApp::clamp_all_scroll_pages` keeps every tracked area's page in range against its own content (and prunes an entry whose area no longer exists), not just the focused one. Review follow-up: an interim cut keyed both by the area's *ordinal* tree-walk position instead (a plain `Vec<usize>`/`usize`), which broke the moment a sibling `ScrollArea`'s position among its siblings changed, whether by removing an earlier one or reordering them directly (`AppTree::reorder_children`) — every area after the shift point silently started answering for the wrong area (reproduced directly both ways: focus area B, advance its page, then either remove an unrelated earlier sibling or reorder the siblings outright — B's own page silently reset while whichever area now occupied B's old ordinal slot inherited B's advanced page *and* its focus). Keying by each area's own `NodeId` instead means removing or reordering an unrelated sibling never touches another area's own tracked state at all. Scroll focus extends the console's existing unified selection cursor rather than living beside it as an unrelated concept: every `Selectable` (and `ConsoleMenuItem`) now carries `scroll_area: Option<NodeId>`, the top-level `ScrollArea` it lives inside (`None` outside every one), and `Mikui::sync_focused_scroll_area` moves scroll focus there whenever Up/Down/Left/Right navigation lands the cursor on one — so arrow-key navigation and PageUp/PageDown never disagree about which area is "current." New Tab/Shift-Tab bindings (`ConsoleApp::focus_next_scroll_area`/`focus_prev_scroll_area`, both wrapping, now driven by the tree-walk-ordered list of area ids rather than a bare count) cycle focus explicitly, independent of the cursor — the only way to reach a `ScrollArea` with no interactive controls of its own (e.g. a scrollable text/log pane). `Line::ScrollIndicator` gains an `area: NodeId` field — its own stable identity, not a cached "am I focused" flag; `render()` decides the `> `/`  ` leading marker (the same legible-without-color convention `Line::MenuListItem` already uses for the selection cursor) by comparing `area` against the live `ConsoleApp::focused_scroll_area()` fresh on every render, exactly how `Line::Button`/`Line::MenuListItem` already decide "is this one selected" rather than baking it into the `Line` — an earlier cut of this feature cached a `focused: bool` directly on `Line::ScrollIndicator` instead, which went stale (the `>` marker stuck on the old area) whenever focus changed via Tab or arrow-key focus-follow without a `build_layout()` rebuild in between, since neither of those mutate anything `build_layout()` would otherwise need to re-walk for. The footer's hint grows a `Tab: Switch area` entry once `scroll_area_count > 1`, but only when it fits: the new `footer_instructions` free function builds the whole footer line width-aware against the terminal's actual column count rather than assuming unlimited width — an earlier cut spliced the hint in unconditionally, which on the common 80-column terminal grew the line to 96 columns and auto-wrapped it onto the next row, scrolling the whole screen on every redraw. The hint is now omitted whenever including it wouldn't fit, and the whole line is hard-truncated to the terminal's width as a last-resort safety net besides. Every `Selectable` also gains a persistent `SelectableId` (`Selectable::id`) — a `Button`/`TextField`/`Toggle`/`Slider`/`SegmentedSelect`'s own runtime tree `NodeId`, or for a `MenuList` item (which has no `NodeId` of its own) its owning menu's `NodeId` paired with its index — because `Mikui::build_layout` used to re-find the selected control after a rebuild by clamping its old *positional* index back into range, which broke whenever an *unrelated*, earlier `ScrollArea` paged: that changes how many lines/controls it contributes to the flattened list, shifting every later control's position even though nothing about its own area changed, so a selection could silently jump onto a different control several rows away. An interim fix tried a recomputed traversal ordinal (`stable_order`) instead of a raw index, which only traded one recomputed-identity bug for another: removing *any* control anywhere in the tree, even one on a hidden page of a different area, reassigned every later control's ordinal, so a selection could still land on the wrong control. `build_layout` now re-finds the previously-selected control by its tree-node identity instead, which is immune to both — neither an unrelated area's pagination nor an unrelated tree mutation elsewhere changes a control's own `NodeId`. Round 3: when the exact control genuinely isn't in the rebuilt list at all because it paged *itself* out of view, falling straight through to a plain index clamp had no notion of *which* area that index pointed into, and could (reproduced directly) land the selection in a completely different, unrelated area; `build_layout` now prefers any visible control still inside the *same* `ScrollArea` first, only falling through to the plain clamp once that area has nothing selectable either (no interactive controls at all, or the area itself is gone). `ScrollWindow` (and the `walk_tree`/`walk_children`/`push_scroll_area_lines` plumbing under it) now carries a per-area `pages: &[(NodeId, usize)]` alongside its original single `page`/`page_lines` fields, falling back to `page` for any area id not present in `pages` — every pre-#345 single-area (or no-area) call site keeps working unchanged. Out of scope per the issue: `mikui-wgpu`/`mikui-web` `ScrollArea` behavior (unaffected — #335 owns wgpu's own per-area drag/keyboard/gamepad routing separately) and `ScrollArea`-inside-`ScrollArea` nesting semantics, which still render transparently as before (#337 round 2).

- **Double/triple-click word/whole-value selection in `mikui-web`'s canvas `TextField` (#574), the follow-up #571 itself deferred.** Ports `mikui-wgpu::WgpuApp`'s #571 click-count tracking onto `canvas::CanvasApp::on_pointer_down` — `last_text_field_press` (now keyed on this backend's `now_ms()` milliseconds rather than `std::time::Instant`, unavailable on `wasm32-unknown-unknown`) advances a capped-at-3 click count for a press within the same 500ms/4-logical-px double-click interval/radius on the same field. A 2nd click selects the word (or non-word run) under the pointer via the shared, backend-neutral `text_field_word_click_hit` + `word_range_at` pair #571 added; a 3rd selects the field's entire value. Neither begins a drag the way a plain click's `begin_text_field_drag` does. Also ports #571's own follow-up fix: a new `text_field_click_gesture` token, independent of `text_field_drag`, keeps a double-/triple-click's field focused (and its selection intact) when the release lands outside the field — now also pointer-captured on press so that release reaches `on_pointer_up` even when it lands outside the `<canvas>` element entirely.

- **Selector-based interaction driver exposed over C/Python FFI (#592,
  FFI exposure of #577).** `mikui_runtime::interact`'s `Selector`/
  `resolve`/`press`/`set_value`/`set_focus` shipped Rust-only in #577;
  `mikui-c` now exports `mikui_app_resolve`/`_press`/`_set_value`/
  `_set_focus` over a `repr(C)` `MikuiSelector` (`kind` is a plain
  `c_int` + `MIKUI_SELECTOR_*` constants, mirroring `MIKUI_BUTTON_*`'s
  own "never a native enum across the FFI boundary" precedent, not a
  real `enum`), and `mikui-py` exposes the same four operations as
  `App` methods taking a new `Selector` pyclass with one static
  factory per variant (`Selector.label`/`.placeholder`/`.class_`/
  `.id`). `bindings/cpp/mikui.hpp`'s hand-written C++ wrapper gets a
  matching `mikui::Selector` class and `App::resolve`/`press`/
  `setValue`/`setFocus`. **Breaking (pre-1.0):**
  `mikui_runtime::interact::press`'s return type changed from
  `Result<RuntimeCtx, InteractError>` to
  `Result<PressOutcome, InteractError>` (`PressOutcome { action,
  ctx }`) — neither FFI binding ever registers a *local* closure
  (`ActionRegistry::fire` alone can't reach a binding's own foreign
  callback table), so `press` now hands back the fired `ActionId` and
  each binding finishes dispatch itself through the same
  `invoke_foreign_callback`/`invoke_callback` path `fire_action`
  already uses. `MikuiErrorCode` also gained five additive variants
  (`MikuiSelectorNotFound`/`MikuiSelectorAmbiguous`/
  `MikuiWrongNodeKind`/`MikuiNodeDisabled`/`MikuiNoAction`, values
  5–9) mirroring `ResolveError`/`InteractError` one-to-one, so a C
  caller can branch on *why* an interact call failed instead of
  string-matching `MikuiResult::message`; values 0–4 are unchanged.
  `mikui_app_text_field_child`/`App.text_field_child` were also added
  to both bindings — the load-bearing minimum needed to construct a
  `TextField` node at all through either FFI surface, so
  `set_value`/`set_focus` have something to test against.

### Added
- **A node can now carry a static per-node transform — rotation, uniform
  scale, and opacity — independent of any animation system (#267).**
  `Node` gains a `transform: Transform` field; `AppTree::set_rotation`/
  `set_scale`/`set_opacity` follow #177's no-op-on-equal, no-per-frame-
  allocation setter contract, so a host can drive a rotation from live
  state every frame (e.g. a needle-style indicator) with no interpolation
  and no allocation. `mikui-wgpu` applies rotation/scale/opacity on the
  CPU side for the triangle (`Quad`/`Text`/`Icon`), `Image`, and `Shadow`
  render lanes — no shader change for rotation/scale on the triangle/Image
  lanes, a one-line `image.wgsl` fragment multiply for `Image`'s opacity.
  A `Quad`'s opacity is applied to the fragment shader's own *final*
  composited alpha (both the plain-fill and the combined fill+stroke
  case), not pre-multiplied into `color`/`stroke_color`'s own alpha —
  pre-multiplying is only exact for a plain fill; a combined fill+stroke
  quad's "stroke over fill" compositing is non-linear in its two input
  alphas, so scaling them independently before compositing does not scale
  the result by the same factor. **Review follow-up, eight more bugs:**
  (1) a sharp-cornered (zero-radius) `Quad`'s fill and stroke used to draw
  as separate hard-edged geometry sharing the fill's own outer boundary —
  two independently alpha-blended draws of that shared border compounded a
  node's opacity instead of applying it once (opaque fill+stroke at
  opacity `0.5` read border alpha `0.75`, not `0.5`, while the fill-only
  interior stayed correct). Fixed by routing the zero-radius-*with-stroke*
  case through the same combined fill+stroke SDF shape the rounded case
  already used (the SDF math degenerates exactly to a sharp box at radius
  `0`, so no shader change is needed) — a zero-radius *fill-only* `Quad`
  has no second draw to overlap it, so it keeps the cheap hard-edged path.
  (2) a rounded `Quad`'s (or now, a stroked sharp-cornered one's) AA
  feather needs real geometry past its true edge to shade — a fixed
  1-logical-pixel margin baked in *before* the active transform's own
  scale (and device pixel ratio) is applied to the vertex position. A
  scaled-down node (or a sub-`1.0` device pixel ratio, e.g. a zoomed-out
  browser tab) shrinks that already-fixed margin right along with the
  shape, so a pixel just past the true edge that should still get real
  partial coverage can end up with no rasterized geometry at all — not a
  quantization error, a hard, silent clip of real coverage (at scale
  `0.25`, a pixel that should read ~15–20% coverage was fully omitted).
  Fixed by sizing the margin as `1.0 / (device_pixel_ratio * node_scale)`
  (floored at the original `1.0`, so nothing shrinks below what every
  pre-#267 caller already shipped), threaded into tessellation alongside
  the `transform` that already reaches `gui_vertices`. `render::shadow`'s
  own analogous device-pixel-ratio-only margin had the identical gap for
  the same reason and gets the same fix. (3) `image.wgsl`'s per-fragment
  rounded-corner AA had the same fixed-local-unit problem as (2), but in
  its coverage ramp's *width* rather than its geometry padding — `Image`'s
  SDF clip has no separate padded geometry at all (the textured quad
  already covers its own bounding box), so the symptom was different: a
  scaled-up node blurred its rounded corners outward (a pixel a couple of
  screen pixels past the true scaled edge still read partial coverage,
  visibly blurry on an enlarged image) and a scaled-down one narrowed the
  ramp down into a near-hard alias (a sub-screen-pixel-wide transition,
  visibly jagged) instead of a smooth ~1px fringe either way. Fixed the
  same way `ui_triangles.wgsl`'s `quad_color` already measures its own
  feather (#496): `fwidth(local_pos)` gives the real local-units-per-
  screen-pixel ratio at each fragment, so dividing the signed distance by
  it before the ramp keeps the transition pinned to ~1 screen pixel
  regardless of scale or device pixel ratio — no CPU-side change, since
  `local_pos`/`rect_size` already stay in the box's own unscaled local
  space for the SDF's sign test to stay correct under rotation.
  (4) `tessellation.rs`'s public, documented ADR-0006 "escape hatch"
  (`tessellate_scene`/`tessellate_scene_with_text`/`tessellate_primitives`/
  `WgpuRenderer::tessellate`) used to skip `Primitive::PushTransform`/
  `PopTransform` outright, so a host calling it directly on a transformed
  scene always got back full-size, untransformed geometry — a real
  divergence from what the real GPU dispatchers draw for the identical
  scene (a quad inside a `set_scale(node, 0.0)` scope rendered at its full
  original size instead of collapsing). Fixed by giving this entry point
  its own internal transform stack, driven through the same
  `render::apply_transform_primitive`/`apply_clip_primitive` the real
  dispatchers already use, so composition order can't drift between the
  two paths. `GuiTriangle` gains `local_points` (the pre-transform
  coordinates `QuadAA`'s SDF test reads — kept exact under rotation,
  since baking the transform into `points` never touches this field) and
  `opacity` (carried separately from `color`/`stroke_color`, for the same
  non-linear-FillStroke-compositing reason as the base feature's own
  opacity field, above); `points` itself becomes the final, already-
  transformed position a host can rasterize directly, with no further
  transform step of its own needed. A `PushClip`/`PushSelectionPass`
  pushed inside this entry point's own active transform scope now maps
  its rect through that transform before narrowing, matching
  `apply_clip_primitive`'s own axis-aligned-bounding-box precision under
  rotation, and exact under a pure scale — clipping against the stale,
  untransformed rect (an earlier cut of this fix) narrowed correctly only
  for a clip pushed *inside* the same scope it bounds, and silently wrong
  for the common "ancestor `ScrollArea` clip around a scaled child"
  shape. (5) A tree's root node accepted `set_rotation`/`set_scale`/
  `set_opacity` (they operate on any `NodeId`, root included — no
  special-case excluded it) but the root's own transform was never
  actually applied on any of the three backends: `mikui-wgpu`'s walker
  started painting from `root.children` directly, bypassing the
  push/pop transform bracket every other node goes through;
  `mikui-web`'s `render_tree` built its top-level wrapper `<div>` with no
  transform applied to it at all; `mikui-console`'s cascade always seeded
  at opacity `1.0` regardless of what the root itself carried. Fixed on
  all three: the wgpu walker now brackets the root's own `walk_children`
  call exactly like `walk_node` does for any other node, pivoting on the
  viewport's own center (the root never has a laid-out rect of its own to
  center on instead — same CSS `transform-origin: 50% 50%` default the
  web backend already assumes); the web backend applies `transform_css`
  to the wrapper itself, through the same merge-not-replace helper
  (`merge_style`, newly extracted from `render_node`'s own inline logic so
  the merge rule itself can be unit tested natively) that already protects
  a `NodeKind::Custom` element's own inline style; the console backend
  seeds its cascade with the root's own `transform.opacity` instead of a
  hardcoded `1.0` (rotation/scale stay the documented no-ops they always
  were there).
  (6) On `mikui-web`, CSS `transform` (`rotate()`/`scale()`) is a
  documented no-op on a non-replaced *inline* box — the built-in `"badge"`
  `<span>` has no `display` rule of its own in either `DEFAULT_COMPONENT_
  CSS` or the browser's UA stylesheet, so `set_scale(badge, 0.0)` left it
  rendering at full size regardless of what the inline `style` string said
  (`opacity` has no such restriction, so it was unaffected). The first fix
  shipped for this (reading the element's resolved `display` via
  `getComputedStyle` and patching it when literally `"inline"`) was never
  actually exercised in a browser and turned out to be dead code:
  `render_node`/`render_tree` build every element while it is still fully
  detached from `document`, and per the CSSOM spec `getComputedStyle` on a
  detached element returns an empty declaration, so the `"inline"` check
  could never fire. Replaced with a connection-independent check — the
  element's own tag name (`is_naturally_inline_tag`, checked against the
  HTML tags whose UA-default `display` is non-replaced inline: `span`,
  `a`, `label`, …) — paired with a single idempotent CSS rule
  (`ensure_transform_fallback_stylesheet`) that forces
  `display: inline-block` only through the cascade, never by touching the
  element directly. That rule is wrapped in a named layer
  (`@layer mikui-transform-fallback`) and always *prepended* as `<head>`'s
  first child, so its layer is always the earliest-declared one regardless
  of whether this runs before or after a host's own CSS loads — losing to
  any other named layer a host declares later (including
  `DEFAULT_COMPONENT_CSS`'s own `@layer mikui-defaults { :where(.toggle) {
  display: inline-flex; } }`) and to any unlayered host rule (e.g. a plain
  `.badge.parity-badge { display: inline-flex; }`), while still beating
  the browser's own UA stylesheet default when nothing else targets the
  element. Verified for real in headless Chrome
  (`wasm-pack test --headless --chrome`), not just compiled: the badge
  rotation/scale bounding-box tests and the `.toggle`/flex-`View`
  non-regression tests in `crates/web/tests/transform_attrs.rs` all pass
  against a live DOM, and a negative control (the marker attribute
  temporarily disabled) confirmed both badge tests genuinely fail without
  the fix, rather than passing on some coincidental `.badge` rule
  elsewhere — `styles.css` has no `.badge` selector at all. (7) On `mikui-
  console`, the cascaded opacity `walk_children` already computed correctly
  for every node was only ever consumed by `Text`/`Image`'s own `Line::
  Dimmed` wrapping — a `Button`, `TextField`, `Toggle`, `Slider`,
  `SegmentedSelect`, `MenuList` item, `Badge`, and a `Card`'s own border
  chrome all stayed fully bright under a faded ancestor. `CardTop`/
  `CardBottom`/`Badge`/`ScrollIndicator` now go through the same `Line::
  Dimmed` wrapping `Text`/`Image` always did. The `Selectable`-indexed,
  interactive rows (`Button`/`TextField`/`Toggle`/`Slider`/
  `SegmentedSelect`/`MenuList` items) can't be wrapped the same way —
  `render()` reads them back through the live cursor by index, and
  `push_scroll_area_lines`'s own pagination remap only knows how to re-home
  a bare `Line::Button(i)`/etc., not one nested inside a `Dimmed` — so each
  one's own `Console*` struct gained a `dimmed: bool` field instead,
  composed into the final styled content via a new `dim_if` helper at each
  `render()` call site, the same way `Line::Dimmed`'s own unwrap chains
  `.dim()` onto a simple line's styling. **Review follow-up, bug 7 round
  2:** wrapping `Badge` in `Line::Dimmed` was itself a regression, not a
  fix — `render()`'s `Line::Dimmed` arm styles its inner line through
  `simple_line_styled_content`, which returned `None` for `Line::Badge`
  (every other interactive/structural variant's answer, since those are
  never actually wrapped), so a faded badge didn't just render undimmed,
  it vanished outright, and `render()`'s `if let Some(styled)` skipped the
  `current_row` advance along with it, shifting every line below it
  upward. Before this bug (7) round even existed, an undimmed `Badge`
  always rendered fine through `render()`'s own direct call to
  `badge_styled_content`, so this was strictly worse than doing nothing.
  Fixed by routing `Line::Badge` through `simple_line_styled_content` too
  (calling the same `badge_styled_content` that direct call used), so it
  renders — dimmed or not — exactly like `Text`/`Image` already did.
  **Review follow-up, bug 7 round 3:** wrapping `ScrollIndicator` in
  `Line::Dimmed` turned out to be the same regression a second time, on a
  different consumer — `Mikui::has_scroll_area()` detected a `ScrollArea`
  by scanning the console's flattened layout for a bare
  `Line::ScrollIndicator`, a shape that never occurs once the indicator is
  wrapped in `Line::Dimmed`. A text-only `ScrollArea` faded to, say, `0.5`
  (on itself or an ancestor) made `run()` think there was no scroll area
  at all, take the "nothing to page through" early return, render only
  the first page, and exit — every later page became completely
  unreachable. Fixed by having `has_scroll_area()` read
  `ScrollStats::scroll_area_count` straight from `walk_tree`'s own return
  value (now cached on `Mikui` by `build_layout`) instead of pattern-
  matching a `Line` variant at all — immune to however many layers of
  wrapping get added on top of `Line::ScrollIndicator` in the future.
  **Review follow-up, bug (8) (`mikui-wgpu`, a #513/#267 interaction, not
  another bug-7 round):** `render_scroll_area`'s own
  `reinset_hairline_dividers_to_rounded_corners` (#513) re-insets a
  full-width hairline divider that lands inside the container's rounded-
  corner band — but it measured that proximity against the divider's
  pre-transform `Primitive::Quad.rect` alone, never the real on-screen
  position a `Primitive::PushTransform`/`PopTransform` scope (#267) around
  it actually renders at. A `ScrollArea.h-48.w-80` with one
  `Text.text-sm.py-2.border-t` row — its own top-flush `border-t` divider
  lands inside the top corner band even with no scroll offset at all, so
  #513's mechanism trims it either way — scaled to `0.5` moves that
  divider's real, transformed position well clear of the corners, but the
  stored `rect` still got clipped by ~14px (reproduced exactly: trimmed
  from `318` to `304` local pixels) as if nothing had moved. Fixed by
  tracking an `ActiveTransform` across the `PushTransform`/`PopTransform`
  markers in the same primitive slice this function already scans,
  testing proximity against `Affine2::transform_rect_bounds` of the
  transformed footprint instead of the raw local `rect`, and — when a
  genuine trim is still needed under an active *pure scale* — mapping the
  trimmed edges back into local space by dividing back out the uniform
  scale factor, so whatever reads `rect` later (vertex generation, which
  re-applies the same transform on top) lands in the right place. Gated to
  skip (leave untouched) a divider under any active *rotation* instead of
  approximating it: an advisor review caught that naively dividing back
  out `a`/`d` either divides by zero at a clean 90° rotation or silently
  drops the real trim amount at another angle, since a rotation mixes the
  x/y axes and the whole "distance from a straight edge" premise this
  function is built on stops describing the divider's real shape once
  rotated. **Disclosed, not fixed:** a rotated divider is simply left
  untouched rather than corner-inset at all — the same documented
  rotated-clip gap above (a GPU scissor can't itself rotate) already
  means a `ScrollArea`'s rounded-corner clip is only exact under a pure
  scale, so a rotated divider bleeding past the (already-approximate)
  rounded chamfer is a narrower instance of a gap this PR discloses
  elsewhere, not a new one.
  **Disclosed, not fixed (unrelated to any of the eight bugs above,
  pre-existing, out of this round's scope):** a
  default-themed `Card`'s `slug`-feature chrome (#141) pushes its fill and
  border as two separate `PlacedVectorPath`s whose outer contours
  coincide exactly — if that lane's own coverage test applies independent
  per-path AA at that shared boundary, the same double-composite class of
  bug could apply there too, just on the Slug/vector2d-wgpu lane instead
  of `ui_triangles.wgsl`; `tessellation::push_text_cell`'s bitmap-text glow
  halo likewise draws fully underneath its own opaque core, which can
  read a few percent brighter than intended for a semi-transparent glyph
  edge pixel. Neither was named by this round's review, both predate
  #267, and neither is a `Quad`-lane bug. The opt-in `VectorPath`/Slug-glyph lanes
  (used by `slug`-feature text and a default-themed `Card`'s own
  fill/border) now apply rotation and uniform scale too, not just opacity
  — review follow-up: since `slug` is a default feature, the earlier cut of
  this PR left rotation/scale broken for mikui's *own default
  configuration* (`set_scale(card, 0.0)` left a Card's fill/border fully
  visible while only its shadow/bitmap children collapsed; rotation
  likewise separated a Card's chrome from its contents and left Slug text
  fixed in place). `VectorPath`/`PlacedStroke` fold the active rotation
  straight into the path's own local `VectorPath::transform` (re-encoded
  fresh every frame, so this needs no new adapter capability); a
  pre-encoded Slug glyph blob has no such per-frame hook, so it instead
  gained a new `rotation` field threaded through to a small `slug.wgsl`
  vertex-shader change (`GpuGlyph`'s previously-always-`0.0` pad float).
  Both lanes also now skip a primitive/glyph outright once the active
  transform's own scale factor collapses toward zero, rather than feeding
  a near-zero divisor into the shader — gated on the transform's own
  factor, not the combined placement scale, so an untransformed call site
  can't change behavior for a pre-existing glyph/path whose own placement
  scale happened to already be tiny. A Slug glyph's small-text
  baseline-snap threshold now scales with the active transform too, so a
  node-scaled-up small font stops snapping and a scaled-down large one
  starts. A clip (`ScrollArea`/`TextField`) pushed inside
  an active rotation/scale scope now narrows against the *transformed*
  box, not a stale untransformed one — exact under a pure scale; under
  rotation, the tightest axis-aligned bounding box, since a GPU scissor
  can't itself rotate (so a rotated clip's content can still paint into
  the bounding box's corners, and a `TextField`'s selection passes split
  along that same looser bound). `mikui-web` sets rotation/scale/opacity
  as an inline CSS `transform`/`opacity` style, merged into (never
  replacing) whatever inline style a `NodeKind::Custom` renderer's own
  element already carries — note the CSS path also composites a
  transformed subtree's opacity as one group (CSS semantics), while
  `mikui-wgpu` multiplies each primitive's own alpha independently, so
  overlapping children under partial opacity can render differently
  between the two backends. The inline opacity is a `calc(var(--mikui-
  disabled-opacity, 1) * …)` expression, not a plain number (review
  follow-up): an inline `style` always outranks a class/pseudo-class rule
  in CSS specificity, so a disabled `Button`/`TextField`'s own CSS dim
  (`styles.css`'s `button.btn:disabled`/`.text-field:disabled`, which now
  set that same custom property rather than `opacity` directly) would
  otherwise be replaced outright by `set_opacity` instead of composing
  with it — nudging a disabled control's opacity from `1.0` to `0.99` used
  to render it *more* opaque than its disabled dim alone, and restoring
  `1.0` made the dim vanish entirely. `mikui-console` dims a `Text`/`Image` row
  (`crossterm::Attribute::Dim`) when the *cascaded* opacity of a node and
  all of its ancestors drops below `1.0` — its only representable piece of
  the primitive; rotation/scale have no terminal-native equivalent. Nested
  transforms cascade the same way nested CSS `transform`s do, on every
  backend. Scope not built in this PR (documented, not hidden):
  `transform-origin`/pivot customization, hit-testing under transform,
  rotation/scale for the opt-in `Backdrop` lane, `Backdrop`'s opacity (its
  pipeline draws with blending disabled entirely, a real pipeline change
  unlike the other lanes' plain color multiply), and per-field mutation
  setters in the C/Python bindings (which expose no per-field setters for
  any property today, not just this one).
- **`Badge` finished to 3/3 backends (#580, P0 of the shadcn/ui coverage
  review, #276/#577).** `mikui-wgpu`'s `"badge"` `NodeKind::Custom` node
  (`bridge::builtins::BadgeRenderer`, #192) had no `mikui-web`/
  `mikui-console` counterpart — a declarative `Badge` only ever rendered on
  wgpu. `mikui_core::components::Badge` is now the cross-platform builder
  (`.variant(BadgeVariant::...)`/`.size(BadgeSize::...)`/`.class(...)`),
  lowering to that *exact same* `"badge"` schema (`label`/`variant`/`size`)
  rather than a new mechanism, so `examples/atoms-on-wgpu`'s existing
  `tree.push_custom(parent, "badge", json!({...}), "")` call sites and
  `BadgeRenderer` are unchanged. Like `MenuList` (#580's own template),
  `Badge` lowers through `NodeKind::Custom` rather than a dedicated
  `NodeKind` variant — `NodeKind` is not `#[non_exhaustive]`, so a new
  built-in variant would break every backend's exhaustive match; `Custom`
  is the designated extension point (`NodeKind`'s own doc, `MenuList`'s).
  No new `mikui-core::headless` module: a badge is non-interactive
  (construction-time data only), so there is no interaction state to
  extract. `mikui-web` special-cases `"badge"` in `render_node` (ahead of
  the `WebRendererRegistry` dispatch, so it can merge the author's own
  `class` the way `.card`/`.scroll-area` do) and emits a `<span
  class="badge badge-{variant}[ badge-sm]">`; variant/size color recipes
  are an application-level CSS concern, same as `.btn`/`.btn-{variant}`.
  `mikui-console` adds a non-interactive `Line::Badge` row (no
  `Selectable` — same as `Line::Image`'s own stub), rendered as a
  `(label)` chip colored by variant (filled for `Default`/`Destructive`/
  `Secondary`, plain for `Outline`/`Ghost`, underlined blue for `Link`).
  Dialog, Toast, Tooltip, and Menu/Dropdown — the rest of #580's P0 tier
  — need #271's shared overlay/dismissal contract first (the issue's own
  "coordinate with that issue" note) and are deferred to follow-up
  issues. Switch/Toggle, Slider, and Toggle Group (segmented select) are
  all finished to 3/3 backends in this same PR (see the entries below)
  — Slider and Toggle Group had headless (`mikui_core::headless`) logic
  and standalone wgpu scene-primitives already, but — unlike
  `Badge`/`Dot`/`Tooltip` — no `AppTree`/
  `NodeKind::Custom` wiring on any backend yet (wgpu included), so
  finishing them is new tree-integration work on all three backends, not
  a web/console backfill of an existing wgpu schema.
- **`Switch`/`Toggle` finished to 3/3 backends (#580).** Unlike `Badge`,
  this is a new schema, not a backfill: `mikui-wgpu`'s
  `components::toggle` scene primitive and `mikui_core::headless::Toggle`
  state machine predate this issue, but neither had *any* `AppTree`
  wiring on *any* backend — a host had to paint the primitive and drive
  the headless type by hand. `mikui_core::components::Toggle` is now the
  cross-platform builder, lowering to a new `"toggle"`
  `NodeKind::Custom` node (`label`/`checked`/`disabled`, plus two
  fixed-outcome actions — `on_check_action`/`on_uncheck_action` —
  registered only if `.on_change(...)` was set, the same "bake the
  outcome into the registered closure" trick `MenuList::on_select` uses
  per item, generalized to a boolean's two possible values: a fired
  `ActionRegistry` closure takes no live value, so there is no way to
  thread a freshly-computed `bool` through a single action). The single
  place a transient `headless::Toggle` actually runs is the new
  `mikui_core::components::toggle::activate(tree, id)` — flips `checked`,
  writes it back via `AppTree::set_custom_props`, and returns whichever
  action matches the new value. Every backend's activation path calls
  only this: `mikui-console`'s `activate_selected` special-cases
  `Selectable::Toggle` (it never has a precomputed action, since the real
  one isn't known until `activate` runs) and renders a `[x] label`/
  `[ ] label` row; `mikui-wgpu` paints the existing track/thumb primitive
  and registers a `HitTestEntry` whose `action` is always `None` for the
  same reason. Both `WgpuApp::fire_action` and `mikui-web`'s own
  `wgpu`-registry-backed canvas mode (`CanvasApp::fire_action`, same
  `WgpuRendererRegistry` and thus the same gap) route a dynamically-
  activated Custom node (currently just `"toggle"`) through one shared
  `mikui_wgpu::dispatch_custom_click(tree, node)` helper instead of two
  hand-copied `is_toggle` checks that could only ever drift apart —
  `cursor_for_hit` delegates to the same `is_dynamically_activated_custom`
  predicate so the "clickable" cursor can never disagree with what a
  click actually does. `mikui-web`'s ordinary
  DOM mode is the one exception, rendering a real
  `<input type="checkbox" role="switch">` and leaning on the browser's
  native click-to-flip semantics (the same "native primitive" choice
  already made for `TextField`/`ScrollArea`), but still calls `activate`
  from its `onchange` handler to keep the tree's `checked` prop and
  `on_change` firing in lockstep. `activate` always writes the flipped
  `checked` back to the tree even when the click's direction has no
  `on_change` registered (it only returns `None` for firing, not for
  whether anything changed) — `mikui-console`'s `activate_selected` and
  `mikui-wgpu`'s `fire_action` both rebuild/mark-dirty unconditionally in
  that case too, so a handler-less toggle still redraws correctly rather
  than going stale until some unrelated action happens to trigger a
  rebuild. `mikui-wgpu`'s scene primitive now also paints a non-empty
  `label` via the new `components::toggle_with_label` (to the right of
  the track, via the existing `components::label`/`Scene::text`
  primitive), widening the `HitTestEntry` to cover the label too —
  matching the web backend's `<label>` wrapper, where clicking the text
  also flips the control; `walker::measure_custom` reserves the extra
  layout width for it ahead of render time (an approximation, pending
  real glyph measurement — same caveat `slider_with_label` already
  documents, #182). Slider and Toggle Group are also finished to 3/3
  backends in this same PR (see the entries below); Dialog/Toast/
  Tooltip/Menu-Dropdown remain blocked on #271.
- **`Slider`/`SegmentedSelect` ("Toggle Group") core lowering layer
  (#580).** Same from-scratch, three-backend tree-integration shape
  `Toggle` needed — `mikui-wgpu`'s `components::slider`/
  `components::segmented_select` scene primitives and
  `mikui_core::headless::{Slider, SegmentedSelect}` state machines
  predate this issue, but neither had *any* `AppTree` wiring on any
  backend. This entry covers the shared `mikui-core` half; per-backend
  rendering/interaction wiring (console, wgpu, web) lands in the entries
  below. `mikui_core::components::Slider` lowers to a new `"slider"`
  `NodeKind::Custom` node (`min`/`max`/`step`/`value`/`disabled`, snapped
  through the headless builder's own degenerate-input guards at
  construction time). `mikui_core::components::SegmentedSelect` lowers
  to a new `"segmented_select"` node (`options`/`selected`/`disabled`,
  plus one fixed-outcome `option_actions[i]` `ActionId` per option,
  registered only if `.on_change(...)` was set — the same "bake the
  outcome into the registered closure" trick `Toggle`/`MenuList::
  on_select` use, generalized from two outcomes to N since the option
  count is fixed at construction time).
  `mikui_core::components::segmented_select::{select, select_next,
  select_previous}` are the single place a transient
  `headless::SegmentedSelect` actually runs (mirrors `toggle::activate`:
  always writes `selected` back via `AppTree::set_custom_props`
  regardless of whether the selection actually moved, and returns the
  matching `option_actions` entry only when it did — a backend always
  marks dirty on its own regardless of the return value, so a click/key
  press that lands on the already-selected option still redraws).
  `Slider` has **no** `on_change`/payload-carrying callback at all — the
  same scope decision `TextField`'s own doc already makes:
  `ActionRegistry` actions take no live value, so a continuous value
  (unlike `SegmentedSelect`'s fixed, small option count) has no "one
  action per outcome" trick to fall back on. `mikui_core::components::
  slider::{set_value, set_fraction, increment, decrement,
  page_increment, page_decrement, jump_to_min, jump_to_max}` write the
  new value straight to the tree's `value` prop; any code holding the
  `NodeId` reads it back directly, the same way `TextField`'s value
  already is. **Prelude rename (breaking):** `mikui_core::prelude`'s
  headless `Slider`/`SegmentedSelect`/`SegmentedSelectBuilder`/
  `SliderBuilder` plain names collided with these new cross-platform
  component names — the headless ones are now `HeadlessSlider`/
  `HeadlessSegmentedSelect` (their `*Builder` names are unchanged),
  matching the `Button as HeadlessButton`/`Toggle as HeadlessToggle`
  precedent the prelude already uses for every other component that has
  both a headless and a cross-platform name.
- **`SegmentedSelect` finished on `mikui-wgpu` (#580/#598).** New
  `bridge::builtins::SegmentedSelectRenderer` (`"segmented_select"`)
  paints the existing `components::segmented_select` primitive and
  registers exactly *one* whole-track `HitTestEntry` — unlike `Toggle`'s
  entry-per-node (there's only one possible outcome to resolve), N
  per-segment entries would each collapse to the same `ClickHit::node`
  with no way to tell them apart. `pointer::dispatch_custom_click` now
  takes the matched entry's `rect` and the release cursor (both newly
  carried on `ClickHit`) so it can work out *which* segment a release
  landed on (`segment_index_at`) before calling `mikui_core::
  components::segmented_select::select`. `walker::measure_custom`
  reserves `options.len() * SEGMENTED_SELECT_SEGMENT_WIDTH_PX` — exact,
  not an approximation, since every segment paints into a fixed-size
  slot the renderer itself also controls (unlike `Toggle`'s free-text
  label).
- **`Slider` finished on `mikui-wgpu` (#580/#598), including real
  press-and-hold drag.** New `bridge::builtins::SliderRenderer`
  (`"slider"`) paints the existing `components::slider` primitive and
  registers one whole-track `HitTestEntry` with `action: None` — a
  `Slider` has no action to fire at all (see the core-layer entry
  above), so unlike `SegmentedSelect` there's no later-resolved action
  to leave `None` *for*, only ever a value write-back.
  `components::slider::fraction_at` (new, lives next to `slider` itself
  so the paint-time `fraction -> thumb_center_x` mapping and its
  hit-time inverse can never drift apart the way #513 kept finding for
  the scroll thumb's own paint-vs-hit geometry) turns a cursor x
  position into the fraction `mikui_core::components::slider::
  set_fraction` writes back. `pointer::is_dynamically_activated_custom`/
  `dispatch_custom_click` gain a `"slider"` arm doing exactly that —
  the single piece of click-to-position math every surface (`mikui-web`'s
  canvas mode included, see its own entry below) drives real drag
  through. `WgpuApp` gets real drag on top of that shared
  click-to-position: `begin_slider_drag`/`update_slider_drag`/
  `end_slider_drag`, wired into `handle_mouse_press`/`CursorMoved`/
  `handle_mouse_release` exactly where `begin_scroll_thumb_drag`/
  `update_scroll_thumb_drag`/`end_scroll_thumb_drag` already are — a
  press anywhere on the track jumps the value to that position
  immediately (matching a native `<input type="range">`), and every
  subsequent move re-reads the node's *current* `HitTestEntry` rect from
  `self.hit_tests` (not a rect cached at drag start), so a resize
  mid-drag re-targets against fresh geometry instead of a stale
  snapshot. `walker::measure_custom` reserves a fixed
  `SLIDER_WIDTH_PX`/`SLIDER_HEIGHT_PX` box, matching `SegmentedSelect`'s
  own "exact, not approximated" sizing. `bridge::builtins::SliderRenderer`
  centers a thin `SLIDER_TRACK_HEIGHT_PX` track inside that box (a thin
  track under a larger thumb, not a track as tall as the whole hit box),
  so the registered hit rect lands exactly on the measured box.
- **`Slider` real press-and-hold drag also shipped on `mikui-web`'s
  canvas mode.** `CanvasApp` already had a press-and-hold drag
  precedent for `TextField` selection (`text_field_drag`/
  `drag_pointer_id`, #446) that `Slider` generalizes cleanly onto. New
  `CanvasApp::slider_drag: Option<NodeId>`, mutually exclusive with
  `text_field_drag` by construction (`on_pointer_down` only tries a
  slider drag when the press didn't land on a `TextField`), sharing the
  same `drag_pointer_id` capture/release and the same Escape-cancels and
  lost-capture/interrupted-drag settling `text_field_drag` already has.
  `begin_slider_drag`/`update_slider_drag` mirror the native `WgpuApp`
  pair exactly (same fresh-rect-every-move contract), calling the same
  `dispatch_custom_click` the native side and the plain click-only path
  both already use.
- **`Slider`/`SegmentedSelect` finished on `mikui-web` (#580/#598).**
  `Slider` renders as a real `<input type="range">` — the same
  native-primitive choice `render_toggle` makes for `checkbox`/
  `switch` — listening on `oninput` (every drag tick) rather than
  `onchange` (release only): with no `on_change`/action to fire at all
  (see the core-layer entry above), there is nothing a release-only
  listener would buy over a live one, and a live `oninput` keeps the
  tree's own `value` prop from lagging a whole drag behind what the
  user already sees on screen. `SegmentedSelect` renders as a
  `role="radiogroup"` of `role="radio"` buttons (`aria-checked` on the
  selected one) — the W3C APG single-select "radio group" pattern,
  matching the exactly-one-selected semantics `headless::
  SegmentedSelect` already enforces, rather than a multi-select
  `aria-pressed` toggle-button group. Both `oninput`/`onclick` handlers
  call `slider::set_value`/`segmented_select::select` (mirroring
  `sync_toggle`'s write-back shape), so the native DOM interaction and
  every other backend's activation path still agree by construction.
  Click-driven only for `SegmentedSelect` (no arrow-key roving tabindex
  yet), the same scope `render_toggle`'s click-only wiring already
  keeps. Unlike `render_toggle`'s native checkbox, a `role="radio"`
  button has no native checked state of its own, and `mikui-web`'s DOM
  mode has no tree-driven re-render yet (`Mikui::run`'s own module doc:
  "full re-render is a Sprint 5+ follow-up") — so each option's
  `onclick` updates every sibling's `aria-checked` directly, rather
  than relying on a redraw that doesn't happen yet. `aria-checked` alone
  is accessibility-tree only and paints nothing on a plain `<button>`
  (unlike `.toggle`'s native checkbox, which *is* its own visual
  indicator), so `styles.css` also carries an opt-in `.segmented-select`/
  `.segmented-select-option[aria-checked="true"]` rule (matching the
  pinned `toggle-group.tsx`'s own default look: a flat, background-less
  track with `hover:bg-muted`/`data-[state=on]:bg-accent` options — not
  `TabsList`'s muted-track, lifted-active-segment look, which an earlier
  draft of this entry incorrectly claimed), so the selection is now both
  correct in the accessibility tree and visibly distinguishable to a
  sighted user.
- **`Slider`/`SegmentedSelect` finished on `mikui-console` (#580/#598).**
  New `ConsoleSlider`/`ConsoleSegmentedSelect` projections and
  `Line::Slider`/`Line::SegmentedSelect` rows, same shape as `ConsoleToggle`/
  `Line::Toggle` — including a `push_scroll_area_lines` remap arm for
  each, proactively, rather than waiting to hit the exact
  `ScrollArea`-silently-discards-the-row bug this PR already fixed once
  for `Toggle`. The console's Up/Down (and Left/Right, which duplicate
  them) are globally bound to moving the selection cursor between rows —
  there is no spare arrow-key pair left to also mean "adjust the
  selected control," the mapping the headless `Slider`/`SegmentedSelect`
  themselves use. Resolved by reserving Left/Right for "adjust the
  currently-selected row" *only* when that row is a `Slider`/
  `SegmentedSelect` (`Selectable::is_adjustable`, checked ahead of the
  generic navigation arms in `run()`'s key match), leaving Up/Down as the
  console's one unambiguous navigation pair — the W3C APG convention of
  a dedicated "adjust" key pair separate from whatever moves focus,
  applied to a backend that had already spent arrow keys twice over on
  navigation alone. `Mikui::adjust_selected` calls
  `mikui_core::components::slider::{increment, decrement}` (no action to
  fire — see the entry above for why `Slider` has no `on_change` at all)
  or `segmented_select::{select_next, select_previous}` (firing the
  returned action if any), unconditionally marking the tree dirty and
  rebuilding either way — the same "always redraw, the write-back
  already happened" contract `activate_selected`'s own `Toggle` case
  follows, since a `Slider` never returns anything to make that
  conditional on, and a `SegmentedSelect` clamped at an end still writes
  `selected` back. Space/Enter are no-ops on either row
  (`on_activate` returns `None`, mirroring `Toggle`'s own reason — there
  is nothing for either to confirm that Left/Right haven't already done).
  The footer's key hint now reflects whatever is currently selected
  (`←→: Adjust` vs. `←→: Select`), since Left/Right's own meaning
  depends on it.
- **`examples/shadcn-parity` gains the parity-comparison *tool* #577 itself
  deferred — a component × state × backend coverage table, checked through
  the shared `mikui_conformance` harness (#591), rather than gaps found by
  hand (#590).** `compare-computed-styles.mjs --export` (new on #406's
  existing real-browser computed-style diff) writes every captured
  (combo, target, property) comparable pair — not just mismatches — to a
  committed `oracle/web-report.json`, alongside pinned `Oracle` metadata
  and the raw shadcn-side values. `known-gaps.mjs` names the 34 (target,
  property) gaps that export's first run already finds, so a future
  refresh can tell "a known gap, still open" from "a new regression." A
  new `src/conformance.rs` (`cargo test -p shadcn-parity conformance`)
  reads that export back into a `mikui_conformance::Report` for the
  web/DOM backend, and builds a second `Report` for the wgpu backend from
  `conformance_snapshot`'s (#577) real idle Button/Card/Text colors and
  font size, checked against the same oracle's `oklch(...)` strings via a
  from-scratch OKLab→linear-sRGB conversion (independent of `mikui-wgpu`'s
  own private `oklch_to_color`). Since `getComputedStyle` never exposes
  Chrome's own converted display bytes for a plain `var(--token)` color
  (confirmed empirically, not assumed), a match proves the variant→token
  mapping is right and this from-scratch conversion agrees with
  `mikui-wgpu`'s own — both anchored to the oracle's resolved tokens, not
  that the two renderers agree pixel-for-pixel, which neither can observe;
  every color this fixture exercises is also achromatic, so the
  conversion's chromatic path stays untested. Every `TARGETS` row
  `conformance_snapshot` can't yet resolve (`TextField`, every
  interaction-state override, the card footer's own buttons, `ScrollArea`
  — #577's own documented extraction gaps) gets an explicit `Unsupported`
  case instead of being left out of the `Report`. Surfaced two real,
  pre-existing gaps that were previously only a comment in
  `crates/wgpu/src/theme.rs`: `Card`'s dark-mode fill alpha (0.92, a
  deliberate HUD-panel translucency choice, not shadcn's opaque 1.0) and
  `Card`'s border (a hand-picked overlay technique, not the
  `--border`/`--input` token shadcn's real `Card` resolves) — both now
  tracked as machine-checked `KnownGaps` entries instead of prose alone.
  The combined table is a real component × state × backend grid committed
  at `oracle/COVERAGE.md` (`UPDATE_COVERAGE=1 cargo test` to refresh), with
  a drift test regenerating and asserting it matches, plus an explicit
  N/A column for the `console` backend (no DOM/CSS or GPU scene to extract
  comparable structured data from) rather than a silent omission.

### Added
- **A node can now carry a static per-node transform — rotation, uniform
  scale, and opacity — independent of any animation system (#267).**
  `Node` gains a `transform: Transform` field; `AppTree::set_rotation`/
  `set_scale`/`set_opacity` follow #177's no-op-on-equal, no-per-frame-
  allocation setter contract, so a host can drive a rotation from live
  state every frame (e.g. a needle-style indicator) with no interpolation
  and no allocation. `mikui-wgpu` applies rotation/scale/opacity on the
  CPU side for the triangle (`Quad`/`Text`/`Icon`), `Image`, and `Shadow`
  render lanes — no shader change for rotation/scale on the triangle/Image
  lanes, a one-line `image.wgsl` fragment multiply for `Image`'s opacity.
  A `Quad`'s opacity is applied to the fragment shader's own *final*
  composited alpha (both the plain-fill and the combined fill+stroke
  case), not pre-multiplied into `color`/`stroke_color`'s own alpha —
  pre-multiplying is only exact for a plain fill; a combined fill+stroke
  quad's "stroke over fill" compositing is non-linear in its two input
  alphas, so scaling them independently before compositing does not scale
  the result by the same factor. **Review follow-up, five more bugs:**
  (1) a sharp-cornered (zero-radius) `Quad`'s fill and stroke used to draw
  as separate hard-edged geometry sharing the fill's own outer boundary —
  two independently alpha-blended draws of that shared border compounded a
  node's opacity instead of applying it once (opaque fill+stroke at
  opacity `0.5` read border alpha `0.75`, not `0.5`, while the fill-only
  interior stayed correct). Fixed by routing the zero-radius-*with-stroke*
  case through the same combined fill+stroke SDF shape the rounded case
  already used (the SDF math degenerates exactly to a sharp box at radius
  `0`, so no shader change is needed) — a zero-radius *fill-only* `Quad`
  has no second draw to overlap it, so it keeps the cheap hard-edged path.
  (2) a rounded `Quad`'s (or now, a stroked sharp-cornered one's) AA
  feather needs real geometry past its true edge to shade — a fixed
  1-logical-pixel margin baked in *before* the active transform's own
  scale (and device pixel ratio) is applied to the vertex position. A
  scaled-down node (or a sub-`1.0` device pixel ratio, e.g. a zoomed-out
  browser tab) shrinks that already-fixed margin right along with the
  shape, so a pixel just past the true edge that should still get real
  partial coverage can end up with no rasterized geometry at all — not a
  quantization error, a hard, silent clip of real coverage (at scale
  `0.25`, a pixel that should read ~15–20% coverage was fully omitted).
  Fixed by sizing the margin as `1.0 / (device_pixel_ratio * node_scale)`
  (floored at the original `1.0`, so nothing shrinks below what every
  pre-#267 caller already shipped), threaded into tessellation alongside
  the `transform` that already reaches `gui_vertices`. `render::shadow`'s
  own analogous device-pixel-ratio-only margin had the identical gap for
  the same reason and gets the same fix. (3) `image.wgsl`'s per-fragment
  rounded-corner AA had the same fixed-local-unit problem as (2), but in
  its coverage ramp's *width* rather than its geometry padding — `Image`'s
  SDF clip has no separate padded geometry at all (the textured quad
  already covers its own bounding box), so the symptom was different: a
  scaled-up node blurred its rounded corners outward (a pixel a couple of
  screen pixels past the true scaled edge still read partial coverage,
  visibly blurry on an enlarged image) and a scaled-down one narrowed the
  ramp down into a near-hard alias (a sub-screen-pixel-wide transition,
  visibly jagged) instead of a smooth ~1px fringe either way. Fixed the
  same way `ui_triangles.wgsl`'s `quad_color` already measures its own
  feather (#496): `fwidth(local_pos)` gives the real local-units-per-
  screen-pixel ratio at each fragment, so dividing the signed distance by
  it before the ramp keeps the transition pinned to ~1 screen pixel
  regardless of scale or device pixel ratio — no CPU-side change, since
  `local_pos`/`rect_size` already stay in the box's own unscaled local
  space for the SDF's sign test to stay correct under rotation.
  (4) `tessellation.rs`'s public, documented ADR-0006 "escape hatch"
  (`tessellate_scene`/`tessellate_scene_with_text`/`tessellate_primitives`/
  `WgpuRenderer::tessellate`) used to skip `Primitive::PushTransform`/
  `PopTransform` outright, so a host calling it directly on a transformed
  scene always got back full-size, untransformed geometry — a real
  divergence from what the real GPU dispatchers draw for the identical
  scene (a quad inside a `set_scale(node, 0.0)` scope rendered at its full
  original size instead of collapsing). Fixed by giving this entry point
  its own internal transform stack, driven through the same
  `render::apply_transform_primitive`/`apply_clip_primitive` the real
  dispatchers already use, so composition order can't drift between the
  two paths. `GuiTriangle` gains `local_points` (the pre-transform
  coordinates `QuadAA`'s SDF test reads — kept exact under rotation,
  since baking the transform into `points` never touches this field) and
  `opacity` (carried separately from `color`/`stroke_color`, for the same
  non-linear-FillStroke-compositing reason as the base feature's own
  opacity field, above); `points` itself becomes the final, already-
  transformed position a host can rasterize directly, with no further
  transform step of its own needed. A `PushClip`/`PushSelectionPass`
  pushed inside this entry point's own active transform scope now maps
  its rect through that transform before narrowing, matching
  `apply_clip_primitive`'s own axis-aligned-bounding-box precision under
  rotation, and exact under a pure scale — clipping against the stale,
  untransformed rect (an earlier cut of this fix) narrowed correctly only
  for a clip pushed *inside* the same scope it bounds, and silently wrong
  for the common "ancestor `ScrollArea` clip around a scaled child"
  shape. (5) A tree's root node accepted `set_rotation`/`set_scale`/
  `set_opacity` (they operate on any `NodeId`, root included — no
  special-case excluded it) but the root's own transform was never
  actually applied on any of the three backends: `mikui-wgpu`'s walker
  started painting from `root.children` directly, bypassing the
  push/pop transform bracket every other node goes through;
  `mikui-web`'s `render_tree` built its top-level wrapper `<div>` with no
  transform applied to it at all; `mikui-console`'s cascade always seeded
  at opacity `1.0` regardless of what the root itself carried. Fixed on
  all three: the wgpu walker now brackets the root's own `walk_children`
  call exactly like `walk_node` does for any other node, pivoting on the
  viewport's own center (the root never has a laid-out rect of its own to
  center on instead — same CSS `transform-origin: 50% 50%` default the
  web backend already assumes); the web backend applies `transform_css`
  to the wrapper itself, through the same merge-not-replace helper
  (`merge_style`, newly extracted from `render_node`'s own inline logic so
  the merge rule itself can be unit tested natively) that already protects
  a `NodeKind::Custom` element's own inline style; the console backend
  seeds its cascade with the root's own `transform.opacity` instead of a
  hardcoded `1.0` (rotation/scale stay the documented no-ops they always
  were there).
  **Disclosed, not fixed (unrelated to any of the five bugs above,
  pre-existing, out of this round's scope):** a
  default-themed `Card`'s `slug`-feature chrome (#141) pushes its fill and
  border as two separate `PlacedVectorPath`s whose outer contours
  coincide exactly — if that lane's own coverage test applies independent
  per-path AA at that shared boundary, the same double-composite class of
  bug could apply there too, just on the Slug/vector2d-wgpu lane instead
  of `ui_triangles.wgsl`; `tessellation::push_text_cell`'s bitmap-text glow
  halo likewise draws fully underneath its own opaque core, which can
  read a few percent brighter than intended for a semi-transparent glyph
  edge pixel. Neither was named by this round's review, both predate
  #267, and neither is a `Quad`-lane bug. The opt-in `VectorPath`/Slug-glyph lanes
  (used by `slug`-feature text and a default-themed `Card`'s own
  fill/border) now apply rotation and uniform scale too, not just opacity
  — review follow-up: since `slug` is a default feature, the earlier cut of
  this PR left rotation/scale broken for mikui's *own default
  configuration* (`set_scale(card, 0.0)` left a Card's fill/border fully
  visible while only its shadow/bitmap children collapsed; rotation
  likewise separated a Card's chrome from its contents and left Slug text
  fixed in place). `VectorPath`/`PlacedStroke` fold the active rotation
  straight into the path's own local `VectorPath::transform` (re-encoded
  fresh every frame, so this needs no new adapter capability); a
  pre-encoded Slug glyph blob has no such per-frame hook, so it instead
  gained a new `rotation` field threaded through to a small `slug.wgsl`
  vertex-shader change (`GpuGlyph`'s previously-always-`0.0` pad float).
  Both lanes also now skip a primitive/glyph outright once the active
  transform's own scale factor collapses toward zero, rather than feeding
  a near-zero divisor into the shader — gated on the transform's own
  factor, not the combined placement scale, so an untransformed call site
  can't change behavior for a pre-existing glyph/path whose own placement
  scale happened to already be tiny. A Slug glyph's small-text
  baseline-snap threshold now scales with the active transform too, so a
  node-scaled-up small font stops snapping and a scaled-down large one
  starts. A clip (`ScrollArea`/`TextField`) pushed inside
  an active rotation/scale scope now narrows against the *transformed*
  box, not a stale untransformed one — exact under a pure scale; under
  rotation, the tightest axis-aligned bounding box, since a GPU scissor
  can't itself rotate (so a rotated clip's content can still paint into
  the bounding box's corners, and a `TextField`'s selection passes split
  along that same looser bound). `mikui-web` sets rotation/scale/opacity
  as an inline CSS `transform`/`opacity` style, merged into (never
  replacing) whatever inline style a `NodeKind::Custom` renderer's own
  element already carries — note the CSS path also composites a
  transformed subtree's opacity as one group (CSS semantics), while
  `mikui-wgpu` multiplies each primitive's own alpha independently, so
  overlapping children under partial opacity can render differently
  between the two backends. The inline opacity is a `calc(var(--mikui-
  disabled-opacity, 1) * …)` expression, not a plain number (review
  follow-up): an inline `style` always outranks a class/pseudo-class rule
  in CSS specificity, so a disabled `Button`/`TextField`'s own CSS dim
  (`styles.css`'s `button.btn:disabled`/`.text-field:disabled`, which now
  set that same custom property rather than `opacity` directly) would
  otherwise be replaced outright by `set_opacity` instead of composing
  with it — nudging a disabled control's opacity from `1.0` to `0.99` used
  to render it *more* opaque than its disabled dim alone, and restoring
  `1.0` made the dim vanish entirely. `mikui-console` dims a `Text`/`Image` row
  (`crossterm::Attribute::Dim`) when the *cascaded* opacity of a node and
  all of its ancestors drops below `1.0` — its only representable piece of
  the primitive; rotation/scale have no terminal-native equivalent. Nested
  transforms cascade the same way nested CSS `transform`s do, on every
  backend. Scope not built in this PR (documented, not hidden):
  `transform-origin`/pivot customization, hit-testing under transform,
  rotation/scale for the opt-in `Backdrop` lane, `Backdrop`'s opacity (its
  pipeline draws with blending disabled entirely, a real pipeline change
  unlike the other lanes' plain color multiply), and per-field mutation
  setters in the C/Python bindings (which expose no per-field setters for
  any property today, not just this one).
- **New `WebPlatformHost`: a real `mikui_core::platform::PlatformHost` implementation for `mikui-web` (#220), closing the gap #206 deliberately left open (see ADR 0009 — `mikui-core` ships only the trait + `NoopPlatformHost`).** Backed by `navigator.clipboard` (`writeText`/`readText`) for `copy_to_clipboard`/`copy_to_clipboard_then`/`paste_from_clipboard`, and `navigator.share` for `share`. Lives in a new `mikui_web::platform` module, exported as `mikui_web::WebPlatformHost`, and is not gated behind the `webgpu` feature — applications using the default DOM backend can wire it into `Button::on_press` the same way `PlatformHost`'s own module doc shows. Distinct from `crate::canvas`'s private, `webgpu`-feature-only `WebClipboardHost` (#447), which stays scoped to routing the WebGPU `<canvas>` path's own hand-rolled `TextField` Ctrl/Cmd+C/X/V and is left untouched. `wasm-bindgen-futures` moves from an optional, `webgpu`-only dependency to an unconditional one, since the new host awaits `Promise`s the same way; `web-sys` gains the `ShareData` feature for `Navigator::share_with_data`. `paste_from_clipboard` checks `Clipboard::readText` is actually present before calling it — Firefox has long shipped `navigator.clipboard`/`writeText` without `readText` for ordinary web content, and the unconditional call used to throw a JS `TypeError` there instead of reporting it through the callback as documented.
- **`Badge`, `Toggle`, `Slider`, and `SegmentedSelect` added to `examples/shadcn-parity`'s fixture and `examples/native-showcase`'s pinned-shape test (#580/#598 review follow-up).** Four new row-builders in `examples/shadcn-parity/src/lib.rs` (`badges`/`toggles`/`sliders`/`toggle_groups`) follow the existing `card`/`buttons`/`inputs` pattern, appended after `scroll_area` in `canvas_root`, so all four now render in both the `mikui.html` DOM pane and the `webgpu.html` canvas pane of the parity fixture, and in `examples/native-showcase`; `native-showcase`'s own pinned-shape test grew matching `NodeKind::Custom` assertions for each new row. `shadcn.html` also gained real, hand-vendored shadcn/Radix reference markup for all four (verified against the pinned `badge.tsx`/`toggle-group.tsx`/`switch.tsx`/`slider.tsx` sources and `cn()`/`tailwind-merge`'s own real output, not hand-concatenated classes), and `parity-targets.mjs` gained matching `TARGETS` entries for Badge (6 variants) and ToggleGroup (4 items) — both now show zero computed-style mismatches under `compare-computed-styles.mjs` across all 8 theme/width/focus combinations. Switch and Slider are listed in `NOT_COMPARABLE` instead: both swap a native interactive primitive (`<input type="checkbox">`/`<input type="range">`) for Radix's own custom-primitive DOM shape, the same native-vs-custom divergence already documented for ScrollArea's scrollbar/thumb. Reaching zero mismatches also required two library-level `crates/web/styles.css` fixes, not just fixture-local CSS: new `.toggle`/`.toggle-input`/`.slider` rules give the native checkbox/range controls a themed `accent-color` instead of the browser's default blue, and `.segmented-select-option`'s box model was rewritten (explicit `height`/`font-size`/`line-height` matching real `toggleVariants`' `size="default"`, instead of unwanted vertical padding plus an inherited font-size) — both affect every `mikui-web` consumer, not just this fixture.

### Fixed
- **`mikui-wgpu`'s `Outline` button hover/active fill always applied the light-theme `accent` recipe, never real shadcn's dark-mode `dark:hover:bg-input/50` tint, regardless of which theme instance was actually active — and, review round 2, resolved that tint for the wrong `BlendSpace`/backdrop too (#492).** `WgpuTheme::button_style`'s `ButtonVariant::Outline` arm hardcoded `active_fill: self.tokens.accent` unconditionally — the original bug this issue was filed against (an inverted, near-solid `primary`-filled pill) was already fixed by #509, but #509's own fix left the *light-only* half of shadcn's hover recipe applied in every theme, the mirror image of `idle_fill`'s pre-existing `dark`-only gap (`theme.rs`'s own adjacent comment). `active_fill` now `lerp`s between `accent` (the light endpoint) and an `input`-tinted `/50` fill (the dark endpoint, same `linear_alpha_for_srgb_blend` derivation `idle_fill` already uses for its own `/30` tint) using `input_idle_fill_opacity` — the same 0.0-light/1.0-dark scalar `idle_fill` reads — as the blend factor, so a dark theme now gets the real `dark:hover:bg-input/50` recipe instead of `accent`. Also fixes `active_stroke`, previously a stray `tokens.surface` literal with no shadcn class backing it: shadcn's hover classes never touch border color, so it now tracks `idle_stroke` unchanged through the hover state.
  **Review round 2** caught that the first round's fix hardcoded `linear_alpha_for_srgb_blend`'s correction against a fixed `BlendSpace::Linear`/`tokens.card_fill` assumption for *both* `idle_fill` and `active_fill` — correct for this renderer's native GPU blend over a `Card`-nested button, but wrong for `mikui-web`'s `BlendSpace::SrgbDirect` canvas path (that correction under-corrected the alpha there, rendering the dark-theme hover tint as ~`rgb(26,26,26)` instead of the correct ~`rgb(40,40,40)`, confirmed by a new rendered-pixel test) and wrong for any button that isn't actually sitting on a `Card`. `WgpuTheme::button_style` is now a thin wrapper around a new, public `button_style_for_blend_space(variant, size, blend_space, backdrop)`, mirroring the existing `input`/`input_and_blend_space` split for `InputStyle`'s own analogous `input`-tinted fill — `walker::resolve_button_colors` (the real tree-walk paint path, shared by `render_button` and `conformance.rs`'s snapshot builder) now calls the new method with its own already-live `blend_space`/`backdrop`, while every other `button_style` call site (`components::button`/`button_with`, `chip_group`, `UiBuilder::number_row`'s stepper buttons) stays on the context-free default, since each either has no real backdrop/blend_space to offer or resolves a variant (`Default`/`Ghost`) whose fill doesn't depend on either. Regenerates `examples/shadcn-parity/oracle/COVERAGE.md`'s one affected cell (`wgpu/dark/button-outline/fill`, a pre-existing known `FAIL` against the oracle, alpha byte `2` → `1`) — direct evidence the real backdrop now reaches the parity fixture's own bare-page `Outline` button, previously miscomputed against a `Card` backdrop it isn't actually nested in.
  Real shadcn's `shadow-xs` idle elevation (also part of this variant's recipe) is deliberately left unimplemented — the issue's own scope note explicitly frames this as "evaluate ... or whether that's acceptable to drop," and dropping it here isn't a faithfulness call (adding it genuinely would be more faithful: `Outline` really is the one Button variant shadcn gives a shadow, and this crate already has the `Shadow`/`ShadowStyle` rendering infrastructure `Card`'s own elevation uses) but a scope one — wiring a new `shadow` field through both real paint paths for a barely-visible 1px/5%-alpha effect is disproportionate to this fix's actual bug, a hover-fill color token.
- **`mikui-wgpu`'s `Destructive`/`Secondary`/`Ghost` button variants painted a visible border shadcn's reference never has (#529).** `WgpuTheme::button_style` set each variant's `idle_stroke`/`active_stroke` to a non-transparent, border-colored token (`destructive`/`destructive_foreground` for `Destructive`, `border.with_alpha(0.24)` for `Secondary`, `border.with_alpha(0.22)`/`primary_ring` for `Ghost`), relying on the color's own alpha to make the stroke read as invisible rather than being an actual "no paint" sentinel — `render_button`/`button_with` draw `style.*_stroke` unconditionally for every variant. `Default` had the exact same bug, fixed in #506 round 7 by setting both fields to `Color::TRANSPARENT` (`examples/shadcn-parity/mikui.css`'s `.btn.parity-btn { border: none; ... }` is the base rule for every variant; only `.btn-outline.parity-btn` adds a real border). This applies the same `Color::TRANSPARENT` fix to the other three variants' `idle_stroke` and `active_stroke`, matching `Default`'s/`Link`'s own borderless convention; `Outline`'s own visible border, and every variant's `focus_ring_color` (a separate field), are both untouched. Not ground-truth-verified against a live-rendered `examples/shadcn-parity` screenshot this round — the fix matches `mikui.css`'s base rule and `Default`'s own prior fix, not a new real-Chrome pixel sample.
- **Caret blink didn't restart on a successful clipboard cut/paste, or on a click-driven caret reposition within an already-focused field, on either backend (#459, independent review of #458/#425/#444).** Two gaps, fixed identically on both `mikui-wgpu::WgpuApp` and `mikui-web::canvas::CanvasApp`, both pre-existing on native since before #425/#444 ported the blink to web (clipboard since #451, click-reposition since #446) — web now matches native's own gaps exactly, so closing them here is parity, not a regression from the port. (1) `apply_clipboard_paste_to_core`/`delete_focused_text_field_selection_if_unchanged` (native) and their web `paste_into_focused_text_field_if_unchanged`/`delete_focused_text_field_selection_if_unchanged` equivalents never reset the blink anchor once their mutation actually applied — a cut/paste landing on the blink's hidden half left the caret invisible right where the user's attention is. Native's `try_clipboard_shortcut` callback closures can only close over a cloned `Rc<RefCell<Mikui>>`, never `&mut WgpuApp`, so they can't call `self.restart_caret_blink()` directly; the first pass instead checked a local `dirty` flag once, immediately after dispatch, which only restarted the blink for a host whose callback already happened to fire synchronously (true of every native host this crate ships, but `PlatformHost`'s own doc explicitly permits a host to defer completion arbitrarily) — a follow-up review reproduced the deferred-completion miss for both cut and paste, including a callback firing a full tick later, and rejected documenting it as an accepted limitation. Fixed with a new shared `Rc<Cell<bool>>` field, `caret_blink_restart_pending`: the callback sets it on a successful mutation, and a new `drain_pending_caret_blink_restart` helper reads-and-clears it, both right after dispatch (the synchronous case) and again on every subsequent `on_about_to_wait_tick` (the deferred case) — so the restart (and an accompanying redraw request) fires exactly once whenever the callback actually resolves, not only when it resolves before the dispatching call returns. New native tests cover this with a `DeferredPlatformHost` test double that captures its callback instead of invoking it, for both Ctrl/Cmd+X and Ctrl/Cmd+V. Web resets inside `spawn_clipboard_cut`/`spawn_clipboard_paste`'s own async callback directly — it closes over `Rc<RefCell<CanvasApp>>`, not just the tree, so it can call `app.restart_caret_blink()` itself whenever it fires, sync or deferred, with no equivalent gap to begin with. Ctrl/Cmd+C, which never mutates, is untouched. (2) `begin_text_field_drag`'s click-to-caret, `extend_text_field_drag_selection`'s drag-extend, and `select_word_at_text_field_click`/`select_all_at_text_field_click`'s double-/triple-click selection all move the caret within an already-focused field without changing focus itself — so `handle_text_field_focus_click`'s own `changed && newly_focused` blink-restart gate never fired for any of them. All four now restart the blink keyed on `AppTree::set_text_field_value`'s own `bool` return (did the caret/value/anchor actually change), not a blanket reset on every click — a click that lands exactly where the caret already is leaves a still-running blink phase alone. Both backends gain a shared `restart_caret_blink` helper (`WgpuApp`/`CanvasApp` respectively) consolidating what were previously duplicated inline resets at each call site; the text-field focus-ring fade (#457) is deliberately *not* wired through it — only an actual focus transition still restarts that fade, same as before. Native coverage: new unit tests drive the real `handle_mouse_press`/`handle_mouse_release`/`try_clipboard_shortcut` entry points for the clipboard, single-click-reposition, and double-/triple-click cases; the drag-extend case calls `begin_text_field_drag`/`extend_text_field_drag_selection` directly, mirroring the existing #446 drag test's own established pattern. Covers both gaps plus the no-op case (a click/drag that doesn't actually move the caret, and a copy/rejected cut/empty paste that doesn't mutate). Web: `canvas::CanvasApp` has no test-constructible instance (the module compiles only under `cfg(target_arch = "wasm32", feature = "webgpu")`, and CI's own wasm32 `mikui-web` test-compile step never passes `--features webgpu` at all, so it never touches this module either — see that module's own header comment), so this fix is verified only by a local `cargo clippy -p mikui-web --target wasm32-unknown-unknown --features webgpu --lib` pass, a local `cargo test -p mikui-web --target wasm32-unknown-unknown --features webgpu --no-run` compile check, and exact structural mirroring of native's now test-covered logic — no test or browser run exercises the web click/clipboard blink restart itself; a manual click/cut/paste smoke against `examples/shadcn-parity/webgpu.html` would close that gap but is left as a known one here, same as the #580/#598 Slider fix below already documents for a different browser-only gap.
- **DOM `Slider` could never actually reach an off-grid `min`/`max` endpoint through drag or keyboard, silently diverging from the rest of the application's own state (#580/#598 review follow-up, `crates/web/src/render.rs`).** A native `<input type="range">`'s own value-sanitization algorithm snaps an assigned value to the nearest point on the step grid measured from `min` — including `max` itself, when `max - min` isn't an exact multiple of `step` (e.g. `min=0, max=10, step=3`: grid points are `0, 3, 6, 9`, so the browser silently rewrote an assigned `10` down to `9`). `mikui_core::headless::Slider::snap` deliberately never snaps `min`/`max` so `End`/`jump_to_max`/a full-width drag can always reach the real endpoints on every backend — `render_slider` now sets `step="any"` unconditionally (not just on grids a tolerance heuristic classified as "uneven": that heuristic itself was a second review-round bug, see below) and replays `ArrowLeft`/`ArrowRight`/`ArrowUp`/`ArrowDown`/`PageUp`/`PageDown`/`Home`/`End` through `mikui_core::components::slider`'s own entry points unconditionally too, writing the result straight back into the control. A new browser test (`crates/web/tests/slider_off_grid_endpoint.rs`) covers initial render, drag, and keyboard reachability — CI currently only compiles `mikui-web`'s wasm-bindgen-test suites (`--no-run`), it does not execute them in a real browser yet, so this one still needs a local `wasm-pack test --headless --firefox crates/web` (or `--chrome`) run to verify.
- **The grid-alignment classifier the previous fix used to decide `step="any"` had its own false negative (#580/#598 review round 2, `crates/web/src/render.rs`).** For `min=0, max=10.0005, step=1`, the endpoint gap (`0.0005`) fell below the classifier's `1e-3`-scaled tolerance, so it called the grid "aligned" and trusted the native `step="1"` — which then silently capped the control at `10.0`, short of the tree's real `10.0005` max. Fixed not by tuning the tolerance but by removing the classifier entirely: `render_slider` sets `step="any"` and installs the keyboard replay on every slider now, aligned or not, so there is no "is this grid even?" question left to get wrong. A new regression test (`a_max_a_hair_past_the_last_even_step_still_reaches_its_real_value`) covers the exact reported `min`/`max`/`step` triple.
- **An explicit `width` on a labeled `Toggle` dropped its label's layout reservation on wgpu instead of adding to it (#580/#598 review follow-up, `crates/wgpu/src/walker.rs`).** `measure_custom`'s `"toggle"` case computed `track_width + label_width` as the default reservation, but then an explicit `width` prop unconditionally replaced that *entire* sum rather than composing with it — `ToggleRenderer`/`toggle_with_label` always paint the label starting right after the track rect regardless of what `width` is, so a labeled toggle with an explicit width overlapped its own label with whatever sat after it. `measure_custom` now always adds the label width on top of the (possibly explicit) track width.
- **`Slider`'s hit-test rectangle on wgpu and `mikui-web`'s WebGPU canvas path spanned only the track's width, not the thumb's own full visual extent — pressing the visible far half of a min/max-position thumb registered no hit at all (#580/#598 review follow-up).** `components::slider`'s thumb is centered exactly on the track's edge at fraction 0.0/1.0, so half its diameter always overhangs past either end, but `SliderRenderer` pushed a `HitTestEntry` sized to the track alone. Widening that entry's `rect` to the thumb's full extent would have broken `pointer::dispatch_custom_click`'s `"slider"` arm, which also reads `rect` to compute the resulting value from a click/drag position — so `HitTestEntry` gained a new `value_rect: Option<Rect>` field (same precedent as `clip_rect`, #349 round 3): `None` everywhere except `SliderRenderer`, which sets it to the *unwidened* track rect. Every `dispatch_custom_click` call site (native `WgpuApp` and `mikui-web`'s `CanvasApp`, both press and drag) now resolves `value_rect.unwrap_or(rect)` before computing a value, so hit-testing can grow to reach the thumb without shifting what a given cursor position resolves to.
- **`Toggle`'s label width was sized by a flat `chars().count() * font_size_px * 0.6` per-glyph average that undershoots the bundled Lato font's real advance widths — an ordinary label like "On" (15.6px under that formula) was narrower than Lato's own advance for those two glyphs, forcing `slug_text`'s box-too-narrow ellipsis/truncation fallback on both native wgpu and `mikui-web`'s WebGPU canvas path despite ample available space (#580/#598 review follow-up).** `components::toggle` gained `measure_label_width`, a real glyph-measurement helper (mirrors `walker::WgpuLeafMeasure::measure_sized_text`'s own single-line reduction over `TextSystem::layout`) that both `toggle_with_label`'s paint-time `label_rect` sizing and `walker::measure_custom`'s `"toggle"` layout-reservation arm now call with the same `&dyn TextSystem`/`FontId` the render pass itself paints with, so painting, layout reservation, and hit testing (derived from the same `label_rect` inside `toggle_with_label`) can no longer drift from each other or from what the real font actually needs. Removes the now-unused `TOGGLE_LABEL_FONT_SIZE_PX` constant. `examples/shadcn-parity`'s toggle row, which previously dodged this bug with "Enabled" instead of "On", now uses "On" again to exercise the fix end to end.
- **`Slider` ignored a layout-class-driven width/height on wgpu and `mikui-web`'s WebGPU canvas path — `Slider::new().class("w-80")` still painted (and hit-tested) a hardcoded 200px track instead of the real 320px the class allocated (#580/#598 review follow-up).** `WgpuLeafMeasure::measure_custom`'s `"slider"` arm read only an explicit `width`/`height` prop or a hardcoded default, never `node.resolved`'s own `w-*`/`h-*` class — unlike every built-in container, which already gets this via `layout_container`'s own `explicit_width_px`/`explicit_height_px` read. `mikui_layout` now exports those two helpers (`pub`, same precedent as `leaf_padding_px`) so `measure_custom`'s `"slider"` arm can apply the same class-wins-over-default precedence, and the real post-layout size now flows all the way to paint via a new `WgpuRenderCtx::resolved_size: Option<Size>` field that `SliderRenderer::render` reads ahead of its own `width`/`height` props — fixing rendering and hit-testing together, since both derive from the same `width`/`height` locals. Scoped to `Slider` only; `Badge`/`Toggle`/`SegmentedSelect` share the same underlying gap but were not reported and are left untouched.
- **Clicking or dragging a `Slider` on wgpu left a previously-focused `TextField` focused, so subsequent typing kept editing that stale field (#580/#598 review follow-up, `crates/wgpu/src/app.rs`).** `handle_mouse_release`'s `end_slider_drag()` branch returned early (correctly skipping the redundant action-fire a slider's value-already-written-on-drag doesn't need), but that also skipped the ordinary click's focus cleanup (`handle_text_field_focus_click`/`sync_focused_node_on_click`) every other interactive control still runs through. Unlike a `ScrollArea`'s scrollbar thumb (not a focusable form control, so skipping that cleanup there is correct), a `Slider` maps to a real `<input type="range">` and must blur stale focus like any other control. `mikui-web`'s `CanvasApp::on_pointer_up` was checked and does not share this bug — it never short-circuits before its own focus cleanup for a slider release.
- **`mikui-wgpu`'s `conformance_snapshot` resolves ancestor-aware and opt-in live-interaction theme state (#589), closing #577's own deliberately narrow scope.** **Breaking:** `conformance_snapshot` gains a 4th parameter, `ConformanceInteractionState` — opt-in `hovered_node`/`armed_node`/`root_backdrop`/`blend_space`, mirroring `WalkOptions`' own fields, with no `focused_node` field at all: `render_button` paints no `focus:` color override, only a ring, so there is nothing such a field could ever report. `mikui_runtime::snapshot::ResolvedTheme` (not `#[non_exhaustive]`) also gains a `placeholder: Option<Rgba>` field, which breaks any external exhaustive struct literal. The flat per-node callback #577 shipped is replaced with a real depth-first descent threading the same ambient-foreground/-background cascade `render_view`/`render_card` use, with `render_button`/`render_text`/`render_text_field`'s own color-resolution logic extracted into shared `pub(crate)` functions in `walker.rs` (`resolve_button_colors`, `resolve_text_color`, `resolve_text_field_style`, `view_ambient_foreground`/`view_ambient_background`, `card_ambient_foreground`/`card_ambient_background`) so the snapshot and the real paint walk can never drift into two disagreeing copies. Closes every gap #577's own module doc named: a disabled `Button`'s colors, dimmed against the tracked ambient backdrop exactly like `render_button`'s own `disabled_dim`; an enabled `Button`'s `hover:`/`active:` class-override or built-in `active_*` fallback colors, when the caller opts a `NodeId` into `hovered_node`/`armed_node`; `TextField`'s full idle/invalid/disabled/focused fill, border, text, and placeholder color plus font size — `TextField` focus is tree-intrinsic (`AppTree::focused_text_field`), not a live-interaction opt-in, so it's always visible to a headless snapshot with no opt-in needed; and `Text`'s color, inherited from the tracked ambient foreground the same way `render_text` resolves it. `examples/shadcn-parity`'s wgpu-backend conformance report gains real cases for all of the above, including the card footer's own `Cancel`/`Invite` buttons (disabled/focus-target Button rows stay `Unsupported` for color — CSS `opacity` dimming is invisible to `getComputedStyle`, and `render_button` has no `focus:` override to compare at all — but gain real font-size cases; `TextField`'s `placeholder` has no comparable oracle value in any theme) and `Input`/`Outline`-button fill in every theme (a new `parse_rgba_to_rgba` reads light theme's real `Input`'s literal `rgba(0, 0, 0, 0)` oracle value — no background paint at all — and two fully transparent colors with different RGB now count as equal in `color_case`, since they paint identically), surfacing three more real, pre-existing gaps: `destructive`'s own dark-mode 0.92 alpha choice; `ButtonVariant::Outline`'s `idle_fill` sharing its exact formula with `TextField`'s own `InputStyle::fill` (`theme.rs`'s doc comment on that variant), where light theme's `input_idle_fill_opacity = 0.0` deliberately collapses that shared formula to fully transparent — matching shadcn's real light `Input` exactly but not its real light `Outline` button (an opaque `bg-background`); and, separately, dark theme's alpha for that same shared formula being `linear_alpha_for_srgb_blend`'s deliberate linear-light-blend compensation, not an imprecision — all three now tracked in `wgpu_known_gaps` alongside `Card`'s existing two.

### Fixed
- **`mikui_c`'s public C header filename is now `mikui.h`, not `mikui_c.h` (#562).** The `_c` suffix leaked
  the Cargo crate name (`mikui-c`) into the public-facing header filename even though cbindgen's output
  path has always been configured independently of it. The crate is still named `mikui-c` and the linked
  library is still `mikui_c` (`-lmikui_c`); only the checked-in header's filename and include guard
  (`MIKUI_C_H` → `MIKUI_H`) changed. Every `#include` across the C/C++ examples, `bindings/README.md`,
  the root `README.md`, and the `cbindgen-header-clean` CI job is updated to match.
- **`bindings/cpp/mikui.hpp`'s `App::registerCallback` callbacks could never actually fire — in two
  independent ways, both fixed here (#562):**
  1. Its `trampoline` looked up the registering `App` instance through a thread-local "current app"
     pointer that nothing ever set, so every callback silently no-opped — including the button-press
     handlers wired up in `examples/cpp-example/main.cpp` and the root README's/`bindings/README.md`'s
     Qt-comparison snippet. Fixed by heap-allocating each `std::function<void()>` and passing its own
     address straight through as the C binding's `user_data`, matching the ownership contract
     `mikui_app_register_callback` already documents; no lookup table or thread-local state needed.
  2. Even with (1) fixed, a callback registered via the C ABI (`mikui_app_register_callback`, a
     `register_remote()` action with no local `ActionRegistry` closure) still never fired through *real*
     interactive dispatch — only `mikui_app_fire_action`'s explicit test-harness bypass reached it.
     `mikui_console`'s `activate_selected` (what Enter/Space actually calls) fires through
     `ActionRegistry::fire`, which silently no-opped for a remote slot by design; the binding's own
     foreign-callback table lives on `MikuiApp`, which the console loop never sees once
     `mikui_app_run_console` moves the `AppTree` into it. Fixed in `mikui_runtime::ActionRegistry` with a
     `set_remote_hook` a binding can install before its tree moves anywhere; `mikui_app_run_console`
     installs one routing to the same `invoke_foreign_callback` helper `mikui_app_fire_action` now shares.
     `mikui-py` has the identical gap and is not fixed here (out of scope for this PR).
  3. A C++ callback that throws must not cross the `extern "C"` boundary into Rust — Rust cannot catch a
     foreign exception and the process aborts. `trampoline` now catches and stashes it; `App::fireAction`/
     `App::runConsole` rethrow it on the C++ side once the Rust call that invoked it returns.
  4. Even with (2) fixed, a foreign callback fired through real console dispatch ran against an `app`
     handle whose tree had already been replaced with an empty placeholder — `mikui_app_run_console`
     moves the real `AppTree` out of `MikuiApp.tree` (via `mem::replace`) into the console loop, and
     `app_ref.tree` is left holding `AppTree::new()` for the rest of the session. A reentrant
     `mikui_app_*` call from inside the callback (e.g. `mikui_app_remove_node` on its own button, the
     delete-row pattern) therefore operated on that empty tree instead of the one actually on screen:
     removal failed with `MikuiInvalidParameter`, and a reentrant `mikui_app_snapshot_json` showed only
     an empty root — reproduced through a real console session driven over a PTY. Fixed by giving
     `ActionRegistry`'s remote-dispatch hook `&mut AppTree` access (a new `AppTree::fire_action`, which
     console's `activate_selected` now calls instead of `ActionRegistry::fire` — web/wgpu register every
     action locally and never reach the remote-hook branch, so they keep using `fire` unchanged) and having
     `install_remote_console_hook`'s hook `mem::swap` that live tree into `app_ref.tree` for the
     duration of the foreign callback, then swap it back — so every reentrant `mikui_app_*` call during
     the callback sees and mutates the real data, and the console keeps rendering from whatever the
     callback changed.
  5. `mikui_app_view_child`/`_scroll_area_child`/`_text_child`/`_button_child_with_disabled`/
     `_register_callback` each built a `&mut MikuiApp` from the raw `app` pointer.
     `mikui_app_fire_action` and the console hook above already hold a `&MikuiApp` across the foreign
     callback they invoke, so a reentrant call into any of those five from inside that callback created
     a second, mutable reference to the same `MikuiApp` while the first, shared one was still live — the
     same hazard `mikui_app_remove_node` was already fixed for. Switched all five to `&MikuiApp`; nothing
     in any of them ever needed exclusive access, since both of `MikuiApp`'s fields are `RefCell`s.

  Regression coverage: `mikui_runtime`'s own tests cover `AppTree::fire_action` routing a live remote
  slot through the installed hook with `&mut AppTree` access, a stale id not reaching it, and the hook
  surviving a second fire; `mikui_console::high_level::tests` adds
  `activate_selected_routes_a_remote_action_through_the_installed_hook`, which calls the real (private)
  `activate_selected` — not a copy of its body — against a tree with a live remote action and an
  installed hook. `mikui-c`'s own test suite gets
  `remote_console_hook_routes_fire_action_to_the_foreign_callback` (one layer below `run()`, firing
  through the moved tree's own `fire_action`) and
  `remote_console_hook_gives_a_reentrant_callback_the_live_tree_not_the_empty_placeholder`, which drives
  the exact `build_console_core` sequence `mikui_app_run_console` runs and fires *after* the tree has
  moved — the gap the previous round's test, which fired before any move, missed. All of the above were
  confirmed to actually fail without their respective fixes before being left in place.
  `crates/c/tests/cpp_wrapper.cpp` gets a callback that throws, asserting it's caught at the `fireAction`
  call site rather than aborting, and that the `App` is still usable afterward. Reentrant construction
  and registration (not just removal) now has coverage too — a standalone test driving all five entry
  points through `mikui_app_fire_action`, and the reentrant-removal console-hook test above extended to
  also exercise them; `cargo +nightly miri test` (Stacked Borrows and Tree Borrows both) is clean on this
  particular trace before and after (5), since every `MikuiApp` field is a `RefCell` — the fix removes a
  fragile reliance on that exemption, not a diagnosed Miri failure.

  Scope decision: the issue that reported this also claimed `mikui.hpp` was "missing entirely" — it
  already existed (added alongside the mkui→mikui rename, see below) but had the bugs above. `mikui.hpp`'s
  `App` is the RAII type (constructor/destructor manage the `MikuiApp*` handle regardless of storage);
  `mikui::createApp()` is kept as a `std::make_unique<App>()` convenience factory, matching every existing
  example/doc snippet rather than rewriting them. `App` also gains `scrollAreaChild`/`removeNode` wrappers
  for `mikui_app_scroll_area_child`/`mikui_app_remove_node` (mirroring `viewChild`'s and `buttonChild`'s
  own argument/`checkResult` conventions), closing the gap originally deferred to #584.
- **`mikui-py`'s registered callbacks never fired through real console dispatch — the same gap #562 fixed
  for `mikui-c`, explicitly deferred there (#594).** `App::register_callback` allocates a `register_remote()`
  action with no local `ActionRegistry` closure; `run_console` moved the real `AppTree` out of `self.tree`
  (via `mem::replace`) into the console loop with no `set_remote_hook` installed at all, so real
  Enter/Space activation (`mikui_console::high_level`'s `activate_selected`, via `AppTree::fire_action`)
  silently no-opped for every Python callback — only the explicit, host-driven `fire_action` test-harness
  bypass ever reached one. Fixed by extracting `fire_action`'s existing lookup-and-invoke logic into a
  shared `App::invoke_callback`, and installing a `set_remote_hook` (`App::install_remote_console_hook`)
  before the tree moves, mirroring `mikui_c::install_remote_console_hook`'s `mem::swap` of the live
  `&mut AppTree` into the binding's own tree handle for the duration of the callback — so a reentrant
  `App::remove_node` on the callback's own button (the delete-row pattern) sees and mutates the live tree,
  not the empty placeholder `run_console`'s move leaves behind, then swaps back so the console keeps
  rendering from whatever the callback changed. Unlike `mikui-c`'s hook, the swap here is load-bearing for
  *basic* firing too, not only reentrancy: `invoke_callback`'s liveness check reads the binding's own
  `self.tree` directly, which is the empty placeholder without the swap, so the very first dispatch would
  reject the action as stale before ever reaching Python. Dispatch itself needed no change — console's
  `activate_selected` already called `AppTree::fire_action` after #562, which falls back to any installed
  remote hook regardless of which binding installed it. A Python exception raised from inside a callback
  fired this way has no caller to propagate to (unlike `fire_action`'s own `PyResult`), so it's printed via
  `PyErr::display` instead of silently discarded — deliberately not `PyErr::print`, which special-cases
  `SystemExit` by exiting the whole process, which would be surprising mid-console-session.

  Regression coverage: `crates/py/tests/console_dispatch.rs` (gated behind `parity-test` + `console`, like
  `tests/smoke_py.rs`, since constructing a `Py<PyAny>` callback needs a live interpreter) adds
  `remote_console_hook_routes_fire_action_to_the_python_callback` (one layer below `run_console`, firing
  through the moved tree's own `fire_action` via a new `App::build_console_core` test-only helper mirroring
  `mikui-c`'s) and `remote_console_hook_gives_a_reentrant_callback_the_live_tree_not_the_empty_placeholder`,
  which additionally asserts the console's own tree keeps a sibling node the callback never touched and the
  callback's own reentrant registration, and that the binding's own tree handle is back to the empty
  placeholder once the hook returns — confirming the swap-back, not just the swap-in. Both tests were
  confirmed to fail without the fix; the reentrant test was additionally confirmed to fail with only the
  swap-back half of the fix removed, isolating that it exercises more than the swap-in alone.

### Added
- **A node can now carry a static per-node transform — rotation, uniform
  scale, and opacity — independent of any animation system (#267).**
  `Node` gains a `transform: Transform` field; `AppTree::set_rotation`/
  `set_scale`/`set_opacity` follow #177's no-op-on-equal, no-per-frame-
  allocation setter contract, so a host can drive a rotation from live
  state every frame (e.g. a needle-style indicator) with no interpolation
  and no allocation. `mikui-wgpu` applies rotation/scale/opacity on the
  CPU side for the triangle (`Quad`/`Text`/`Icon`), `Image`, and `Shadow`
  render lanes — no shader change for rotation/scale on the triangle/Image
  lanes, a one-line `image.wgsl` fragment multiply for `Image`'s opacity.
  A `Quad`'s opacity is applied to the fragment shader's own *final*
  composited alpha (both the plain-fill and the combined fill+stroke
  case), not pre-multiplied into `color`/`stroke_color`'s own alpha —
  pre-multiplying is only exact for a plain fill; a combined fill+stroke
  quad's "stroke over fill" compositing is non-linear in its two input
  alphas, so scaling them independently before compositing does not scale
  the result by the same factor. The opt-in `VectorPath`/Slug-glyph lanes
  (used by `slug`-feature text and a default-themed `Card`'s own
  fill/border) also multiply their own opacity in — a plain CPU-side alpha
  multiply on a color each lane already computes, unlike rotation/scale
  there, which would need a real `mikui-vector2d-wgpu` adapter pipeline
  change. A clip (`ScrollArea`/`TextField`) pushed inside an active
  rotation/scale scope now narrows against the *transformed* box, not a
  stale untransformed one — exact under a pure scale; under rotation, the
  tightest axis-aligned bounding box, since a GPU scissor can't itself
  rotate (so a rotated clip's content can still paint into the bounding
  box's corners, and a `TextField`'s selection passes split along that
  same looser bound). `mikui-web` sets rotation/scale/opacity as an inline
  CSS `transform`/`opacity` style — note this composites a transformed
  subtree's opacity as one group (CSS semantics), while `mikui-wgpu`
  multiplies each primitive's own alpha independently, so overlapping
  children under partial opacity can render differently between the two
  backends. `mikui-console` dims a `Text`/`Image` row
  (`crossterm::Attribute::Dim`) when opacity drops below `1.0` — its only
  representable piece of the primitive; rotation/scale have no
  terminal-native equivalent. Nested transforms cascade the same way
  nested CSS `transform`s do. Scope not built in this PR (documented, not
  hidden): `transform-origin`/pivot customization, hit-testing under
  transform, rotation/scale for the opt-in `VectorPath`/Slug-glyph/
  `Backdrop` lanes (so a default-themed `Card`'s now-transform-aware
  `Shadow` can visually detach from its still-axis-aligned `VectorPath`
  fill/border under rotation), `Backdrop`'s opacity (its pipeline draws
  with blending disabled entirely, a real pipeline change unlike the
  other lanes' plain color multiply), and per-field mutation setters in
  the C/Python bindings (which expose no per-field setters for any
  property today, not just this one).

### Changed
- A browser host passes the running time to `CanvasHandle::set_animation_time`, not a time that starts again every two seconds: each animation takes its own cycle from it. (#1367)
- **Breaking: start values of four components have a new name (#1332).** Use `Checkbox::default_checked`, `Collapsible::default_open`, `AccordionItem::default_open` and `Tabs::default_selected` where you used `checked`, `open` and `selected`. The old names still compile, and now give a value that only the application changes. `Collapsible::on_toggle` receives the new open state.
- The crate `mikui-wgpu` is renamed `mikui-graphics` (folder `crates/graphics`, library `mikui_graphics`). The `wgpu` feature of `mikui` keeps its name. (#1179)
- **`TextField`'s builder-level `.html_id(...)` is renamed to `.id(...)`,
  and now backs `Component::id()` directly (#564).** `Component::id()`
  was dead code — its default returns `None` and nothing overrode it — so
  `html_id` existed only to avoid colliding with a method nothing used.
  `TextField` now implements `Component::id()` to return the builder-set
  value instead of carrying a separate accessor; `TextFieldProps.id`
  (`crates/runtime/src/tree.rs`) is unchanged, since the tree-level shape
  was already named `id`. `TextField::name` (and the `name` plumbing
  through `TextFieldProps`, `AppTree::push_text_field[_unchecked]`, and
  `mikui-web`'s `set_attribute("name", ...)`) is removed entirely — there
  is no `<form>`/submission concept anywhere in mikui yet, so nothing
  in-tree ever consumed the real HTML `name` attribute it set. Re-add it
  alongside a real form-submission concept if one is ever built, rather
  than carrying unused scaffolding now.
- **`examples/atoms-on-wgpu` now actually selects a Slug font before
  `.run()` when built with `--features slug` (#165), closing the same gap
  #311/#330 closed for `native-showcase`/`component-gallery`.** `main.rs`
  forwarded `slug` down to `mikui-wgpu` already, but never called
  `Mikui::with_slug_font` — so even a `--features slug` build left
  `slug_font_id` unset and kept rendering the title text through the
  bitmap fallback regardless of the flag. `main` now registers the same
  per-example Lato fixture `examples/native-showcase` embeds (#381/#568 —
  a closer visual match for this example's shadcn/ui-styled badges than
  `examples/host-embed-wgpu`/`examples/text`'s own Abel) via a new
  `mikui-text` dependency, factored into a `slug_text_system()` helper, and
  pairs it with `Mikui::from_core(core)?.with_slug_font(text_system,
  font_id)` under `#[cfg(feature = "slug")]`. A new CPU-only regression test
  (`title_text_routes_through_the_slug_lane_once_a_slug_font_is_selected`)
  walks this example's own tree with the font selected and asserts
  `expand_slug_text` actually produces a `Primitive::SlugGlyph` for the
  title — the proof this was previously silently false — and a dedicated
  CI step (`cargo test -p atoms-on-wgpu --features slug`) runs it, since
  nothing in `--workspace` turns this crate's own `slug` feature on
  otherwise. Unlike #311/#330, this does **not** flip `slug` to
  default-on: #323 deliberately keeps `atoms-on-wgpu`'s default (and
  `--no-default-features`) build bitmap-only, and CI's existing `cargo
  tree` assertions pinning that stay green unchanged — only the
  `--features slug` leg's actual runtime behavior changes. A GPU
  golden-image/screenshot check for this example's badge/dot atoms is out
  of scope here — #354's screenshot pipeline (now the
  `shadcn-parity-screenshot` binary under `examples/wgpu-screenshot`) only
  captures `examples/shadcn-parity`'s own Card/Button/Input/ScrollArea
  fixture (the `component-gallery` example it originally targeted was
  removed in #551/#553), and has no coverage of this example's badge/dot
  content either way; tracked as a follow-up (#604).
- **CI: `fmt`, `clippy`, `test`, and `build-release` now run on `macos-latest`
  in addition to `ubuntu-latest` (#23).** Follow-up to #17 / #22, which
  deferred macOS coverage to land the Linux floor first; it pays off most
  behind the Sprint 2+ renderer work, where platform-specific font/surface/
  windowing behavior actually diverges from Linux. Each job gains a
  `strategy.matrix.os: [ubuntu-latest, macos-latest]` axis (`runs-on:
  ${{ matrix.os }}`); the `test` job's existing package-aware legs move from
  a flat `include:` list to an object-valued `leg:` dimension crossed with
  `os:` (36 combinations: 18 legs x 2 OSes) — `include:`'s merge semantics
  against a sibling base dimension are underspecified/surprising enough to
  risk silently collapsing or duplicating legs instead of a clean cross
  product. `mikui-py` is excluded from the new macOS legs (`clippy`'s
  `--workspace` line, `test`'s `workspace-default` leg, and
  `build-release`) as a scope decision, not a workaround for an observed
  failure — `cargo clippy/test/build -p mikui-py` were verified locally on
  macOS and all succeed with no extra linker config; the issue predates
  #5's Linux-only re-inclusion of `mikui-py`, and extending that to a
  second platform is scope this template issue doesn't ask for. Linux
  coverage of `mikui-py` is unchanged. Windows coverage and reworking the
  existing Linux jobs beyond what the matrix requires are out of scope.
- **BREAKING: the Python binding now publishes and imports as plain
  `mikui`, not `mikui-py` / `mikui_py` (#561).** The PyPI distribution name
  (`[project] name` in `crates/py/pyproject.toml`) and the importable
  module name (`[tool.maturin] module-name`) both move to `mikui`, so real
  usage is `pip install mikui` and `import mikui`; the old `import
  mikui_py` no longer resolves to anything — there is no alias. (No
  existing `pip install mikui-py` users are affected: the `mikui-py`
  distribution was never published to PyPI, so this only changes
  source-build / `maturin develop` workflows.) The underlying Cargo
  package stays named `mikui-py` — a crate literally named `mikui` already
  exists in this workspace (`crates/mikui`), and Cargo requires unique
  package names — so this is purely a PyO3-module-name-override change
  (`#[pymodule(name = "mikui")]` on the still-`mikui_py`-named Rust fn in
  `crates/py/src/lib.rs`), not a crate rename; a new test
  (`pyproject_module_name_matches_pymodule_override` in
  `crates/py/tests/smoke_py.rs`) pins `pyproject.toml`'s `module-name`/
  `name` to that override so the two can't drift silently. `cargo test -p
  mikui-py` and the Rust-side `mikui_py::App` paths are unaffected — only
  the *Python-facing* import name changed. `examples/python-example` and
  its README, the root `README.md`'s Python example, and the binding
  tests' embedded Python scripts (`crates/py/tests/smoke_py.rs`) are
  updated to `import mikui` accordingly.
- **`native-showcase` now renders `examples/shadcn-parity`'s own canonical
  `canvas_root()` fixture (#570), not `examples/showcase-common`'s separate
  marketing-style landing page.** Previously the two examples showed
  different content, so a visual difference between this interactive
  window and the shadcn/ui reference could be a real native-vs-shadcn
  parity gap or just the two examples showing different components —
  there was no way to tell. `native-showcase` now depends on
  `shadcn-parity` directly (via that crate's `native-screenshot`
  feature, the same one `examples/wgpu-screenshot`'s
  `shadcn-parity-screenshot` binary already uses, #542/#545) and builds
  its app from that same Card/Button-row/Input-row/ScrollArea tree
  (wrapped in a `ScrollArea`, mirroring #328, since the fixture's own
  measured natural height slightly exceeds the default 1280×720 window),
  so a human (or that native-GPU screenshot tool) can diff this window
  directly against the pinned shadcn/ui reference. A new `cargo test -p
  native-showcase` CI step pins this tree's exact shape. `showcase-common`'s
  `create_showcase_ui` is unchanged and still used by `web-showcase`,
  `console-showcase`, and the Python bindings' own `run_showcase`;
  `create_gallery_ui` is unchanged too, but — unrelated to this PR — has
  had no remaining callers since `examples/component-gallery` was removed
  in #551/#553. `examples/wgpu-screenshot`'s own gallery-section captures
  (`showcase_common::button_section`/`card_section`/…) are also unchanged.
  Font/color/sizing parity between this window and the browser canvas pane
  was a separate concern, closed in #568 below.
- **`native-showcase` and `wgpu-screenshot`'s own `showcase-common` gallery
  capture now embed Lato as their Slug font, not Abel (#568).** Both
  previously registered the condensed-display Abel face (Google Fonts,
  SIL Open Font License 1.1) that predates `examples/shadcn-parity`'s own
  #381 switch to Lato — a closer shape match to shadcn/ui's real
  Inter/Geist character. That left `native-showcase`'s window visibly
  off-type from the shadcn/ui reference (and from `shadcn-parity`'s own
  browser WebGPU canvas pane) even after #570 unified the two examples'
  content onto the same `canvas_root()` tree. Both examples now embed the
  same `crates/text/tests/fixtures/lato/Lato-Regular.ttf` fixture
  `shadcn-parity`'s `canvas_demo` already registers; `examples/wgpu-
  screenshot`'s committed `component-gallery-*.png` goldens are
  regenerated to match (Metal/Apple Silicon, same adapter the prior
  goldens were captured on). `examples/host-embed-wgpu` and
  `examples/text` keep their own Abel embeds unchanged — neither consumes
  `showcase-common`, so they're outside this issue's stated scope.
  Wiring bold/medium Slug weights through `WgpuApp`'s native interactive
  render path (today hard-coded to `None` for every native caller, see
  `crates/wgpu/src/app.rs`'s own `WalkOptions` construction) remains a
  separate, pre-existing gap, not introduced by this font swap — deferred
  to a follow-up issue.
- **`mikui-wgpu`: `WgpuTheme::default()` is now shadcn/ui's light palette,
  not dark (#549).** shadcn/ui's own convention — and
  `examples/shadcn-parity`'s own `theme_for(None)` — is light-first; a
  brand-new app built with mikui previously got dark mode with zero
  configuration instead. `WgpuTheme::dark()` is the new explicit
  constructor for the old default's dark palette. Both constructors now
  source their shadcn-mapped color tokens (`primary`, `secondary`,
  `muted`, `accent`, `destructive`, `border`, `input`, `ring`, …) from
  `mikui-style`'s shared oklch catalog (#548) via a new
  `oklch_to_color` conversion, rather than hand-picked/hand-converted
  literals; `WgpuTheme::dark()` preserves this backend's existing
  per-token alpha corrections exactly, so its *stored token values* are
  byte-identical to the old default's (a new test proves this for 16
  shadcn-mapped fields). The live oklch conversion isn't bit-identical to
  the old hand-rounded f32 literals, though, so a handful of composited
  (alpha-blended) pixels can land on a different final byte even when
  their own token still quantizes to the same one: diffing a real native
  (Metal) capture against the previously-committed one found 33,361 of
  926,720 pixels (3.6%) differing by at most 6/255 per channel, all
  within 3 contiguous regions matching solid button fills (e.g. the
  secondary/destructive buttons), not scattered noise. Cosmetically
  negligible (≤2.4% of full range) and not asserted on by any test, so
  left as-is rather than chasing bit-parity with the old literals.
  **This is a breaking change** for
  `native-showcase`, `host-embed-wgpu`, `examples/wgpu-screenshot`'s
  native component-gallery captures (regenerated in this PR), any other
  consumer calling `WgpuTheme::default()` expecting the old dark
  appearance, and any test asserting dark-specific color values against
  the default theme; such tests should switch to `WgpuTheme::dark()`.
  The C/Python bindings (`mikui-c`/`mikui-py`) are unaffected — neither
  exposes a `wgpu` feature, so neither ever resolves
  `mikui-wgpu`/`WgpuTheme` at all.
  Four related fixes shipped in the same PR, all surfaced by the light
  flip rather than pre-existing:
  - A real window's `Renderer` (and the disabled-dim root backdrop it
    feeds) cleared to a fixed, theme-unaware dark warm gray
    (`native_clear_color`) every frame — harmless while the only built-in
    theme was dark, but left page-level content with no panel/card behind
    it (e.g. `native-showcase`'s own header text) nearly illegible once
    the default flipped to light. `Renderer` now clears to (and
    `root_backdrop_for_window_state` now claims) the active theme's own
    `surface`, kept in sync on every `WgpuApp::set_theme`.
  - The same gap reached two more **public** entry points a real
    `WgpuApp` window doesn't go through: `Renderer::new`'s own
    un-overridden default and `capture_scene_rgba`/
    `capture_scene_rgba_with_slug_weights`'s `None` clear-color fallback
    both also defaulted to `native_clear_color`, so any direct `Renderer`
    or offscreen-capture consumer who renders default-themed content and
    never overrides the clear color still hit the exact same bug. Both
    now default to the *library default theme's* own `surface` instead;
    `Renderer::set_clear_color` is now `pub` (was crate-private) so a
    caller who needs to track some other theme can actually do so. Swept
    every other `wgpu::LoadOp::Clear` site in `mikui-wgpu`/`mikui-web`
    for the same hardcoded-dark-default shape; found none else (`mikui-
    web`'s canvas path already clears to `self.theme.tokens.surface`).
  - `glass_solid_fill`/`glass_tint` (the `GlassMode::Solid` opaque
    fallback and `Blur`'s tint — no shadcn CSS-variable analogue) and
    `caption_on_primary` (painted on top of `primary`, currently reached
    by no in-tree renderer but public API) both stayed pinned to
    `dark()`'s own hand literal in `light()` too — each read fine against
    `dark()`'s own near-white `primary`/opaque-dark-panel look, but
    `light()`'s near-black `primary` flipped the polarity, so any
    consumer painting either (e.g. `host-embed-wgpu`'s pause/settings
    overlay, which uses the library default, for the glass panel) got a
    near-invisible result under the new light default. Measured (WCAG
    contrast ratio, composited at each token's own real alpha in linear
    light, matching this backend's own blend-space contract): glass
    panel text 1.01 → 16.7; `caption_on_primary` on `primary` 1.02 →
    14.7 (dark, unchanged by either fix: 4.74). Both now get their own
    light-compatible tone, guarded by new WCAG-contrast-ratio regression
    tests covering both themes (so a future change to either side can't
    silently regress the other the same way again); the glass fix was
    also visually confirmed by rendering the real `host-embed-wgpu`
    pause and quit-confirm overlays offscreen.
  - `UiBuilder::readonly_row`'s value text (`builder.rs`) was a third
    instance of the same bug: a flat near-white literal
    (`Color::rgba(0.98, 0.94, 0.88, 0.96)`) that read fine on `dark()`'s
    own near-black card chrome but measured 1.12:1 contrast against
    `light()`'s near-white one. Now derives from `tokens.surface_foreground`
    (the same token `title_style` and other card-painted text already use)
    instead, guarded by a new per-theme WCAG-contrast-ratio test. A full
    sweep of `builder.rs`/`theme.rs`/`walker.rs` for any other
    hardcoded-color-literal-outside-`dark()`/`light()`'s-own-constructors
    found no further instance — every other literal is either inside
    `dark()`'s own byte-preserved constructor, inside `light()`'s own
    constructor (and already light-appropriate), a test fixture, or a
    luminance-adaptive helper (`elevation_shadow_color`) that already
    picks white-vs-black overlay from the actual surface passed in.
- **`mikui-web`'s baked-in `styles.css` fallback colors now come from `mikui-style`'s shared light-mode token catalog instead of independently hand-picked hex approximations (#550).** Every `var(--token, fallback)` in `crates/web/styles.css` previously fell back to a guessed Tailwind-scale hex — most were already light-ish approximations (`--background`/`--card` to `#fff`, `--border`/`--input` to zinc-200 `#e4e4e7`, `--muted` to zinc-100 `#f4f4f5`), but `--ring` fell back to blue-500 `#3b82f6` even though shadcn's real `--ring` is a neutral gray (`oklch(0.708 0 0)`) in both themes — any consumer that didn't define its own `--ring` got a blue focus ring instead of shadcn's gray one, and `--destructive`'s red-600 `#dc2626` was a plausible-looking but inexact stand-in for shadcn's actual `oklch(0.577 0.245 27.325)`. Every fallback is now the literal `oklch(...)` value `mikui_style::ColorTokens::light()` carries for that token (`mikui-web` gained a test-only `mikui-style` dev-dependency), pinning this DOM backend's implicit (no-theme-CSS) default to exactly shadcn's light palette — matching `mikui-wgpu`'s own planned `mikui-style`-sourced default (#549, tracked separately) instead of two independently hand-picked copies that could drift from each other or from shadcn's pinned `tokens.css` again. `crates/web/src/lib.rs`'s new `style_drift` test module pins this going forward. This only changes the CSS *fallback* a browser paints when the host app supplies no theme CSS of its own (e.g. `examples/web-showcase`, which defines its own full `tokens.css`-sourced palette, is unaffected) — adding a live, host-overridable CSS custom-property mechanism (the way real shadcn/ui lets a page override `--primary` etc. at runtime) is a deliberate, separate scope cut, not covered here.

- **`WebApp::new()` now actually defaults to light mode (#550).** Its `theme_mode` field was still initialized to `ThemeMode::System`, so a brand-new app with no saved preference on a dark-OS/dark-browser machine added the `.dark` body class unconditionally — making the fallback-literal change above moot on exactly the machines where it mattered most, since those `oklch(...)` light fallbacks only resolve once `.dark` ISN'T applied. The initial field is now `ThemeMode::Light`, and `load_theme_preferences`'s catch-all for an unrecognized stored value (corrupted `localStorage` data — `save_theme_preferences` never writes anything else) now falls back to `Light` too, for the same reason: neither case is an explicitly-saved preference. An explicitly saved `"system"` (or `"dark"`/`"light"`) is untouched and still wins, as `crates/web/tests/theme_default.rs`'s two browser tests confirm.
- **`font-medium` is now parsed for generic `Text` nodes (#440).**
  `mikui_runtime::style::StyleClass::parse` gained a `font-medium` arm,
  setting a new `ResolvedStyle::font_medium: bool` field (mirroring
  `font_semibold`/`font_bold`). `mikui-wgpu`'s `resolved_font_weight`
  (used by both `render_text` and `measure_text`) now resolves it to
  `FontWeight::Medium`, routing to the `slug_font_id_medium` face #434
  already registered — that PR shipped `Medium` unconditionally for
  themed `Button` labels but left this class-driven generic-`Text` case
  as a follow-up, which this closes.
- **`TextEditState` moved from `mikui-wgpu` into `mikui-core`'s shared
  `headless` module (#449), matching `headless::slider`/`headless::
  toggle`/`headless::menu_list`'s pattern.** The caret/selection/IME-
  composition model (#185) was the one interactive primitive still
  wgpu-private rather than living alongside its five siblings — the
  reason `mikui-web` had to depend on `mikui-wgpu` just to borrow it, and
  the reason `mikui-console` couldn't do text editing at all. It now
  implements `HeadlessComponent` (`State = Self`), `Focusable` (a new
  `focused` field, purely additive), and `KeyboardInteractable`, same as
  every other headless component. `crates/wgpu/src/text_edit.rs` is now a
  thin re-export (`pub use mikui_core::headless::TextEditState;`), so
  `mikui_wgpu::text_edit::TextEditState` and every existing wgpu-internal
  call site keep resolving unchanged; `mikui-web`'s `canvas.rs` now
  imports the type from `mikui-core` directly instead of through
  `mikui-wgpu` (which stays a dependency there for everything else the
  `webgpu` canvas feature needs). `mikui-console` gets its own consumer:
  the typed-input edit loop now drives a real `TextEditState` instead of
  a push/pop-at-the-end-only `String`, so Left/Right/Home/End/Delete move
  a real caret mid-string and the rendered block cursor tracks it,
  closing #317's "console caret/selection" bullet. Shift-extended
  selection in the console loop stays open on #317 — this crate reads no
  key modifiers yet, a separate change from this relocation.

- **`mikui-wgpu` can now render bold and medium font weights, not just
  regular (#434).** `TextStyle` gained a `weight: FontWeight` field
  (`Regular`/`Medium`/`Bold`); the Slug render path (`slug_text::
  expand_text_primitive`) and the layout measurer (`WgpuLeafMeasure::
  measure_text_inner`) both resolve it to whichever registered `FontId`
  the renderer currently has for that weight, falling back to the regular
  face when the weight's own face isn't registered. Generic `Text` nodes
  resolve `Bold` from `ResolvedStyle::font_semibold`/`font_bold` (the
  class parser already recognized these; nothing downstream ever read
  them). Themed `Button` labels always resolve `Medium`, unconditionally —
  shadcn renders Button labels at `font-weight: 500` regardless of any
  class, not via `font-medium` class-parsing (which `mikui_runtime::style`
  still doesn't recognize; tracked separately in #440). Wired end-to-end
  for `examples/shadcn-parity`'s WebGPU canvas pane via two new registered
  faces, `Lato-Bold.ttf` and `Lato-Medium.ttf` (same upstream build and
  simple-outline guarantee as the existing `Lato-Regular.ttf`, see
  `fixtures/lato/PROVENANCE.md`); the native `WgpuApp`/`Renderer` path
  keeps its pre-#434 single-weight behavior, since nothing on that path
  renders a weight-classed fixture yet.

  **BREAKING:** `mikui_wgpu::slug_text::expand_slug_text`/
  `expand_text_primitive` each gained a new `slug_font_id_medium:
  Option<FontId>` parameter (after the existing `slug_font_id_bold`); every
  `WalkOptions`/`WgpuLeafMeasure` literal gained a `slug_font_id_medium`
  field alongside `slug_font_id_bold`; `mikui_web::canvas::mount` gained a
  new `slug_font_id_medium: Option<FontId>` parameter (after
  `slug_font_id_bold`) and `EmbeddedRenderer` gained a matching
  `set_slug_font_medium` setter, mirroring the bold-weight pair's own
  shape. An existing caller passes `None` at each new call site to keep
  the pre-#434 single-weight behavior unchanged.

  **BREAKING (review follow-up):** `expand_slug_text`/
  `expand_text_primitive`'s existing `slug_font_id` parameter changed from
  `FontId` to `Option<FontId>`, matching the bold/medium parameters next to
  it — a caller with only a bold/medium face registered and no regular one
  can now pass `None` there directly, rather than a sentinel `FontId` no
  face is registered under. This also fixes a real bug a second review
  pass caught: `EmbeddedRenderer::render_into` previously gated the whole
  Slug expansion on `slug_font_id` (regular) being registered, so a
  bold/medium-only configuration silently painted via the bitmap lane
  while `measure_text_inner` had already reserved layout space against
  that weight's (narrower) Slug metrics — truncating the painted text. The
  gate now triggers on *any* of the three weights being registered.
- **`examples/shadcn-parity`'s WebGPU canvas pane now registers Lato instead
  of Abel for its Slug-lane SFNT face (#381).** #374 first wired a real SFNT
  face into the canvas pane to clear a blocky-bitmap-glyph bug, reusing the
  condensed-display Abel face `examples/host-embed-wgpu`/`native-showcase`/
  `component-gallery` register for the native Slug lane — real glyphs, but
  a shape that didn't match shadcn/ui's own sans-serif reference. Lato
  (Google Fonts, SIL Open Font License 1.1) is a non-condensed,
  general-purpose sans and a much closer match; the issue's suggested
  Inter/Geist were ruled out because both fonts' default instances render
  their `i`, `j`, and `·` as composite `glyf` glyphs, which `mikui-text`'s
  narrow, from-scratch SFNT decoder rejects (confirmed by decoding both
  with that exact decoder; see `crates/text/tests/fixtures/lato/
  PROVENANCE.md`'s "Why Lato, not Inter/Geist" and the new `sfnt_lato.rs`
  coverage). Scoped to the canvas-pane example only — the native examples
  above are unaffected and stay on Abel.
- **BREAKING: adopted `Mik/ui by Miklabs` as the public project identity and
  `mikui` as the canonical package/import namespace, replacing `mkui` across
  every surface (#357).** This is a mechanical, repo-wide rename with no
  behavior change: every Cargo package, Rust crate/import path, the Python
  distribution and import module, the C symbol prefix, and the C++ namespace
  move from `mkui*` to `mikui*`. The crate *directory* layout from #308 is
  unchanged (`crates/mkui` still holds the bridge crate on disk) — only
  package names, import paths, and binding identifiers moved.

  **Rust.** Every workspace package is renamed: `mkui` → `mikui`,
  `mkui-core` → `mikui-core`, `mkui-web` → `mikui-web`, `mkui-wgpu` →
  `mikui-wgpu`, `mkui-console` → `mikui-console`, `mkui-runtime` →
  `mikui-runtime`, `mkui-text` → `mikui-text`, `mkui-layout` →
  `mikui-layout`, `mkui-hud` → `mikui-hud`, `mkui-vector2d` →
  `mikui-vector2d`, `mkui-vector2d-wgpu` → `mikui-vector2d-wgpu`,
  `mkui-vector2d-svg` → `mikui-vector2d-svg`, `mkui-c` → `mikui-c`, `mkui-py`
  → `mikui-py`. Update `Cargo.toml` dependency names and any Git/path
  dependency to match (e.g. `mkui-core = { path = "..." }` →
  `mikui-core = { path = "..." }`; a Git dependency on
  `https://github.com/mikbry/ui` now resolves `mikui*` package names from
  the same repo). Rust import paths follow the same substitution
  (`mkui_core::components::Mkui` → `mikui_core::components::Mikui`, etc.).
  The `MkuiError` / `MkuiErrorCode` types, and every `mkui_*` constant and
  function, are renamed to their `Mikui*` / `mikui_*` equivalents; the old
  names are removed, not aliased.

  **Python.** The distribution is now `mikui-py` and the importable module
  is `mikui_py` (`import mikui_py`, previously `import mkui_py`). Update
  `pip install` / `pyproject.toml` / `requirements` references accordingly.
  The old `mkui_py` module no longer exists.

  **C and C++.** The checked-in header moved from
  `crates/c/include/mkui_c.h` to `crates/c/include/mikui_c.h`; the linked
  library is `mikui_c` (`-lmikui_c`, `libmikui_c.{a,so,dylib}`), and every
  `mkui_*` C function/type/constant (e.g. `mkui_app_new`, `MkuiApp`,
  `MkuiResult`, `MKUI_SUCCESS`, `MKUI_BUTTON_PRIMARY`) is renamed to its
  `mikui_*` / `Mikui*` / `MIKUI_*` equivalent. The C++ header moved from
  `bindings/cpp/mkui.hpp` to `bindings/cpp/mikui.hpp` and its namespace
  moved from `mkui` to `mikui`. **Existing C/C++ binaries must be rebuilt
  and relinked against the new header and library — the old `mkui_*`
  exports are gone, not kept as aliases.**

  **Web.** `mkui-web`'s rendered DOM class names (e.g. `.mkui-toggle`,
  `.mkui-toggle--checked`) and the `mkui-theme-mode` / `mkui-color-theme`
  `localStorage` keys are renamed to their `mikui-*` equivalents. A
  consumer styling against the old `.mkui-*` classes needs to update their
  selectors; a returning user's previously saved theme preference resets
  once under the new `localStorage` key (no migration shim — a one-time,
  expected side effect of the rebrand).

  **Not renamed:** the `crates/mkui` directory path (per #308), and
  historical `CHANGELOG.md` entries and `docs/architecture/*.md` ADRs,
  which describe the project as it was at the time they were written and
  are left as-is.

- **`git mv crates/mkui crates/mikui`, completing on-disk consistency with
  #357 (#368).** #357 deliberately left this one directory unrenamed (the
  bridge crate's directory happened to be exactly its old package name with
  no `mkui-` prefix to strip, unlike every other crate directory). Every
  live reference to the `crates/mkui` path — the workspace `members`/
  `default-members` lists, the `crates/py` and `crates/c` sibling relative
  `path = "../mkui"` dependencies, the example crates' `path =
  "../../crates/mkui"` dependencies, a CI workflow comment, and README.md's
  crate-layout section — now points at `crates/mikui`. Purely cosmetic:
  directory names are invisible to consumers, so this has no effect on
  Cargo package names, Rust import paths, or binding identifiers, all of
  which #357 already completed. Historical `CHANGELOG.md` entries and ADRs
  that name the old `crates/mkui*` paths as of when they were written are
  left as-is, per the same rule #357 followed.
- **One interaction-state store per window (#1236).** `mikui-core` adds
  `interaction::InteractionState`, and the Graphics, Web canvas and Console
  hosts keep focus, hover, scroll offsets and text-gesture state in it. The
  state is bound to one tree: it is cleared when the tree is replaced and
  drops a node's state when the node goes, so neither needs a hand-written
  reset. A scroll area that is alive but not laid out, for example hidden at
  the current width, now keeps its offset on Graphics and Web canvas.
- **The Graphics renderer splits what the application shares from what a window owns (#1237).** Device, queue, pipelines, samplers, image textures, the glyph cache and vector geometry belong to the application; targets, bind groups, clear colour and font selection belong to a window. The application keeps the shared part and window constructors borrow it, so it outlives any one window. Pipelines are cached by intermediate format and sample count, and the present pipeline by surface format. Nothing changes on screen, and no second window is offered yet. `mikui-vector2d-wgpu` gains `SlugGeometry` and `SlugAdapter::with_geometry`, so several adapters can share one geometry cache.

### Added
- **New `mikui-style` crate: shared color-token catalog sourced from shadcn's pinned `tokens.css` (#548).** `mikui-core` deliberately stays colorless by design, leaving `mikui-wgpu`'s `WgpuTheme` and `mikui-web`'s CSS variables as two independent, hand-picked copies of the same palette — a future `mikui-metal` would have had to invent a third. `mikui-style` is a new, zero-dependency crate sitting conceptually between `mikui-core`'s abstract `ThemeMode`/`ColorTheme` and each color-capable backend: `Oklch` + `ColorTokens` hold the literal oklch numbers from `tokens.css`'s `:root`/`.dark` blocks as plain spec data (no renderer-specific blend-space correction, per the #512/#547 lesson), `ColorTokensRefinement` is an optional partial override mirroring Zed's `ThemeColorsRefinement` pattern (formalizing what `examples/shadcn-parity::light_theme()` already does ad hoc), and `SurfaceMaterial` is a reserved, currently-unused extensibility slot (e.g. for future macOS/iOS Liquid Glass work) so this crate's shape doesn't need a breaking redesign later. A drift test reads the real pinned `tokens.css` file and asserts every `ColorTokens` field matches it exactly, in both directions. Migrating `mikui-wgpu`'s default theme, `mikui-web`'s alignment, or `native-showcase`'s light/dark toggle onto this crate is out of this issue's scope — each is its own blocked follow-up.

- **`active:`/`focus:` state-variant classes get their first real backend
  consumers in `mikui-wgpu` (#359), a follow-up to #294/#366.**
  `ResolvedStyle` gains `active_colors()`/`focus_colors()` accessors,
  mirroring the existing `hover_colors()`/`disabled_colors()` shape.
  `render_button` now applies a class-declared `active:` override while
  `WalkOptions::armed_node` (#366) names the button — ahead of the
  `hover:` branch, so `active:` wins over `hover:` on a press the same way
  Tailwind's cascade does — and `render_text_field` applies a
  class-declared `focus:` override while `AppTree::focused_text_field`
  (#312) names the field, in place of the theme's own built-in focus
  look. #359 originally assumed `active:` needed a new press/release
  model of its own; #366 had already built one (`PointerState::armed` /
  `WalkOptions::armed_node`) for an unrelated reason, so this is a
  mechanical copy of the `hover:` pattern, not a new design. `focus:` on a
  plain `Button` (needs real keyboard/gamepad focus traversal, #203) and
  `mikui-wgpu` hover on a non-`Button` leaf (no non-`Button`/`TextField`
  node is hit-tested today) stay deferred — see #359's follow-up
  discussion for why each is a genuine blocker, not a scope cut.

- **Real OS clipboard copy/cut/paste for a focused `TextField` on both backends (#447), superseding #317's clipboard bullet.** Ctrl/Cmd+C/X/V did nothing on web or native even though `TextEditState::copy`/`cut`/`paste` (#185) already existed and were tested — nothing wired a real clipboard to them. The issue's original framing assumed wiring `arboard`/`navigator.clipboard` directly into `crates/wgpu/src/app.rs`/`crates/web/src/canvas.rs`; an architecture correction redirected this through `mikui-core`'s existing `PlatformHost` trait (`crates/core/src/platform.rs`, from closed #206) instead, which neither backend had started consuming and which was missing a paste/read method. `PlatformHost` gains `paste_from_clipboard`/`copy_to_clipboard_then`, both callback-based (not a direct `Result` return) because a web host's real clipboard access is `Promise`-based — `copy_to_clipboard` itself is unchanged, kept for the pure-copy case that never depends on the write's outcome. `WgpuApp`/the web `CanvasApp` each gain a `platform_host` seam (`WgpuApp::set_platform_host`, `Mikui::with_platform_host` on both `mikui-wgpu`'s own high-level `Mikui` and the top-level `mikui` facade); `WgpuApp` defaults to no host configured (not `NoopPlatformHost`) so an unconfigured app's Ctrl/Cmd+C/X/V stay the pre-#447 no-op instead of silently reaching an always-succeeding clipboard. `mikui-web`'s canvas ships its own `WebClipboardHost` (`navigator.clipboard`, feature-detected); `native-showcase` adds an `arboard`-backed demo (`default-features = false`, evaluated for maintenance/transitive footprint same as #201's SVG work applied before banning svgtypes/usvg in `deny.toml`) — its `clipboard-win`/`error-code` Windows-only transitives are BSL-1.0, scoped into `deny.toml` via `licenses.exceptions` for exactly those two crates. Ctrl+X on both backends only deletes the selection once the clipboard write has actually succeeded (not merely been dispatched) — both defer the delete to `copy_to_clipboard_then`'s completion callback, re-checked against a snapshot of the selection taken at keypress so a selection that changed while the write was in flight isn't blindly deleted; a dispatch that reports success but whose completion later fails (or, on web, a write deferred until its `Promise` resolves) now correctly leaves the field untouched too, rather than deleting on the strength of dispatch alone. An empty paste (`navigator.clipboard.readText()` resolving to `""` when the real clipboard holds only an image or a file) is also a no-op rather than deleting a selection and inserting nothing, and on native the same empty-paste guard now applies even though no `PlatformHost` this crate ships can trigger it today. Ctrl/Cmd+V's paste on both backends is now also re-checked against a snapshot of the focused field taken at keypress before it's applied — mirroring Ctrl+X's existing cut snapshot — so a paste that outlives a refocus to a different field (while the async web read, or a future async native read, is still in flight) can no longer land in the wrong field. Native's Ctrl/Cmd+C/X/V now match on the logical key (`winit::keyboard::Key::Character`, layout-aware) instead of the physical key position (`PhysicalKey::Code`, QWERTY-labeled regardless of the active layout) — the latter made the shortcuts fail to copy/cut/paste at all on a non-QWERTY layout (Dvorak, AZERTY, …), since the physical key position matched didn't necessarily type 'c'/'x'/'v' under that layout. Web was unaffected; its keydown handling already read the DOM's layout-aware `key` string.

- **`native-showcase` gets a live light/dark theme toggle, sourced from `mikui-style`'s token catalog (#548) via `WgpuTheme::default()`/`::dark()` (#549) — the same toggle shape `examples/shadcn-parity`'s own `webgpu.html` pane already demonstrates on the web backend (#552).** `WgpuApp` gains an opt-in (`false` by default) F6 keybinding — `WgpuApp::set_theme_toggle_enabled`/`theme_toggle_enabled`, and `WgpuApp::toggle_theme` as the underlying swap, built on `WgpuApp::set_theme` (added by #549) so it inherits that method's identical-theme no-op guard and clear-color/tree-dirty side effects. Threaded through the high-level `Mikui` facade as `with_theme_toggle(bool)`, on both `mikui-wgpu`'s own `Mikui` and the top-level `mikui` crate (wgpu-only, like `with_platform_host`) — stored as its own field rather than set directly on the pre-built `WgpuApp`, since the declarative construction path's `into_app` discards that instance entirely in favor of a fresh one (same pitfall #311/#447 already fixed for `text_system`/`platform_host`). No new keybinding is armed for any other `mikui-wgpu` consumer; `native-showcase` is the one example that opts in, since it has no host chrome of its own to put a toggle button in (the web pane's own DOM button has no native equivalent). A held F6 does not strobe the theme — `event.repeat` is checked before toggling.

- **Double/triple-click word/whole-value selection in `mikui-wgpu`'s native `TextField` (#571), the double/triple-click selection #446 explicitly left out of scope.** `WgpuApp` tracks each press's node/position/instant plus a click count (capped at 3) in a new `last_text_field_press`; a press within the standard double-click interval (500ms) and radius (4 logical px) of the last one on the *same* field advances that count instead of resetting it. A 2nd click selects the word (or, symmetrically, the run of non-word characters, e.g. whitespace) under the pointer via two new `mikui-wgpu::components` helpers — `word_click_byte_at_x` (the clicked glyph's own byte offset — not `caret_for_x`'s nearest-*boundary* one, which disagrees with it for a click past a glyph's own midpoint) and `word_range_at` (the word/non-word boundary scan itself) — surfaced through a new `text_field_word_click_hit`, the double-click counterpart to the existing `text_field_caret_hit`. A 3rd click selects the field's entire value; a single-line `TextField` has no separate "select line" tier, so triple-click and select-all collapse to the same gesture. Neither a word- nor a select-all-click begins a drag the way a plain single click's `begin_text_field_drag` does — the whole decision (`WgpuApp::handle_mouse_press`) is now one method the real event handler calls, factored out the same way `handle_mouse_release` already was, so a test drives it through real presses/releases rather than re-implementing the click-count wiring by hand. `mikui-web`'s `canvas::CanvasApp` — which otherwise mirrors `mikui-wgpu`'s drag-select exactly — does not get this yet; tracked as a follow-up.

### Fixed
- **`examples/shadcn-parity`'s `canvas_root()` now takes a `harness: bool`
  parameter gating its fixture-only `parity-*` marker classes, stopping
  `examples/native-showcase`'s per-frame "unrecognized class token"
  log spam (#587).** `card()`/`buttons()`/`inputs()`/`scroll_area()`'s
  `parity-*` classes exist solely to pair with `shadcn.html`'s own CSS for
  the side-by-side comparison page — `mikui-runtime`'s utility-class
  parser has no idea what they mean and logged a dropped-token warning for
  each one, every frame. Since #570, `native-showcase` renders this same
  `canvas_root()` tree for its own general demo window, which has no
  `shadcn.html` counterpart to pair those classes against, so it now calls
  `canvas_root(false)` (same tree shape, no comparison-only classes, no
  log spam) while the two consumers that actually diff against
  `shadcn.html` pixel-for-pixel — `examples/wgpu-screenshot`'s
  `shadcn-parity-screenshot` binary and `shadcn-parity`'s own browser
  WebGPU canvas pane — call `canvas_root(true)` to keep the classes. The
  DOM pane (`shadcn-parity`'s own `web::start`) is unaffected: it always
  needs the markers to pair with `shadcn.html`'s CSS, so it calls
  `card(true)`/`buttons(true)`/`inputs(true)`/`scroll_area(true)` directly.
- **`mikui-wgpu`'s `card_shadow` token was still roughly an order of
  magnitude too strong/diffuse vs. shadcn's near-invisible reference
  shadow, and had no directional offset at all (#507).** #481 fixed the
  shadow's falloff *shape* (hard edge → a real analytic gradient) without
  retuning `card_shadow`'s own magnitude, by design — but that token's
  `blur_radius: 10.0, spread: 2.0, alpha: 0.35` had been tuned by
  #430/#442 specifically to compensate for the pre-#481 hard-edge bug
  ("the only lever available was making the flat band wide/opaque enough
  to read as a shadow", per `theme.rs`'s own doc at the time) — direct
  measurement against the issue's cited reference (`0 1px 2px 0
  rgb(0 0 0 / 0.05)`) confirmed the now-stale overtune painted a large,
  symmetric, diffuse halo wrapping the whole card instead of a barely-
  visible, bottom-weighted sliver. Fixed in two parts: (1) `ShadowStyle`
  (and the `Shadow` primitive it feeds) gained `offset_x`/`offset_y`
  fields — a type-level change threaded through `render::shadow::
  shadow_vertices`, which now translates the quad/`local_pos` reference
  origin by the offset before anything else runs, so `shadow.wgsl`'s own
  SDF math needed no change at all (it only ever sees a position relative
  to that already-shifted origin, never an absolute coordinate); every
  pre-#507 call site passes `0.0, 0.0`, reproducing the old symmetric-
  expansion-only shape bit-for-bit. (2) `card_shadow` retuned to
  `blur_radius: 2.0, spread: 0.0, alpha: 0.05, offset_y: 1.0` — taking
  the CSS blur-radius/offset values directly now that `blur_radius *
  0.35` (the same falloff conversion `shadow`/every `expand_amount` call
  site already used) gives a real, if now sub-pixel, analytic falloff
  instead of needing to be inflated to read as anything at all (see
  `theme.rs`'s `card_shadow` doc for a naming note: this repo's pinned
  Tailwind v4 fixture resolves `shadow-sm` to a *stronger* two-layer
  value than the one the issue cites under that name — the issue's own
  explicit numbers were followed as written). #442's dark-theme
  calibration math (`elevation_shadow_color`) needed no retune of its own
  constants — `CALIBRATION_ALPHA`/`DARK_OVERLAY_NOMINAL_ALPHA` still
  record the real value a past CI run was measured at — but the
  *default* theme's derived dark-surface overlay moves mechanically with
  the new alpha (≈`0.000362`, down from ≈`0.002852`), strictly weaker on
  every channel, so the non-regression invariant that value's own pixel
  test guards (never tying or exceeding `card_fill`'s own composited
  byte) only gains margin.
- **`ButtonVariant::Outline`/`Secondary` hover fill read the wrong token
  family, compounded by #504's own light-theme gap (#509).**
  `ButtonVariant::Outline`'s hover fill/label resolved to
  `tokens.primary`/`primary_foreground` —
  real shadcn's own recipe for this variant, verified directly against
  the pinned SHA's source
  (`shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`,
  `apps/v4/registry/new-york-v4/ui/button.tsx`), is `border bg-background
  shadow-xs hover:bg-accent hover:text-accent-foreground dark:border-input
  dark:bg-input/30 dark:hover:bg-input/50` — a different token family
  entirely for light mode's hover, not just #504's wrong-value
  light-theme inheritance on top of the right one. New
  `ThemeTokens::accent`/`accent_foreground` fields (shadcn's
  `--accent`/`--accent-foreground`) back the light-mode hover,
  defaulted/overridden the same way `primary`/`primary_foreground` are.
  `ButtonVariant::Secondary` also resolved to
  `primary`/`primary_ring`/`primary_foreground`, but real shadcn's own
  `Secondary` recipe (verified the same way: `bg-secondary
  text-secondary-foreground hover:bg-secondary/80`) uses neither
  `primary` nor `accent` — it dims `secondary`'s own fill and leaves the
  label color unchanged on hover; resolved that way now, dimming
  `button_secondary_idle_fill` (the token `idle_fill` itself paints, and
  the one `light_theme()` overrides) rather than the raw `tokens.secondary`
  token directly — `light_theme()` never overrides `tokens.secondary` at
  all, so dimming it directly would have silently repainted this hover
  in the *dark* theme's own `--secondary` gray even in light theme, the
  same shape of bug #504 fixed for `primary` one token family over
  (`active_label` reusing `idle_label` verbatim), deliberately diverging
  from issue #509's own text (which named `accent` for both variants)
  once the real, verified recipe for `Secondary` specifically turned out
  not to match. A full
  `tokens.primary`/`primary_foreground` consumer audit across every
  crate and example in this workspace (not just `mikui-wgpu`) found no
  other production call site needing a token-family change — every other
  consumer (`slider`, `toggle`, `segmented_select`, `progress_bar`,
  `ButtonVariant::Link`/`BadgeVariant::Default`/`BadgeVariant::Link`,
  `WgpuTheme::input`'s `selected_text_color`) already reads the
  *correct* token for its own recipe; #504's light-theme fix already
  corrected their shared *value* bug. `text_style_active`'s own
  `primary_foreground` use has no real caller yet (checked via the same
  whole-workspace grep), so it's unaffected in practice either way.
  Known, deliberately out-of-scope gaps found along the way: `Outline`'s
  `active_stroke`/`idle_stroke` already diverged from each other
  (`surface` vs `input`) before this fix; `Secondary`'s `idle_label`
  reads `surface_foreground` rather than real shadcn's own
  `secondary_foreground`; and `Outline`'s real *dark*-mode hover
  (`dark:hover:bg-input/50`) is a third recipe this one `accent` token
  can't represent — this codebase's own `idle_fill` for the same variant
  has the mirror-image version of this gap (it always applies the
  *dark*-only `dark:bg-input/30` recipe, light or dark theme instance
  alike), so this isn't a new inconsistency introduced here, just not
  fixed here either; it would need `button_style` to know which theme
  it's resolving for, which it currently doesn't.
- **`mikui-wgpu`'s selected-text recoloring, rebuilt from scratch: five
  prior rounds (#504) each patched one more glyph-type-specific case
  (Slug/bitmap-fallback color resolution, a truncated field's own
  ellipsis, stripped leading whitespace, partial-advance containment,
  per-output-pixel clipping in the bitmap lane) that all traced back to
  the same root cause — recoloring decided from *logical*
  advance-cell/cluster-index math rather than from a glyph's *actual
  rendered ink position*. This round removes that whole family of
  special cases rather than adding a sixth: `text_field_editable` now
  paints the label's value up to five times — plain passes open-ended
  left, open-ended right, open-ended above (bounded to the highlight's
  own x-range), and open-ended below (same x-range) of the real
  selection highlight, plus a `selected_text_color` pass clipped to the
  highlight rectangle exactly — each pass scoped by an ordinary
  `Scene::push_clip`/`pop_clip` (#336) the GPU scissor (and, off the GPU
  path, the CPU tessellator's own clip-aware triangle culling) resolves
  per pixel. Recoloring is now purely a function of *where ink lands on
  screen*, decoupled entirely from which glyph produced it — Slug,
  bitmap, bitmap-fallback, a synthesized ellipsis, all paint through the
  same four-plus-one partition with no per-type branch left anywhere in
  the recoloring path. `Text` loses the `selection: Option<TextSelection>`
  field the original round added (breaking, reverting that round's own
  breaking change) — `TextSelection`/`glyph_is_selected`/`glyph_color`/
  `run_truncation_boundary`/`pixel_falls_in_highlight` and every other
  per-glyph-type recoloring helper are gone along with it, so an external
  `Text { .. }` struct-literal construction (e.g. `examples/text`'s own
  Slug demo, updated here) drops its `selection: None` field entirely
  rather than supplying one.

  Two design flaws surfaced during review and were fixed before this
  landed, not after: the first pass bounded the left/right plain passes
  to the field's own padded text rect, which dropped ink that
  legitimately overhangs past a glyph's own advance cell (e.g. a
  descender's negative left sidebearing) whenever a selection starts at
  the very first character — fixed by making those two passes open-ended
  (a 10,000px clip margin) instead of rect-bounded. The fix for *that*
  then over-corrected by giving the selected pass the same open-ended
  *vertical* extent, which would have recolored a selection's entire
  column rather than just the visible highlight band, catching an
  ascender/descender/anti-aliasing halo that sits in the highlight's
  x-range but outside its y-range — fixed by adding the two above/below
  plain passes and clipping the selected pass to the highlight rectangle
  on all four edges again, exactly. Separately, the GPU scissor
  (`scissor_rect_px`) floors a clip's near edge and ceils its far edge by
  design (#336 — "a clip never shaves a whole device pixel off content
  that is genuinely unclipped"), which makes two adjacent passes'
  scissors overlap by one physical pixel at a fractional physical
  boundary, each then overpainting the other's ink there — review-caught
  and confirmed as a real, full double-painted pixel at any *fractional*
  device-pixel ratio (1.25x, 1.5x), not merely a sub-pixel residual:
  snapping the highlight rectangle's edges to whole *logical* pixels
  (still done, for a separate reason below) only closes this at an
  *integer* ratio, where a rounded logical edge always lands on an exact
  physical pixel too. The real fix is a second clip primitive,
  `Scene::push_clip_exact`/`Primitive::PushClipExact`, which every one of
  `text_field_editable`'s five passes now uses instead of plain
  `push_clip`: its GPU scissor rounds *both* edges to the nearest physical
  pixel rather than flooring/ceiling, so two sibling clips that share a
  logical boundary resolve it to the *same* physical pixel regardless of
  device-pixel ratio — floor and ceil can disagree on a fractional value,
  but the same function applied to the same input never does. Scoped to
  this one call site rather than changing every clip's own rounding
  mode: the old floor-near/ceil-far behavior (`ClipRounding::Outward`)
  stays the default for every other clip (`ScrollArea`'s own single,
  isolated scope among them), which genuinely relies on never shaving a
  device pixel off content that sits right at its own boundary — a
  guarantee nearest-rounding does not carry and an isolated clip has no
  sibling to need it for.

  A second, independent gap surfaced while implementing this: narrowing
  a pushed clip against its active ancestor used to happen in *logical*
  space (`Rect::intersect`) before converting once at the end — but
  `Rect::intersect` stores a narrowed rect's far edge as `origin + size`,
  and a later `width_end()` call recomputes it by re-adding, which isn't
  always bit-identical to the original edge. A direct `f32` sweep
  confirmed this really disagrees (not hypothetically) for roughly half
  of a wide range of inputs whenever an ancestor's own fractional-origin
  clip (e.g. a `ScrollArea` scrolled to a non-whole offset) binds one
  sibling clip but not another sharing the same boundary — a `TextField`
  nested in a scrolled `ScrollArea` is a real, reachable composition.
  Fixed by tracking each pushed clip's exact logical edges (`x0, y0, x1,
  y1`, not a `Rect`'s `origin + size`), each tagged with the
  `ClipRounding` of whichever side's value actually won the narrowing —
  the ancestor's, when its edge is the binding one, not unconditionally
  the mode of the clip being pushed, so an ancestor's own edge still
  rounds the same way through every descendant that inherits it as the
  ancestor's own unnarrowed scissor does. Narrowing happens with plain
  `f32::max`/`f32::min` on the edge values themselves — the narrowed far
  edge *is* `min(a, b)`, never reconstructed from a stored size — with
  physical-pixel conversion deferred to draw time, and emptiness checked
  in logical space before any rounding (so a child clip that only
  *touches* its ancestor, one's far edge exactly equal to the other's
  near edge, still narrows to "nothing to draw" rather than a spurious
  1px sliver). This replaces `Rect::intersect`-based narrowing for
  *every* nested clip across all three real dispatch paths — a
  `ScrollArea` nested inside another `ScrollArea` narrows through the
  same code and gets the same fix, not only `TextField`'s own passes.
  The push/pop clip-stack logic, previously duplicated three times
  (`render/mod.rs`, `render/embedded.rs`, `render/capture.rs`'s
  `draw_images`), is now one shared function (`render::
  apply_clip_primitive`), so the `PushClipExact → ClipRounding::Nearest`
  mapping can only be wrong in one place.

  **A third, review-reported gap** in that same tagging rule: tying the
  narrowed result to "the ancestor's, when its edge is the binding one"
  above still fell through to the *child's* mode on an exact tie — when
  a child's own edge is numerically *equal* to its ancestor's, not
  strictly inside it. Not a rare case: `text_field_editable` has no
  `CLIP_MARGIN` widening on the side bordering the field's real content,
  so a field that fills its container exactly (no padding) ties a
  selection pass's edge against the container's. At `x = 23`, `23 * 1.25
  = 28.75`: the container's own `Outward` scissor floors this to 28, a
  tied child's `Nearest` mode rounds it to 29 — a real, observable
  one-column gap between a selection pass and the container clipping it,
  dropping a drawable column and potentially cropping glyph overhang.
  Fixed by changing the tie-break itself: on an exact tie, the
  ancestor's value *and* mode win outright, collapsed into one function
  (`render::apply_clip_primitive`'s `narrow_edge`, parameterized only by
  near-vs-far direction) so the rule can't independently diverge between
  the x and y axes or between the near and far edge — exactly the kind
  of drift that produced this report. Doesn't reopen the sibling-tiling
  case the second gap's fix exists to close: two sibling `PushClipExact`
  passes can only tie with the same ancestor edge from opposite sides if
  the ancestor's own box has zero extent there, which narrows both to
  the empty sentinel rather than two live, disagreeing siblings.

  **Flagged, not fixed:** a `PushClip` (`Outward`) child *strictly*
  inside a `PushClipExact` (`Nearest`) ancestor, with no tied edge, can
  still exit the ancestor's own physical box by a pixel (ancestor edge
  `23.0` rounds to 29; a child strictly inside at `23.1` rounds to 28,
  one pixel outside its own ancestor) — a containment gap, not a
  shared-boundary rounding gap, and fixing it would mean resolving
  physical edges at push time and clamping to the ancestor's own box.
  Confirmed unreachable today (nothing in this crate pushes a plain
  `PushClip` inside a `PushClipExact` scope), so no real call site is
  affected yet.

  The highlight rectangle's edges are still snapped to whole logical
  pixels, now solely so the open-ended plain passes' `± 10,000px` margin
  arithmetic stays numerically exact in `f32`, independent of how the
  physical scissor itself rounds. The caret's own x/y are not snapped the
  same way, so it can sit up to 0.5px off the highlight's edge in either
  axis — a pre-existing gap, unchanged by this round. **Breaking:** adds
  a new, non-`#[non_exhaustive]` public variant, `Primitive::
  PushClipExact` — an external consumer that exhaustively matches on
  `Primitive` (ADR 0006's "retained escape hatch" for a custom renderer
  backend) needs a new arm.

  **A fourth round, superseding the third's tie-break entirely:** that
  round's "on an exact tie, the ancestor's value *and* mode win outright"
  rule is what produced this round's own two findings — a nested clip
  escaping its ancestor by a physical pixel (exactly the case the third
  round's own changelog entry above flagged as "confirmed unreachable
  today" and left unfixed), and selected ink painting past the
  highlight's own boundary. Both traced back to one design mistake:
  ancestor-contains-child (a `TextField` nested inside a `ScrollArea`'s
  clip) and these-five-passes-partition-a-region are not the same
  relationship, and sharing one tie-breaking rule between them was
  fragile by construction — a new counterexample surfaced in each of the
  three previous rounds. Replaced with three separate rules, with no
  cross-clip tie logic anywhere:
  1. **Containment**: every clip ([`Primitive::PushClip`], the only
     clip-pushing primitive left for ordinary nesting) rounds its own
     logical edges to physical pixels independently (floor the near
     edge, ceil the far edge — `render::outward_box`), *never* inheriting
     a mode from its ancestor, then intersects the result with the
     ancestor's own already-physical box via plain `f32::max`/`f32::min`
     on the edges (`render::PhysEdges::intersect`). `child ⊆ ancestor`
     then holds by construction — a set intersection is always a subset
     of both operands — with no special case for a tie, and no
     "confirmed unreachable today" caveat needed: the previously-flagged
     containment gap cannot occur for *any* pairing anymore, not just the
     ones this crate happens to construct today.
  2. **Selection snapping**: a `TextField`'s highlight's four logical
     edges snap to physical pixels exactly once, via a pixel-center rule
     (`render::snap_to_pixel_center`: physical pixel `i` is selected iff
     its center `i + 0.5` falls inside `[start_logical * dpr, end_logical
     * dpr)`) — not the floor/ceil `outward_box` uses for ordinary
     containment, which is what let the third round's selected pass
     disagree with its own highlight's actual pixel-center boundary. At
     1.25x, a boundary at logical `x = 23` has pixel center `28.75`,
     which snaps to physical `29` — *not* `28`, the value `Outward`
     rounding (or the third round's "ties go to the ancestor") would
     have produced.
  3. **Passes**: each of a `TextField`'s five passes — now pushed via a
     single new primitive, `Primitive::PushSelectionPass(Rect,
     SelectionPass)`, carrying the *same*, un-pre-snapped highlight rect
     every time, tagged only by which of the five slices
     (`PlainLeft`/`PlainRight`/`Top`/`Bottom`/`Selected`) it represents —
     builds its own box directly from the ancestor's own resolved edges
     and the shared snapped boundaries (`render::selection_pass_box`).
     By construction these five intervals are pairwise disjoint and
     their union is exactly the ancestor, with no overlap, no gap, and
     no coincidence-tie-breaking needed; an empty pass (e.g. a selection
     flush against the ancestor's own edge) is a normal, non-special-
     cased outcome. The "fringe" pixel between an ancestor's own
     rounding and the selection's snapped boundary (physical `28` in the
     example above) now reliably paints the ordinary plain text color —
     not dropped, not double-painted, not left wrongly selected — because
     the plain-left pass's own far edge is the *same* shared snapped
     value the selected pass's near edge uses, so whichever one the
     ancestor's box doesn't already exclude picks it up automatically.

  `Primitive::PushClipExact`/`Scene::push_clip_exact`/`ClipRounding`
  (the third round's second rounding mode, which made nesting fragile
  round after round) are deleted outright rather than kept alongside the
  new primitive — nothing outside `text_field_editable`'s own five
  passes ever used it (grepped, not assumed), and `apply_clip_primitive`
  now resolves every clip's physical box at *push* time (passing the
  frame's device-pixel ratio and target size through on all three real
  dispatch paths, the backdrop composite site, and the offscreen
  capture's `Image` arm — previously deferred to draw time), rather than
  deferred, so there is no second rounding mode left for a future round
  to conflate with the first. Verified against a parameterized sweep
  (`render::tests::
  text_field_selection_clip_sweep_satisfies_containment_partition_and_pixel_center_invariants`)
  covering every DPR in `{1, 1.25, 1.5, 1.75, 2, 2.5, 3}` plus three
  mismatched-axis ratios, the field's own logical position stepped by
  0.05 across 3px, a fractional scroll-style translation on the other
  axis, and an ancestor clip swept across both coincident and non-
  coincident positions relative to the highlight — asserting containment,
  pairwise-disjoint-and-ancestor-covering passes, and the selected pass's
  pixel-center subset invariant on every point, including this round's
  own two named repros directly. A synthetic fixture from the third
  round's own test suite (two clips that only *touch*, one's far edge
  exactly equal to the other's near edge) now narrows to a real, if thin,
  physical box (e.g. `[26, 27)`) rather than "nothing to draw" — a
  legitimate behavior change following directly from Rule 1's
  independent-then-intersect construction (outward rounding genuinely
  covers that shared pixel from both sides), not a regression, so that
  test is deleted rather than special-cased.

  **Breaking (on top of the breaking change above):** `Primitive::
  PushClipExact` is removed again, replaced by `Primitive::
  PushSelectionPass(Rect, SelectionPass)` and a new public `SelectionPass`
  enum — an external consumer exhaustively matching on `Primitive` needs
  another arm update; `Scene::push_clip_exact` is replaced by `Scene::
  push_selection_pass`.

  **A fifth round, two further gaps the review caught in this round's
  own mechanism:**

  **P2 #1 — logical emptiness must be checked *before* rounding, not
  after.** Rule 1 as shipped above rounded a pushed `PushClip`'s own
  edges independently (via `outward_box`), then intersected the result
  with its ancestor's already-physical box — correct *if* the two were
  already known to overlap, but missing a check: two clips that are
  genuinely disjoint (or merely touching) in *logical* space can still
  round toward each other into a non-empty *physical* overlap, since
  outward rounding (floor the near edge, ceil the far edge) pulls each
  one's own edge toward the other independently, before anyone checks
  whether they were disjoint to begin with. Named repro (the review's
  own): ancestor logical `[0, 10.1)`, child logical `[10.3, 20.3)` at
  1.25x — logically disjoint (the child starts *after* the ancestor
  ends), but the ancestor's far edge outward-rounds to physical `13`
  while the child's near edge outward-rounds to physical `12`,
  producing a spurious `[12, 13)` scissor from what should be nothing.
  Fixed by computing the *logical* intersection first (`LogicalEdges`,
  tracked in a parallel stack alongside the existing physical one, kept
  in lock-step by `apply_clip_primitive` itself) and rounding the result
  — once — only if that logical intersection is non-empty; an empty
  logical intersection now stays empty, full stop, with no rounding ever
  applied to a pair already known to be disjoint. `PushSelectionPass`
  needed no equivalent fix: nothing about its own construction
  independently rounds two possibly-disjoint rects (every pass's own box
  is built from the ancestor's *already-resolved* edges, copied
  directly, plus the shared snapped boundary), so this specific failure
  mode cannot arise there regardless of what a future nested push would
  narrow against — confirmed unreachable today (nothing in this crate
  nests a plain clip inside a selection pass), the same scoping
  precedent as the fourth round's own containment gap.

  **P2 #2 — the CPU tessellator's open-ended plain passes used a
  `±1.0e4` finite sentinel to stand in for "no active ancestor clip".**
  Real scene geometry positioned beyond that margin from the origin (a
  wide canvas, a field scrolled far from the origin) silently dropped
  out of the "unbounded" side the instant a selection existed — "renders
  normally until selection begins" describes exactly this: before a
  selection, no `PushSelectionPass` ever fires, so the sentinel never
  mattered; the moment one does, every pass's clip narrows against a
  region that may not even overlap where the field's real content
  actually is. Fixed by representing the CPU clip stack's unbounded
  side as genuine `±f32::INFINITY` (a new `ClipEdges` type, replacing
  the stack's previous `Vec<Rect>`) rather than any finite stand-in —
  `f32::max`/`f32::min` compose exactly with infinities, and `ClipEdges`
  is never converted into a `Rect` (whose `origin + size`
  reconstruction would turn an infinite edge into `NaN` via
  `-inf + inf`, silently clipping away *everything* rather than
  nothing, since every comparison against `NaN` is false) until a
  triangle is clipped against it directly by edge value — Sutherland-
  Hodgman naturally treats an infinite half-plane as "keep everything"
  with no special case needed.

  **Also checked, per the review's own question:** whether this CPU
  path computes its selection-pass boundaries independently of the GPU
  path's Rule 2 pixel-center snap, or shares it. It's independent, and
  deliberately stays that way: an attempt to make it call the exact same
  `snap_to_pixel_center` regressed three pre-existing, intentional
  per-pixel-exactness tests from the sixth round's own structural fix
  (see `components::text_field::tests`' own doc: "the clip's own exact
  tolerance ..., not the old per-case 0.5px snap-tolerance") — this CPU
  path has no physical pixel grid to snap to in the first place; it
  clips triangle geometry exactly, in `f32` logical space, strictly
  *more* precise than a GPU scissor rect's necessarily-integer rounding
  can ever be. A bounded (≤1 physical-pixel-wide, fractional-DPR-only)
  visual difference between this exact path and the GPU scissor path is
  a real, deliberate, and now-documented consequence of the two having
  fundamentally different precision — not a drifting duplicate
  implementation of Rule 2 that needs to be kept in lock-step with it.

  Verified against an extended version of the fourth round's
  parameterized sweep plus a new dedicated one (`render::tests::
  push_clip_nesting_sweep_never_rounds_a_logically_disjoint_pair_into_overlap`)
  covering the child's near/far edge swept across the *entire* range
  from clearly-before the ancestor's own range through touching,
  straddling, nested, and clearly-after, on both axes, under every DPR
  in the fourth round's own set, nested one level deeper under a
  fractional-origin grandparent clip (approximating a scrolled
  ancestor) — asserting containment, `scissor ⊆ outward_round(L)`, and
  specifically that a logically empty `L` always resolves to `None`.
  Drives both this round's own named repro and the fourth round's
  nested-escape repro (x=23/23.1 @1.25x, which belongs here rather than
  in the `TextField` sweep: it's a plain-`PushClip`-vs-plain-`PushClip`
  case, not a selection pass) directly. The fourth round's own
  `TextField` sweep is widened to move each of the ancestor's four
  edges in turn (it previously only ever moved the left edge, leaving
  the other three — and the y axis entirely — untested for ancestor/
  highlight coincidence). Two new CPU-specific tests
  (`tessellation::tests::selection_passes_do_not_drop_plain_ink_far_from_the_origin`,
  driving real `text_field_editable` scenes at x≈12,000 and near the
  16,384 scene-width boundary the review named, and `tessellation::
  tests::selected_pass_clips_within_one_physical_pixel_of_the_gpu_snapped_boundary`)
  cover the CPU-side findings. Both named repros, and both new CPU
  tests, were confirmed to fail against the pre-fix mechanism before
  the fix landed (196 containment violations recur in the extended
  sweep's own organic coverage; the CPU margin test failed with "the
  highlight's own fill produced no triangles at all"; the CPU snap test
  failed with a vertex 40 logical units outside the old unsnapped
  clip), and pass after.
- **`mikui-wgpu`'s keyboard-focus ring didn't match shadcn's additive
  `box-shadow` convention, a focused `TextField` painted no ring at all,
  and `ButtonVariant::Default`'s hover/press fill swapped to an unrelated
  color instead of a darkened version of its own fill (#480).**
  `Button`'s own `emit_focus_ring` already drew a decorative ring, not a
  fill swap, but with the wrong shape: an `outline-offset`-style 2px gap
  plus a 2px stroke, rather than shadcn's `focus-visible:ring-[3px]`
  convention — a flush, zero-offset 3px ring composited at `ring/50`
  (`color-mix(in oklab, var(--ring) 50%, transparent)`). `emit_focus_ring`
  now paints that flush, 3px, half-alpha halo instead (new
  `FOCUS_RING_HALO_WIDTH_PX`/`FOCUS_RING_HALO_ALPHA` constants in
  `components::button`; `emit_inset_focus_ring`'s separate `ScrollArea`
  geometry (#390) is untouched). A focused `TextField` previously only
  swapped its border color (`InputStyle::stroke`, #424's
  `input_focus_stroke`) with no additive ring to go with it — visibly
  flatter than shadcn's two-tone halo-around-a-border look;
  `render_text_field` now also emits the same halo shape outside the
  field's own box, scaled by the existing `focus_ring_fade_delta` (#457)
  so it fades in alongside the border-color switch rather than snapping
  in a step the border doesn't. An invalid, focused field tints that ring
  `destructive` at a lower alpha instead
  (`aria-invalid:ring-destructive/20`/`dark:…/40`, mirroring #394's DOM
  analogue in `crates/web/styles.css`) rather than painting the ordinary
  `--ring` color on top of its destructive border — a new
  `ThemeTokens::input_invalid_focus_ring_alpha` token carries this,
  mirroring `input_idle_fill_opacity`'s own per-theme seam
  (`WgpuTheme::default()`'s dark palette gets `0.4`;
  `examples/shadcn-parity`'s `light_theme()` overrides it to `0.2`); the
  halo color is composited with `multiply_alpha` (scaling the ring
  token's own alpha) rather than `with_alpha` (which would silently
  discard it — caught in review, since `destructive`'s own default alpha
  is `0.92`, not `1.0`).
  Separately: real-browser verification of this issue found the "Keyboard
  focus" `Button`'s fill swapping from its own dark idle look to a
  near-white fill on hover/press — root-caused to
  `ButtonVariant::Default`'s `active_fill`/`active_label` resolving
  straight from `primary`/`primary_foreground` (#366), rather than a
  darkened version of its own `idle_fill`/`idle_label` the way shadcn's
  `hover:bg-primary/90` convention actually works. New
  `ThemeTokens::button_default_active_fill`/`_active_label` tokens split
  these off `primary`/`primary_foreground` (defaulting to their values, so
  `WgpuTheme::default()`'s dark palette, golden PNGs, and `ButtonState::
  Active` consumers render unchanged); `examples/shadcn-parity`'s
  `light_theme()` overrides both to a darkened `button_default_idle_fill`/
  the unchanged `button_default_idle_label`, keeping the hover look dark
  like shadcn's light-mode recipe instead of swapping to the near-white
  dark-mode `primary`. Separately noted, but explicitly out of scope
  here: `examples/shadcn-parity`'s own WebGPU-canvas "Keyboard focus"
  `Button` has no `on_press`, so it's structurally excluded from the real
  Tab/focus order (`WgpuApp::focus_order`'s `is_focusable` requires one)
  and can't demonstrate the ring fix in that fixture without first
  renumbering every `#423`-series Tab-order smoke test in
  `examples/shadcn-parity/webgpu.html` — tracked as a follow-up (#487)
  rather than folded into this fix.
- **`shadcn-parity`'s light-theme canvas pane left a focused `TextField`'s
  border almost invisible (#424), a likely WCAG 1.4.11 non-text-contrast
  issue.** `WgpuTheme::input(active)` drew the focus `stroke` from
  `tokens.primary`, which `light_theme()` never overrode, leaving the dark
  palette's near-white default against the light palette's near-white
  `surface`/`card_fill`. `tokens.primary` also drives several non-focus
  consumers (progress/slider fill, switch "on" state, checkbox fill,
  segmented-control active label), so recoloring it directly would have
  been a much wider design call than this fix needs. `ThemeTokens` gains a
  dedicated `input_focus_stroke` token, split off `primary` for just this
  path and defaulting to `primary`'s own value (no change to
  `WgpuTheme::default()`'s dark palette); `light_theme()` overrides it to
  `primary_ring` — the token every other focus-visible resolver in
  `crates/wgpu/src/theme.rs` already uses (`Button`/`ScrollArea`'s `focus_ring_color`,
  `InputStyle::caret_color`), and already proven to read with real
  contrast against this light palette.
- **`shadcn-parity`'s light theme left a focused `TextField`'s text
  selection highlight almost invisible (#471), the same root cause as
  #424 for a different element.** `WgpuTheme::input(active)`'s
  `selection_fill` drew from `tokens.primary.multiply_alpha(0.4)`, and
  `light_theme()` never overrode `primary`, leaving the dark palette's
  near-white default at 0.4 alpha over the light palette's near-white
  `input_active_fill`. Unlike #424's drop-in `primary_ring` reuse, real
  shadcn's light-mode selection recipe (`selection:bg-primary`) is light
  mode's own `--primary` — a near-black `oklch(0.205 0 0)`, not a
  mid-gray ring color — so this needed its own split token rather than
  reusing an existing one. `ThemeTokens` gains a dedicated
  `input_selection_fill` token, split off `primary` for just this path
  and defaulting to `primary`'s own value (no change to
  `WgpuTheme::default()`'s dark palette); `light_theme()` overrides it to
  a near-black literal matching real shadcn's light-mode `--primary`.
  `WgpuTheme::input`'s existing `multiply_alpha(0.4)` still applies on
  top, so the (unchanged) selected-text color stays legible; adopting
  real shadcn's full-opacity fill plus its inverted
  `selection:text-primary-foreground` text color is deferred to #476,
  which needs a new selected-text-color field and a `text_field.rs`
  render change, not just a `ThemeTokens` value.
- **`shadcn-parity`'s WebGPU canvas scrollbar thumb/track was sized to the
  whole canvas instead of the `ScrollArea`'s own box (#414).** Before #380
  landed a `w-*` width scale, `mikui-layout` had no width scale at all —
  only `h-*` — so a flex-column child with no explicit width stretched to
  the column's full cross-axis size by default; `scroll_area()`'s canvas
  fixture had no width class at all, so its 192px-tall, 320px-wide (`h-48
  w-80`, matching the DOM pane's `width: 20rem`) box stretched to the
  canvas's full width, and the scrollbar track `render_scroll_area` paints
  at the box's own right edge landed at the canvas's far right instead of
  right after the item rows. #380's `w-80` on the fixture (already landed
  on `main`) fixes this; this issue adds regression coverage that inspects
  the actual painted scrollbar-track `Quad` primitive (not just the
  `ScrollArea` box's own geometry) and a before/after screenshot —
  `examples/shadcn-parity/screenshots/webgpu-scroll-area-414-{before,after}.png`.
- **The WebGPU canvas pane's layout and text were badly broken vs. the
  shadcn/mikui-web DOM parity panes (#374).** The shared `card()`/
  `buttons()`/`inputs()`/`scroll_area()` parity fixture
  (`examples/shadcn-parity`) only carried semantic `parity-*` class names
  meant for the DOM pane's hand-written CSS; `mikui-wgpu`'s layout walker
  reads Tailwind-shaped utility tokens (`flex`, `gap-*`, `h-*`, …) directly
  off a node's class string and has no stylesheet concept, so every
  container fell back to plain block stacking — no side-by-side button
  rows, no padding/gaps, and no bounded scroll area (all ten rows rendered
  unclipped). The fixture's classes now carry both: the existing semantic
  names (inert on the canvas pane, still read by the DOM pane's CSS) plus
  matching utility tokens pixel-matched to that same CSS file's rules.
  Separately, `mikui_web::canvas::mount` hardcoded a bare `BitmapTextSystem`
  with no registered font, so canvas-pane text rendered as blocky 5×7
  bitmap glyphs instead of real anti-aliased ones — unlike the native
  `Renderer`, nothing routed component text through the Slug vector-glyph
  lane. `mikui-wgpu`'s `slug` feature (and its `mikui-vector2d-wgpu`
  adapter) turn out to have no platform-specific dependencies despite
  being gated `not(target_arch = "wasm32")` in a few spots on the
  (unverified) assumption that they were native-only; those gates are
  removed, and `mikui-web`'s `webgpu` feature now carries `mikui-wgpu`'s
  real `slug`-on default, same as every other consumer.

  **BREAKING:** `mikui_web::canvas::mount` gained two required parameters,
  `text_system: Box<dyn TextSystem>` and `slug_font_id: Option<FontId>`,
  mirroring the native `WgpuApp::with_app_tree_and_text_system` +
  `set_slug_font_id` pair. An existing caller passes
  `Box::new(mikui_text::BitmapTextSystem::new())` and `None` to keep the
  pre-#374 bitmap-only behavior unchanged, or a `CompositeTextSystem` with
  a registered SFNT face + that face's `FontId` to opt into real glyphs —
  see `examples/shadcn-parity`'s `canvas_demo` module, which registers the
  same Abel face `host-embed-wgpu`/`native-showcase` already use for the
  native Slug lane.

  **Review round 2:** the real CSS-pixel-matched spacing added above also
  introduced a second bug of its own — `mikui-layout`'s `ScrollArea`
  shrink-to-zero floor (#328, mirroring CSS's `min-height: auto` for a
  scroll container) could squeeze an explicit-height `ScrollArea` all the
  way to a literal *zero*-height, unreachable box once its now-correctly-
  spaced, unshrinkable siblings (card, button row, input row) alone
  exceeded a short viewport — not just a smaller box, a degenerate one
  other code (scrollbar geometry, hit-testing) doesn't expect either. A
  new `shrink-0` utility token (`ResolvedStyle::shrink_0`, same semantic as
  the real Tailwind `shrink-0`) opts a `ScrollArea` out of that floor,
  keeping it at its own full natural/explicit size — same floor every
  other container already has — with the accepted trade-off that the
  column as a whole can now overflow its own box instead of the
  `ScrollArea` collapsing.

  **Review round 3:** round 2's `shrink-0` fix only held on the column
  (height) axis — `layout_row_children`'s own floor for a non-shrink-to-
  zero child was `min_content_width` unconditionally (correct for an
  *ordinary* `View`/`Card`, per #338), not the child's own natural basis
  width, so a `shrink-0` `ScrollArea` on the row axis could still shrink
  narrower than real CSS `flex-shrink: 0` (never shrinks at all) allows;
  fixed by giving `shrink-0` its own distinct row-axis floor. Separately,
  round 2 fixed the inner `ScrollArea`'s own collapsed *height* but not
  *reachability*: at a canvas shorter than the card/button-row/input-row
  column's full natural height, that box's content rendered entirely below
  the fold with nothing able to reach it — a `<canvas>`, unlike the DOM/
  shadcn panes, has no page scroll of its own to fall back on once content
  overflows. `examples/shadcn-parity`'s canvas-only `canvas_fixture()`
  wrapped the shared fixture in one more outer, page-level `ScrollArea`,
  using `mikui-wgpu`'s already-shipped nested-scroll support (#328, #341)
  rather than a new mechanism.

  **Review round 5:** round 3's outer-`ScrollArea`-wrapper mechanism kept
  surfacing new edge cases of its own — its content-height measurement
  double-counted a nested `ScrollArea`'s full unclamped children instead
  of stopping at its own clipped box, and its wheel-input targeting broke
  once that outer wrapper shrank smaller than the inner box it wrapped.
  Round 5 abandons emulated page scroll inside the canvas entirely:
  `canvas_fixture()`/`canvas_start` go back to mounting the shared fixture
  directly (no wrapper), and `mikui_web::canvas::CanvasApp::rebuild_and_
  render` instead grows the `<canvas>` element itself to its mounted
  content's natural, unclamped height — read from the same layout pass it
  already runs for painting, with a `ScrollArea`'s own descendants
  excluded from that measurement since that box still clips and scrolls
  them independently — the same way the DOM/shadcn panes' own normal-flow
  content already grows past a short viewport, needing no scroll chrome
  of its own at all. The write lands on the element's inline `height`
  (which overrides only the stylesheet `height` property, not
  `min-height` — that keeps applying as a floor on top of it regardless)
  and is picked up by the `ResizeObserver` already observing it.
  `examples/shadcn-parity/webgpu.html`'s `#mikui-canvas` CSS pairs a
  definite `height: 100vh` with a `min-height: 100vh` of the same value:
  the `height` avoids a `<canvas>`'s own replaced-element auto-height
  algorithm (no definite height at all derives a result from its own
  `width`/`height` HTML attributes' ratio, the exact attributes
  `resize()` keeps rewriting to match whatever height that very algorithm
  just produced — a self-referential loop with no connection to the
  mounted content's real height, confirmed empirically: it settles on the
  browser's unrelated default 300×150 canvas ratio instead); the
  `min-height` is what still lets the canvas grow back toward a taller
  viewport on a later resize even after this grow-only write has pinned
  its `height` below that (the write is grow-only, so with no
  `min-height` of its own, the canvas would otherwise stay pinned at
  whatever height it last grew to, no longer filling a taller viewport).
  Separately, `CanvasApp`'s own `wheel` listener used to call
  `WheelEvent::prevent_default()` unconditionally, every time, which this
  round's design depends on it *not* doing any more: with the canvas now
  covering the whole page, that would have silently swallowed every wheel
  event, with nothing left for the browser's own native page scroll to
  ever actually fire for. `CanvasApp::on_wheel` now reports whether a
  `ScrollArea`'s clamped offset actually changed, and the listener calls
  `prevent_default()` only then — letting a wheel event with no
  `ScrollArea` under the cursor, or one already at its real scroll limit,
  fall through to the page, the same way a real nested `overflow: auto`
  box lets wheel input chain upward once it's scrolled all the way.
  **Behavior note:** [`mikui_web::canvas::mount`] may now write a taller
  inline CSS `height` onto the caller-owned `<canvas>` element on any
  render where the mounted tree's content needs more room than its
  current layout box gives it. The caller's own CSS should pair a
  definite `height` (never `auto`, never `min-height` alone with nothing
  else) with a `min-height` of the same value — see `mount`'s own doc
  comment for why both matter here.

  **Review follow-up:** round 5's own growth had no ceiling of its own,
  but a GPU surface does — `wgpu::Limits::max_texture_dimension_2d`
  (commonly `8192` physical px; a realistic 300-text-row page comfortably
  exceeds that at `devicePixelRatio: 2`). `wgpu::Surface::configure`
  rejects an oversized request outright rather than clamping it itself,
  so `CanvasApp::resize` could be driven into an invalid surface
  configuration by content alone — something a fixed-viewport-size canvas
  could never hit before this round. Fixed with two new `mikui-wgpu`
  helpers, `clamped_physical_size` and `growth_target` (pure functions
  with real `cargo test -p mikui-wgpu` coverage, unlike this crate's own
  `#[wasm_bindgen_test]`s — compiled in CI but never executed there, no
  chromedriver): the growth write in `rebuild_and_render` now never asks
  for more height than the device can actually render, and `resize`
  (and `mount`'s own initial configure, which had the same latent gap)
  clamps physical dimensions to the same limit regardless of what drove
  the resize. **Defined fallback:** content past that ceiling is clipped
  on the growth path specifically — never drawn, but never a `configure`
  panic either — not independently reachable; real pagination/viewport
  culling (already flagged as deliberately out of scope in
  `rebuild_and_render`'s own doc comment) is the eventual fix once
  content regularly gets this long. (A host CSS box or `min-height`
  taller than the ceiling, or a `devicePixelRatio` increase after an
  earlier grow-only write already pinned a smaller height, instead hits
  `resize`'s own clamp on a *valid* surface — that content is uniformly
  downscaled to fit the CSS box's display size, not clipped; see the
  next paragraph for why "uniformly" matters.)

  **Review follow-up, round 2:** `clamped_physical_size`'s first cut
  clamped width and height *independently* — correct in isolation, but
  every downstream CSS-to-physical conversion (`scissor_rect_px`,
  tessellation's device-pixel snap, the Slug/backdrop adapters) recovers
  one `device_pixel_ratio` scalar from the physical surface vs. the
  logical scene viewport (`render::embedded::render_into` and
  `render::Renderer::render` both derive it from the *width* axis alone)
  and reuses that same number for the y-axis too. Clamping height alone
  — e.g. a 1280×6000 CSS page at `devicePixelRatio: 2`, where only the
  height axis would overflow an `8192` limit — desynced that recovered
  ratio between axes: content and the scissor rect clipping it would
  land at different physical y-coordinates, so a `ScrollArea`'s content
  past the point where the axes diverged was silently misclipped or
  invisible. (Pointer/hit-testing round-trips through the *nominal*,
  unclamped `device_pixel_ratio` on both the multiply and divide side,
  so it was never affected by this — only the physical-surface geometry
  path was.) Fixed by making the clamp uniform: whenever either axis
  would overflow, both scale down together by the same factor, so
  `physical_width / css_width == physical_height / css_height` always
  and that one recovered scalar stays valid for every axis. The visible
  cost of an oversized page is therefore a uniformly lower-resolution
  backing store, never skew — which is also what the previous paragraph's
  "uniformly downscaled" now means precisely, replacing the former,
  less precise "resampled" framing.

  **Review follow-up, round 3:** round 2's "one recovered scalar stays
  valid for every axis" claim was still slightly wrong — not from
  per-axis clamping anymore (round 2 fixed that), but from a step round 2
  didn't account for: `physical_width`/`physical_height` are each rounded
  to their own nearest integer independently, since a GPU surface can
  only have integer pixel dimensions. `clamped_physical_size`'s
  *pre-rounding* scale is identical on both axes, but `physical_width /
  css_width` and `physical_height / css_height` — the two ways
  `render::embedded::render_into`/`render::Renderer::render` could
  recover that scale from the rounded integers — agree only to within
  rounding, not exactly. For a 390×6000 CSS page at `devicePixelRatio: 2`
  against an `8192` limit, `physical_width` rounds to `532`:
  `532 / 390 ≈ 1.3641` vs. `8192 / 6000 ≈ 1.3653` — close, but reusing the
  *width*-derived value for the y-axis in `scissor_rect_px` (as both
  renderers' single `device_pixel_ratio` did) still misplaced a clip at
  logical y=4500 by ~6 physical px (landing at ~6138 instead of the
  content's actual 6144) — the same misclipping-content failure mode as
  round 2, just from rounding drift instead of per-axis clamping. Fixed
  by giving `scissor_rect_px` **two** ratios, `device_pixel_ratio_x` and
  `device_pixel_ratio_y`, each computed the same way
  `device_pixel_ratio` always was — `target_dimension / viewport_dimension`
  — just per axis instead of reusing one axis's value for the other. This
  is exactly how content is actually drawn (the GPU's own NDC → viewport
  transform maps each axis through its own `target_dimension /
  viewport_dimension`), so the scissor rect and the content it clips now
  use the identical per-axis math, not a reconstruction of it. Scoped to
  `scissor_rect_px` only — the hard, content-visibility-affecting clip
  boundary — not to tessellation's device-pixel snap or the Slug
  adapter's baseline snap/dilation, which stay on the shared
  width-derived scalar: those are sub-pixel cosmetic nudges bounded by at
  most ~0.5 physical px of snap-grid drift, not a visibility bug, and
  fixing them would mean changing `mikui-vector2d-wgpu`'s public API for
  no correctness gain.

- **`mikui-wgpu`'s default theme now matches shadcn's real neutral palette,
  and buttons get built-in hover/press visual feedback (#366).**
  `WgpuTheme::default()` previously shipped a warm, saturated "gold HUD"
  palette (e.g. `primary: Color::rgba(0.94, 0.79, 0.48, 0.92)`) that read as
  warm browns/reds/golds against the pinned shadcn/ui reference's
  grayscale/monochrome look (`shadcn-ui/ui@0e5b2e6`, `new-york-v4`/`neutral`)
  — `mikui-web`'s DOM path already rendered the real tokens via
  `examples/shadcn-parity/tokens.css`; only this backend's independently
  designed palette diverged. Every neutral token (`primary`,
  `primary_foreground`, `secondary`, `secondary_foreground`, `destructive`,
  `muted`, `muted_foreground`, `border`, `surface`, `surface_foreground`,
  `card_fill`, `body_foreground`, `primary_ring`) now converts shadcn's
  pinned dark-mode `oklch(...)` CSS variables to sRGB; the remaining
  mkui-only composite tokens (`button_*_idle_fill`, `card_selected_fill`,
  `surface_sunken`, `glass_*`, …) are desaturated to true gray so they read
  as the same neutral family. Separately, every `ButtonVariant`'s
  `active_fill`/`active_stroke`/`active_label` tokens were already defined
  but `render_button` never read them for an ordinary button: hovering or
  pressing a button with no `hover:` class (every Primary/Secondary/
  Destructive/Outline button in `showcase-common`) painted the same idle
  look regardless. `PointerState::armed` is now threaded through
  `WalkOptions::armed_node`/`bridge::WgpuRenderCtx::armed_node` the same way
  #294 threaded `hovered_node`, and `render_button`'s fill-selection now
  resolves (highest precedence first): disabled; a class-declared `hover:`
  override while hovered, regardless of armed state (review round 1: a
  button can only be armed while the cursor is over it, so pressing a
  `hover:`-styled button must not silently drop its authored colors in
  favor of the built-in look — backward-compatible with #294); armed
  (pressed) or hovered with no override → `active_*`; plain idle.
  `WgpuApp::update_hovered_node`'s filter widened
  from "an enabled `Button` with a `hover:` override" to "any enabled
  `Button`," since every button now visually reacts to hover.
  `examples/wgpu-screenshot`'s golden PNGs are regenerated against the
  corrected palette.
- **`mkui-wgpu` `TextField` caret/selection/composing-underline positions now
  come from real glyph measurement, and the caret blinks (#351).**
  `components::text_field::text_field_editable` previously placed the
  caret, selection highlight, and IME-composing underline with a flat
  `font_size_px * 0.5` per-char approximation — visibly wrong against a
  real proportional font (e.g. a Slug-rendered face), where the caret
  landed away from the end of the typed text instead of immediately after
  it. It now lays out the field's value once per frame through
  `&dyn TextSystem` (the same `FontId` — `WalkOptions::slug_font_id`, now
  also threaded onto `bridge::WgpuRenderCtx` — the render pass actually
  paints the value with) and indexes the resulting glyph x-offsets by
  char count, fixing the systemic flat-approximation gap; one narrow edge
  case remains where the value overflows the field's own box (documented
  in the module doc, clamped to the box's right edge rather than painting
  past it). Separately, `render_text_field` previously passed `focused`
  straight through as `caret_visible` with no blink timer anywhere in the
  wgpu app's render loop, so a focused caret was steadily visible and
  never toggled off. `WgpuApp` now owns a wall-clock blink phase
  (`WalkOptions::caret_visible`, ~500ms half-period, restarted on
  click-to-focus and on every applied edit) driven by a
  `ControlFlow::WaitUntil`-armed `about_to_wait` tick that wakes only
  while a text field is focused; `walk_node_or_cached`'s per-subtree cache
  is poisoned for the currently-focused field (mirroring the existing
  `ScrollArea` live-scroll-offset precedent) so the blink can't freeze
  behind a cache hit. The host-embedding `update_frame` path (no live
  winit window, so nothing ever ticks the blink) keeps a steady caret
  instead of freezing at an arbitrary wall-clock-derived phase.
- **`mkui-vector2d-svg` — sanitized-subset SVG parser + `mkui-vector2d`
  lowering (#201).** Renders host-supplied vector art (icons, portraits)
  limited to a deliberately small subset: shapes (`path circle ellipse rect
  line polyline polygon g defs`), linear/radial gradients with stops, and
  the presentation attributes `fill stroke opacity transform`. XML
  tokenization goes through `roxmltree`; numbers, the `d` path-data grammar
  (including elliptical arcs), `transform` functions, and color are
  hand-written against exactly the subset's grammar — no `svgtypes`, no
  `usvg` (now a `deny.toml` `[bans]` entry). An element/attribute outside
  the subset, a DOCTYPE, a processing instruction, or non-whitespace text
  is a typed `SvgError`, never a best-effort guess. Gradient *data* is
  fully parsed and resolved against each shape's `objectBoundingBox`, but
  no GPU adapter in this workspace can shade one yet — GPU gradient
  shading and wiring `Document::shapes` into a renderer are follow-up work.
- **`NodeKind::ScrollArea` — a viewport-clipping container promoted into
  the shared contract (#328), following the `Card`/`TextField`/`Image`
  promotion pattern (#270/#301/#312/#196, ADR 0015).** `mkui-runtime`
  gains a `ScrollArea(ScrollAreaProps)` variant (empty props — scroll
  offset is each backend's own transient view state, not tree-shared
  data) and `AppTree::push_scroll_area[_unchecked]`; `mkui-core` gains a
  `components::ScrollArea` builder (`.class`/`.child`, symmetric with
  `View`/`Card`). `mkui-layout` treats it as an ordinary container with
  one difference: its column-shrink floor is `0.0` rather than its own
  natural height (CSS's `min-height: auto` resolving to zero for a scroll
  container) — absorbing overflow is its whole purpose. Each backend
  renders through its own native primitive: `mkui-web` emits a real
  `overflow-y: auto` box (the browser owns scrolling entirely natively);
  `mkui-wgpu` paints the existing `components::scroll_area`/`scrollbar`
  chrome (#194) — its first live consumer anywhere in the crate, with a
  scrollbar thumb sized to the real content:viewport ratio each frame —
  and wires real mouse-wheel input: `WgpuApp` now owns a
  `HashMap<NodeId, f32>` of live scroll offsets (host-side view state,
  mutated by a new `WindowEvent::MouseWheel` handler), and each rebuild
  translates every scrolled `ScrollArea`'s descendant rects right after
  layout and before any painting, so painted pixels, per-node layouts,
  and hit-test rects all agree on the live offset. `mkui-console` renders
  it transparently (no console-native scroll primitive, same bar
  `Image`'s `[image WxH]` stub clears). The example showcase's outermost
  page container (`examples/showcase-common`, shared verbatim by
  `native-showcase`/`web-showcase`/`console-showcase`) and
  `component-gallery`'s own root are now wrapped in `ScrollArea` instead
  of a plain `View`, so content taller than the window actually scrolls
  (web natively; wgpu via the new wheel input) instead of overlapping.
  `mkui-wgpu` has no clip/scissor on scrolled content yet (`Scene` has no
  generic clip-rect primitive) — harmless for the shipped root-spanning
  usage (the window's own render-target bounds are the only clip that
  ever mattered there), but a `ScrollArea` with neighboring content would
  paint over it once scrolled; tracked as #336. Deferred, tracked as
  follow-ups: drag/keyboard/gamepad input on the promoted `mkui-wgpu`
  component (`ScrollState` itself already supports all three in addition
  to wheel, #194 — #335), the clip/scissor gap above (#336), real
  per-area console scrolling (#337), and `mkui-c`/`mkui-py` constructors
  (#339).

- **`mkui-c`/`mkui-py` `ScrollArea` FFI constructors (#339).** Closes the
  FFI gap `#328` deferred: `mkui_app_scroll_area_child(app, parent,
  class)` in `mkui-c` and `App.scroll_area_child(parent, class="")` in
  `mkui-py`, mirroring `mkui_app_view_child`/`view_child` exactly (same
  `(parent, class)` shape — `ScrollAreaProps` carries no fields a
  constructor would need to accept). A C or Python host can now build a
  `ScrollArea` directly instead of only a Rust consumer. Parity-tested
  byte-for-byte against the Rust reference builder in both bindings,
  including a child node attached under the scroll area.

- **`examples/shadcn-parity` — runnable side-by-side `mkui-web` vs.
  shadcn/ui parity fixture (#278).** Renders the shared `Card`/`Button`
  components through the production `mkui-web` DOM renderer next to a
  pinned shadcn/ui reference (`shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`,
  `new-york-v4`/`neutral`, component source and class strings reproduced
  verbatim, not from memory). Covers default/outline/disabled/keyboard-
  focused `Button` states and light/dark themes at desktop (1280px) and
  narrow (500px) widths, with no WebGPU requirement. `capture.mjs` is a
  zero-dependency screenshot workflow (same raw-headless-Chrome pattern as
  `examples/web-recipe-smoke/check-cascade.mjs`) producing 8 committed
  baseline PNGs plus a manifest, each gated on an in-page `data-smoke`
  self-check covering native button semantics, disabled opacity/pointer-
  events, and card border presence. `src/lib.rs`'s fixture builder is
  asserted against the shared `AppTree` in a host-side `cargo test`
  (no browser). The README documents the pinned reference, build/run/
  screenshot commands, and a behavior/accessibility comparison table
  recording intentional differences — notably mkui-web's `pointer-events:
  auto` on disabled buttons (vs. shadcn's `pointer-events-none`) and the
  Card's lack of shadcn's `data-slot` sub-component structure (tracked in
  #276).

- **`NodeKind::TextField` — a single-line editable text input promoted
  into the shared contract (#312), following the `Card` promotion
  pattern (#270/#301, ADR 0015).** `mkui-runtime::tree::NodeKind` gains a
  `TextField(TextFieldProps)` variant: `value`, `placeholder`, byte-offset
  `caret`/`anchor` (directional, not a normalized selection range, so an
  extend-selection gesture round-trips which end is moving), `disabled`,
  and `invalid` (the shadcn `aria-invalid` convention). `AppTree` gains
  `push_text_field[_unchecked]`, a `set_text_field_value` setter (clamps
  `caret`/`anchor` to a UTF-8 char boundary and strips line breaks, same
  no-op-on-equal contract as `set_text_props`/`set_button_props`), and a
  new singleton `focused_text_field: Option<NodeId>` + `focus_text_field`/
  `blur_text_field` (at most one field focused at a time, cleared
  automatically on `remove_node`) — the first promoted component with
  live, user-driven mutable state rather than only declaratively-set
  props. `mkui-core::components::TextField` is the ergonomic builder,
  registered in `LoweringRegistry::with_defaults`; `mkui-layout` measures
  it as a leaf (`LeafMeasure::measure_text_field`, a new required trait
  method — every implementor updated). Every backend renders through its
  own native primitive and reuses `mkui-wgpu`'s pre-existing, already-
  tested `text_edit::TextEditState` (#185) editing algorithm unchanged —
  this promotion adds a new entry path into that logic, not a parallel
  reimplementation: `mkui-wgpu`'s `WgpuApp` click-to-focuses a field
  (reusing the existing `HitTestEntry`/`ClickHit` pointer machinery — a
  text field's hit entry carries `action: None`) and routes
  typing/Backspace/Delete/Home/End/Shift-extend-selection/Ctrl+A through a
  transient `TextEditState::from_parts` built from the node's current
  state each keystroke, writing the result back via
  `set_text_field_value`; `theme.input_invalid()` gives an invalid field a
  destructive-stroke treatment regardless of focus, and disabled dims
  fill/stroke/text/caret by the same `DISABLED_ALPHA_FACTOR` disabled
  buttons use. `mkui-web` renders a real `<input>`, wiring `disabled`/
  `aria-invalid` from the shared flags and `oninput`/`onfocus`/`onblur` to
  write the live value/caret/selection (converted from the browser's
  UTF-16 selection offsets to the UTF-8 byte offsets the contract carries)
  back into the tree. `mkui-console` renders a bracketed `[value]` row
  with a dedicated typed-input edit mode (Enter to start editing,
  Enter/Esc to stop) — caret/selection mid-string editing is a documented
  follow-up (#317), explicitly allowed by #312's own acceptance criteria.
  Real OS clipboard (Ctrl+C/X/V) and `winit::event::Ime` composition
  wiring for `mkui-wgpu`, and `mkui-c`/`mkui-py` FFI constructors, are
  also deferred to #317 — `TextEditState::copy`/`cut`/`paste`/
  `set_composing` remain exactly as #185 shipped and tested them, just not
  yet wired to a live OS clipboard or `Ime` event from this new
  declarative-tree entry point. `examples/showcase-common` gained a "Text
  Field" section (enabled/disabled/invalid) exercised through every
  backend's canonical showcase. See
  `docs/architecture/0015-component-promotion-process.md`'s "Text field:
  the third completed case" section for the full design rationale.
- **Source migration for `TextField`:** exhaustive Rust matches on
  `mkui_runtime::tree::NodeKind` must handle `NodeKind::TextField(_)` (as
  a leaf, like `Text`/`Button` — never a container); `mkui_layout::
  LeafMeasure` implementors must add `measure_text_field`. No existing
  constructor signature changed.
- **`NodeKind::Image` — GPU-texture or decoded-bytes source, contain/cover
  fit, rounded clip, no visible seams (#196).** `mkui-runtime` gains
  `NodeKind::Image(ImageProps)` (`source: ImageSource::Texture(TextureHandle)`
  for a host-supplied GPU texture already in VRAM, or
  `ImageSource::Encoded { format, bytes }` for still-encoded PNG/WebP bytes;
  `fit: ImageFit::Contain | Cover`; intrinsic `width`/`height`) and a
  matching `AppTree::push_image`/`push_image_unchecked`. `mkui-core::image`
  decodes PNG (via `png`, promoted from `mkui-wgpu`'s dev-dependency
  golden-comparison role to a real dependency here) and WebP (via the new
  `image-webp` real dependency — no AVIF; no general multi-format decoder)
  once, at `Image::from_encoded` construction time, to validate the bytes
  and recover `width`/`height`; the node keeps the *original encoded
  bytes*, not the decoded pixels, so a backend with its own decoder never
  pays for a redundant decode. `mkui-layout` treats `Image` as a leaf whose
  intrinsic size is already known data on the node — unlike `Text`/
  `Button` it needs no `LeafMeasure` callback — and keeps that intrinsic
  width unless the node has `flex-1` (`ResolvedStyle::flex_grow`), in which
  case it takes the flex algorithm's already-distributed `avail_width`
  instead (the lever that gives an `Image` a box whose aspect ratio
  diverges from its own, the scenario the fit modes exist to handle); a
  non-growing `Image` keeps its intrinsic width even under a `Column`'s
  default stretch alignment, which otherwise hands every child the full
  container width regardless of kind. Height stays the image's own
  intrinsic height either way. Every backend renders it through its own
  native primitive: `mkui-wgpu` builds a brand-new textured-quad pipeline
  (`image.wgsl`) with a per-fragment rounded-rect SDF clip evaluated across
  the whole quad — one shader, no separate corner geometry to seam against,
  unlike a tessellated rounded rect — decoding/uploading/caching a
  decoded-bytes texture once per node and resolving a host-registered
  texture (`Renderer::register_texture`/`unregister_texture`) by handle —
  both reachable from a real `WgpuApp` consumer via the matching
  `WgpuApp::renderer`/`register_texture`/`unregister_texture` accessors;
  `mkui-web` emits a native `<img>` sourced from a `data:` URI built from
  the same encoded bytes (hand-rolled base64, no new crate) for the
  decoded-bytes path, styled via the opt-in `mkui-web/styles.css` /
  `DEFAULT_COMPONENT_CSS` recipe (`object-fit: contain|cover`, a
  `border-radius` that clips the `<img>`'s own bitmap directly), and a
  documented placeholder for the host-texture path (no web equivalent of a
  GPU handle); `mkui-console` renders a documented `[image WxH]` stub (no
  terminal pixel/texture primitive). `mkui-c`/`mkui-py` FFI constructors
  (#320) and wiring the pipeline into `EmbeddedRenderer::render_into`
  (#321 — the standalone `Renderer` path above is fully reachable and
  GPU-tested; only the host-embedded path remains) are explicit
  out-of-scope follow-ups (ADR 0015 step 8) — a GPU acceptance test drives
  the real pipeline directly against the offscreen harness's device/queue
  instead.
- **`NodeKind::Card` — the second component promoted into the shared
  contract, plus `Button`'s `disabled` field folded in as the first
  completed case (#270, #245).** `mkui-runtime::tree::NodeKind` gains a
  `Card(CardProps)` variant (`CardProps` is empty, like `ViewProps` — fill/
  border/corner-radius come from each backend's own theme, never a field
  on the node) and a matching `AppTree::push_card`/`push_card_unchecked`,
  mirroring `push_view` exactly; `mkui-core::components::Card` is the
  ergonomic builder, registered in `LoweringRegistry::with_defaults`.
  `mkui-layout` treats `Card` as a flex container identically to `View`.
  Every backend renders it through its own native primitive: `mkui-wgpu`'s
  `walker::render_card` calls `components::card`, the same theme-driven
  chrome function `render_view`'s `bg-card` class escape hatch (#205)
  painted a plain `Quad` version of by hand — not byte-identical, since
  `components::card` forks onto the anti-aliased vector-path lane under
  this crate's own default `slug` feature; `mkui-web`
  emits a real `<div class="card">` styled by the opt-in public
  `mkui-web/styles.css` / `DEFAULT_COMPONENT_CSS` recipe (application-owned
  variables and classes override defaults; no global theme is installed);
  `mkui-console` wraps the card's flattened lines in a box-drawing
  `┌───┐`/`└───┘` border, the terminal's native "there is no nested-box
  model" primitive. `examples/showcase-common`'s "Button Components"
  section now builds a real `Card` instead of a `View` carrying
  `bg-card`/`border`/`rounded-lg` classes by hand — the canonical
  three-backend proof, not just a unit test. Also folded in: `ButtonProps`
  gains `disabled: bool`, threaded through new `push_button_with_disabled`/
  `push_button_with_disabled_unchecked` and
  `mkui-c`'s `mkui_app_button_child_with_disabled`, with a trailing `int disabled`,
  and its C++ wrapper (defaulted for ordinary calls; exact member-pointer types
  need migration as noted below). The original six-argument
  `mkui_app_button_child` symbol and enabled semantics are preserved, as are
  Rust's enabled-only `push_button`/`push_button_unchecked` methods. Also updated:
  `mkui-py`'s `button_child` (defaulted via `#[pyo3(signature = ...)]`, so
  existing Python callers are unaffected), every binding's parity-test
  fixture, and `mkui-wgpu::walker::render_button` (reuses
  `components::button`'s existing dim-by-`DISABLED_ALPHA_FACTOR`, retaining
  an inert rounded silhouette that blocks controls underneath without hover,
  activation, or touch-target expansion) / `mkui-web` (native `disabled`
  attribute, public opacity recipe, and pointer blocking) / `mkui-console`
  (dims the row, `Selectable::on_activate` refuses to hand back the action).
  Explicit action dispatch remains available. Wgpu Card descendants inherit
  the Card's explicit supported foreground utility ahead of its default token.
  A standalone `examples/web-recipe-smoke` browser consumer checks computed
  recipe styling, application overrides, inheritance, and disabled overlap.
  See `docs/architecture/0015-component-promotion-process.md` for the
  repeatable checklist this is the second and first-folded-in instance of,
  a status table of the ~20 still-unpromoted components, and why Tooltip
  is the next candidate but carries real anchor/overlay design debt Card
  did not.
- **Source migration for Card and disabled Button:** exhaustive Rust matches on
  `mkui_runtime::tree::NodeKind` must handle `NodeKind::Card(_)` (as a container
  where appropriate). Direct `mkui_runtime::tree::ButtonProps` and
  `mkui_wgpu::walker::HitTestEntry` struct literals must add `disabled: false`
  for existing enabled controls, or `true` for disabled controls. Destructuring
  patterns must include the field or use `..`. The serde default for old
  `ButtonProps` data does not make Rust struct literals source-compatible.
  Existing enabled-only Rust constructors and the six-argument C function
  remain available. C++ ordinary `App::buttonChild` calls still compile via
  the default argument, but exact member-function-pointer types must append
  `bool` and pointer-based calls must pass it explicitly; see
  [`bindings/README.md`](bindings/README.md).
- **Node removal API: `ActionRegistry::remove`, `AppTree::remove_node`,
  FFI `mkui_app_remove_node`, and PyO3 `App.remove_node` (#83).** Option A
  from #70: the generation-reservation infrastructure #70 left dormant is
  now load-bearing — `diff_keyed`'s `DiffOp::Remove` (#268) finally has
  something to apply it to. `ActionRegistry::remove(id)` bumps the slot's
  generation, returns its index to a `free` pool for the next
  registration to recycle, and hands back the previously-stored
  `LocalAction` (or `None` if the slot was already empty or `id` was
  stale). `AppTree::remove_node(id)` detaches the node from its parent,
  recurses into every descendant (freeing each one's slot the same way),
  and unregisters any `ActionId` a removed `Button` held; it rejects a
  stale/missing id *and* the root (which has no parent to detach from)
  by returning `None` rather than panicking. The C binding's
  `mkui_app_remove_node(app, node)` returns `MkuiErrorCode::
  MkuiInvalidParameter` on the same rejections, never panicking across
  the `extern "C"` boundary (`ffi_guard` still catches a genuine Rust
  panic as a defense in depth, but there is none on this path). The
  Python binding's `App.remove_node(id)` raises `PyValueError` instead.
  New cross-binding tests (`mkui-c/tests/parity.rs`, `mkui-py/tests/
  parity.rs`) assert the Rust, C, and Python surfaces each reject a
  stale `NodeId` the way that binding already rejects a stale id
  elsewhere (Rust: `None`; C: `MkuiInvalidParameter`; Python:
  `PyValueError`), with no panic on any of the three. Firing a removed
  `Button`'s `ActionId` is rejected the same way: `mkui_app_fire_action`
  and `App.fire_action` check the new `ActionRegistry::contains(id)`
  against the runtime registry (which `remove` bumped) before consulting
  their own foreign-callback table — not that table's own `generation`
  field alone, which only a fresh registration updates — and
  `mkui_app_remove_node` / `App.remove_node` sweep that table clear of
  any now-dead entries right after a successful removal, so neither a
  raw `user_data` pointer nor a `Py<PyAny>` sits referenced indefinitely.
  Both checks drop their borrow before invoking the callback, so a
  callback that removes its own node from inside the call `fire_action`
  is still making (the delete-row-button pattern) does not reenter an
  already-borrowed `RefCell`. Two buttons sharing one `ActionId`
  (nothing stops this — the C/Py `register_callback` APIs allow handing
  the same id to two `*_child` calls) both go dead when either is
  removed; this is the issue's mandated unregister-on-removal behavior,
  not refcounted, so a caller that needs two buttons to survive one
  removal must register two separate actions.
- **`mkui-runtime::AppTree` gains dynamic-tree operations: child
  reordering in place, wholesale class/prop replacement, and a keyed-
  child diff algorithm (#268).** F2 of the mkui goal/course-correction
  foundations: `AppTree::reorder_children` moves one or more children to
  new positions within the same parent without removing/re-adding any of
  them (so backend-side identity keyed to a `NodeId` survives);
  `AppTree::set_class` replaces a node's class string (and re-resolved
  style) in place, and `AppTree::set_text_props` /
  `AppTree::set_button_props` / `AppTree::set_custom_props` replace a
  node's kind-specific props wholesale — all four preserve the node's
  `NodeId` and no-op (no allocation, no `touch`) when the new value
  already matches. `mkui_runtime::diff_keyed` computes the minimal
  add/remove/reorder/update operations between an old and a new keyed
  child list (the virtual-DOM-style diffing problem, scoped to this
  tree): a key that only moved produces exactly one `Move`, never a
  `Remove`+`Insert` pair. `mkui-wgpu`'s existing `WalkCache` already
  applies a reorder or a class/size change without a full subtree
  re-render — its per-node cache key includes the node's own computed
  rect, so only the affected node (and anything whose position actually
  shifted) re-walks; two new tests prove the cached output exactly
  matches an uncached walk after each. `mkui-web` and `mkui-console` have
  no live re-render loop to make incremental yet (tracked separately in
  #296) — out of scope here.
- **`mikui-wgpu`'s Card elevation shadow (and every other `Shadow`-consuming
  chrome — `panel`/`glass_panel`/`toast_stack`) rendered as a hard-edged flat
  rectangle, not a blurred halo, once `blur_radius` was positive (#481).**
  `components::shadow::emit_shadow`'s `slug` lane painted a single
  flat-alpha rounded rect at the full `spread + blur_radius * 0.35`
  expansion — the same `expand_amount` #279's own docs already named, with
  no actual falloff between the shadow's own rect and that outer edge; the
  same bug class #430/#442 worked around by tuning the token's width/alpha
  rather than fixing the shape. Once `blur_radius` is positive, `emit_shadow`
  now stacks `BLUR_LAYERS` (8) concentric, fully-overlapping rounded-rect
  fills instead of one, spanning *only* the `blur_radius` contribution
  (`spread` up to `spread + blur_radius * 0.35`) — not the combined amount
  from zero, which an earlier cut of this fix got wrong (caught in review):
  spreading every layer across the full combined amount turned `spread`
  itself into part of the gradient, so a point deep inside the solid
  `spread` core read a different alpha depending on whether `blur_radius`
  was exactly `0.0` or merely small, even though CSS spread has nothing to
  do with blur. Each layer's alpha is solved so independently stacked
  `src-over` compositing reconstructs exactly the pre-#481 `effective_alpha`
  nearest the shadow's own rect (not retuning `theme.rs`'s `card_shadow`/
  `shadow` tokens, including #442's three-real-CI-run dark-theme
  calibration), fading toward fully transparent at the same outer edge as
  before — and staying exactly that `effective_alpha`, un-faded, for every
  point still inside `spread`'s own radius, regardless of `blur_radius`. A
  pure CSS `spread` (`blur_radius: 0.0`) has nothing to blur and is
  unchanged — still the single flat rect it always was. The triangulated
  (non-`slug`) lane's `tessellate_shadow` keeps the same flat-rect shape,
  deferred to #488 per #279's own precedent of leaving that lane's geometry
  bugs to the vector lane's fix alone. A second review round caught a
  further bug in this same fix: splitting one visible `effective_alpha`
  across all `BLUR_LAYERS` equal layers can round *every single one* of
  them away to nothing on this renderer's 8-bit intermediate target, even
  though the identical alpha blended in one step stays visible — for
  `color.a: 0.02` (`effective_alpha ≈ 0.012`), each of 8 equal layers gets
  alpha `≈ 0.0015`, under the roughly `0.5/255` an 8-bit blend step needs
  to move a destination pixel at all, so a shadow that visibly darkened
  the background at `blur_radius: 0.0` could vanish completely the moment
  `blur_radius` went positive. `components::shadow::safe_layer_count`
  fixes this by picking the largest layer count (down to a guaranteed-safe
  `1`) whose own per-layer alpha still clears a full `1/255` floor, rather
  than always splitting into the full `BLUR_LAYERS` regardless of how
  faint the shadow is — a narrower, PR-scoped sibling of #464's broader
  `INTERMEDIATE_FORMAT` 8-bit precision wall, not a fix for that wider
  issue. A third review round then found a *different* quantization
  variant of the same family: even a comfortably loud `effective_alpha`
  (well above that floor) could still land one byte fainter than a single
  blend would have, for some shipped light-theme token/background pairs
  — splitting the *core* itself (the solid region within `spread`, not
  just the falloff beyond it) across multiple layers reconstructs the
  same alpha in ideal float math, but this renderer's real sequential
  8-bit blending doesn't always reconstruct what one step would have. A
  pinned invariant added for that round (every shipped `card_shadow`/
  `shadow` — #463 — token, on both default theme surfaces, must never
  read fainter inside `spread` than `main`'s pre-#481 single layer did)
  confirmed this on real CI Lavapipe hardware for the light-theme
  `card_shadow` and `shadow` tokens specifically (dark theme passed both
  times, but vacuously — its own byte is already at this renderer's `1`
  floor and can't move further regardless of layer count). The fix: the
  core is now `emit_shadow`'s own separate, single,
  un-split layer at the full `effective_alpha` — bit-identical in
  mechanism to the pre-#481 `blur_radius: 0.0` shape, so it can no longer
  regress by construction — and only the falloff *beyond* `spread` is
  still split across `BLUR_LAYERS`-many rings (`FillRule::EvenOdd` holes
  punched at exactly `spread`'s own edge, #304's nested-contour
  mechanism), never overlapping the core at all. A further review round
  found that every ring's own hole shared its outer contour's winding
  direction — geometrically correct (#304's own documented mechanism is
  about *where* a hole sits, not which way it winds), but this
  renderer's antialiased coverage accumulates each contour's own
  *signed* winding contribution (`mikui-vector2d-wgpu`'s `slug.wgsl`,
  `fill_rule_fold`), so two same-winding contours whose edges land
  within a pixel of each other — exactly a thin ring, near
  `blur_radius: 0.0` — *summed* their partial coverage toward a full
  extra layer instead of *canceling* it toward nothing, producing a
  visible dark discontinuity the instant `blur_radius` left `0.0`.
  Invisible to every prior round's pixel-aligned, single-point probe —
  it only shows up at a *fractional* rect position, where antialiasing
  genuinely blends both contours' edges in the same pixel. Fixed by
  winding the hole contour opposite its outer one (`reverse_contour`),
  the same convention a glyph's own counter contour already uses, and
  pinned by a GPU sweep across `blur_radius`, sub-pixel offset, theme
  surface, and token (continuity and monotonicity, not a single probe)
  plus a CPU-only shoelace check on the two contours' own signed areas.
  A further, structurally distinct review round (round 8) found the
  layered design's second bug in as many rounds: a visible seam right at
  the core/ring boundary itself, from compositing two *separately*
  antialiased draws (the core's own single flat layer, the falloff's
  stack of rings) via `src-over` rather than evaluating one continuous
  function — the reviewer's repro (`color.a: 1.0`, `spread: 2.0`,
  `blur_radius: 64.0`, a half-pixel-offset core edge) read byte ~114 at
  the boundary against ~102 on either side, over white. Rather than
  patch a second compositing-seam class onto the same discrete-layers
  design, this retired layering altogether: `emit_shadow` now pushes a
  single `Primitive::Shadow` unconditionally (the `slug`-feature fork
  that made it a `VectorPath` stack is gone), rendered by one new,
  analytic GPU pipeline (`render::shadow`, wired into both the native
  `Renderer` and `EmbeddedRenderer` — unlike `Image`/`Backdrop`, since the
  `mikui-web` `webgpu-canvas` path this crate's own visual regression
  relies on goes through the embedded renderer, not the native one). Per
  fragment: one signed-distance-to-rounded-rect calculation
  (`sd_round_box`, offset by `spread` so CSS spread grows every corner's
  radius along with the shape — the same "for free" arc-center invariant
  the old design had to derive by hand per layer), one smoothstep-style
  falloff over `blur_radius` (`coverage = 1 - clamp((s + 0.5) / (w + 1),
  0, 1)`), one alpha, one write — no discrete rings, no second draw to
  seam against. At `blur_radius: 0.0` this degenerates to exactly the
  same 1px analytic-AA edge every other coverage mask in this renderer
  already uses, so the `blur_radius` zero-to-positive transition (round
  2's own bug class) and the core/ring boundary (round 8's) are both
  continuous by construction rather than by per-case tuning. The old
  per-layer machinery (`BLUR_LAYERS`, `layer_count_for`/
  `safe_layer_count`, the ring/hole path builders, `card.rs`'s
  `reverse_contour` made `pub(crate)` for round 7's fix) is deleted
  along with it — `reverse_contour` is private again, used only by its
  original border-hole caller. Every `Shadow` primitive now renders
  through the one analytic lane regardless of the `slug` feature when
  drawn through the ordered `RenderCommand` dispatch
  (`render::mod.rs`/`render::embedded.rs`), closing #488 for that path
  (the triangulated lane's old `tessellate_shadow` fallback was
  `corner_radii`-blind). Round 10 review found that the public, documented
  `tessellate_scene`/`tessellate_primitives`/`WgpuRenderer::tessellate`
  API surface (ADR 0006's low-level escape hatch) never goes through that
  dispatch at all, so removing the fallback there made a direct caller's
  shadow silently vanish; `tessellate_shadow` is restored verbatim for
  that one surface, `corner_radii`-blindness and all — #488 stays open
  for it specifically, not closed by this round's fix. The round 7 GPU
  sweep (continuity + monotonicity across
  `blur_radius`, sub-pixel offset, theme surface, and token) is
  rewritten against the new pipeline with the round 8 repro added as a
  fourth, synthetic "stress" token in its own sweep — a seam at the old
  core/ring boundary would show up as a monotonicity violation at that
  exact distance, so this is a direct, not incidental, regression guard.
  A further review round (round 9) found a narrower bug in the analytic
  shader itself rather than the layering-vs-analytic architecture change —
  a sign the architecture change was sound: `shadow.wgsl`'s antialiasing
  fringe width was a fixed `0.5`/`1.0`-logical-pixel constant, not aware
  of device pixel ratio — on a host rendering at a ratio above `1.0`
  (`mikui-web`'s `webgpu-canvas`, the same path `examples/shadcn-parity`'s
  browser screenshot drives, on any Retina/HiDPI display), one logical
  pixel spans more than one physical pixel, so that fixed-width ramp
  feathered a hard (`blur_radius: 0.0`) edge across that many physical
  pixels instead of one. Fixed by deriving the fringe width from
  `fwidth(s)` — the GPU's own per-fragment screen-space derivative of the
  signed distance — instead of a constant, so the ramp stays exactly one
  physical pixel wide at any device pixel ratio with no ratio value
  threaded in from the CPU side at all (the same technique
  `mikui-vector2d-wgpu`'s `slug.wgsl` already uses for glyph-coverage AA,
  and already proven to run correctly on this crate's CI Lavapipe/Vulkan
  backend). A new GPU test renders the same hard edge at simulated device
  pixel ratios of `1.0`/`2.0`/`3.0` (a physical target larger than the
  logical dimensions fed into `shadow_vertices`, mirroring the real
  CSS-size-vs-surface-size split a browser canvas makes) and asserts the
  antialiased transition band never grows past two physical pixels
  regardless of scale. A follow-up strict regression pins the same claim
  with no tolerance at all: for a pixel-aligned, `blur_radius: 0.0` edge,
  the first physical pixel fully outside the shape must read the *exact*
  background byte at device pixel ratios `0.25`/`1.0`/`2.0`/`3.0`, not a
  value merely classified as "not partial" relative to a measured plateau.
  A round 10 review found two further, narrower bugs: first, the public
  `tessellate_scene`/`tessellate_primitives`/`WgpuRenderer::tessellate` API
  surface (ADR 0006's documented low-level escape hatch) never goes
  through the ordered `RenderCommand` dispatch the analytic Shadow lane
  lives on, so round 8 turning `tessellate_primitives`'s `Shadow` arm into
  a no-op made a direct caller's shadow silently vanish — fixed by
  restoring main's exact pre-#481 `tessellate_shadow` (flat rect,
  `corner_radii`-blind #488 and all) for that one surface specifically,
  not reworked into the newer analytic shape, since that would mean
  rebuilding blur as CPU geometry for a plain triangle-returning
  tessellator, the same approach rounds 1-8 already found compositing bugs
  in. Second, `shadow_vertices`'s quad-expansion margin was a fixed `1.0`
  logical pixel, but `shadow.wgsl`'s `fwidth`-based AA fringe
  (`aa = 1 / device_pixel_ratio`) grows past that at any device pixel
  ratio below `1.0` (`crates/web/src/canvas.rs`'s own `resize` floors the
  ratio at `0.0001`, not `1.0` — a zoomed-out browser tab reaches this in
  practice) — clipping the ramp's own outer half before it finished
  falling to zero, an incorrect hard cutoff instead of the shadow's
  intended soft coverage. Fixed by scaling the margin with
  `device_pixel_ratio` (`max(1.0 / device_pixel_ratio, 1.0)`, exactly
  `1.0` and unchanged for every ratio the renderer already shipped and
  tested against) and threading the ratio through
  `shadow_vertices`/`shadow_vertices_for_range` from the same value
  `render::mod.rs`/`render::embedded.rs` already compute per frame.

### Fixed
- **`ColorRole::Accent`/`AccentForeground` added so `bg-accent`/
  `text-accent-foreground` stop being silently dropped (#352).**
  `examples/showcase-common`'s GitHub button declares
  `hover:bg-accent hover:text-accent-foreground` — its own canonical Ghost
  hover feedback — but `ColorRole` had no `Accent` variant, so both tokens
  fell through `apply_token`/`apply_state_variant`'s unknown-token path
  (dropped, logged per #269). `mkui-wgpu`'s `color_role_fill`/
  `color_role_foreground` resolve the new roles to `button_ghost_active_fill`
  / `surface_foreground` (no new `ThemeTokens` field — reuses the Ghost
  variant's own hover fill, which is exactly what shadcn's `--accent` means);
  `mkui-console`'s `color_role_to_crossterm` gets its own explicit
  `Blue`/`White` pair rather than falling into the shared unknown-role
  default, which would have painted the selected row's label white-on-white
  the moment these two tokens stopped being dropped — covered by a new
  console test asserting the pair never collides. `mkui-web` needed no
  change — it already renders `--accent`/`--accent-foreground` from raw CSS
  classes. `mkui-console` applies the override on the selected button right
  away (it already reads `ResolvedStyle.hover`, per #269); `mkui-wgpu`'s
  walker still doesn't read hover at render time at all (tracked as #294),
  so this issue alone doesn't make the GitHub button's hover visible there.
- **`mkui-layout`'s column (height) flex-shrink now stops at a `View`/`Card`
  child's own natural content height instead of compressing it below what
  its subtree requires (#328).** `distribute_main_axis` used to shrink
  every shrinkable child proportionally to its basis with no floor other
  than zero on both axes; on the column axis this let a child's box end up
  smaller than its own children needed, so those grandchildren were
  positioned inside an undersized box and visibly overlapped the next
  sibling — the "Button Components"/"Text Field"/"Image Component" card
  sections in `examples/showcase-common::create_showcase_ui` (rendered by
  `native-showcase`/`web-showcase`/`console-showcase`) once a window's
  height dropped below the showcase tree's natural content height; issue
  #328 attributes the observation to `component-gallery` (#310), but that
  example's own tree (`create_gallery_ui`) carries no matching sections —
  the overlap is real and reproducible on the showcase tree regardless.
  Block height
  has no CSS "min-content" narrower than a child's own natural height, so
  a plain `View`/`Card` column child's shrink floor is now that natural
  height (it never actually shrinks on this axis); the row (width) axis
  keeps its pre-existing zero floor unchanged (no min-content-width
  concept exists yet — tracked separately as #338). Once every shrinkable child bottoms out, remaining
  negative free space is left unresolved and surfaces as genuine overflow
  past the container's own box instead of overlap. Two new regression
  tests in `crates/layout/src/lib.rs` lay out a minimal two-sibling repro
  and the full canonical showcase tree at a viewport shorter than their
  content and assert no overlap.
- **`mkui-layout`'s row (width) flex-shrink now floors at a `View`/`Card`
  child's own min-content width instead of a flat zero (#338), mirroring
  #328's column (height) fix.** `natural_width` (a Row child's flex basis)
  is max-content — shrink-to-fit, never-wrapped — and real CSS
  flex-shrink floors the main axis at *min-content* width instead: the
  width at which the widest unbreakable run of content (a single
  whitespace-separated word, for `Text`) still fits, which can be
  meaningfully narrower than max-content whenever text is involved. This
  engine had no min-content-width concept at all before this change, so a
  Row's shrinking `View` children could be compressed arbitrarily narrow
  (down to zero), clipping their own text mid-word. New sibling function
  `min_content_width` mirrors `natural_width`'s recursion shape — summing
  children along a non-wrapping Row, maxing along a Column or a
  `flex-wrap` Row (a line break can fall between any two children there,
  so the floor is bounded by the single widest child, not their sum) —
  and is threaded into `layout_row_children`'s `distribute_main_axis` call
  as the per-child `min`, computed lazily (only once a line's `free` space
  actually goes negative) so a non-shrinking Row pays nothing extra. A
  `ScrollArea` child keeps a `0.0` floor on this axis too, the same
  absorb-overflow exception #328 gave it on the column axis. `TextField`
  is its own carve-out too: unlike `Text`/`Button`, a field fills whatever
  width it's given rather than measuring content at all, so flooring it at
  its own max-content width (the full value/placeholder text, same as
  `natural_width`'s basis call) would make a long value's wrapper refuse
  to shrink below that full width — worse than the pre-#338 zero floor.
  It floors at a new small fixed `TEXT_FIELD_MIN_WIDTH_PX` constant
  instead. New regression tests in `crates/layout/src/lib.rs`: a Row of
  `View` children with wrapped-text content, squeezed narrower than their
  combined min-content width, floors each at its own min-content width
  rather than collapsing further; a `flex-wrap` child's own floor is its
  widest single item, not the sum of all its items; and a `TextField` with
  a long value floors at the small fixed width rather than pushing a
  sibling `Button` out of the Row's viewport.
- **`mkui-web` button listeners now resolve their action against the tree
  that owns their own mount, not a process-wide thread-local (#305).**
  `render_button` used to capture only the raw `(index, generation)` of a
  `Button`'s `ActionId` and look it up through `high_level::ACTIVE_TREE`
  — a `thread_local!` slot that `Mkui::run()` overwrote on every mount.
  Mounting a second `Mkui` app in the same document pointed that slot at
  the second tree, so the first app's buttons silently fired against the
  second app's `ActionRegistry` whenever the two trees happened to
  allocate the same raw id (the common case: two fresh registries both
  hand out `(0, 0)` to their first action). Each button's onclick closure
  now clones a strong `Rc<RefCell<AppTree>>` from the exact tree
  `render_button` rendered it from, so dispatch is scoped per mount
  regardless of how many other `Mkui` apps share the document; the
  thread-local and `fire_action_global` are gone. Because
  `Closure::forget()` already leaks every button's closure for the page's
  lifetime, a mount's tree lives as long as any of its own listeners do —
  there is no path through this API for `owner` itself to go stale. What
  *can* go stale is a single action: once `ActionRegistry::remove` (e.g.
  via `AppTree::remove_node`) bumps a slot's generation, a leftover DOM
  button whose onclick still carries the pre-removal id resolves to
  `None` and no-ops, per `ActionRegistry::fire`'s existing generation
  check — expected while `mkui-web` has no live re-render loop yet (#296).
  New `crates/web/tests/dispatch_scope.rs` (`#[wasm_bindgen_test]`, run via
  `wasm-pack test --headless --chrome crates/web`) mounts two trees whose
  first action collides on the same raw id and clicks both buttons,
  proving each only ever updates its own counter; it fails against the
  pre-fix code (clicking the first app's button bumps the second app's
  counter instead) and passes against the fix.
- **`mkui-vector2d`'s general path encoder now honors `VectorPath::fill` and
  `VectorPath::transform` instead of silently hard-coding non-zero winding
  and ignoring the local transform (#304, following up on #137's
  intentionally-scoped nonzero-only ship).** `encode_vector_path` carries the
  source fill rule verbatim into a new `SlugGlyph::fill_rule` field, and
  applies `Affine2::transform_point` to every authored point — including a
  cubic's control points, before subdivision — before flattening, bounds
  derivation, and band partitioning; a non-finite transform field, a
  transformed point that overflows to infinity, or a transform with a
  zero-determinant linear part are each rejected with a typed
  `VectorPathEncodeError` variant rather than producing degenerate geometry.
  `stroke_to_fill` now carries the centreline's transform onto the generated
  outline (previously reset to `Affine2::IDENTITY`, silently dropping it)
  while always keeping the outline itself `FillRule::NonZero` regardless of
  the centreline's own rule, since the stroker's overlapping same-wound
  convex pieces would otherwise gain spurious holes under an even-odd leak.
  The actual non-zero-vs-even-odd rasterization decision lives in
  `mkui-vector2d-wgpu`'s `slug.wgsl`: `calc_coverage` now takes a `fill_rule`
  (threaded through `SlugGlyph` → `GpuGlyph`, reusing the formerly-spare
  `_pad` field, so the GPU struct stays 96 bytes) and folds the winding
  accumulation through an even-odd parity wave when set, so two same-winding
  nested contours correctly punch a hole under even-odd while staying filled
  under non-zero — covered by new Lavapipe pixel-regression tests
  (`mkui-wgpu`'s `gpu-tests,slug`-gated `render::vector_path_fill_rule_gpu`)
  plus CPU-level geometry/plumbing tests in `mkui-vector2d` and
  `mkui-vector2d-wgpu`. The glyph lane (`encode_slug_glyph`) is unchanged in
  behavior but now typed-rejects a non-`NonZero` fill rule or a non-identity
  transform instead of silently ignoring them, since that lane trusts a
  provider-resolved outline's bounds verbatim and has no rasterization
  support of its own for either. `VectorPathKey`'s canonical cache key now
  includes the fill rule and transform (format version bumped to 2) so two
  geometrically-identical paths differing only in rule or transform no
  longer alias the same cached blob.
- **`mkui-runtime`'s class parser no longer panics on an unrecognized
  utility — it's dropped (logged, and counted on
  `ResolvedStyle::unknown_count`) instead, and every other class on the
  same string still resolves (#269).** F3 of the mkui goal/course-
  correction foundations: the parser used to accept exactly 44 literal
  tokens and fail-fast on the first one that didn't match, which
  `Mkui::child` turned into a hard panic — a typo in one Tailwind-like
  class could take down construction entirely. The exact-literal
  allowlist is also generalized into scale-based matching: numeric
  utilities (`gap-*`, `p-*`/`px-*`/`py-*`, `mb-*`/`mt-*`, `h-*`,
  `space-x-*`/`space-y-*`) now accept any non-negative integer, not just
  the handful the showcase happened to use, and `justify-*` validates
  against a defined value set (`start`/`center`/`between`/`end`/`around`/
  `evenly`) instead of two hardcoded literals. `hover:`/`focus:`/
  `disabled:`/`active:` state-variant prefixes (cva-style composition) now
  resolve into a per-state `ResolvedStyle::hover`/`focus`/`disabled`/
  `active` color override rather than being tolerated as an inert no-op;
  `mkui-console` applies the `hover:` override to a `Button`'s current
  keyboard selection — its terminal-native equivalent of mouse hover — as
  the first conditional consumer. `sm:*` and `transition-colors` remain
  plain no-ops (a responsive breakpoint, not a component state).

### Changed
- **`mkui-wgpu`'s `slug` Cargo feature is now default-on (2026-11-17).** The
  Slug vector-glyph/VectorPath lane (#66, #140/#141/#142) was proven via the
  chevalier mkui-slug-rewrite mission (max Δ ≤ 1/255 across 24 golden-image
  comparisons on real GPU hardware) and three components (`button`, `card`,
  `dot`) already ship GPU-acceptance-tested `VectorPath` rendering on top of
  it — this flips the default per ADR 0007's own anticipated "Sprint 8+
  promotion" criteria, which are now met. **This changes default rendering
  output**: a plain `cargo build`/`cargo run` now renders through the Slug
  lane wherever it's wired (text glyphs, `button`/`card`/`dot` corners +
  borders) instead of the bitmap/triangulated fallback. `--no-default-
  features` retains the original v0.10.0 behavior unchanged — that path
  stays the permanent debug-fallback / visual-regression oracle per ADR
  0002, not dropped. See ADR 0007 for the full rationale.
- **Slug promoted *explicitly* through the declarative bridge: `mkui` →
  `examples/showcase-common` → `examples/native-showcase` (#311).** Before
  this change, `cargo run -p native-showcase --release` already happened
  to render through the Slug lane — but only as a side effect of nothing
  in the chain pinning `default-features = false` on `mkui-wgpu`, so the
  2026-11-17 crate-level default leaked through by accident. There was no
  way to turn it back off: `native-showcase` had no `[features]` table of
  its own at all, so `--no-default-features --features wgpu` was not even
  a valid invocation (`cargo` rejected it — "the package 'native-showcase'
  does not contain this feature: wgpu"). This replaces that accident with
  a real, designed default: `mkui`, `examples/showcase-common`, and
  `examples/native-showcase` each gain their own `slug` feature,
  default-on (mirroring `mkui-wgpu`'s own default one layer down) via a
  *weak* dependency forward at the `mkui` layer (`slug =
  ["mkui-wgpu?/slug"]`, so `slug` being part of `mkui`'s own `default`
  stays a no-op for `web`/`console` consumers that never enable `wgpu`),
  and each crate pins `default-features = false` on its downstream
  dependency so the opt-out is real at *every* layer, not just wherever
  `mkui-wgpu` happens to sit. `cargo run -p native-showcase
  --no-default-features --features wgpu --release` now genuinely renders
  bitmap, CI-verified (not just a successful compile) by checking whether
  `mkui-vector2d-wgpu` — the Slug GPU-resource crate, pulled in by
  `mkui-wgpu` only when its `slug` feature is active — is present in
  `cargo tree`'s resolved dependency graph, in a dedicated `mkui-examples`
  job step, plus a new `mkui-bridge-wgpu-slug` test leg at
  the bridge-crate layer — the pre-existing `mkui-bridge-wgpu` leg's own
  behavior flips from implicit slug-on to real slug-off as part of this
  change, since it passes `--no-default-features`.
  `console-showcase`/`web-showcase` are unaffected (no Slug lane on either
  backend, and `mkui-wgpu` never enters their build graph); `atoms-on-wgpu`'s
  and `examples/text`'s own independent `slug` features are unchanged
  (`atoms-on-wgpu`'s own `--no-default-features` opt-out has the same
  accidental-leak bug this PR fixes at the bridge layer — tracked
  separately as #323, out of scope here). ADR 0007 amended with the dated
  rationale.
- **`examples/component-gallery` now actually selects a Slug font before
  `.run()`, closing the same gap #311 closed for `native-showcase` (#330).**
  `component-gallery` already compiled with `slug` on at build time (it
  depends on `showcase-common`, which default-enables `slug`), but its
  `main.rs` still called the plain `mkui::run!(create_gallery_ui, wgpu)`
  macro with no seam to call `Mkui::with_slug_font` in between, so it
  rendered bitmap text at runtime regardless. `component-gallery` gains its
  own `slug`/`wgpu` `[features]` table (default-on, mirroring
  `native-showcase`'s, with `default-features = false` pinned on both its
  `showcase-common` and `mkui` dependencies) so `--no-default-features
  --features wgpu` is a real bitmap-fallback opt-out here too; `main.rs` is
  expanded by hand (`run!`'s own `wgpu` arm, with the Slug font-selection
  step inserted) to embed the same per-example Abel fixture
  `native-showcase` uses and call `.with_slug_font(text_system, font_id)`
  before `.run()`. CI-verified the same way as #311/#324: a dedicated
  `mkui-examples` job step builds the `--no-default-features --features
  wgpu` leg, and two `cargo tree` assertions confirm `mkui-vector2d-wgpu`
  (the Slug GPU-resource crate) is present in the default build's resolved
  graph and absent from the opt-out build's.

### Added
- **New crate `mkui-hud` — second-class, host-reusable HUD plumbing
  scaffold (#290, ADR 0013).** Adds `crates/mkui-hud` as an empty workspace
  member (library crate, standard package metadata, one smoke test) so
  future HUD-host work (#230, #250, #262, and beyond) has a real crate to
  land in instead of accumulating inside `examples/host-embed-wgpu`
  indefinitely. `mkui-hud` is never a dependency of `mkui-core` or any
  backend crate, and is not held to ADR 0013's three-backend "done" bar.
  ADR 0013 gains an appendix stating the concrete boundary test (what
  needs `mkui-wgpu`'s host-embedding mode, isn't a cross-backend primitive,
  would work unchanged for a second host, and doesn't carry a specific
  host's own look) plus one-line dispositions for #230 (stays in the
  example for now), #250 (stays in `mkui-wgpu` — it extends a type that
  crate already owns), and #262 (stays in the example — host-specific font
  choice). No existing `examples/host-embed-wgpu` code moved; this is
  scaffolding + boundary definition only.
- **New crate `mkui-layout` — a backend-neutral flex layout engine over
  `mkui_runtime::AppTree` (#63, ADR 0014).** F1 of the mkui goal/course-
  correction foundations (2026-11-16): turns the Sprint 5 wgpu-local
  layout seam (`mkui-wgpu::walker`'s top-down vertical flow) into a
  permanent, from-scratch flex algorithm — row/column direction,
  `flex-wrap`, `flex-grow`/`flex-shrink`, `justify-content`/`align-items`,
  `gap`, and a generic min/max clamp (`max-w-4xl`'s 896px today) — written
  without any external layout crate, consistent with ADR 0002's "own the
  stack" precedent. `Text`/`Button`/`Custom` leaves are measured through a
  caller-supplied `LeafMeasure` callback rather than a hard dependency on
  `mkui-text`, so the crate carries zero renderer/device/text-stack types.
  Output is absolute border-box rects keyed by `NodeId`
  (`mkui_layout::LayoutResult`). Tested against the canonical showcase
  tree with both a deterministic fake measurer and `mkui-text`'s real
  `BitmapTextSystem`; `mkui-wgpu` gains a dev-dependency interop test
  (`tests/mkui_layout_interop.rs`) proving its own walker *can* consume
  this crate's rects, though `walker.rs` itself has not been rewritten to
  call it yet — that's tracked as issue #287. Also adds `justify-center`
  to `mkui-runtime`'s Tier 1 class tokens (44 now, was 43): the README's
  own quickstart example used it, and it previously hit
  `ClassParseError` — worse, silently dropped every other token on the
  same class string via `mkui-c`/`mkui-py`'s unchecked FFI construction
  path.
- **`mkui-wgpu::components::panel`/`glass_panel`/`toast_stack` — the
  `VectorPath` lane now extends to `Shadow`, fixing #219/#212's
  corner-radii bug class at its source for the vector lane (#279).**
  `tessellate_shadow` (`tessellation.rs`) never reads `Shadow::corner_radii`
  — it always emits a plain expanded rectangle — so a shadow paired with a
  rounded `Quad` (every real `Shadow` producer in this crate: `panel`,
  `glass_panel`, and `toast_stack`'s row chrome; `button`/`card`/`dot`
  never emit one at all, despite #279's own text suggesting otherwise) has
  always rendered with square corners poking out past the fill's rounded
  ones. Under `slug`, those three call sites now push a fill-only
  `Primitive::VectorPath` rounded rect instead (`components::shadow::
  emit_shadow`, the same compile-time chrome fork #140/#141/#142 already
  use for `button`/`card`/`dot`): the shadow's rect expands by the same
  `spread + blur_radius * 0.35` approximation `tessellate_shadow` already
  uses, and its `corner_radii` grows by that same amount too (CSS
  `box-shadow`'s own spread semantics), which keeps every corner arc
  centered on the exact same point as the paired `Quad`'s own arc — only
  the radius differs, by exactly the expansion. **Off `slug`, nothing
  changes**: `tessellate_shadow` stays byte-identical, same scope #140 set
  for `Button`'s own triangulated lane. No new blur treatment — the vector
  lane matches `tessellate_shadow`'s existing flat-alpha approximation
  exactly (`color.multiply_alpha(0.6)`), since neither lane has real
  Gaussian blur today. A new cross-consumer GPU acceptance test
  (`render::shadow_vector_gpu`, same dual gate as `card_vector_gpu`) renders
  `panel()`'s real shadow chrome on both lanes through #106's Lavapipe
  harness, proving the vector lane's corner is genuinely excluded where the
  triangulated lane's unfixed square corner still paints.
- **`examples/host-embed-wgpu` — always-on CPU/GPU per-frame timing + GPU
  memory instrumentation (#263, #264).** Builds the measurement harness
  #230 needs without requiring real hardware to build it: every frame now
  prints one grep/parse-friendly `frame_stats` line. `cpu_update_ms` (scene
  build) and `cpu_ui_ms` (`EmbeddedRenderer::render_into`'s own CPU cost —
  also where its re-tessellate-every-call cost, the embedded-path sibling
  of #230's `Renderer::render` hotspot, becomes visible) are the pair
  #230's "UI update + draw ≤1ms" budget is about; `cpu_acquire_ms` and
  `cpu_render_ms` are logged separately so vsync wait and present's own
  potential blocking never get mistaken for CPU render cost. GPU
  cube-pass/HUD-pass/total time in ms comes from `wgpu::Features::
  TIMESTAMP_QUERY`, each pass bracketed directly via the new
  `EmbeddedRenderer::render_into_timed` (#264 — no marker-pass
  approximation), through a double-buffered query set (`gpu_frame_ms=
  unsupported` on an adapter without the feature, `=pending` for the first
  frame before double-buffering has anything to resolve yet, `unreliable`
  as a defensive residual check) — one submission writes a slot, the
  *next* frame's submission resolves it, deliberately never the same
  submission that wrote it, because resolving in the same submission
  occasionally returned the previous frame's stale values on real Apple
  Silicon hardware even after this binary's own blocking `Device::poll`.
  `ui_gpu_mem_bytes` (mkui's own per-frame transient allocations — the
  number #230's 64MB UI-memory ceiling is about, including the Slug lane
  under this crate's default-on `slug` feature) and `host_gpu_mem_bytes`
  (this host's own static allocations) are logged separately.
  `EmbeddedRenderer` gains `last_frame_ui_vertex_bytes()`,
  `render_into_timed()`, and, under `slug`, `last_frame_slug_bytes()`;
  `mkui-vector2d-wgpu::PreparedSlug` gains `memory_bytes()` to back the
  latter. `HEADLESS=1` never reaches any of this (unaffected); additive
  logging only, no visual change. See the module doc's new "Reading the
  profiling output" section for the full format and known limitations
  (neither memory field captures the swapchain/surface textures or
  driver-level allocator overhead; `gpu_cube_ms`/`gpu_hud_ms` need not sum
  to `gpu_frame_ms`, since the two passes aren't guaranteed back-to-back
  with zero gap).
- **`mkui-wgpu::EmbeddedRenderer::set_slug_font` + `examples/host-embed-wgpu`
  — real anti-aliased text via the Slug lane (#259).** `EmbeddedRenderer`
  gains the same component-text routing `Renderer::set_slug_font` already
  had (#171 Part B.2): selecting a registered Slug face expands every
  `Primitive::Text` through `slug_text::expand_slug_text` before command
  classification, so a host-embedded HUD's labels/badges/menus/tooltips
  render through real SFNT outlines instead of the 5x7 bitmap face. `#234`
  had already wired the Slug glyph/vector-path *draw* lanes into
  `render_into`; this closes the remaining gap — component text itself was
  still unconditionally laid out against `FontId::BITMAP`. **Breaking:**
  `EmbeddedRenderer::render_into` now takes `&mut self` (was `&self`), since
  the new Slug-font path needs to mutate a persistent glyph cache the same
  way `Renderer::render` already does. `examples/host-embed-wgpu` switches
  its `BitmapTextSystem` to `mkui_text::CompositeTextSystem`, registers the
  licensed Abel TTF fixture (Google Fonts, SIL OFL), and calls
  `set_slug_font` behind its own `slug` feature — default **on** (`cargo run
  -p host-embed-wgpu --release` now renders anti-aliased text out of the
  box; `--no-default-features` keeps the pre-#259 bitmap-only path). Default-
  on here unifies `mkui-wgpu`'s `slug` feature across the whole
  `--workspace` build graph, so `.github/workflows/ci.yml` gained a
  dedicated `mkui-wgpu-default` test leg and a default-features `mkui-wgpu`
  clippy line to keep linting/running `mkui-wgpu`'s `cfg(not(feature =
  "slug"))` path somewhere.
- **`examples/host-embed-wgpu` — extended into a full HUD/pause-menu scene
  for #230's profiling target (#255).** The host-owned-GPU example's UI pass
  (#175) grows from two placeholder quads into something resembling a real
  game HUD, assembled entirely from batch 15's already-shipped components:
  an always-on-screen `progress_bar` + `counter_chip` + "LIVE" `badge`/status
  `dot`, and a `toast_stack` banner that fires on a timer. `Escape` opens a
  pause/settings overlay — a `glass_panel` backdrop (`GlassMode::Solid`,
  since `EmbeddedRenderer::render_into` doesn't wire up the `Backdrop` blur
  lane yet), a keyboard-navigable `mkui_core::headless::MenuList`, a
  `toggle`/`slider_with_label`/`segmented_select` settings row, a focus-
  driven `tooltip`, and — selecting "Quit" — a `titled_dialog` confirmation
  stacked on top. Still one `wgpu::CommandEncoder` and one `queue.submit`
  per frame (#175's contract, unregressed). This issue only assembles the
  scene; #230 (not this issue) measures CPU/GPU frame cost and memory
  against it. No new library component work — strictly wiring up what
  batch 15 (#186–#194) already shipped.
- **`mkui-runtime::AppTree::subtree_revision`/`epoch` + `mkui-wgpu::walker::{walk_app_tree_cached, WalkCache, WalkStats}`
  — per-subtree dirty tracking for the retained wgpu walker (#229).**
  `AppTree` now tracks a monotonic revision per node, propagated up through
  every ancestor on `push_*`/`set_text`/`set_button_label`
  (`AppTree::subtree_revision(id)` — `O(depth)` per mutation, `O(1)` to
  read), plus a coarse `epoch` bumped only by the pre-existing `mark_dirty`
  escape hatch. `walk_app_tree_cached` is an incremental sibling of the
  stateless `walk_app_tree`: a caller-owned `WalkCache` lets a built-in
  (`View`/`Text`/`Button`) subtree whose `subtree_revision` — and exact
  layout position/content-width/inherited-foreground — hasn't moved since
  the cache last captured it be spliced from the cached primitives/hit
  entries/layouts instead of re-walked, so a HUD with one ticking value
  among many unchanging rows skips layout math, text measurement, and
  registry dispatch for every row that didn't change. No translation is
  attempted — a near-miss (an earlier sibling's height changed) just falls
  back to a normal re-walk of that subtree, so the incremental output is
  always identical to a fresh `walk_app_tree` call. A subtree containing
  any `NodeKind::Custom` node is never cached (its renderer may read state
  outside the tree entirely — scroll offset, hover, the toast queue — which
  `subtree_revision` cannot see); a theme or viewport change flushes the
  whole cache. `WgpuApp::try_rebuild_scene_from_tree` now drives the cached
  path by default. Scope decision: hardware CPU/GPU budget verification
  (#177 acceptance criteria #1-#3) stays with #230, which needs #173's toy
  host example to profile against — this issue ships the mechanism + a
  regression test proving the skip, not a measured number.
- **`mkui-wgpu::toast_stack::ToastStack` + `components::{toast_stack, toast_history}`
  — toast/banner stack: dismiss, minimise, unread count, history (#193, C8 of
  #173).** `ToastStack` is a caller-owned, immediate-mode-friendly state
  struct (same shape as `TextEditState`/`PointerState`): `push` starts a
  toast unread and non-minimised; `mark_read`, `minimise`/`restore`, and
  `dismiss` are independent per-item transitions; `dismiss` always forces
  `read` before moving the toast to `history` (most-recent-first, capped at
  `HISTORY_CAP` = 50). `unread_count()` is always derived from the active
  list's `!read` entries rather than a maintained counter, and toasts are
  addressed by a stable `ToastId` (never an index), so a hit region captured
  on one frame still names the right toast after an earlier dismiss has
  shifted every later index. `components::toast_stack` renders the active
  toasts **newest-first** inside `region` without overlap — minimised rows
  use a compact height (still showing one line of identifying message text,
  not a blank pill), full rows a taller one — and stops emitting (rather
  than overlapping or spilling) once a row would not fit; rendering
  newest-first means an overflowing stack drops the *oldest* toasts, never
  the one that just arrived. It pushes three `HitRegion`s per rendered
  toast into the caller's `PanelLayout<T>` (row body → `MarkRead`, then the
  minimise and dismiss buttons on top, which win on overlap since later
  entries win in `PanelLayout::hit`), mirroring `chip_group`'s `to_target`
  shape, and returns `(ToastId, Rect)` pairs rather than bare rects so a
  caller never has to re-derive an id from array position.
  `components::toast_history` renders the on-demand dismissed-items list;
  `ToastStack::history_visible` makes "on demand" part of the state
  machine, not just a render-call convention. A new
  `ToastVariant`/`ToastStyle`/`WgpuTheme::toast_style` reuse the existing
  `surface`/`success`/`warning`/`destructive` tokens — no new `ThemeTokens`
  field. Long messages wrap/ellipsize through the same text-layout pipeline
  every other `Scene::Text` emitter in this crate already uses (the row's
  width is passed straight through) — no toast-specific truncation logic
  needed.
  - Scope decision: an unread-count badge has no dedicated render helper —
    `ToastStack::unread_count()` plus the existing `components::badge` atom
    already cover it; a wrapper would only be guessing at a host's anchor
    point. Auto-expiry (a toast disappearing after N seconds) is out of
    scope — not in #193's acceptance criteria, and `ToastStack` holds no
    clock to drive it; a host that wants it supplies its own timer and
    calls `dismiss`.
  - Not yet exercised against a real render target: covered by CPU-only
    `Scene`-level unit tests (geometry, overlap, hit-region round trips),
    not a Lavapipe/offscreen GPU readback or a showcase example. Deferred to
    the first host/showcase consumer that actually draws a toast stack.
- **`mkui-wgpu::WgpuApp` — resolution, HiDPI, live resize, and a UI-scale
  setting (#179, E6 of #173, ADR 0006 §"UI-scale setting").** `WgpuApp::
  ui_scale` / `set_ui_scale` add a user-facing size multiplier, clamped to
  0.5–3.0, folded into the same `physical / scale_factor` conversion the
  viewport already used for OS HiDPI — `viewport = physical / (scale_factor
  * ui_scale)` — so doubling it magnifies every primitive the walker (or
  any custom `WgpuRenderable`) emits uniformly, with no per-widget code
  change. `WgpuApp::set_surface_size(physical_width, physical_height,
  scale_factor)` is a new entry point (non-wasm; see the scope decision
  below) for the host-embedding path (`with_app_tree` + `update_frame`,
  #177): that path previously had no way at all to report a resize, so its
  viewport stayed pinned at construction-time defaults for the app's
  lifetime. It queues the viewport change and marks the tree dirty rather
  than rebuilding eagerly, so the resize is only observed through
  `update_frame`'s own `true` return — the contract that method's docs
  already commit hosts to reacting on. Both the winit-owned resize handlers
  and the `MouseInput` cursor-position conversion now multiply by the same
  combined `scale_factor * ui_scale` (`WgpuApp::effective_scale_factor_for`),
  so hit-testing never drifts out of sync with the layout once
  `ui_scale != 1.0`. `InputRouter::route`'s `scale_factor` contract is
  documented to expect the same combined factor. `walker.rs`'s
  `render_text` also now reserves rect height for exactly as many lines
  as `WalkOptions::text_system`'s own `layout()` call actually produces at
  that width (the identical spec `tessellate_text` builds later, down to
  the bitmap-only `font_id`) — not a character-count estimate, which an
  earlier revision used and which ignored word boundaries and explicit
  newlines, under-reserving for ordinary wrapped settings text and
  silently truncating it. Live `set_ui_scale` changes on the winit-owned
  path now also schedule a redraw (a dedicated one-shot
  `redraw_requested` flag, consumed by `about_to_wait`) — an earlier
  revision rebuilt the scene but requested no repaint at all, so the
  previous frame stayed on screen indefinitely on an idle window while
  hit-testing had already moved on to the new coordinates.
  - Scope decision: scoped to the non-wasm desktop target, matching the
    issue's own text (`~390x844 phone portrait... for the WASM/mobile gate
    tracked separately`, #180/E7) and this crate's existing
    `#[cfg(not(target_arch = "wasm32"))]` convention for the embedding-host
    API surface (`update_frame`, `rebuild_scene_from_tree`). Fullscreen
    toggling (mentioned in the issue's Goal but not its acceptance
    criteria) needs no new code — it already arrives as an ordinary
    `WindowEvent::Resized`.
  - Scope decision: on the winit-owned path (`Mkui::run`, which consumes
    the app into the event loop), there is currently no way for in-tree
    application code (e.g. a settings screen's button handler) to reach
    `WgpuApp::set_ui_scale` at all — `RuntimeSignal` only carries
    `RequestRedraw`, and `Mkui::run` takes `self` by value. This is a
    pre-existing gap shared with `WgpuApp::set_theme` (same reachability
    problem, no `RuntimeSignal` variant for a theme change either), not
    something #179 introduces. The host-embedding path this issue is
    actually scoped under (#173) is unaffected: a host owns its `WgpuApp`
    directly and can call `set_ui_scale` at any time. Wiring a
    settings-change signal through the action/runtime-signal path for the
    winit-owned path is a separate, orthogonal issue.
- **`mkui-wgpu::components::button` — disabled state, keyboard/gamepad focus
  ring, and a touch-friendly hit target (#186, C1 of #173).** `button` /
  `button_with` now take `disabled: bool` and `focused: bool` alongside the
  existing `state`, and return a `ButtonRegions { visual_rect, hit_rect }`
  (mirroring `SliderRegions`). `disabled` dims the resolved chrome/label so
  a disabled button is visually distinct regardless of variant, and
  `hit_rect` is `None` when disabled — a caller that only ever registers
  `Some` hit rects into its hit-test layout can never fire a disabled
  button's action. `focused` draws an outer ring in the new
  `ButtonStyle::focus_ring_color` token, driven only by this explicit flag
  (never by mouse hover, which this module has no concept of). When
  enabled, `hit_rect` expands `visual_rect` to at least the new
  `MIN_TOUCH_TARGET_PX` (44px) on each axis via the new
  `Rect::expand_to_min_size`, so a compact `ButtonSize::Icon` button keeps
  its small visible chrome while still exposing a touch-friendly tap area.
  The three variants the issue asks for — primary (`ButtonVariant::Default`),
  `ButtonVariant::Ghost`, and `ButtonSize::Icon` — already existed and
  already resolved independently through theme tokens; this issue's net new
  surface is the disabled/focus/touch-target behavior layered on top.
  `mkui-wgpu::walker::render_button` (the `AppTree`/`NodeKind::Button` path
  real embedding hosts draw through, per #176's input-routing contract) also
  now widens its `HitTestEntry` coverage to `MIN_TOUCH_TARGET_PX` — its
  36px `BUTTON_HEIGHT_PX` row height is otherwise 8px short of the floor.
  It registers the exact, unchanged silhouette entry (same `rect`/
  `corner_radii` as always, so a click in the chamfered-off rounded corner
  still misses exactly as before) plus zero or more plain-rectangle padding
  strips tiling the gap out to the touch-target floor, via a new
  `touch_target_padding_strips` helper — a single rounded rect sized to the
  wider target can't represent this without re-admitting clicks into that
  same corner sliver (a regression caught in review before merge: an
  earlier revision widened the rect and zeroed its `corner_radii`
  wholesale, which did exactly that). Only the hit-test rects change;
  the painted/layout rect, `ButtonProps`, and the FFI-facing tree shape
  are untouched.
  - Scope decision: shipped disabled dimming, the focus-ring render path,
    and the touch-target hit-rect for `mkui-wgpu`'s low-level
    `components::button`, per the issue's own framing ("Builds on
    `mkui-wgpu`'s existing button component ... this is an extension, not a
    new component from scratch"). Deferred: wiring an actual
    keyboard/gamepad focus-traversal manager that sets `focused` — tracked
    separately as #203 ("gamepad and focus navigation") in #173's own
    ordering, after the component-coverage phase this issue belongs to.
    Also deferred: a literal gradient fill for the primary variant — the
    issue's "(filled/gradient-capable)" is read as describing the general
    class of primary-button looks, since `Scene`'s `Quad`/`VectorPath`
    primitives only support a single solid fill color today; adding a real
    gradient fill is a renderer-primitive change, not a `button`-level one.
    Not touched: the higher-level, FFI-serialized `mkui_runtime::ButtonProps`
    / `NodeKind::Button` tree layer (used by `mkui-c`/`mkui-py`/`mkui-web`
    parity) — the issue names the `mkui-wgpu` component file specifically,
    and adding `disabled`/`focused` there would ripple through the C/Python
    FFI surface and every binding's parity tests, well past this issue's
    scope.
- **`mkui_core::headless::MenuList` — keyboard/gamepad-selectable menu list
  (#189, C4 of #173).** A headless component for title-screen/pause-style
  menus: `move_up`/`move_down` navigate with wraparound, `confirm` fires
  `on_select` with the activated index, and `is_selected(index)` tells a
  renderer which row to style distinctly. Wired through
  `KeyboardInteractable::handle_key_down` on `"ArrowUp"`/`"ArrowDown"`/
  `"Enter"`/`" "` — the same shared `Key` vocabulary every other headless
  component in this crate uses, so a host that maps gamepad D-pad/stick and
  confirm-button input into that vocabulary (per the backend-agnostic input
  contract in `mkui_core::input`) gets gamepad navigation for free, with no
  gamepad-specific code in `MenuList` itself. `MenuList` never reacts to
  `Tab`/`Escape`, so it composes with a future modal dialog's focus trap
  (#188) without fighting it — the trap can own those keys for cycling and
  dismiss while `MenuList` only moves its own selection.

  **`mkui_core::components::MenuList` — cross-platform lowering + a
  rendered console demo**, added after review flagged that the headless
  state machine alone left the "current selection is visually distinct"
  criterion unverified (no renderer consumed `is_selected`). `MenuList`
  lowers through the `NodeKind::Custom` extension slot (`type_name =
  "menu_list"`, mirroring the `TestWidget` extension proof) rather than a
  new `NodeKind` variant, so it doesn't ripple into every backend's
  exhaustive match. `mkui-console`'s `walk_tree` decodes `"menu_list"`
  nodes into one `Line::MenuListItem { label, selected }` row per item, and
  `high_level::Mkui::render` gives the selected row a `> ` marker plus
  inverse-video styling versus a plain, dimmed `  ` row for the rest —
  visible by running `cargo run -p mkui-console --example menu_list`.
  Covered by tests asserting the indicator lands on the selected row (and
  only that row) and moves when `selected_index` changes.
  - Scope decision: rendering is wired for `mkui-console` only. `mkui-web` /
    `mkui-wgpu` would each need their own `"menu_list"` handler in their
    own `Custom`-node registries (`WebRendererRegistry` /
    `WgpuRendererRegistry`) — not filed as a follow-up issue, since #189's
    acceptance criteria don't name a specific backend and console is
    sufficient to verify the visual-distinction criterion end to end.
  - Scope decision: the console demo renders statically (`selected_index`
    fixed at construction) rather than wiring `ArrowUp`/`ArrowDown`/`Enter`
    into `mkui-console`'s interactive run loop. That loop currently tracks
    selection only across `Line::Button` rows (`ConsoleApp::select_prev`/
    `select_next`); merging a second, independent selection cursor for
    `MenuList` rows is live-navigation plumbing, not the rendering gap the
    review flagged, and the headless `MenuList`'s own navigation is already
    fully tested independent of any renderer.
  - Scope decision: no per-item `disabled` state. The issue's acceptance
    criteria cover selection + activation only; `disabled` wasn't asked for
    and can be added alongside `Button`'s existing `disabled` precedent if
    a future issue needs it.
- **`mkui-wgpu::components::{progress_bar, counter_chip}` — determinate
  progress bar and icon+count chip with a hover/focus tooltip (#191, C6 of
  #173).** `progress_bar` draws a track plus a proportionally filled portion
  (the `slider` shape minus the thumb — non-interactive, nothing to grab);
  `fraction` clamps to `[0.0, 1.0]`, with the 0%/100% edge cases covered
  explicitly (0% emits the track only, no degenerate zero-width fill quad;
  100% fills flush with the track's own rect and corner radius). `counter_chip`
  draws an icon (an `IconId` handle placed via the existing `Icon` scene
  primitive — rasterizing it stays a renderer concern), a count label, and,
  while the caller-supplied `hovered` or `focused` flag is `true`, a tooltip
  bubble above the chip — clamped to `scene.viewport` so it flips below the
  chip and clamps horizontally rather than running off-screen for a HUD
  counter pinned to a screen edge. Both resolve through new
  `WgpuTheme::progress_bar` / `WgpuTheme::counter_chip` methods
  (`ProgressBarStyle` / `CounterChipStyle`), following the existing
  variant-free atom shape `SliderStyle`/`ScrollbarStyle` already use.
  - Scope decision: the issue's "Builds on" note asks whether the counter
    chip is better framed as extending `chip_group`. `chip_group` is a
    pick-one-of-many row of toggle options (one `HitRegion` per option, a
    selected index); a counter chip is a single, non-toggling icon+count
    readout — a different shape, not a row of options — so it ships as a
    new atom (mirroring `badge`/`dot`) instead.
  - Scope decision: `hovered` and `focused` are two separate caller-supplied
    booleans, not one OR'd flag — the acceptance criterion is "hover **or**
    focus," and a host routing keyboard/gamepad focus has no pointer
    position of its own to fold into a single bool.
  - Scope decision: the tooltip bubble drawn here is a minimal inline pill,
    not the general-purpose `Tooltip` atom tracked separately by #192 (C7 of
    #173, not yet implemented — confirmed via `miky issue view 192`). Once
    #192 lands, `counter_chip` should delegate to it instead of drawing its
    own bubble (noted on #192 for whoever picks it up).
  - The tooltip bubble is sized from `mkui-text::bitmap`'s own
    `bitmap_scale`/`measure_line_width` formula — the same font-load-free
    math `tessellate_text`'s default `BitmapTextSystem` lays glyphs out
    with — not a guessed character width, so the bubble matches what the
    renderer actually draws. A headless test tessellates a real scene and
    checks the tooltip text's rendered pixel extent against the bubble
    rect to prove it.
  - Review fix: the text width handed to `label()` carried a small
    round-trip float error (computed by adding the tooltip padding onto the
    measured width, then `inset()`-subtracting the same padding back off
    the bubble — float addition isn't exactly invertible). `max_glyphs_for_width`
    does a hard `floor()` right at that width's own boundary, so even a
    sub-ULP shortfall dropped a whole trailing glyph — reproduced at 16- and
    31-character tooltips (2 and 10 were a *second*, now-removed source of
    error from the same inset round trip). Fixed by building the text rect
    directly from the measured width (no inset-reconstruction) plus a fixed
    0.5px safety margin absorbing any remaining float error in
    `measure_line_width`/`max_glyphs_for_width`'s own round trip — far
    smaller than one glyph's ~5-6px advance, so it never makes a narrower
    string falsely fit. A test sweeps tooltip lengths 1..=64 asserting the
    measured width always fits every character, plus an end-to-end test at
    the four reported lengths checking the rendered `Text` primitive still
    carries the full string.
  - Review fix: the viewport clamp only constrained the bubble's *origin*,
    so a bubble wider/taller than the viewport (a long sentence, or flipping
    below a top-aligned chip in a short viewport) still had its far edge
    run off-screen. Fixed by capping `bubble_width`/`bubble_height` to the
    viewport *before* positioning (a tooltip too wide for the screen now
    relies on `mkui-text`'s existing wrap/ellipsis path rather than drawing
    an oversized bubble), then clamping both `bubble_x` and `bubble_y` into
    `[0, viewport - bubble]`. Regression tests cover both reported
    scenarios directly.
  - Scope decision: neither atom gets a visual showcase wiring in this PR.
    `slider`/`chip_group`/`scrollbar`/`swatch` ship the same way — unit-tested
    scene builders with no example call site — and get wired into a demo
    only once a panel actually needs them; `progress_bar`/`counter_chip`
    follow that same precedent. The "renders correctly" acceptance bar is
    covered instead by headless tests that tessellate through
    `tessellate_scene` (the same path every example renders with) and
    assert non-empty, finite, correctly-bounded output; visual wiring into
    an actual host demo is deferred to #173's step-4 "full desktop-host
    acceptance pass."
  - Both atoms are `Quad`/`Text`/`Icon` primitives only — no `slug`-feature
    vector-path fork — matching `slider`/`badge`/`chip_group`'s current
    (not-yet-migrated) shape.
  - Review fix: `tessellate_icon` ignored `Icon::icon` entirely and always
    drew the same tinted inset rect, so two `counter_chip`s requesting
    different icons rendered byte-identical triangles. A first fix pass
    varied the placeholder rect's size/offset by a hash of `IconId` —
    geometrically different triangles, but still the same silhouette
    shape, not a genuinely different icon. No icon atlas or image
    rasterization pipeline exists anywhere in this crate (`IconMask` is
    defined in `types.rs` but nothing constructs or consumes one —
    confirmed by grep), so real icon artwork stays separate, currently
    untracked work. What's fixed now: `tessellate_icon` reuses the one
    icon-adjacent drawing path that *does* already exist — the same 5×7
    bitmap glyph table and rasterization `tessellate_text` draws real text
    with — to render a representative glyph character chosen
    deterministically per `IconId` from a curated set of built-in symbols
    (`#`, `+`, digits, punctuation, …). Two different icons now render
    genuinely different pixel silhouettes (different letterforms have
    different bitmap coverage), not a translated/rescaled copy of one
    shared shape. Tests cover: two ids render different *sets* of pixel
    cells (not just a translated copy, and not just a different cell
    *count* either — both checked); the same id stays deterministic across
    calls; every curated glyph resolves to a real table entry, never the
    hollow-box fallback every unmapped codepoint would otherwise render.
  - Review fix: the truncation regression test
    (`tooltip_text_is_never_truncated_end_to_end_at_flagged_lengths`) used
    to check the stored `Text.content` source string — but `label()`
    always stores the full original string regardless of what the renderer
    later does with it; wrapping/ellipsizing happens inside
    `tessellate_text` at tessellation time and never mutates the
    primitive. Checking `Text.content` would have passed even while the
    truncation bug was live, since the bug truncated what got *drawn*, not
    what got *stored*. Rewritten to tessellate the real scene and compare
    the actual rendered pixel-width of the tooltip glyphs against the full
    string's expected geometric width — verified to actually fail (at
    85.4px rendered vs. 92px expected for the 16-char case) when the
    measurement-margin fix above is reverted, confirming it now catches
    the regression it claims to.
- **Toggle, slider value label, and segmented select (#190, C5 of #173).**
  Three new widgets for the `wgpu` host-embedding component set, each split
  the same way as the existing `text_field`/`TextEditState` pair: logic in
  `mkui_core::headless` (identical across every backend), rendering in
  `mkui-wgpu::components`.
  - `mkui_core::headless::{Toggle, Slider, SegmentedSelect}` — `Toggle`
    already shipped with #190's keyboard contract (`" "`/`Enter`) but had no
    tests, now added. `Slider` is new: min/max/step/value state, `increment`/
    `decrement`/`page_increment`/`page_decrement`/`jump_to_min`/`jump_to_max`,
    and a `dragging` flag a renderer can read to decide whether to show a
    live value label. `SegmentedSelect` is new: a clamped (non-wrapping)
    `select_next`/`select_previous`/`select_first`/`select_last` over a
    fixed option count. All three implement `KeyboardInteractable` — the
    same hook a future gamepad-button mapping (#203) will call into; no
    gamepad code is added here, since no gamepad input exists anywhere in
    the workspace yet.
  - `mkui_wgpu::components::toggle` — pill track + sliding thumb, two-state
    on/off switch, new `WgpuTheme::toggle()`/`ToggleStyle`.
  - `mkui_wgpu::components::slider_with_label` — extends the existing
    `slider` (left unchanged; `UiBuilder::number_row` keeps calling it
    directly) with an optional caller-formatted value label centered above
    the thumb, shown while dragging.
  - `mkui_wgpu::components::segmented_select` — one continuous pill track
    with a single sliding highlight behind the selected segment (the
    shadcn/iOS "Segmented Control" shape), new `WgpuTheme::segmented_select()`
    /`SegmentedStyle`. Kept as a sibling of `chip_group` rather than built on
    top of it: `chip_group`'s per-chip gap and button chrome are tuned for
    `picker_row`'s label-above layout and don't draw into exactly the rect
    they're given.
  - Scope decision: general keyboard-focus navigation across widgets (which
    widget currently owns the keyboard) is explicitly out of scope — it's
    tracked separately as #203 ("gamepad and focus navigation") and nothing
    in the existing `mkui-wgpu` input router builds it yet for any widget,
    including the pre-existing `button`/`chip_group`. These three widgets
    ship the state/render split that a focus-navigation layer will drive;
    they don't invent that layer.
- **`mkui-wgpu::EmbeddedRenderer` — host-owned GPU and frame mode for
  embedding hosts (#175, E2 of #173, ADR 0012).** A second, parallel entry
  point alongside the existing winit-owned `Renderer`/`WgpuApp` shell (which
  is unchanged). `EmbeddedRenderer::new` borrows the host's `wgpu::Device`,
  target `TextureFormat`, and an explicit `EmbeddedColorSpace`, creating no
  instance/adapter/surface/window of its own.
  `EmbeddedRenderer::render_into` records exactly one UI render pass into
  the host's own command encoder and texture view (`LoadOp::Load`, so the
  host's already-drawn 3D scene survives underneath) — it never submits or
  presents; the host does both once per frame around this call, meeting the
  one-frame/one-submission/no-extra-copy acceptance bar.
  - Scope decision: `EmbeddedColorSpace` (`Linear`/`EncodedUnorm`) is
    explicit rather than inferred from `target_format.is_srgb()`, since a
    plain UNORM sRGB format and a linear HDR float format can both report
    `is_srgb() == false` while needing opposite fragment-shader handling —
    an early version that inferred from `is_srgb()` alone silently
    mishandled linear float targets, caught in review before merge.
- **`mkui_core::platform::PlatformHost` — clipboard + native share routed
  through the host, not the OS (#206).** New `mkui-core` module defining
  `PlatformHost` (`copy_to_clipboard`, `share`) and `ShareRequest`
  (`title`/`text`/`url`, all optional). `mkui-core` ships only
  `NoopPlatformHost`, a zero-dependency no-op default usable in headless
  targets and unit tests; every OS-touching implementation (clipboard,
  share sheet) lives in host/application code, consistent with #173's
  sandboxed-embedding constraints (no filesystem, no network calls from
  inside mkui). No new action-registry plumbing was needed — `Button::
  on_press` already accepts an arbitrary closure, so an app wires a host by
  capturing `Rc<dyn PlatformHost>` in it; see ADR 0010. A backend-provided
  implementation (e.g. a `web_sys`-backed host in `mkui-web`) is deferred to
  #220 — #206's acceptance criteria ask only for the trait and the no-op/test
  double.
- **`mkui-text`: weight/italic family-variant selection and `kern`-table
  kerning for registered SFNT faces (#181).** `SfntFace` now reads
  `OS/2.usWeightClass` / the `fsSelection` italic bit (defaulting to
  regular/upright when the table is absent), the typographic family name
  (name id 16, preferred over the compatibility family, id 1, so non-RIBBI
  statics like "Open Sans SemiBold" still group under "Open Sans"), and the
  `kern` table's version-0 format-0 horizontal subtable. `CompositeTextSystem`
  now registers every face a family shares under one grouping key and picks
  among them by `FontQuery::weight`/`italic` — exact match preferred, then
  nearest `usWeightClass` (unspecified weight is treated as 400, not
  "whichever face registered first"), with an italic request falling back to
  the nearest upright face when the family has no italic. `SfntProvider`
  applies the face's kerning between consecutive Slug-mapped glyph pairs at
  layout time (never across a bitmap-fallback boundary), folding the
  adjustment into the pen position and, per the shaping convention, into the
  trailing glyph's own `x_advance_px` too, so a caller that reconstructs
  positions by summing advances agrees with `x_px`. Verified against
  `ttf-parser` as an oracle across every one of Abel's 748 real kerning
  pairs, plus its weight/italic reading.
  - Scope decision: the narrow SFNT decoder still only parses TrueType
    `glyf`/`loca` outlines — CFF-flavored OpenType (`OTTO`) fonts remain a
    typed rejection (`SfntError::UnsupportedOutlineFormat`), unchanged by
    this issue. Deferred to #223.
  - Scope decision: only the legacy OpenType `kern` table is read. A font
    that carries pair kerning exclusively through `GPOS` (common among newer
    releases) gets no kerning from this path. Deferred to #225.
  - Scope decision: an embedding host already registers arbitrary TTF/OTF
    bytes with no filesystem access via the existing
    `CompositeTextSystem::register_sfnt_face(bytes, index)` (#67); this issue
    did not need to add a new entry point for that criterion.
  - Scope decision: crisp rendering at ~19px/~64px and 1x/2x DPI is produced
    by the existing resolution-independent Slug/outline pipeline (#157/#165/
    #171) and its `device_pixel_ratio`-aware snapping (`mkui-vector2d-wgpu`,
    `mkui-wgpu::tessellation`); no renderer change was needed or made here.
- **`mkui-wgpu::input_router` — input routing contract for embedding hosts
  (#176, ADR 0011).** A standalone `InputRouter` a `wgpu` host forwards its
  `winit::WindowEvent`s into, reporting `mkui_core::input::Routed`
  (`Consumed`/`Ignored`) per event so the host knows whether to also feed
  the event to its own gameplay input. Covers the tracker #173 acceptance
  criteria: gesture-length pointer capture (a drag stays consumed even once
  the cursor leaves the armed control's rect), a modal stack giving Escape
  dialog precedence over everything else, and a text-focus slot that
  swallows every other key while a field is composing. `mkui_core::input`
  gains the shared `Routed` vocabulary type. Fixed alongside: `HitTestEntry`
  now carries `CornerRadii` and `pointer::hit_test` uses the new
  `types::rect_contains_rounded` instead of a plain bounding-box test, so a
  click in a rounded button's chamfered corner no longer registers as a
  hit — this also fixes the standalone `WgpuApp` shell's existing hit-test,
  not just the new router. Scope decision: `InputRouter` is not wired into
  `WgpuApp`'s event loop (no regression risk to the tuned resize/redraw
  state machine there), and the modal/text-focus hooks are inert until
  #185 (text field) and #188 (dialog) call them — see ADR 0011.
  - **Review round 1 hardening:** key and gesture routing verdicts are now
    locked in once (at the initial press / arm) and replayed for repeats
    and the matching release/end-of-gesture, instead of being re-derived
    from current router state each time. Fixes: a key's `Consumed`/`Ignored`
    verdict no longer flips if focus changes between its press and release;
    an Escape key-repeat no longer pops more than one modal off the stack;
    cancelling a drag (Escape or `CursorLeft`) no longer hands the rest of
    a still-physically-held gesture to the host; and losing window focus
    now cancels a pending pointer activation instead of leaving it armed
    for a later, unrelated release to fire. See ADR 0011's addendum.
- **`mkui-text` bitmap face: full Latin-1 Supplement letter coverage, defined
  fallback glyph (#184).** `BitmapTextSystem`'s 5×7 table now covers every
  letter in the Unicode Latin-1 Supplement block (U+00C0-U+00FF) — the
  French-accented letters in both cases (à â ä é è ê ë î ï ô ö ù û ü ÿ ç and
  À Â Ä É È Ê Ë Î Ï Ô Ö Ù Û Ü Ÿ), the acute/tilde/ring vowels needed for
  Spanish, Portuguese, and Scandinavian text (á í ó ú ã å õ ì ò ý and their
  capitals), ñ/Ñ, ß, and the Icelandic/Old English letters eth and thorn
  (ð/Ð, þ/Þ) — plus the œ/Œ and æ/Æ ligatures, guillemets, curly double
  quotes, ellipsis, and the previously-missing ASCII `!` and `;`, and folds
  NBSP / narrow-NBSP to a plain space. The only Latin-1 Supplement
  codepoints with no table entry are `×` and `÷`, which are symbols, not
  letters — an exhaustive test iterates the whole block and asserts every
  letter in it renders a real glyph. `Ç` still folds to `C` — a
  cedilla sits below the baseline, and `C`'s bottom row already uses every
  column the 5-bit cell has, unlike the other accented capitals, which free
  row 0 for the diacritic by compressing their letterform into 6 rows. Any
  codepoint still missing a glyph renders a new, explicit `FALLBACK_GLYPH`
  (a hollow box) instead of reusing `'?'` — legible, never blank, never a
  panic. `BitmapTextSystem::rasterize` now normalizes before table lookup
  so this applies uniformly, including to callers (like `cache_key_for`)
  that build a `GlyphCacheKey` straight from a raw codepoint.
- **`mkui-wgpu`: `WgpuApp::update_frame` — self-gating per-frame entry point
  for embedding hosts (#177, E4 of #173).** Unlike `rebuild_scene_from_tree`
  (unconditional — callers already gate it on `is_dirty()` for the winit
  `RedrawRequested` path), `update_frame` owns its own dirty check, so a
  host driving its own render loop can call it unconditionally, once per
  frame, without a `RedrawRequested`-style "should I redraw" signal of its
  own. On a frame where nothing changed it performs zero heap allocations
  (no tree walk, no fresh `Scene`/hit-test/layout vecs) and leaves the
  previous frame's scene in place — verified by a dedicated
  allocation-counting test (`crates/mkui-wgpu/tests/alloc_free_frame.rs`,
  acceptance criterion #4).
  - `AppTree::set_text` / `AppTree::set_button_label` (`mkui-runtime`):
    in-place content updates for already-built nodes, with a
    compare-before-write contract — writing the same value is a no-op
    (no `mark_dirty`, no allocation), so a host can write a HUD value
    every frame the same way it calls `update_frame`. `AppTree` previously
    had no way to update a node once built, only `push_*` to append new
    ones.
  - `WgpuApp::set_theme` now compares before assigning and only marks the
    tree dirty on an actual change — previously it never marked dirty at
    all, so a theme swap silently didn't force a redraw on *either* the
    winit or the new embedded path. Folded into this change because
    `update_frame`'s correctness depends on it.
  - See ADR 0006 §"Update (#177)" for what this does and does not change:
    the dirty bit stays whole-tree (eager rebuild-on-dirty, unchanged from
    Codex round 7) — per-subtree skip, and the CPU/GPU/memory budget
    numbers in #177's acceptance criteria, need the embedded host +
    toy-scene example #175/#173 bring and are tracked as follow-ups.
  - PR review fixes: `update_frame` now reports `false` (not `true`) when
    a custom renderer's `walk_app_tree` call errors — it returns the
    actual "did the scene get replaced" outcome from a new
    `try_rebuild_scene_from_tree` instead of unconditionally returning
    `true` after calling the unconditional `rebuild_scene_from_tree`,
    which would have told a host to re-upload a scene that was never
    replaced. Covered by a regression test using a `WgpuRenderable` that
    always errors. `tests/alloc_free_frame.rs` also gained a file-level
    `#![cfg(not(target_arch = "wasm32"))]` guard — `update_frame` is
    native-only, so the file failed a `wasm32-unknown-unknown` check.
- **`vector-showcase` example — Sprint 8 Wave 2 vector-primitives showcase
  (#143).** A new `examples/vector-showcase` binary renders button/card/dot
  in a 3×2 grid: the right column emits a rounded-rect through
  `Primitive::VectorPath` (#139) — one `moveTo` plus a cubic-Bézier arc per
  corner, with `r == size/2` on a square closing the dot row into a true
  circle. The left column is a showcase-local faceted-polygon approximation
  of the same shape (`rounded_rect_polygon` + `push_faceted_polygon_fill`,
  3 segments per 90° corner, rasterized as many 1px `Quad` rows) — **not**
  the shared `Quad`/`tessellate_quad` path real components use, which at the
  time only rendered a rounded `Quad` as a plain square (#212; see the scope
  note below — fixed below, same issue). Sizes (button 18px radius, card
  36px radius, dot 55px radius) sit well above the theme-token scale so the
  comparison reads at 1x window scale with no zoom.
  - `cargo run -p vector-showcase --release --features slug` — both columns
    live.
  - `cargo run -p vector-showcase --release` (no `slug`) — the vector column
    falls back to the same faceted-polygon approximation as the left,
    mirroring the zero-API-break contract #140-#142 commit to for the real
    atoms.
  - `HEADLESS=1` (either build) exits after a single walk pass, per
    `mkui_wgpu::Mkui::run`'s existing smoke-test gate.
  - Scope note: an earlier revision of this showcase tried fixing the
    shared `tessellate_quad` tessellator directly so the triangulated
    column would facet for real. That broke #142's merged, reviewed GPU
    acceptance test (`dot_vector_gpu.rs`), which hand-builds the
    triangulated dot as `CornerRadii::all(r)` and explicitly asserts it
    renders as a plain square — a ratified scope decision in #142's own
    CHANGELOG entry, not a bug. Reverted; the showcase-local rasterizer
    above demonstrates the polygon-vs-smooth-curve contrast without
    touching code #142 depends on. #212 still tracks the production-wide
    gap.
  - Fixed: the stroked rows (button/card) originally painted the full
    outer polygon in the stroke color, then the inner polygon in the
    fill color *on top of it* — since both `BORDER` and `FILL`/`CARD_FILL`
    are translucent (`< 1.0` alpha), every interior pixel composited two
    colors instead of one, visibly lightening the triangulated column
    relative to the vector column (measured center RGB ~(79,74,69) vs.
    ~(40,32,27)). `push_faceted_ring_and_fill` now rasterizes the stroke
    as a true ring — disjoint `[outer, inner)` segments per row around a
    separate `[inner_x0, inner_x1)` fill segment.
  - Fixed (#143): both comparison columns now use inset borders with
    disjoint border/fill regions. The vector border uses an outer contour
    with an inner hole instead of a centered stroke over the fill. Faceted
    rows preserve the card's fractional 1.5px border boundaries. Regression
    samples on all four straight edges verify matching border/fill colors
    and no overlapping paints, including 1.5px inside the button's edge.
- **`Primitive::VectorPath` scene seam + `RenderCommand::VectorPath` — Sprint 8
  substrate Wave 1 (#139).** `mkui-wgpu` now exposes the scene-level seam
  consumer components (button/card/dot, Wave 2 #140-#142) will emit into,
  parallel to Sprint 7 #66's `Primitive::SlugGlyph` seam:
  - **`Primitive::VectorPath(PlacedVectorPath)`** (`types.rs`, `slug` feature) —
    an arbitrary vector path fill and/or stroke placed on screen. `path` is
    `Arc`-shared so re-pushing the same primitive across frames only bumps a
    refcount at the scene level (the renderer still copies the geometry once
    per frame into the adapter's own, non-shared `PlacedVectorPath`/
    `PlacedStroke`); `stroke` is `mkui_vector2d::Stroke` (width/caps/joins/
    dash, per `sprint-8-plan.md` §2.2), paired with its own `stroke_color`.
    `fill_color`/`stroke` combine independently (fill only, stroke only, or
    both, each with its own color) and `stroke: None, fill_color: None` paints
    nothing (skipped, not an error). `Scene::vector_path` is the push helper,
    mirroring `Scene::slug_glyph`.
  - **`RenderCommand::VectorPath(Range<usize>)` + `RenderLane::VectorPath`**
    (`render_command.rs`) — extends the ordered command stream from #66/#119;
    `classify_primitive` routes `Primitive::VectorPath` here explicitly (not
    through the UI-triangle wildcard fallback).
  - **`scene_vector_paths` collection function** (`render/mod.rs`) — collects
    the `PlacedVectorPath`s carried by a primitive slice, in order; round-trips
    exactly (parallel to #66's `scene_slug_glyphs`).
  - **`Renderer::render`** consumes `VectorPath` commands through the same
    single ordered render pass that draws UI/BitmapText/SlugGlyph commands —
    no "draw all vectors then all glyphs" bypass. Fill and stroke colors are
    linearized at the render boundary (ADR 0006), matching the Slug glyph lane.
  - **`mkui-vector2d-wgpu::SlugAdapter::prepare_path_paints` + `PathPaint`**
    (new, #138's crate) — an order-preserving sibling to `prepare_paths`: the
    existing `prepare_paths` packs all fills then all strokes, which would
    silently reorder an interleaved fill/stroke run when several `VectorPath`
    primitives coalesce into one command (primitive A's stroke painting over
    primitive B's fill even though B is later in scene order). `prepare_paths`
    was kept unchanged for its existing non-interleaved callers;
    `prepare_path_paints` is the #139 render lane's entry point.
  - **Exhaustive `RenderCommand` match** updated at every dispatch site:
    `RenderCommand::lane`/`primitives`/`from_lane`, `tessellate_primitives`
    (no-op arm — vector paths never tessellate to triangles), the production
    `Renderer::render` loop, and the #67 GPU acceptance harness's defensive
    exhaustive match (`sfnt_slug_gpu.rs`) — grep-verifiable, no `_ => {}`
    catch-all on `RenderCommand` anywhere. `classify_primitive` (the one
    `Primitive`-level, not `RenderCommand`-level, site) is also now exhaustive
    over every variant (`Shadow`/`Quad`/`Icon` listed explicitly) instead of a
    trailing `_ => UiTriangles` wildcard, closing the one spot where a future
    primitive variant could have silently fallen through to the triangle lane
    with no compile error (the #119 stubbed-seam bug class).
  - **Cross-lane GPU test** (`render/slug_gpu.rs`) — a real `Scene` carrying
    both a `Primitive::VectorPath` and a `Primitive::SlugGlyph` over the same
    screen region, routed through the real `build_render_commands` +
    `scene_slug_glyphs`/`scene_vector_paths` seam, asserts the later primitive
    wins the overlap in both scene orders (Sprint 7 #67/#120 cross-provider
    pattern applied to the two Slug-pipeline lanes).
  - **Scope decision:** the issue's original sketch of `PlacedVectorPath` had
    no stroke color field, but `sprint-8-plan.md` §2.2 requires `Stroke` to be
    `mkui_vector2d::Stroke`'s cap/join/dash descriptor held *alongside*
    `VectorPath` (not embedding a color) and requires Sprint 8 to ship
    "solid-color fill + solid-color stroke." `stroke_color` is the one field
    this struct adds beyond the issue's sketch to satisfy that — it is read
    only when `stroke` is `Some`. Everything else (width/caps/joins/dash
    units, placement scale) passes straight through to the adapter unchanged;
    no local reinterpretation of stroke units.
- **`dot` emits `Primitive::VectorPath` for its circle — Sprint 8 Wave 2 (#142),
  the killer Sprint 8 demo primitive.** With the `slug` feature on, `dot`'s
  body (and halo, when present) now paint as a true vector circle instead of
  the quad this atom drew through v0.10.0 — triangulated circles are famously
  polygonal; vector circles are mathematically smooth at any radius.
  - **Circle construction**: 4 cubic Bézier arcs around a unit circle
    (`kappa ≈ 0.5523`), placed by translating to the dot's centre and scaling
    by its radius — no `LineTo` segments, so the boundary is a true curve, not
    a polygon. The general `encode_vector_path` encoder (#137) subdivides the
    cubics to quadratics internally; `dot` needs no local flattening. A CPU
    test calls the real encoder directly on the cached unit circle — the
    renderer's own call site, `encode_fill`, drops an encode failure
    silently via `.ok()?`, so a dot would just vanish on the `slug` lane
    with no error if it ever didn't; this is checked directly rather than
    inferred from `dot()` only having built a primitive — and it encodes
    cleanly.
  - **Allocation-free hot path**: the unit-circle geometry is built once into
    a process-wide `Arc`-shared `VectorPath` (`std::sync::LazyLock`); every
    `dot()` call — body and halo alike, across every variant/size — clones
    the `Arc` (a refcount bump) and only varies placement (`origin_px`/
    `scale_px_per_unit`) and fill color.
  - **Zero behavior change off `slug`**: the fallback is the exact v0.10.0
    quad, same primitive order (halo, then body).
  - **Cross-consumer GPU acceptance test** (`render/dot_vector_gpu.rs`,
    `dot_vector_vs_triangulated_*`, `gpu-tests`+`slug`) — drives the real
    vector-path lane (`scene_vector_paths` + `vector_path_paints` +
    `SlugAdapter`) against the real triangulated quad path
    (`tessellate_scene` + the UI pipeline) on #106's Lavapipe harness: a point
    inside the square's bounding box but outside the circle — the corner a
    circle doesn't have — is covered by the triangulated primitive and not by
    the vector one; a whole-target scan finds several partial-coverage
    (anti-aliased) texels around the vector circle's curved edge and exactly
    zero around the triangulated quad's flat, binary edge; and the vector
    shape's integrated coverage area tracks circle area (~`pi/4` of the
    square), not square area.
  - **Scope decision — halo stays two solid fills, not one stroked path**:
    the issue's anti-pattern note prefers a single stroked path over a
    separate halo fill, for primitive economy. The decisive fact:
    `render/mod.rs`'s `vector_path_paints` already lowers one
    `PlacedVectorPath` carrying both a `fill_color` *and* a `stroke` into
    **two** `PathPaint`s (`Fill` then `Stroke`), which pack into two
    separate Slug GPU instances — exactly the same instance count as `dot`'s
    two independent fills. A combined path would only save one entry in
    `Scene::primitives` (a `Vec` push, not a draw), while adding a per-frame
    `stroke_to_fill` expansion (`mkui-vector2d`) that flattens the
    centreline to polylines (`CURVE_FLATTEN_STEPS = 24`) before offsetting —
    the halo ring would itself end up faceted, exactly what this issue's
    circle work is about *not* shipping — and reversing today's halo-then-body
    paint order (a combined path's stroke always draws after its own fill).
    `dot` keeps the halo as its own solid-fill `VectorPath` (the same shared
    unit circle, placed at 1.5× the radius): no GPU-instance cost over a
    stroked alternative, no faceting, no reordering.
  - **Scope decision**: the triangulated (off-`slug`) fallback renders as a
    plain square, not a rounded shape — `tessellate_quad`/`push_rect` never
    consumed `Quad::corner_radii` even before #142 (confirmed by inspection;
    the renderer has no quad-corner-rounding path at all today). Rounding the
    triangulated fallback is a pre-existing, unrelated gap, out of scope here;
    #142's contract is only that the `slug` circle is exact and the
    off-feature path is byte-identical to v0.10.0, which it is.
- **Component Slug-lane rendering path (`mikbry/ui#171`, Part B.2 of `#165`'s
  Sprint 8 tail).** `mkui-wgpu`'s component call site — `slug_text::place_slug_run`
  plus a new `slug_text::expand_slug_text` — now consumes Part B.1's
  `extract_slug_glyph` bridge, and `Renderer` can route real `mkui-core`/
  `mkui-wgpu` widget text (Button/Card/Label/Heading/View-Text — every widget
  that renders text lowers to exactly one `Primitive::Text` seam, so this one
  call site covers the whole set) through the Slug lane instead of the bitmap
  lane.
  - **`mkui-text`**: `TextSystem` gained a default-`None` `sfnt_face(&self,
    FontId) -> Option<&SfntFace>` method (mirroring the existing crate-private
    `FontProvider::as_sfnt_face` pattern) so a `&dyn TextSystem` caller can
    obtain a concrete `SfntFace` for Part B.1's bridge without downcasting;
    `CompositeTextSystem` overrides it (replacing its prior inherent method of
    the same name).
  - **`mkui-wgpu::slug_text::place_slug_run`**: now extracts each glyph
    through `extract_slug_glyph` when the text system exposes an `SfntFace`
    for the run's font — cache-aware via `SlugBlobCache::encode_with_units_per_em`
    (through the bridge), so a warm cache never re-decodes. A glyph whose
    extraction fails with a typed `TextExtractionError` (composite glyph,
    non-quadratic curve, missing outline data) is now returned as a
    `BitmapFallbackGlyph` instead of being silently dropped — the return type
    changed from `Vec<PlacedSlugGlyph>` to `SlugRunResult { glyphs,
    bitmap_fallback }` to carry both.
  - **`mkui-wgpu::slug_text::expand_slug_text`**: the new component call site.
    Rewrites a `Scene`'s primitives, laying out each `Primitive::Text` against
    a caller-selected `FontId` and expanding any `TextRenderClass::Slug` run
    into `Primitive::SlugGlyph`s. Both the composite router's own layout-time
    bitmap fallback (e.g. a character the face doesn't map) and any per-glyph
    extraction failure degrade to a narrowed, repositioned bitmap
    `Primitive::Text` — the widget as a whole always renders, no user-facing
    failure. A `Primitive::Text` that resolves to no Slug run at all (no font
    selected, or every character falls back) is pushed through **unchanged**,
    so the no-font-selected/no-`slug`-feature path stays byte-identical to the
    pre-#171 bitmap-only renderer.
  - Because the Slug-lane provider (`SfntProvider`) only ever lays out a
    single unwrapped, Start-aligned line, `expand_slug_text` bails to the
    untouched bitmap primitive (rather than silently losing behavior) when
    the box allows more than one line, the primitive isn't Start-aligned, or
    the laid-out line overflows the box width (Codex round 1 of `#172`: a
    naive first cut ignored all three, which would have rendered
    centered/end-aligned or multi-line component text incorrectly). The
    bitmap-fallback primitive's synthesized `line_height_px` is the bitmap
    glyph cell's own height (not the original, larger line height), so
    `BitmapTextSystem`'s internal vertical-centering doesn't double-apply on
    top of the already baseline-corrected position (same review round: a
    naive first cut visibly misaligned fallback glyphs whenever the line
    height exceeded the bitmap glyph height). It also bails on content
    containing a hard line break (`\n`), which `SfntProvider` has no line
    breaking to honor at all (Codex round 2: `"M\nA"` would otherwise route
    the `\n` into a one-character bitmap fallback and draw both letters side
    by side on one line instead of respecting the bitmap lane's
    `wrap_text_lines`/`max_lines` hard-break handling).
  - **`Renderer`**: gained `set_slug_font(Option<FontId>)` (`slug` feature
    only) and a persistent `SlugBlobCache`; `render()` runs `expand_slug_text`
    over the scene's primitives before command classification when a font is
    selected. Defaults to `None` — every existing wgpu-with-`slug` render pass
    is unaffected until a caller opts a registered font in (B.3's example
    integration).
  - **Scope decision**: `mkui-core` itself is unchanged and gained no new
    tests — it is backend-neutral by design (#64's one-directional layering,
    ADR 0006's one-backend invariant), so giving it `mkui-vector2d`/`mkui-wgpu`
    dependencies to route text would violate the architecture the rest of
    `#165` depends on. The routing lives in `mkui-wgpu`, the crate that already
    owns the wgpu-backend + `slug`-feature boundary. Example integration
    (`atoms-on-wgpu`, `native-showcase` opting a font in via `set_slug_font`)
    and golden-image regression tests against the extended reference adapter
    are Part B.3 / B.4, per `#171`'s own non-goals.

- **SFNT outline → `SlugGlyph` extraction bridge (`mikbry/ui#169`, Part B.1 of
  `#165`'s Sprint 8 tail).** `mkui-vector2d::sfnt_bridge::extract_slug_glyph`
  is the first fallible, reusable bridge from `mkui-text`'s narrow SFNT
  decoder (`SfntFace`) to the Slug encoder — replacing the hand-assembled,
  `.expect()`-laden call chain `tests/slug_slice.rs` (#67) used per call site.
  It lives in `mkui-vector2d`, not `mkui-text`, because #64's layering is
  one-directional (`mkui-vector2d` depends on `mkui-text`, never the
  reverse) and `SlugGlyph`/`SlugBlobCache` are owned by `mkui-vector2d`.
  - Resolves a glyph's outline via `SfntFace::glyph_outline`, converts it to
    a `VectorPath`, and encodes it through
    `SlugBlobCache::encode_with_units_per_em` using the face's own
    `units_per_em` — the pre-#169 slice used the cache's default (`1.0`)
    instead, leaving the #157 Phase 2 step 5 band-overlap epsilon
    unnormalized to the font's real design-unit scale.
  - Returns `Result<Arc<SlugGlyph>, TextExtractionError>`; `TextExtractionError`
    is a typed, `#[non_exhaustive]` enum with `CompositeGlyph`,
    `NonQuadraticCurve`, and `MissingOutlineData(&'static str)` variants, so a
    caller can degrade to the bitmap lane by reason instead of panicking.
  - Unit + integration tests exercise the licensed Abel-Regular fixture
    (`crates/mkui-vector2d/tests/sfnt_bridge_abel.rs`): calibrated-bounds
    parity for glyph `M`, five ASCII glyphs, cache hit/miss reuse, a real
    out-of-range-glyph-id fallible branch, `units_per_em` plumbing, and
    cross-font key non-collision.
  - **Scope decision**: composite-glyph decomposition and CFF/cubic-Bézier
    support are explicitly out of scope (typed rejection only, per #169);
    component call-site routing (B.2), example integration (B.3), and
    golden-image regression tests (B.4) are follow-up phases of `#165`.

- **Slug rendering completion, Phase 4 — bitmap text restricted to integer
  scales + device-pixel snap (mkui-slug-rewrite mission, `mikbry/ui#157`
  step 8, variant B).** See ADR
  [0008](docs/architecture/0008-bitmap-vs-slug-labels.md) for the full
  variant-A-vs-B rationale (the ratified reference-harness adapter has no
  way to render at an arbitrary font size, making variant A's own BLESS
  criterion unverifiable without amending an immutable oracle).
  - **Integer-only bitmap scale.** `mkui-text`'s `bitmap::bitmap_scale` now
    rounds to the nearest integer instead of returning an arbitrary float
    (e.g. a 16px request previously scaled `1.6`×, now `2`×) — the 5×7
    bitmap face has no intermediate representation, so a fractional scale
    forced nearest-neighbor upscaling to duplicate source rows/columns
    unevenly. A `debug_assert!` documents the always-integer invariant.
  - **Device-pixel position snap.** `mkui-wgpu`'s `tessellate_text` snaps
    every glyph cell's screen position to the device-pixel grid,
    unconditionally, using the frame's fresh `device_pixel_ratio` — computed
    once per `Renderer::render` call and shared with the Slug lane's
    dilation/baseline-snap math. Deliberately unconditional, unlike Phase
    3's Slug baseline snap, which gates on a small-text threshold to protect
    Phase 1/2's large-text adapter-parity fixtures — the bitmap lane has no
    such fixtures to protect. (An earlier revision incorrectly copied
    Phase 3's threshold onto bitmap; Codex round 1 of this PR's review
    caught that it left the demo's own 16px label unsnapped — see Codex
    plan step 8's literal text, "snap every glyph to device pixels" — and it
    was removed.) `tessellate_primitives` gained a `device_pixel_ratio`
    parameter; `tessellate_scene`/`tessellate_scene_with_text` (used by
    `native-window`, `atoms-on-wgpu`, and `mkui-wgpu`'s non-windowed
    `Renderer` helper) keep their existing signatures, passing `1.0`
    internally — unaffected in behavior. Bitmap tessellation already re-runs
    fresh every frame from the declarative `Scene`, unlike Phase 3's first
    cut of the Slug baseline snap, so no Phase-3-style staleness redesign
    was needed.
  - Piecewise-constancy self-check tests mirror Phase 3's exact pattern:
    isolated tests on the snap function (100 sub-pixel offsets -> exactly 2
    cells at 1x DPI, correctly scaled at 1x/1.5x/2x/3x) plus an integration
    test through the real `Scene` -> `tessellate_primitives` path proving a
    "#" glyph's position quantizes in one-physical-pixel steps at 2x DPR at
    every font size tested, including the demo's actual 16px label size.
  - Verified: `cargo fmt --check`, workspace clippy, and feature-slug matrix
    clippy (all `-D warnings`) clean; `cargo test -p mkui-text` 81/81;
    `cargo test -p mkui-wgpu` (default, `slug`, `gpu-tests,slug`) all pass.

- **Slug rendering completion, Phase 2 — bounded dilation + band overlap
  epsilon (mkui-slug-rewrite mission, `mikbry/ui#157` steps 4-5).**
  - **Half-physical-pixel dilation (bounded 2D case).** `crates/mkui-vector2d-wgpu`'s
    quad expansion changed from a flat `1.5`-pixel constant to a half-pixel
    dilation derived from each glyph's own placement scale and the frame's
    logical→physical pixel ratio (`half_pixel_dilation_units`, applied to the
    font-unit bounds before pixel projection): `0.5 / (device_pixel_ratio *
    scale)`, scaled back by the same `scale` at projection time, is exactly
    half a *physical* pixel at every DPI. `SlugAdapter::prepare`/`prepare_paths`
    gained a `device_pixel_ratio` parameter (`1.0` for a caller with no
    logical/physical split); the real windowed renderer (`mkui-wgpu`'s
    `render/mod.rs`) derives it from the physical surface config vs. the
    logical scene viewport, closing the exact logical→physical gap Codex's
    original Sprint 8 review flagged at `app.rs`. mkui's screen transform is
    a uniform, axis-aligned scale + translate (no rotation/skew/perspective),
    so this closed form is exactly what the reference adapter's general
    Jacobian-based `slug_dilate` collapses to for that transform. Full
    per-render MVP/viewport-derived dynamic dilation stays out of scope
    (mkui doesn't ship perspective/transform text yet).
  - **Band overlap epsilon.** `crates/mkui-vector2d`'s CPU band builder
    (`build_bands`) now widens the scan-axis overlap test by an epsilon on
    both sides, closing the floating-point gap that could otherwise drop a
    curve sitting almost exactly on a band boundary. `SlugConfig` gained a
    `units_per_em` field (default `1.0`, additive and `Eq`/`Hash`-preserving —
    every existing `SlugConfig::new` call site is unaffected) and a
    `with_units_per_em` builder; the epsilon is `units_per_em / 1024.0`,
    matching the upstream README's recommended `1/1024` em overlap.
    `SlugBlobCache` gained `encode_with_units_per_em` so the real SFNT-backed
    glyph path (`mkui-wgpu`'s `slug_text::place_slug_run`) can normalize the
    epsilon against each face's *actual* units-per-em instead of the cache's
    default — a 2048-upem face would otherwise get an epsilon 2048x too
    small to have any effect.
  - Verified against the ratified `reference-harness/` adapter under the same
    pinned Docker + Lavapipe image as Phase 1: all 24 comparisons still hold
    (Δ ≤ 1/255, SSIM = 1.000000).
  - **Thin-gap regression test.** dame-rubric.md's Phase 2 "no thin-gap
    regressions" criterion, applied at its literal ≥50% bordering-alpha
    threshold, was jointly unsatisfiable with the same section's Δ ≤ 4/255
    reference-comparison criterion: the ratified `g` fixture (2× DPI) itself
    produces a zero-alpha texel at (157,156) bordered by 206/248 alpha — a
    literal hit under the rubric's own threshold — and mkui reproduces that
    texel byte-for-byte from the reference. No implementation that matches
    the oracle could pass both criteria as literally written (not resolved
    by loosening the detection threshold — tried and rejected by Codex
    review as redefining a frozen criterion). Resolved by operator rubric
    amendment 1 (v1.2.1): the check now excludes any thin-gap texel that is
    byte-identical to the reference golden at the same coordinate — a hit
    only counts as a regression if it also diverges (Δ > 0) from the
    reference there. Test un-ignored.
  - Two new CPU-level tests exercise the real encoder end to end (not a
    pre-encoded fixture): `band_overlap_epsilon_normalizes_to_units_per_em`
    proves a curve straddling a band boundary by `0.0005` em joins the band
    under the default epsilon and is excluded under a tighter `units_per_em`;
    `cache_encode_with_units_per_em_overrides_the_cache_default_per_call`
    proves the same through `SlugBlobCache`'s per-call override — the exact
    path `place_slug_run` depends on.
  - No change to `encode_slug_glyph`'s or `subdivide_cubic`'s signatures, the
    linear-color present-pass contract (#155), or the render-pass
    architecture.
- **Slug rendering completion, Phase 3 — cap-height/baseline snap for small
  UI text + golden-image regression tests (mkui-slug-rewrite mission,
  `mikbry/ui#157` steps 6-7).**
  - **Baseline snap, applied at per-frame pack time.** `crates/mkui-vector2d-wgpu`'s
    `pack` now rounds a glyph's baseline Y to the nearest physical pixel
    (`snap_to_physical_pixel`) when `PlacedSlugGlyph::cap_height_px` is below
    a `SMALL_TEXT_CAP_HEIGHT_PX` (16px) threshold, using the frame's *fresh*
    `device_pixel_ratio` — the same parameter Phase 2's dilation already
    reads there. `PlacedSlugGlyph` gained the `cap_height_px` field (the
    text-layout caller's font-size proxy for cap height, since this codebase
    doesn't parse the SFNT `OS/2.sCapHeight` table; producers with no
    cap-height concept — hand-authored fixtures, arbitrary path/stroke fills
    — pass `f32::INFINITY` to opt out unambiguously). `origin_px` itself is
    never mutated or snapped by the caller: `mkui-wgpu`'s
    `slug_text::place_slug_run` sets `cap_height_px` from `run.font_size_px`
    and leaves the baseline exactly as computed.
    - **Design history (Codex round 1 finding, real and fixed in round 2):**
      an earlier revision applied the snap *inside* `place_slug_run` itself,
      using a caller-supplied `device_pixel_ratio` baked in at
      scene-construction time — before a real window (and its real DPR)
      exists, and with no re-snap on `ScaleFactorChanged`. Codex correctly
      flagged that a fractional-DPI display or a window moved between
      monitors could leave small text snapped to the wrong physical grid,
      and that the golden tests (which bypass `place_slug_run` entirely)
      couldn't have caught a disconnected snap. Moving the snap into `pack`
      — mirroring exactly where Phase 2's dilation already lives — means
      every render call re-derives it from the frame's actual
      `device_pixel_ratio` (`crates/mkui-wgpu`'s `render/mod.rs` computes it
      from `self.config.width / scene.viewport.width` on every frame), so a
      DPI change self-corrects on the very next frame with no separate
      invalidation path and no `app.rs` change needed.
  - **Piecewise-constancy self-check.** `mkui-vector2d-wgpu` gains: two
    CPU-only tests on the isolated `snap_to_physical_pixel` function proving
    100 sub-pixel offsets across one physical-pixel period group into
    exactly 2 cells split at the midpoint, correctly scaled at device-pixel
    ratios 1x/1.5x/2x/3x; three `pack`-level tests proving the gate applies
    correctly (12px snaps, 16px does not — `<`, not `<=`) and that packing
    the *same* unsnapped `PlacedSlugGlyph` at two different DPRs produces two
    independently-correct results with no compounding (proving `pack` never
    mutates its input). `mkui-wgpu`'s `slug_text.rs` keeps two focused wiring
    tests (`cap_height_px` reflects `run.font_size_px`; `origin_px` is never
    snapped there regardless of font size). A new GPU-level test in
    `render/slug_gpu.rs`,
    `small_text_snap_reaches_real_pixels_at_a_fractional_device_pixel_ratio`,
    renders small text through the real `SlugAdapter::prepare`/`draw` path at
    a fractional DPR (1.5x, the case Codex called out): two pen positions in
    the same physical-pixel cell render byte-identical; crossing the cell
    boundary changes the render.
  - **Golden-image regression tests.** `crates/mkui-wgpu/tests/goldens/`
    gains 24 committed PNGs (the 8 ratified glyph fixtures × 1x/1.5x/2x DPI),
    captured from mkui's own renderer via a new `#[ignore]`d
    `capture_phase3_golden_images` regen tool (analogous to the
    reference-harness's `--write-fixtures`). A new always-on test,
    `phase3_golden_images_match_committed_baseline_at_all_dpis`, re-renders
    and diffs against these committed files at the same thresholds as Phase
    1 (Δ ≤ 4/255, differing pixels ≤ 10, SSIM ≥ 0.995) — a real, reviewable
    artifact distinct from Phase 1's dynamic re-render-and-diff, addressing
    Codex's original step-7 complaint that prior tests only asserted "some
    pixels changed" and couldn't catch softness or asymmetric antialiasing.
    (These fixtures render at a fixed, large em size — the small-text snap
    doesn't engage for them, by design: the external reference-harness
    adapter has no cap-height-snap concept and can't regenerate small-text
    goldens, so this reuses the same 8-glyph/3-DPI set Phase 1 already
    validates rather than attempting an oracle-ambiguous comparison.)
  - Verified under the same pinned Docker + Lavapipe image as prior phases:
    `mkui-vector2d`, `mkui-vector2d-wgpu`, `mkui-wgpu` (default, `slug`,
    `gpu-tests,slug`) all pass; `cargo fmt --check` and workspace +
    feature-slug-matrix clippy (`-D warnings`) clean.

- **Slug rendering completion, Phase 1 — dual-ray coverage + `fwidth` AA
  (mkui-slug-rewrite mission, `mikbry/ui#157` steps 1-3).** `crates/mkui-vector2d-wgpu`'s
  Slug coverage pipeline now implements the full published algorithm instead
  of a horizontal-only prototype:
  - **Vertical band + curve-index upload.** `SlugAdapter`'s CPU packer now
    uploads each glyph's `vertical_bands`/`vertical_curve_indices` (already
    produced by #65's encoder) into the shared GPU `bands`/`indices` buffers
    right after the horizontal ones, with new per-glyph `vband_base` /
    `vband_count` / `vindex_base` offsets (`GpuGlyph` grows 64 → 96 bytes).
  - **Dual-ray weighted coverage in `slug.wgsl`.** The fragment shader now
    casts one horizontal ray *and* one vertical ray per sample, each through
    the band selected by a clamped index derived from the glyph's own
    font-unit bounds (matching the Slug reference's `band_transform` lookup,
    not a containment scan — so AA coverage stays correct in the dilation
    margin just outside the exact bounds). Root validity is decided by the
    `0x2e74` sign-bit lookup (`calc_root_code`) rather than a `t in [0, 1)`
    range test, and the two axis coverages are combined via the published
    weighted formula (`calc_coverage`) — replacing the old single-ray,
    direct-root-clamp implementation.
  - **`fwidth`-derived AA width.** The shader's anti-aliasing width is now
    `1 / fwidth(font_pos)` (screen-derivative pixels-per-em), replacing the
    logical-pixel `scale_px_per_unit` that produced asymmetric horizontal vs.
    vertical edge weights. `scale_px_per_unit` remains the vertex-stage
    placement scale (unchanged use).
  - **Debug coverage entry point.** `fs_slug_debug_coverage` exposes the
    pre-clamp combined coverage plus per-axis accumulations for an unclamped
    intermediate capture; not used by the production pipeline.
  - Verified against the ratified `docs/chevalier/mkui-slug-rewrite/reference-harness/`
    adapter: all 24 glyph×DPI comparisons (8 glyphs × 1×/1.5×/2× DPI) render
    within max per-channel Δ ≤ 1/255 and 0 differing pixels under Lavapipe
    (rubric thresholds: Δ ≤ 4/255, ≤ 10 differing pixels).
  - No change to `mkui-vector2d`'s public API, the linear-color present-pass
    contract (#155), or the render-pass architecture; `QUAD_DILATION_PX`
    unchanged (Phase 2 scope).
- **`mkui-vector2d` extended beyond glyph outlines — Sprint 8 substrate Wave 1
  (#137).** The backend-neutral path crate now encodes *arbitrary* 2D vector
  geometry, not only resolved glyph outlines:
  - **`Stroke` descriptor** (`stroke` module) — a value-type stroke descriptor
    (`width_px`, `LineCap` {Butt, Round, Square}, `LineJoin` {Miter, Round,
    Bevel}, optional `DashPattern`) carried alongside a `VectorPath`. Descriptor
    only; stroke *expansion* lands in #138 (`stroke_expand::stroke_to_fill`).
  - **General Bézier encoder** (`encode::encode_vector_path`) — emits the same
    Slug-compatible curve/band records as the glyph lane for any `VectorPath`.
    Cubics are lowered to quadratics by the new `bezier` module using a
    hard-coded 1° angular-error tolerance
    (`CUBIC_SUBDIVISION_TOLERANCE_DEG`); NaN/Inf coordinates are rejected at the
    input boundary; band bounds are derived from the flattened geometry; fill is
    hard-coded non-zero winding.
  - **Content-derived cache key** (`encode::VectorPathKey` +
    `VectorPathBlobCache`) — a canonical, deterministic byte serialization of a
    path's commands (`-0.0` folded to `+0.0`) that is byte-identical across
    threads, enabling per-frame caching and reuse without font identity.
  - No public API break to the existing `SlugGlyph`/`encode_slug_glyph` path;
    zero new dependencies; MSRV unchanged.
- **`mkui-vector2d-wgpu` renders `VectorPath` + `Stroke` — Sprint 8 substrate
  Wave 1 (#138).** The native WGPU adapter now draws arbitrary vector geometry
  through the *unchanged* Slug coverage pipeline — the WGSL shader is untouched
  because it is already a general quadratic-curve rasterizer; only CPU
  prepare-time work is added:
  - **`PlacedVectorPath` fill lane** — an arbitrary `VectorPath` placed on
    screen (origin + uniform scale + colour) is encoded at
    `SlugAdapter::prepare_paths` time via `encode_vector_path` (cubics
    subdivided) and packed into the identical curve/band/glyph buffers as a
    glyph blob.
  - **`PlacedStroke` stroke lane** — a stroked centreline is expanded to a
    fillable non-zero outline by the new `mkui-vector2d`
    `stroke_expand::stroke_to_fill` (Butt/Round/Square caps, Miter/Round/Bevel
    joins with an SVG-default miter limit, and CPU-side dash-pattern splitting),
    then encoded like any other fill. Overlapping convex pieces union
    seam-free under the pipeline's analytic winding coverage.
  - The existing `PlacedSlugGlyph` glyph lane, `pack`, and `SlugAdapter::prepare`
    are byte-identical; both new lanes share `prepare_packed` so every lane hits
    the same buffer/bind-group/draw path. Zero dependency on `mkui-wgpu`; no new
    dependencies beyond `mkui-vector2d` + `wgpu` + `bytemuck`.
- **`mkui-text`'s Slug (SFNT) lane now wraps, aligns, caps lines, and
  ellipsizes — T2 of #173 (#182).** `#171`/`#172` shipped the Slug-lane
  component call site but `SfntProvider::layout_local` only ever laid out one
  unwrapped, `Start`-aligned line — `expand_slug_text` detected the cases it
  couldn't honor (`Center`/`End` alignment, a multi-line-capable box, a `'\n'`,
  an overflowing line) and bailed the whole primitive to the bitmap lane
  instead. `layout_local` now:
  - **Word-wraps** at `max_width_px` using each character's real advance
    width (not a fixed per-glyph advance), breaking at the last whitespace in
    range and hard-breaking mid-word only when a single word exceeds the
    width — the same contract `bitmap::wrap_paragraph` already gives the
    bitmap lane, now width- rather than glyph-count-bounded.
  - Fixes a pre-existing off-by-one in both wrap algorithms: when the
    character that first overflows the line is itself whitespace, the
    previous code never recorded *that* whitespace as a break candidate
    (its width was never added, so it never reached the "record as
    break point" step) and instead broke at an earlier, shorter whitespace
    — wrapping a word that actually fit onto the next line (e.g. a box sized
    to exactly fit `"hello world"` would wrap `"hello world foo"` as
    `"hello"` / `"world foo"` instead of `"hello world"` / `"foo"`). Both
    `composite::wrap_paragraph_by_width` (new, this PR) and the pre-existing
    `bitmap::wrap_paragraph` now check whether the overflowing character
    itself is whitespace before falling back to the backward scan.
  - **Honors `TextAlign::Center`/`TextAlign::End`** by offsetting each line's
    pen start against its measured content width, only when `max_width_px` is
    bounded (unbounded text stays `Start`, matching the bitmap lane).
  - **Caps at `LayoutSpec::max_lines`** and ellipsizes the final line — a
    single `'…'` glyph when the face maps it, else three `'.'` glyphs (mirrors
    `bitmap::wrap_text_lines`'s `"..."` fallback) — shrinking the kept content
    first when `max_width_px` is bounded.
  - Preserves the existing per-character Slug/bitmap-fallback segmentation
    (an unmapped glyph still splits into an adjacent bitmap run) within each
    wrapped line, and keeps every glyph's `cluster` a global index into the
    source string so `expand_slug_text`'s fallback-character lookup is
    unaffected.
  - Fixes a latent `mkui-text::engine::build_layout` bug this change would
    otherwise have exposed: it assumed exactly one `LayoutRun` per line, which
    undercounted/mismeasured any line that splits into a Slug + bitmap-
    fallback run pair. `build_layout` now groups runs sharing the same
    `line_y_baseline_px` into one line and measures each line's width from its
    absolute left/right extent across all its runs, not a single run's local
    width. No prior shipping caller was affected (no component wires
    `TextEngine` yet), but this is the crate's public measurement API
    (acceptance: "a measurement function returns the laid-out size of a text
    block without drawing it").
  - **Fixed a hang in that same grouping loop**, caught by review: a
    non-finite `font_size_px` propagates into `SfntProvider::layout_local`'s
    `sfnt_scale` and from there into every run's `line_y_baseline_px`. The
    grouping loop scanned ahead from `j = i` for `runs[j].line_y_baseline_px
    == baseline`, but `NaN == NaN` is `false`, so with a `NaN` baseline the
    scan matched zero runs — including run `i` itself — leaving the outer
    index unchanged and looping forever. Run `i` is now folded into its own
    group unconditionally and the lookahead starts at `j = i + 1`, so the
    outer index strictly advances every iteration regardless of what
    `line_y_baseline_px` holds.
  - **Fixed ellipsis-glyph identity loss through bitmap fallback**, also
    caught by review: `SfntProvider::ellipsize_range` tagged every
    synthesized ellipsis glyph with a borrowed `cluster` — the last kept
    content character's index — on the theory that a glyph falling back to
    the bitmap lane should "resolve to a real character instead of
    panicking". When the dot/ellipsis glyph itself isn't mapped by the face
    (so it routes into a Bitmap-class run), `expand_slug_text`'s
    `expand_text_primitive` rebuilt the text to draw by slicing the source
    string at that borrowed cluster — silently drawing whichever real
    character happened to sit there instead of a dot. Ellipsis glyphs now
    carry `chars.len()` (an out-of-range sentinel, since they correspond to
    no source-text position at all); every existing consumer already guards
    with `.get()`/`.min(chars.len())`, so nothing needed to start panicking.
    `expand_text_primitive`'s bitmap-fallback reconstruction (and
    `place_slug_run`'s per-glyph extraction-failure fallback) now read each
    glyph's own `glyph_id` instead of `chars[cluster]` — exact for a genuine
    per-character fallback (CJK/emoji, where it matches the source text 1:1)
    and, crucially, also correct for a synthesized glyph with no source-text
    position to borrow.
  - Scope decision: shipped the `mkui-text` layout engine work (wrap, align,
    line-height, max-width, ellipsis, measurement) for the Slug lane.
    Deferred: relaxing `mkui-wgpu::slug_text::expand_slug_text`'s three
    remaining bailout guards (multi-line, non-`Start` align, `'\n'`) so
    already-correct Slug output is actually routed through the Slug lane for
    those cases too — that changes renderer routing and needs GPU (Lavapipe)
    verification this environment cannot run. Tracked as #233.
  - **Routing-visible side effect:** `expand_text_primitive`'s fourth guard
    (width overflow) now sees different input, because `layout_local` can
    ellipsize an overflowing single line to fit instead of overflowing. A
    single-line, `Start`-aligned primitive that previously overflowed its box
    and bailed to bitmap unconditionally now renders through Slug (with a
    `'…'`/`"..."` tail) whenever the ellipsized line fits — only a box
    narrower than the ellipsis glyph(s) themselves still bails. No shipping
    example wires `Renderer::set_slug_font` yet (grepped: only the method
    itself and its own doc comment reference it), so this has no visible
    effect until #233 or a future example opts a font in — but it is a real
    behavior change for the next caller that does.
  - Scope decision: paragraph spacing (mentioned in #182's Goal prose, not
    its Acceptance checklist) is out of scope — `LayoutSpec` has no paragraph-
    spacing field and adding one was not required to satisfy any Acceptance
    item.

### Fixed
- **`mkui-core`'s `JsValue` error variant failed to compile on `wasm32`; no
  wasm32 CI lane (#121).** `MkuiError::JsValue`, gated on
  `#[cfg(target_arch = "wasm32")]`, used `#[from]`, which makes `thiserror`
  treat the inner value as an error *source* and requires
  `wasm_bindgen::JsValue: std::error::Error` — a bound `JsValue` does not
  satisfy, so every `wasm32` build of `mkui-core` failed outright
  (`E0599`/`AsDynError`). CI had never caught this: no job built any crate
  for `wasm32-unknown-unknown` (the web showcase was only ever built on the
  native host — see `mkui-examples`, #102). Fix: the variant drops `#[from]`
  in favor of a manual `impl From<wasm_bindgen::JsValue> for MkuiError`, which
  gives the same `.into()` / `?` ergonomics without the `Error`-source bound.
  No change to native targets' `MkuiError` API. A new `wasm32` CI job builds
  `mkui-core`, `mkui-web`, the `mkui` bridge's `web` backend, and
  `web-showcase` for `wasm32-unknown-unknown`, so the web/WASM path can't rot
  undetected again.
- **`mkui-wgpu`'s native tessellator honors `Quad::corner_radii` (#212).**
  `tessellate_quad` now facets a rounded `Quad`'s fill and stroke into a
  many-sided polygon (`CORNER_ARC_SEGMENTS` = 8 segments per 90° corner)
  instead of silently drawing a plain rectangle — the gap the #143
  showcase surfaced and the earlier `fa7452d` attempt (reverted as `79f7a8c`,
  see that showcase entry above) fixed for fill only, then backed out. This
  fix covers both fill and stroke in one change: the stroke now bends around
  the same rounded corners instead of the four straight 1px-strip rectangles
  it used before, via a ring tessellated between the outer and an
  inset-and-re-radiused inner boundary. A zero-radius `Quad` still takes the
  original plain-rect / 4-strip fast path, byte-identical to before.
  - Scope decision: shipped both fill and stroke (the issue's "suggested
    scope," not just the fill half a parallel PR had narrowed this issue
    to) because this worktree's `tessellate_quad` had neither — the fill fix
    referenced in the issue's narrowing comment was not present on this
    branch's base.
  - Scope decision: also updated the `button_vector_gpu.rs` (#140) and
    `card_vector_gpu.rs` (#141) cross-consumer GPU acceptance tests, not just
    `dot_vector_gpu.rs` (#142) as the issue named explicitly — all three hand-
    built a triangulated reference assuming square corners as their test
    oracle, and all three break the same way once corners actually round.
  - `dot_vector_gpu.rs`'s dot uses a full-radius `Quad` (radius == half the
    side), so its triangulated fallback is now itself a circle
    approximation (52 of the square's 64 pixel centers fall within the
    radius), not a square: its corner-vs-circle probe now expects *both*
    lanes to exclude the probe point, and its coverage-area ratio band
    moved from ~pi/4 (square vs. circle) to ~0.97 (circle vs. circle, ~50.3
    analytic px² over 52 sampled px), since the only genuine remaining
    difference is the triangulated lane's flat/hard edges vs. the vector
    lane's per-fragment AA.
  - Scope decision: `button_vector_gpu.rs`'s corner probe no longer
    distinguishes the two lanes (both now exclude it) — `dot_vector_gpu.rs`'s
    anti-aliasing scan is the remaining cross-consumer AA-vs-hard-edge
    discriminator.
  - Known gap, deferred: `panel`'s `Shadow` (and `card`/`titled_panel`'s,
    both built on `panel`) carries its own `corner_radii`, but
    `tessellate_shadow` still ignores it and always expands to a plain
    rect. A rounded panel's shadow now visibly pokes square corners past
    its newly-rounded fill — previously hidden because both were square.
    Tracked as a follow-up issue (#219).

### Changed
- **Bump workspace `wgpu` requirement `"29.0.1"` → `"30.0.1"`, so a host on
  `wgpu` 30 unifies its dependency graph with `mkui-wgpu` instead of
  duplicating `wgpu` (#174).** A workspace depending on both `mkui-wgpu` and
  a host requiring `wgpu` 30.0.1 previously resolved two separate `wgpu`
  releases (Cargo's default caret requirement on `"29.0.1"`, `>=29.0.1,
  <30.0.0`, never overlaps `30.0.1`'s `>=30.0.1, <31.0.0`) — two incompatible
  copies of `wgpu::Device`, `Surface`, and every other `wgpu` type, which
  would block any future API letting a host and `mkui-wgpu` share one. The
  workspace `wgpu` entry in the root `Cargo.toml` now reads `"30.0.1"`;
  `cargo tree -i wgpu` resolves one entry workspace-wide, and a scratch host
  crate requiring `wgpu = "=30.0.1"` alongside a path dependency on
  `mkui-wgpu` confirms the same single-version resolution. `mkui-wgpu` does
  not yet expose an API for a host to inject its own `wgpu::Device` or
  `Surface` — this bump only removes the version mismatch that would make
  such an API impossible to add later (tracked under parent #173).
  - Six call sites in `crates/mkui-wgpu/src/render/mod.rs` and
    `render/offscreen.rs` needed updates for `wgpu` 30's API changes:
    `RequestAdapterOptions` and `SurfaceConfiguration` both gained a new
    required field (`apply_limit_buckets`, `color_space`) at their two
    construction sites; `SurfaceTexture` lost its own `present()` method in
    favor of `Queue::present(surface_texture)`; `RenderPipelineDescriptor::vertex.buffers`
    now takes `&[Option<VertexBufferLayout>]` instead of
    `&[VertexBufferLayout]`; and `BufferSlice::get_mapped_range()` now
    returns `Result<BufferView, MapRangeError>` instead of `BufferView`.
  - `cargo update -p wgpu` resolved every transitive `wgpu`/`naga` dependency
    to its matching 30.0.1-series release with no other duplicate versions
    introduced; `cargo metadata`'s resolved `rust_version` fields stay at or
    below the workspace's `1.87` floor, so there is no MSRV regression.
  - See `docs/architecture/0009-wgpu-version-skew-policy.md` for the policy
    this bump establishes: `mkui-wgpu` tracks the host ecosystem's `wgpu`
    major as a point dependency, not a range, so this kind of bump is the
    expected, reviewed way a future `wgpu` skew gets resolved.
- **4× MSAA re-enabled on the linear intermediate framebuffer (#156, closes
  #95, supersedes #147).** Builds on #155's linear-intermediate + present-pass
  architecture (prerequisite) and #157's completed Slug algorithm — #156 was
  closed in July pending #157 because an early smoke test on the then-current
  half-finished Slug implementation showed MSAA made no visible difference;
  with #157's dual-ray coverage + `fwidth()` AA now landed, MSAA is back to
  mattering for UI-triangle and rounded-component edges (Slug's own
  antialiasing is analytic, so its marginal gain from MSAA is smaller). The
  UI/bitmap/Slug pipelines now render into a **multisample** `Rgba8Unorm`
  intermediate texture (`sample_count = 4` by default), which resolves — a
  plain linear→linear average, since the target is not sRGB — into the
  existing single-sample linear intermediate before the present pass encodes
  linear→sRGB at the surface boundary exactly as before. `pick_sample_count`
  probes the adapter's `Rgba8Unorm` sample-count support and degrades to `1`
  where 4× isn't available (logged at `Renderer::new`). `SlugAdapter::new`
  gains a `sample_count` parameter so the Slug pipeline's `MultisampleState`
  matches the pass it draws into. New Lavapipe regression test
  (`crates/mkui-wgpu/tests/msaa_no_regression.rs`, `gpu-tests` feature) proves
  the resolve is byte-identical to the single-sample reference and that the
  #149/#155 authored-sRGB-0.5→byte-~55 invariant survives MSAA end-to-end
  through the real `present.wgsl`. Because the intermediate is linear, this
  re-enable cannot reintroduce the Sprint 6 v0.9.1 MSAA-resolve-into-sRGB
  double-encode that motivated pinning MSAA off in the first place — see ADR
  0006 §"MSAA re-enabled on the linear intermediate". Supersedes #147, whose
  pre-#155 design resolved MSAA directly into the sRGB swapchain.
  - **Fixes a latent #187 backdrop-blur bug this re-enable would otherwise
    have shipped.** `BackdropBlur` composited its blur+tint pass directly
    into the resolved single-sample intermediate; with MSAA active, the next
    UI pass segment's `LoadOp::Load` on the live multisample attachment loads
    pre-composite samples, and that segment's own resolve then overwrites the
    intermediate with the stale average — erasing the backdrop every frame,
    including via the always-open trailing segment after the last
    `Backdrop` even with nothing drawn after it. `BackdropBlur::new` now
    takes `sample_count` and `BackdropBlur::composite` takes a
    `BackdropCompositeTarget` so its pass 2 draws into the live multisample
    attachment (resolving back into the intermediate) like every other UI
    segment. New GPU test:
    `backdrop::tests::gpu::composite_into_the_live_msaa_attachment_survives_a_later_segments_resolve`.
    No example currently exercises the `Backdrop` lane through the real
    windowed `Renderer`, so this had no other test coverage. See ADR 0006
    §"Backdrop blur (#187) interaction, discovered landing #156".
  - **Scope decision: visual "crisp edges at 48px" acceptance not captured.**
    `text --features slug`, `atoms-on-wgpu --features slug`, and
    `native-showcase` all ran on this Mac with no panic, and each logged
    `MSAA sample_count=4` from the real adapter probe (none of the three use
    the `Backdrop` lane). Screenshot capture of the actual windows was not
    possible in the agent's sandboxed session (macOS Screen Recording
    permission); the before/after visual crispness comparison the issue
    asked for is deferred to a human operator with real screenshot access.
- **Bridge `Mkui` rustdoc — audit round-7 Phase 1 (#144).** Added `///`
  rustdoc with `# Examples` sections to the bridge `Mkui::new`, `Mkui::child`,
  and `Mkui::run` methods in `crates/mkui/src/lib.rs`, so adopters landing on
  crates.io see the `new` → `child` → `run` builder flow instead of bare
  signatures. Examples use the real public API (`Text`, `Button`, `View` from
  `mkui_core`), compile under `cargo test --doc -p mkui`, and cross-reference
  the relevant `mkui-core` component types. Documentation-only; no public API
  change.
- **Bare `#[allow(dead_code)]` rationale — audit round-7 Phase 1 task #4
  (#145).** The 8 sites audit round-7 flagged across `mkui-text` (6) and
  `mkui-wgpu` (2) are resolved:
  - `crates/mkui-text/src/composite.rs` (`fallback::validate`, `RoutedRun`,
    `add_provider`, `register_face`, `validated_fallback`): the `#[allow]`
    had gone stale — `pub fn register_sfnt_face` (#67) now reaches all five
    transitively, so the lint no longer fires without the attribute. Removed.
  - `crates/mkui-text/src/composite.rs::reload_face`: genuinely has no
    shipping caller yet (only the generation-bump tests exercise it, and it's
    the sole writer of the `font_generation()` accessor's counter). Given a
    `// allow: <reason>` comment per the Sprint 7 #104 pattern.
  - `crates/mkui-wgpu/src/theme.rs::ZERO_SIZE`: genuinely unused (its "keeps
    doc examples compiling" rationale didn't hold — doctests can't see a
    `pub(crate)` item). Deleted, along with the now-unused `Size` import.
  - `crates/mkui-wgpu/src/walker.rs::map_text_variant`: already carried the
    `// allow:` rationale from an earlier pass; no change needed.
  No public API change; zero net clippy warnings.
- **Gamma-correct alpha blending in linear color space (#135).** The wgpu
  backend now renders every lane (UI triangles, bitmap text, Slug curves) into
  a **linear-space intermediate framebuffer** (`Rgba8Unorm`) and encodes
  linear→sRGB once, in a final full-screen present pass, at the surface
  boundary. Alpha blending therefore composites in physically-correct linear
  light. Previously the UI lane pre-linearized its vertex colors but the Slug
  outline-text lane did not linearize its glyph color at all, so anti-aliased
  edges composited in sRGB-encoded space and darkened — visible as the
  "bitmap-enhanced" look on `examples/text --features slug`. `Color` is now
  documented as an sRGB-perceptual value converted to linear exactly once at the
  render boundary (`Color::to_linear_rgba`); `Color::from_srgb` /
  `from_srgb_a` are added as intent-signalling constructors. A Lavapipe GPU
  acceptance test reads back raw bytes proving an authored sRGB `0.5` gray
  linearizes to byte ~55 (not the byte ~128 of the old pipeline). The Sprint 6
  v0.9.1 MSAA-resolve-into-sRGB double-encode is closed by construction — the
  intermediate is linear, so no sRGB texture sits in the compositing path. No
  new dependencies, no MSRV change. See ADR 0006 §"Color space + blending".
  **Reintroduced after revert `f8da740`:** the original PR #149 shipped with
  29 green CI checks and immediately panicked on macOS Metal at first UI draw
  (`bind group index 0, the buffer bound at binding index 2 is bound with
  size 16 where the shader expects 32`) — `present.wgsl`'s `PresentFlags`
  uniform padded `encode_srgb: u32` with a `vec3<u32>` field, which WGSL's
  host-shareable layout rules align to 16 bytes and round the whole struct up
  to 32 bytes, while the CPU side (`create_present_flags_buffer`) only ever
  uploaded a flat 16-byte `[u32; 4]`. Fixed by replacing the `vec3<u32>` pad
  with three scalar `u32` fields, keeping the struct a true 16 bytes on both
  sides (`crates/mkui-wgpu/src/render/present.wgsl`). A new
  `present_flags_uniform_size_matches_wgsl_layout` test
  (`crates/mkui-wgpu/src/render/mod.rs`) computes `PresentFlags`'s size via
  naga's own layout algorithm and asserts it matches the CPU buffer, without
  needing a GPU. CI's Vulkan Validation Layers enforcement (#153/#154) is the
  safety net going forward: the `gpu-offscreen` job now fails outright if a
  bind-group/buffer-size mismatch like this one reaches Lavapipe undetected.
- **`mkui-text`: `FontIdAllocator` rustdoc link in `system.rs` kept in its
  short `[\`FontIdAllocator\`]` form (#116).** PR #109's `isolated()`
  visibility-tighten fix-commit also rewrote this link from the explicit
  `[\`FontIdAllocator\`](crate::FontIdAllocator)` path to the short form;
  Codex round-N+2 flagged the rewrite as unrelated scope creep and filed it
  as a followup. Verified here: the explicit-path form trips
  `rustdoc::redundant_explicit_links` (warn-by-default since Rust 1.73,
  `cargo doc -D warnings`) because `FontIdAllocator` already resolves via the
  crate-root re-export in scope — the short form the #109 agent landed is the
  lint-clean one. Documentation-only; no behavioral impact, no code change.

### Tooling
- **Label-gate the macOS `fmt`/`clippy`/`test` legs #608 added for #23
  (#609).** #608 extended `fmt`, `clippy`, and the 18-leg `test` matrix to
  `macos-latest` as well as `ubuntu-latest`, as #23's acceptance criteria
  required — but those three jobs are not path-gated by the `changes` job
  (only `build-release`, `msrv`, and the other expensive jobs are), so every
  PR, including docs-only ones, started also running ~20 new macOS jobs on
  top of the existing ~20 Linux ones. macOS runner-minutes bill at a higher
  multiplier than Linux, and the new macOS `target/` caches compete with the
  existing Linux caches for the repo's 10 GB cache limit. The repo's
  `ci:full-matrix` label ("Run full OS matrix (macOS + Windows)") already
  existed — `.agent-instructions.md` already has every agent-opened PR carry
  it — but nothing in `ci.yml` read it; it was inert.
  - `.github/workflows/ci.yml`'s `changes` job gains a second output,
    `full-matrix`, computed the same fail-closed way as its existing `code`
    path filter: `push` (main) always reports `true` (the post-merge
    push-to-main full run is the backstop and must never be gate-skipped);
    for `pull_request`, it mirrors whether `ci:full-matrix` is applied.
  - `fmt`, `clippy`, and `test` each compute their `strategy.matrix.os` list
    from that output — `["ubuntu-latest"]` when the gate is off, `
    ["ubuntu-latest","macos-latest"]` when it's on — the dynamic-matrix
    pattern, not a per-instance `if:`. GitHub Actions does not expose the
    `matrix` context to a job-level `if:` at all (confirmed via
    `actionlint`, which rejects it outright), so the gate has to live in
    which values the matrix is given, not in a condition evaluated after
    the fact. When the gate is off, the `macos-latest` job instance is
    never created — it does not run and get skipped, it does not exist.
  - `on.pull_request.types` gains `labeled`/`unlabeled` alongside the
    implicit default (`opened`/`synchronize`/`reopened`): applying the
    label on an already-open PR, per the `.agent-instructions.md`
    convention of opening the PR first and then running
    `gh pr edit --add-label ci:full-matrix`, now itself triggers a run that
    picks the label up immediately instead of waiting for the next push.
  - Linux legs are unaffected either way: the `ubuntu-latest` matrix entry
    is present in both branches of the computed list.
  - **Before/after (per PR):** a docs-only PR without `ci:full-matrix`
    applied: 45 → 25 jobs (the 20 macOS `fmt`/`clippy`/`test` legs no longer
    run). A code PR without the label: 55 → 35 jobs, same 20-job saving. Any
    PR that carries `ci:full-matrix` — every agent-opened PR, per
    `.agent-instructions.md` — is unchanged at 45 or 55 jobs: full
    cross-platform coverage is preserved exactly as #608 landed it. No
    change to required-status-check names (`fmt (macos-latest)` etc. are
    unchanged strings — see #608's mapping table — they simply don't appear
    on an unlabeled PR's check list rather than appearing and being skipped).
- **`cargo doc -D warnings` CI gate closes the rustdoc-link drift gap (#127).**
  The existing `test-doc` job runs `cargo test --workspace --doc --locked` but
  never builds docs with `-D warnings`, so broken intra-doc links (links to
  deleted/private/un-imported items) passed CI undetected — caught twice in
  Sprint 7 (PR #110, PR #112) only by manual Codex grep. `.github/workflows/ci.yml`
  adds a dedicated `cargo-doc` job (`RUSTDOCFLAGS: "-D warnings"`,
  `cargo doc --workspace --no-deps --locked`, the same backend-pinned-example
  `--exclude` set as `test-doc`/`clippy`/`test` per #102), mirroring the
  one-job-per-hygiene-gate pattern (`fmt` / `clippy` / `msrv` /
  `cargo-deny`+`cargo-audit`). Fixed every broken intra-doc link the new gate
  surfaced on current `main`:
  - Private items referenced from public docs, rewritten as plain code spans
    instead of link syntax: `mkui-text` (`RegistryError` in `composite.rs`,
    `SfntProvider` in `sfnt.rs`), `mkui-vector2d::bezier` (`general_sin_bound`, `DVec2`,
    `MAX_SUBDIVISION_DEPTH`, `tangent_intersection_control`,
    `stationary_sin_bound`, `subdivide_pieces`), `mkui-vector2d-wgpu::lib`
    (`pack`, `half_pixel_dilation_units`), and `mkui-wgpu::app`
    (`WgpuApp::in_active_resize_window`).
  - Unresolved links: `mkui-text::sfnt` (`FontId`/`TextRenderClass` needed a
    `crate::` path), `mkui-core::theme` (unsupported
    `<ColorTheme as FromStr>::from_str` fully-qualified syntax, rewritten as
    `ColorTheme::from_str`), `mkui-console::lib` (stale
    `flatten_component`/`collect_buttons_in` names, now `walk_tree`), and the
    cross-backend `mkui_web`/`mkui_wgpu` type links with no such dependency in
    `mkui-console` (`app.rs`, `renderer.rs`) and `mkui-wgpu`
    (`bridge.rs`, `walker.rs`) de-linked to plain code spans.
  - `mkui-web::lib`: `render::WebRenderable` → `render::CustomWebRenderable`
    (renamed since); the Sprint-4-removed `ThemeSelector` link dropped.
  - Redundant explicit link targets in `mkui-core::components` and
    `mkui-wgpu::builder`.
  No new MSRV, no new dependencies.
- **Vulkan Validation Layers on the Lavapipe `gpu-offscreen` job (#153).**
  PR #149 (gamma-correct alpha blending) shipped with 29 green CI checks and
  immediately panicked on macOS Metal at first UI draw; it was reverted at
  `f8da740`. Root cause: the `gpu-offscreen` job's Lavapipe adapter had no
  Vulkan validation layer manifest installed, so a `wgpu` bind-group/layout
  mismatch that Metal rejected at runtime was negotiated without complaint in
  CI. `.github/workflows/ci.yml` now installs `vulkan-validation-layers`
  alongside the Mesa/Lavapipe ICD and adds a load-bearing (non-`|| true`)
  log-grep step that fails the job if `VK_LAYER_KHRONOS_validation` is not
  confirmed active in the Vulkan loader trace, so this gap cannot silently
  reopen. `crates/mkui-wgpu/src/render/vvl_regression.rs` adds a companion
  regression test (`gpu-tests` feature, Lavapipe-only) that binds an
  undersized uniform buffer and asserts `wgpu` raises a validation error —
  documented as testing `wgpu-core`'s own always-on validation rather than
  VVL specifically (VVL enforces a different, Vulkan-driver-specific class of
  check that this CPU-side test cannot exercise); the CI log-grep step is the
  actual VVL-active sentinel. **Known limitation:** neither mechanism
  reproduces Metal-only validation behavior — this closes the "CI ran a real
  Vulkan pipeline with no validation enforcement at all" gap, not every class
  of backend-specific bug #149 could have hit.
- **CI cost reduction — fail-fast + path-gated code jobs + `[skip ci]`
  discipline (#151).** GitHub Actions billing hit ~$14 over three days of the
  Sprint 7 tail; at Sprint 8 pace an unchanged pipeline projected to $50–100.
  Four cheap wins in `.github/workflows/ci.yml` (and contributor docs):
  - The package-aware `test` matrix flips from `fail-fast: false` to
    `fail-fast: true` — a failing feature combo now stops the matrix instead of
    letting the other 13 legs run to completion (~30–50% less on a red run).
  - A new lightweight `changes` job computes whether a PR touches code paths
    (`crates/`, `examples/`, `bindings/`, workflows, Cargo manifests,
    toolchain/deny config) and gates the expensive code jobs — the two Lavapipe
    GPU lanes, `mkui-py-bindings`, `feature-slug`, `mkui-backend-matrix`,
    `mkui-examples`, `build-release`, `msrv`, and `cbindgen-header-clean` — with
    `needs: changes` + `if:`. A docs-only PR (README / CHANGELOG / ADR refresh)
    now runs ~20 jobs instead of ~28; code PRs are unchanged (full coverage
    preserved). Job-level `if:` skips report as "skipped" (branch-protection
    treats them as success), so gating never wedges a required check.
  - `docs/CONTRIBUTING.md` documents the `[skip ci]` iteration convention: mark
    intermediate review-round fix commits `[skip ci]`, drop it on the final
    push so CI runs once against the state that merges.
  - **Before/after (per PR):** docs-only PR ~28 → ~20 jobs (skips both GPU
    lanes + bindings ≈ the run's most expensive minutes); a red code PR saves
    the wasted matrix legs; a 4-commit review round that marks the first three
    `[skip ci]` pays for one CI run instead of four. No public API change, no
    MSRV bump, no new dependencies; `ci.yml` remains a single file.
- **`mkui-wgpu` `Tooltip` atom — hover- and focus-triggered, plus a `Badge`
  overlay mode (#192).** `TooltipState` (`crates/mkui-wgpu/src/tooltip.rs`)
  is a caller-owned, per-frame hover/focus visibility state — the same
  pattern as `PointerState`/`TextEditState` — whose `is_visible()` ORs
  `hovered` and `focused` so a tooltip never shows on hover alone.
  `components::tooltip` paints the bubble (reusing the `card_fill`/
  `card_border` tokens via a new `WgpuTheme::tooltip_style`); `tooltip_rect`
  places it against an anchor rect, flipping to the opposite side when the
  preferred placement would run off the viewport and clamping into the
  viewport as a last resort. `PointerState::hovered` and the new
  `InputRouter::hovered_node` expose a read-only cursor-vs-hit-test query
  (independent of the press-to-arm gesture) that any anchor — not just
  `Tooltip` — can use to discover hover. The `AppTree` `Badge` renderer
  gains an `overlay` prop that skips the walker's `cursor_y` advance, so a
  badge pinned to an icon/button no longer pushes the next declarative
  sibling down. `Dot` needed no code change — its existing `Ok`/`Warn`/
  `Danger`/`Neutral` theme-token fills already satisfy "at least two states
  via theme tokens" (`Ok` ≙ active, `Neutral` ≙ inactive); added a test
  pinning that the fill tracks `ThemeTokens::success`, not a baked-in
  literal.
  - Scope decision: gamepad focus-traversal and a show/hide delay timer are
    deferred to #240 — `TooltipState::set_focused` already accepts the
    plain bool a future gamepad system would feed through the same path a
    keyboard Tab does, so neither is a blocker for #192's acceptance
    criteria.

## [0.10.0] — 2026-07-03

### Added
- **SFNT text-system integration — Phase 1, CPU-side (#67).** A narrow,
  from-scratch SFNT/TrueType decoder in `mkui-text` (`SfntFace`) reads the
  licensed Abel-Regular fixture — table-directory validation, `head`/`maxp`/
  `hhea`/`hmtx`/`cmap` format 4/`loca`/`glyf`/`name`, Unicode→glyph mapping,
  advances, and simple quadratic outlines (font units, y-up) — and rejects
  CFF/CFF2, color/bitmap, composite, malformed, and out-of-range inputs with
  typed `SfntError`s. No runtime font-stack dependency (`ttf-parser` is a
  `[dev-dependencies]` parity oracle only). `CompositeTextSystem::register_sfnt_face`
  registers the face as a `TextRenderClass::Slug` provider beside the built-in
  bitmap face through #62's registry-issued `FontId`s, with layout-time mixed
  fallback honoring `RoutedRun::Fallback(ValidatedFallback)` end-to-end (real
  SFNT + bitmap, cluster order/advances/positions preserved). The Slug CPU
  vertical slice flows decoded outlines through #65's `mkui-vector2d` encoder
  into a size-independent blob reused across 12/16/24/48 px, and glyph-`M`
  calibration proves the Tier-2 baseline-diff threshold feasible. Phase 2 wires
  that outline output into #66's GPU Slug lane: `mkui-wgpu::place_slug_run` turns
  a Slug `LayoutRun` into `PlacedSlugGlyph` primitives, and font-backed offscreen
  readback tests (on #106's Lavapipe harness) render glyph `M` at 12/16/24/48 px
  and assert at least the calibrated changed-pixel count inside its decoded ink
  rectangle. A cross-provider test composes a real SFNT-Slug run and a bitmap
  fallback run through the renderer's ordered command stream, and `examples/text
  --features slug` renders Abel through the Slug lane beside a bitmap label.
- **`mkui-vector2d-wgpu` adapter + ordered Slug render lane (#66).** A new
  acyclic crate packs #65's backend-neutral Slug glyph blobs into WGPU storage
  buffers and renders them through a single-horizontal-ray WGSL coverage
  pipeline (one dilated quad per glyph; band membership/ordering consumed
  verbatim from `mkui-vector2d`, never recomputed). The crate depends only on
  `mkui-vector2d` + `wgpu` — never on `mkui-wgpu` — and owns no surface, adapter
  selection, or frame lifecycle. `mkui-wgpu` gains a default-off `slug` Cargo
  feature (forwarded by `examples/atoms-on-wgpu`); off-feature builds stay
  bitmap-only and v0.9.3-compatible. The renderer now derives an ordered
  `RenderCommand` stream from `Scene::primitives` — preserving paint order,
  coalescing only adjacent same-lane primitives — and draws UI/bitmap triangles
  and Slug glyphs in scene order within one pass. Scenes carry Slug glyphs via a
  new `Primitive::SlugGlyph` variant (the seam #67's outline text system emits
  into); `WgpuApp::with_app_tree_and_text_system` /
  `Mkui::from_core_with_text_system` let declarative apps supply and retain a
  custom/composite text system. Slug curve/band encoding reproduces the
  public-domain Slug contract (Eric Lengyel) from scratch. GPU acceptance tests
  run hand-authored records through #106's offscreen Lavapipe harness — no font
  parser (that is #67).
- **Composite text-system router + font registry in `mkui-text` (#62).**
  `CompositeTextSystem` lets bitmap and Slug (and, from #67, outline) faces
  coexist in one scene without renderer-global conditionals or provider-local
  `FontId` collisions. The registry owns the shared `FontIdAllocator` handle
  and is the only thing that mints public `FontId` values; it maps
  `(ProviderId, LocalFontId) → FontId` and routes every request — `resolve_font`,
  `layout`, `rasterize`, `glyph_outline` — by reverse lookup, handing providers
  only their private `LocalFontId`. The router never constructs a `FontId`.
  Provider-emitted mixed-fallback runs are preserved (a `RoutedRun` discriminator
  keeps each run's validated face) so #67's layout-time SFNT/bitmap fallback
  contract works end-to-end rather than being flattened onto one face.
  `FontSource` models a face's origin separately from its `TextRenderClass`.
  Consumes #61's canonical identity/render/outline contract rather than
  redefining it. Generic-only: no SFNT parser, TTF bytes, Slug encoder, or WGPU
  type lands here.
- **`mkui-vector2d` crate — backend-neutral 2D paths + Slug glyph encoder (#65).**
  New workspace crate owning the CPU/path half of the Sprint 7 vector text
  lane (per the #64 ownership ADR): a renderer-independent `VectorPath`
  model and a deterministic Slug-style glyph curve/band encoder. The encoder
  emits backend-neutral records — glyph bounds, quadratic curve records
  `(p0, p1, p2)`, horizontal/vertical band ranges, and curve-index streams,
  all in font units y-up — cached by the collision-free `SlugGlyphKey`. It
  consumes `mkui-text`'s canonical identity and outline contract from #61
  (`FontId`, `Fixed16_16`, `Affine2Fixed`, `VariationSettings`, `OutlineKey`,
  `GlyphOutline`) rather than redefining them. Implements the public-domain
  Slug algorithm by Eric Lengyel from scratch (no Slug source). No WGPU type
  appears in the crate or its dependency tree; GPU packing is #66's scope.

### Changed
- **Audit round-6 P1: rationale comments on the two `too_many_arguments`
  allows in `mkui-wgpu` components (#104).** `components/chip_group.rs` and
  `components/dot.rs` each carry a `#[allow(clippy::too_many_arguments)]`; their
  explanatory comments now use the `// allow:` prefix, matching the existing
  walker-style pattern (`walker.rs:418`). The rationale text is preserved
  verbatim (signatures mirror `button` / `badge`; a param-struct would diverge
  from the components/atom call shape without clarity gain). Comment-only — no
  signature, public API, dependency, or MSRV change; clippy stays clean.
- **Breaking (pre-1.0): `mkui` enforces exactly one primary backend feature
  at compile time (#102).** The bridge crate (`crates/mkui`) previously
  resolved a build with multiple primary backend features enabled (`web`,
  `console`, `wgpu`) by hidden `cfg` precedence — `console` silently shadowed
  `web`, which shadowed `wgpu`. Cargo feature unification across a dependency
  graph could therefore select a different backend than a downstream consumer
  intended, with no diagnostic. The bridge now emits a `compile_error!` for
  every conflicting pair (and the all-three combo):

  > `mkui: enable exactly one primary backend feature: \`web\`, \`console\`, or \`wgpu\``

  There is no silent precedence remaining; each valid single-backend build has
  exactly one `inner` field and implementation path. The no-backend build is
  still valid (`Mkui::new()` returns a clear `MkuiError` naming which feature
  to enable). This is a **breaking change** for any consumer relying on
  accidental multi-feature precedence — enable exactly one of `web`,
  `console`, or `wgpu`. No runtime backend-selection API, dependency, or MSRV
  change. ADR 0006 documents the invariant; a package-aware CI job
  (`mkui-backend-matrix`, never workspace `--all-features`) asserts the four
  valid builds compile and the four conflicting combos fail.

### Security
- **Bump pyo3 0.28.3 → 0.29.0 (#114).** Resolves two RUSTSEC advisories
  published 2026-06-11 against pyo3 0.28.x, both fixed in 0.29.0:
  - **RUSTSEC-2026-0176** — out-of-bounds read (memory exposure) in
    `BoundListIterator`/`BoundTupleIterator` `nth`/`nth_back`, where a large
    `n` could overflow the unchecked `index + n` addition before the
    bounds-check (PyO3/pyo3#6086).
  - **RUSTSEC-2026-0177** — missing `Sync` bound on
    `PyCFunction::new_closure` closures, allowing concurrent closure
    execution (especially under free-threaded Python) without a `Sync`
    guarantee (PyO3/pyo3#6096).

  mkui-py does not call any of the affected APIs directly, so the bump is a
  pure dependency update with no source changes. Unblocks `cargo-deny` +
  `cargo-audit` CI, which treat `vulnerability` as `error`.
- **Bump memmap2 0.9.10 → 0.9.11 + ignore three build-time-only advisories
  (#132, PR #133).** Resolves RUSTSEC-2026-0186 (memmap2 unsound
  `pointer::offset` in `Mmap::[unchecked_]advise_range`) via a
  cargo-resolver-reachable patch bump within `^0.9`. Three additional
  advisories published 2026-06-28/29 against the Wayland/Linux
  windowing chain — RUSTSEC-2026-0194 + RUSTSEC-2026-0195 (quick-xml 0.39.4
  DoS: quadratic parse + unbounded namespace-declaration allocation) and
  RUSTSEC-2026-0192 (ttf-parser 0.25.1 unmaintained, informational) — are
  ignored in both `deny.toml` and `.cargo/audit.toml` with detailed
  rationale: quick-xml is reached only at BUILD TIME via `wayland-scanner`
  (`proc-macro = true`) parsing static, trusted Wayland protocol XML
  bundled with `wayland-protocols` — its `CVSS:AV:N` threat model
  (remote network attacker with crafted XML) does not apply; ttf-parser
  is reached at runtime only via `sctk-adwaita → ab_glyph` for
  window-decoration font parsing on Linux/Wayland (system fonts, not
  user input) plus a `[dev-dependencies]` parity oracle in `mkui-text`
  per Sprint 7 plan v10 §3.6 (test-only). All three transitive pins are
  out of reach of `cargo update` (`wayland-scanner` pins `quick-xml
  ^0.39`; `ab_glyph` pins `owned_ttf_parser` pins `ttf-parser`);
  clean upstream removal path tracked in #132 with soft 2026-10-01
  re-review deadline.
- **Completed `showcase-common` wgpu action arms and corrected example run
  commands (#94).** All seven shared-showcase button actions (GitHub, Primary,
  Secondary, Destructive, Outline, Ghost, Source Code) previously carried only
  `web` and `console` cfg arms, leaving native WGPU interaction incomplete; each
  now has a `#[cfg(feature = "wgpu")]` arm with a diagnostic print mechanically
  equivalent to its console arm (the current runtime tree has no stateful visual
  action for these buttons). A source-level test in `showcase-common` asserts all
  seven arms are present. The three WGPU package binaries (`atoms-on-wgpu`,
  `native-showcase`, `native-window`) documented the invalid
  `cargo run --example <name>` form even though they are workspace packages; their
  doc comments — plus the matching `README.md` invocations — now use
  `cargo run -p <package> --release`. No public API, dependency, or MSRV change;
  bridge multi-feature precedence semantics remain out of scope (#102).
- **FFI panic safety in `mkui-c` (audit round-6 P1, #103).** A Rust panic
  unwinding across an `extern "C"` boundary is undefined behaviour. Two fixes
  close that gap. (1) `MkuiResult::error` dropped its nested
  `CString::new(...).unwrap()` fallback for `unwrap_or_default()`, so ordinary
  error construction has no panic path from the `CString` fallback. (2) All
  **12** exported `extern "C"` functions now run their body inside
  `std::panic::catch_unwind(AssertUnwindSafe(...))` via a private `ffi_guard`
  helper; a caught panic returns the type-appropriate, allocation-free fallback
  (`null`/`null_mut` for pointers, `invalid_node()`/`invalid_action()` for the
  id mirrors, and a non-allocating `MkuiRuntimeError` + null-message
  `MkuiResult` — never `MkuiResult::error`, which allocates). Best-effort
  logging on the recovery path is static-message-only and itself wrapped in a
  nested `catch_unwind`, so a logging failure cannot escape the ABI. This
  guards Rust panics using mkui's own unwind runtime; it does **not** claim to
  catch process aborts, foreign-language exceptions, or a panic/exception
  crossing an `extern "C"` callback boundary. Panic-injection tests exercise
  every one of the 12 wrappers through a `#[cfg(test)]`-only hook (no Cargo
  feature); release/public builds contain no injection hook or new exported
  symbol. No new `MkuiErrorCode` variant, no `MkuiResult::Panicked`, no
  C-header change, and no new dependency or MSRV change — the cbindgen
  header-drift check and cross-binding parity tests stay green.
- **macOS fast-resize jerk fixed at the presentation layer:
  `CAMetalLayer.presentsWithTransaction` (#101).** The fast-shrink-direction
  vibration (right→left, bottom→top) on macOS live-resize is a **presentation-
  layer race**, not an event-scheduling one. AppKit commits a window's new
  bounds inside a `CATransaction`, but `CAMetalLayer` defaults to
  `presentsWithTransaction = false` — it presents drawables on an independent
  asynchronous timeline, so during a resize Core Animation stretches the
  previous (stale-size) drawable into the new window rect for one or more frames.
  Two earlier event-layer attempts (v0.9.3's `about_to_wait` pump; the
  `CursorMoved` M2 bridge below) could not close it because they change only
  *when* redraws are requested, not how the drawable commits.

  Fix (`render::enable_presents_with_transaction`, macOS-only): reach the
  surface's `CAMetalLayer` via `wgpu::Surface::as_hal::<hal::api::Metal>()` and
  set `presentsWithTransaction = true` once after `configure`. wgpu-hal's Metal
  present path then commits the command buffer, `waitUntilScheduled()`, and calls
  `drawable.present()` inside the current `CATransaction`, so drawable + window
  rect resize atomically — no stretch frame. This is the sole `unsafe` seam in
  the crate: `mkui-wgpu` moves from `#![forbid(unsafe_code)]` to
  `#![deny(unsafe_code)]` with a single scoped `#[allow(unsafe_code)]` +
  `SAFETY:` note on that FFI call; every other module stays unsafe-denied. The
  call is `#[cfg(target_os = "macos")]`-gated (Windows/Linux keep the standard
  wgpu present path, unchanged), uses no new dependencies (the `objc2-quartz-core`
  /`wgpu-hal` Metal path is already in the tree), and changes no public API.
  Verified by operator visual-verify on Retina; not unit-testable without a live
  Metal surface (displayless CI has none). References: Tristan Hume "Glitchless
  Metal Window Resizing"; Raph Levien "The smooth resize test"; wgpu#1168;
  winit#3644.
- **wgpu `CursorMoved` M2 bridge during the active-resize window (#101, event
  layer — orthogonal hygiene; retained, not the root-cause fix).** PR #100 (#99)
  shipped the `about_to_wait` resize redraw pump (cap=60, `Drawn`-decrement,
  `Skipped`-no-burn). This adds a second redraw trigger — **mechanism M2**: a
  `CursorMoved` event inside a recent-resize-active window calls
  `window.request_redraw()` directly, **independent of the pump's counter**,
  giving the redraw cadence a cursor-driven trigger to complement the pump's
  `Resized`-arm trigger. It is deliberately *not* M1 (re-arming the pump): the
  active-resize-window guard is an explicit frame-count timeout
  (`RESIZE_ACTIVE_WINDOW_FRAMES = 60`, ~1s at 60Hz), **not** the circular
  `resize_redraw_pending > 0` predicate (Codex 2026-06-09 #101 review P1#2).
  `about_to_wait` advances a monotonic `frame_counter`;
  `Resized`/`ScaleFactorChanged` stamp `last_resize_frame`; the window closes on
  the timeout so idle pointer motion stays quiescent. The bridge is **macOS-only**
  — compile-time gated with `#[cfg(target_os = "macos")]`, folding to a constant
  `false` on Windows/Linux (those platforms unchanged); the active-resize-window
  state machine is shared infra, compiled + unit-tested on every native target.
  This work keeps redraw cadence sane during a gesture but, per operator
  visual-verify, is **not** what eliminates the jerk — the
  `presentsWithTransaction` fix above is. No public API change, no new deps, no
  MSRV bump. ADR 0006 §"Resize-active redraw pump" documents both layers.
- **wgpu live-resize jerk eliminated on macOS (#99).** PR #98 (#97) fixed
  the HiDPI viewport-units math but the visible scale-snap on shrinking
  resize gestures (right→left, bottom→top) persisted. Root cause was at
  the event-loop redraw-cadence layer: mkui-wgpu had no `about_to_wait`
  handler, so during continuous resize gestures the OS could present
  frames at the new layer size before the next rendered frame caught
  up — visible as a Metal swapchain transition stretch.

  Adds a narrow `about_to_wait`-driven resize redraw pump (60-frame cap,
  arm on `Resized` + `ScaleFactorChanged`). The pump's decay measures
  *presented* frames (`RenderOutcome::Drawn`) rather than event-loop ticks,
  so skipped frames under GPU pressure don't accidentally drain the bridge
  during fast live-resize gestures. The 60-frame cap (~1s at 60Hz) keeps
  the pump saturated through fast gestures — each `Resized` re-arms it —
  then decays back to idle once the drag stops; a smaller cap, or a
  tick-counted one, exhausted faster than fast drags presented frames and
  left the jerk visible (tuned 4 → 60 across Sprint 6.5; a 120-frame cap was
  tested and found *worse* by operator visual verify — likely swapchain
  saturation from over-queued redraws — so the cap stayed at 60). A small
  residual fast-drag vibration remains at 60; it is **not** pump exhaustion
  (the 120 result refutes that) and is tracked as a known issue (#101) for a
  follow-up `CursorMoved`-armed bridge during the active-resize window. Resize handlers only arm the pump; `about_to_wait`
  drives redraws after the resize event batch drains, and cursor movement
  while the pump is armed re-arms the pump and requests a redraw immediately
  to mirror an input-event redraw path (redraw after every input event) during fast edge/corner
  drags. `RedrawRequested` also performs a final `window.inner_size()` sync
  before rendering so a frame is not acquired/presented against stale surface
  dimensions when AppKit has advanced the native layer before the matching
  winit resize event drains. The renderer also mirrors the upstream
  reference's `Suboptimal` swapchain handling: render/present the frame, then
  reconfigure the surface so fast live-resize does not keep presenting
  against a stale surface state.
  Independent of the first-paint state machine; idle windows stay idle. ADR
  0006 §"Resize-active redraw pump" documents the design + the load-bearing
  "`Drawn` decrements but does not clear the pump" invariant.

  **Known issue (residual):** fast shrink-direction drags (right→left,
  bottom→top) still show a small residual vibration that is NOT fully
  resolved by this pump. Three hypotheses were ruled out during the
  v0.9.3 cycle (Sprint 6.5 close, 2026-06-09):
  - Pump-cap exhaustion (cap=60 and cap=120 produced the same residual;
    cap=120 was actually worse, suggesting GPU/swapchain saturation
    above the operator-verified sweet spot)
  - Scene-complexity by primitive count (native-showcase has the largest
    tree but vibrates least among the three wgpu examples)
  - Absolute-vs-relative primitive coords during resize (modifying
    native-window's quad to viewport-relative coords did not change the
    visible vibration)

  The residual root cause remained undiagnosed at v0.9.3 ship time. #101
  (above, this release) addresses it with the substrate-tier C2 expansion —
  the CursorMoved M2 redraw bridge during the active-resize window — rather
  than a further cap tune.
- **wgpu primitives now land at logical-pixel positions on HiDPI displays
  (#97).** The Sprint 5 bridge inherited a viewport-units mismatch: scene
  primitives were authored in logical pixels (matching web's CSS-pixel and
  console's character-grid conventions) but `Renderer::render` projected
  vertices against the physical-pixel surface config. On Retina
  (`scale_factor=2.0`), a logical-200 coord projected to NDC -0.75 instead
  of -0.5 → primitives landed in the upper-left quadrant. Each resize
  surfaced a 1-2 frame scale-snap as walker and renderer briefly desynced.
  Fix: `Renderer::render` now uses `scene.viewport.{width, height}` (logical)
  as the projection denominator instead of `self.config.{width, height}`
  (physical). `WindowEvent::ScaleFactorChanged` is now handled so windows
  dragged between displays of different DPIs reproject correctly. ADR 0006
  §"Viewport units contract" makes the logical-pixel convention explicit
  across the cross-binding API surface. No public API change.
- **wgpu examples render their primitives again; gray backdrop no longer
  darkens on resize (#93).** Two regressions, silently present since the
  Sprint 5 bridge merge (v0.6.0), left both `native-window` and
  `atoms-on-wgpu` showing only the clear color:
  - **Resize clobbered the raw-scene escape hatch.** `WindowEvent::Resized`
    unconditionally replaced the scene with a fresh empty one, which is
    correct for the declarative AppTree path (rebuilt from the tree) but
    wiped the user's primitives in `with_scene` mode before first paint —
    macOS fires a `Resized` post-creation, so `native-window`'s quad was
    gone before it ever drew. The resize handler now honours a per-path
    contract (ADR 0006 §"Resize behaviour contract"): AppTree scenes rebuild
    from the tree; raw scenes keep their primitives and only update the
    viewport in place.
  - **MSAA disabled pending correct sRGB orchestration.** The Sprint 5 4×
    MSAA path (no upstream reference for MSAA) is the suspected source of
    the resize-time darkening and of `atoms-on-wgpu` rendering empty despite
    emitting 9012 valid triangles — consistent with the MSAA-resolve-into-
    sRGB step double-applying sRGB encoding on macOS Metal. The UI pass now
    runs at `sample_count=1` (the direct-write render path, already proven in practice) as a
    deliberate temporary policy (ADR 0006 §"MSAA disabled pending correct
    sRGB orchestration"); re-introducing MSAA with a correct sRGB resolve is
    tracked in #95, and anti-aliasing is intentionally off until then.
  - **Blank first paint until resize.** `resumed()` schedules a single
    redraw; wgpu returns `Skipped` when the surface isn't ready yet, and an
    idle UI event loop had no other redraw trigger, so the window stayed
    blank-gray until the user resized or interacted. The first paint now
    retries on `Skipped` until a frame is `Drawn` (capped to avoid an
    occluded-window spin); once drawn, `Skipped` returns to a no-op so idle
    frames idle (ADR 0006 §"First-paint render scheduling").

  Adds displayless regression tests (raw-scene survives resize, declarative
  resize rebuilds from tree, non-empty render input for both examples'
  scenes, and the first-paint retry state machine) so the empty-render class
  can't reach a release visually-unverified again.

### Tooling
- **Package-aware CI feature matrix (#105).** The `test` job in
  `.github/workflows/ci.yml` is now a per-crate strategy matrix instead of a
  single default-feature `--workspace` run, so feature-gated code (e.g.
  `mkui-runtime`'s `snapshot`, `mkui-core`'s `serde`) is exercised where it
  lives instead of rotting undetected. Compatible crates (`mkui-core`,
  `mkui-runtime`, `mkui-text`, `mkui-web`, `mkui-console`, `mkui-vector2d`,
  `mkui-vector2d-wgpu`) run `--all-features` per-crate; `mkui-wgpu` compiles
  `--all-features --no-run` (its `gpu-tests` need the Lavapipe `gpu-offscreen`
  job to actually run). The `mkui` bridge is tested with each primary backend
  (`web` / `console` / `wgpu`) and `--no-default-features` separately — never
  combined, which would trip the #102 one-backend `compile_error!`. Workspace
  `--all-features` is deliberately NOT used (it fails structurally per the
  Codex Sprint 7 v5-review: the bridge's mutually-exclusive backends and
  `mkui-py`'s interpreter-linked vs. `extension-module` link modes). `mkui-c`
  is tested per-backend for the same one-backend reason. `mkui-py` continues to
  run its dedicated interpreter-linked `mkui-py-bindings` job, not duplicated
  here.
- **Surfaceless offscreen GPU readback harness (#106).** Adds
  `mkui_wgpu::render::offscreen::OffscreenRenderer`, a reusable
  window-less renderer that owns a surfaceless adapter/device/queue, an
  `Rgba8Unorm` render target with `RENDER_ATTACHMENT | COPY_SRC`, and a
  readback buffer padded to `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` (256-byte)
  row alignment. It exposes submission, explicit device polling, buffer
  mapping, and row-unpadding so native WGPU pipelines can be tested
  deterministically without opening a window (the window-bound `Renderer`
  exits before adapter creation under `HEADLESS=1`). The window-bound
  `Renderer` API is unchanged; the shared `DeviceDescriptor` is the only
  refactor.

  The harness and its tests are gated behind the `gpu-tests` cargo feature
  so the default displayless CI `test` job needs no Vulkan ICD. A dedicated
  `gpu-offscreen` CI job provisions `mesa-vulkan-drivers vulkan-tools` and
  pins `VK_ICD_FILENAMES` to Mesa/Lavapipe; the harness selects
  `Backends::VULKAN`, asserts a Vulkan + CPU adapter (logging the adapter
  name diagnostically), and treats adapter/device unavailability as a test
  failure rather than a silent skip. Generic tests cover clear-and-read-back,
  a solid-color triangle vs. a clear-only baseline, non-256-aligned row
  widths, and map completion via explicit polling. Unblocks the GPU
  acceptance tests in #66 (Slug pipeline) and #67 (TTF/font), which own
  their own backend-specific tests.

## [0.9.3] — 2026-06-10

### Fixed
- **macOS live-resize jerk — `about_to_wait`-driven resize pump (#99, PR #100).**
  Post-v0.9.2 the wgpu examples rendered correctly on first paint but visibly
  jerked on resize with an asymmetric shrink-direction-only pattern (bottom→top +
  right→left). Root cause was architectural divergence from wgpu+winit reference
  apps: mkui-wgpu lacked an `about_to_wait` handler driving continuous redraws
  during resize, so swapchain transitions caught the render pump between input
  events. Fix ships a narrow `about_to_wait`-driven resize pump —
  `resize_redraw_pending: u8` armed on `Resized` + `ScaleFactorChanged` to a
  `RESIZE_REDRAW_PUMP_TICKS` cap; `about_to_wait` requests redraws while armed;
  decays via `RenderOutcome::Drawn`-only-decrement (`Skipped` frames under GPU
  pressure never drain the bridge). Non-monotonic cap iteration during PR #100
  (4 → 60 → 120 → 60) confirmed cap=60 as the operator-verified architectural
  ceiling; cap=120 over-fired redraws during fast drag and saturated
  GPU/swapchain. Residual fast-drag vibration remains (tracked in #101 for
  v0.9.4+ CursorMoved-armed bridge substrate work — subsequently fixed at the
  presentation layer via `CAMetalLayer.presentsWithTransaction` in v0.10.0).

## [0.9.2] — 2026-06-09

### Fixed
- **Viewport units — logical vs physical pixels (#97, PR #98).** Post-v0.9.1 the
  wgpu examples rendered primitives but on Retina displays (`scale_factor=2.0`)
  they landed in the upper-left quadrant instead of expected positions.
  `Scene::viewport` was logical pixels after resize but `Renderer::render`
  projected vertices against `self.config.{width, height}` (physical pixels,
  wgpu's surface-config contract). Fix (Codex round-N Candidate B.2 via
  `scene.viewport`): project against `scene.viewport.{width, height}` (logical)
  instead of `self.config.{width, height}` (physical). No new `Renderer` field,
  no `scale_factor` plumbing. Added `logical_viewport_from_physical_size` helper
  at the resize/scale-change boundary, `WindowEvent::ScaleFactorChanged` handler,
  and 3 unit tests including fractional-scale (1.5×).

### Changed
- **ADR 0006 §"Viewport units contract" added.** `Scene::viewport` + primitive
  coords are **logical pixels** (matches web's CSS-pixel + console's
  character-grid conventions). Wgpu surface config stays physical. The
  cross-binding identity contract is now explicit.

## [0.9.1] — 2026-06-09

### Fixed
- **Wgpu examples first-paint + resize regressions (#93, PR #96).** Operator
  visual sanity-check post-v0.9.0 found both wgpu examples (`atoms-on-wgpu`,
  `native-window`) rendering only the clear color (gray) — primitives invisible.
  The wgpu backend had been visually unverified since v0.6.0 across four minor
  releases (0.6.0 → 0.7.0 → 0.8.0 → 0.9.0) because CI's `HEADLESS=1` smoke gate
  validates walker-doesn't-crash but NOT walker-emits-primitives-that-reach-screen.
  Three fixes ship in one PR (Codex round-N+1 BLOCK scope-fix per the
  substrate-tier 4-round cycle):
  - **`WindowEvent::Resized` clobbers `with_scene` primitives.** Resize
    unconditionally replaced `self.scene = Scene::new(new_viewport)`, wiping
    user primitives in `with_scene` mode before first paint (macOS fires a
    `Resized` post-creation). Fix: split per-path resize contract — AppTree
    scenes rebuild from tree; raw scenes preserve primitives + update viewport
    in place.
  - **First-paint `Skipped→retry` state machine.** `RenderOutcome::Skipped` was
    a no-op; if the initial `resumed()` `request_redraw` hit a not-yet-ready
    surface, the window stayed blank-gray until the user resized or interacted.
    Adds `first_paint_pending: bool` + `first_paint_skip_retries: u8` with retry
    cap, decay on `Drawn`, idle-quiescence preserved post-first-paint.
  - **MSAA disabled (`sample_count=1`).** Sprint 5's 4× MSAA path
    (no upstream reference) was the suspected source of resize-time darkening
    and atoms-on-wgpu rendering empty despite emitting 9012 valid triangles.
    MSAA-resolve-into-sRGB was double-applying sRGB encoding on macOS Metal.
    Disable pending correct sRGB orchestration (deferred to #95).

## [0.9.0] — 2026-06-04

### Added
- (no functional additions in this release — Sprint 6 Phase B was hygiene + deletions)

### Removed
- **Deleted the unused `mkui-native` placeholder crate.** `mkui-native` was a
  Sprint-2-era scene-walker placeholder that walked the shared
  `mkui_runtime::AppTree` but rendered nothing and had no consumer — no crate or
  example depended on it, and `mkui` exposed no `native` feature. Sprint 5's
  `mkui-wgpu` is the production native backend with a real `AppTree`-consuming
  bridge (ADR 0006), so the placeholder was pure workspace bloat. The crate
  directory, its `Cargo.toml` workspace-member entry, and the README crate-status
  row are removed; stale doc-comment references to `mkui-native` as a backend now
  point at `mkui-wgpu`. Closes the original Sprint-1 tracker #9; round-5 audit
  Cat 1 + Phase 1 Task 1.3 (#73).
- **Deleted the `mkui-rsx` placeholder crate.** Its `src/lib.rs` was three
  lines (`#![forbid(unsafe_code)]` + a `// Placeholder` line comment) with no
  `//!` doc, no public surface, and no other crate depending on it — pure
  workspace-build time + audit surface for zero current value (round-5 audit
  Cat 1 + Phase 1 Task 1.4). mkui's identity is the fluent builder API
  (`Mkui::new()?.child(View::new()...)`); an RSX-style proc-macro is a separate
  aesthetic, not current scope. The workspace `members` entry is removed too.
  Re-adding the crate is trivial if an RSX macro is ever wanted — there is no
  migration cost to deletion (#74)

### Tooling
- **CI: new `msrv` job pins `dtolnay/rust-toolchain@1.87.0`** and runs
  `cargo check --workspace --exclude mkui-py --locked`. Every other job floats
  on `@stable`, so the declared `rust-version` was never tested. The job fails
  loudly if a dep ever requires a newer toolchain than the declared MSRV,
  before the breakage reaches a user on a fresh-MSRV install (round-5 audit
  Cat 9 + Phase 3 Task 3.1, #72).
- **MSRV bumped from 1.84 to 1.87.** The new gate immediately caught that the
  declared `rust-version = "1.84"` had been silently false since Sprint 4
  (#51 / commit 05fb386): wgpu 29.0.3 (`wgpu-hal` / `wgpu-types` /
  `wgpu-naga-bridge`) requires rustc 1.87. Truth wins — the declared MSRV now
  matches what the workspace actually compiles on; downgrading wgpu would lose
  Sprint 4 substrate work (#72).

### Changed
- **Docs: refreshed the workspace `README.md` + ADR index to v0.8.0
  reality.** The "Current capabilities" header now tracks the actual
  `Cargo.toml` version; ADRs 0005 (`mkui-runtime` substrate) and 0006
  (`mkui-wgpu` declarative bridge) are listed in the README architecture
  section; the `mkui-c` soundness framing reflects the Sprint 4 `// SAFETY:`
  annotations + CI re-entry (no longer "deferred to Sprint 4"); the Python
  3.14 / PyO3 0.28 note points at [#53] instead of a stale Sprint-4/5
  deferral; and `docs/architecture/README.md` says "six records" to match its
  own index. Pure documentation hygiene — no behavior change (#71)
- **`mkui-core`: sharper diagnostic when `Mkui::child` panics on a class-parse
  error.** `.child()` stays infallible (the fluent builder surface is
  unchanged), but the panic is now `#[track_caller]` so the blame points at the
  consumer's `.child(...)` call site instead of mkui-core internals, and the
  panic message carries the offending class token (via `ClassParseError`'s
  `Display`) instead of the opaque `"lowering failed — see ClassParseError"`.
  A typo in a Tailwind-like utility class now shows exactly which token failed.
  The rustdoc gains standard `# Panics` + `# Examples` sections pointing at the
  fallible [`Mkui::try_child`] for callers who want a `Result`. No call-site
  changes (backwards-compatible) (#69)
- **`mkui-runtime`: removed the dead `free` reuse pool from `ActionRegistry`.**
  The pool (and the generation-bump path that fed it) was designed as a
  use-after-free guard for a future node-removal API (Codex round-7
  §"Concrete Shape"), but no public API removes an action, so it was never
  populated — dead infrastructure flagged by the round-5 audit (Phase 2 Task
  2.6). `register_local`/`register_local_action`/`register_remote` are now
  plainly append-only. The public `ActionId` shape is unchanged: the
  `generation` field is retained as an always-`0` forward-compat reservation,
  so `ActionId::from_raw` callers are unaffected, and the lookup guard still
  rejects forged/out-of-band ids. The `free` pool + an
  `ActionRegistry::remove(id)` will be re-introduced if a node-removal API
  ever lands (#70).
- **`mkui-wgpu`: reorganized component implementations into a `components/`
  subdirectory with a grouped layout.** The flat `src/components.rs`
  (15 components) plus the already-extracted `src/badge.rs` / `src/dot.rs` are
  now a single `src/components/` directory. Related functions are grouped per
  file rather than one file per function: `button + button_with` in
  `button.rs`, `panel + titled_panel` in `panel.rs`,
  `text + heading + label` in `text.rs`, `slider + SliderRegions` in
  `slider.rs`. The remaining components (`badge`, `card`, `chip_group`, `dot`,
  `info_list`, `scrollbar`, `swatch`, `text_field`) each ship in their own
  file under `components/`. Pure module reorganization — no behavior change.
  The `components::*` re-export surface (and the `widgets` glob alias) is
  unchanged, but moving the two previously crate-root atom modules into
  `components/` removes their old public module paths (breaking, pre-1.0):
  - `mkui_wgpu::badge::*` → `mkui_wgpu::components::badge` (the `badge` fn is
    now re-exported from `components`; the crate-root `badge` module is gone)
  - `mkui_wgpu::dot::*` → `mkui_wgpu::components::dot` (same shape as `badge`)
  - the input-field component `mkui_wgpu::components::input` →
    `mkui_wgpu::components::text_field` (resolves the name collision with the
    crate's pointer-routing plumbing, now `src/pointer.rs`; "TextField" also
    matches the renderer's single-line text-input semantic better than
    shadcn's generic "Input") (#78)
- **BREAKING (`mkui-wgpu`): renamed `src/input.rs` → `src/pointer.rs`**
  (module path `mkui_wgpu::input` → `mkui_wgpu::pointer`). The file is pointer
  routing — it converts winit cursor/mouse events into press / arm / hit-test /
  activation over the current frame's interactive regions — not text-input
  semantics, so `pointer` names it accurately and frees the `input` namespace.
  The re-exported `hit_test` / `ClickHit` / `PointerState` items at the crate
  root are unchanged; only the module path moves. Pre-1.0 minor-bump policy
  permits the path break (#78)
- **BREAKING (`mkui-wgpu`): scrubbed the HUD paradigm from the backend's
  identity.** Post-Sprint-5 the wgpu backend renders `mkui_runtime::AppTree`
  end-to-end — a UI framework backend, not the 2D HUD pipeline it was ported
  from. The type system and docs now say so:
  - `HudTheme` → `WgpuTheme` (the root theme for the wgpu UI backend). Plain
    `Theme` was rejected because `mkui_core::Theme` already owns that name;
    `WgpuTheme` names the backend and disambiguates. Re-exported from
    `mkui_wgpu::prelude` under the new name.
  - `theme::WgpuTheme::hud_panel()` → `panel_style()`; `components::hud_list()`
    → `info_list()`.
  - Shader `render/hud.wgsl` → `render/ui_triangles.wgsl` (it draws the
    tessellated UI triangle stream, not a widget-specific pass); entry points
    `vs_hud`/`fs_hud` → `vs_ui_triangles`/`fs_ui_triangles`; the `Renderer`'s
    `hud_pipeline` field / `build_hud_pipeline` helper / wgpu debug labels
    reframed from "HUD" to "UI" (`ui_pipeline` / `build_ui_pipeline`).
  - File-level `//!` docs reframed from the HUD-overlay paradigm to the
    UI-framework / `AppTree` substrate identity (`lib.rs`, `render/mod.rs`,
    `theme.rs`, `components.rs`, `walker.rs`). The `Mkui::with_scene` doc keeps
    "custom HUDs" as one valid low-level escape-hatch use case (per ADR 0006).
  Pure rename + doc rewrite — no behavior change. ADR 0004's historical
  "2D HUD pipeline port" framing is preserved as engineering history (#77)
- Docs/comment hygiene pass: scrubbed proper-noun references to the
  predecessor private reference codebase from public-facing source-doc
  comments (`mkui-text`, `mkui-wgpu`), the CHANGELOG history entry for
  v0.3.0, and ADRs 0002 + 0004. The engineering-history meaning
  ("port of an earlier 2D HUD pipeline", "bitmap glyph table") is
  preserved; only the private-repo proper noun is replaced with
  domain-neutral phrasing. Zero functional impact (#58)
- Docs/comment hygiene pass (round-5 audit Cat 4 / 9 / 10): documented the
  `ViewProps` / `TextProps` / `ButtonProps` payload structs in
  `mkui-runtime::tree`; added justifying `// allow:` comments to the
  `#[allow(dead_code)]` on `walker::map_text_variant` and standardized the
  `#[allow(clippy::new_without_default)]` comment in `mkui-py` to the workspace
  pattern; annotated the `pollster::block_on` adapter-init call site in
  `mkui-wgpu::app` (ADR 0004); and added a **Threading model** section to the
  README documenting the single-threaded `AppTree` / `ActionRegistry` invariant
  (ADR 0005 + ADR 0006). Pure documentation — zero behavior impact (#75)

## [0.6.0] — 2026-05-27

### Added
- **`mkui-wgpu` declarative bridge over `mkui_runtime::AppTree`** —
  `Mkui::new()?.child(...).run()` on the wgpu backend now mirrors the
  web and console backends. The walker projects the runtime tree into
  the existing tessellation pipeline (no new GPU pipeline state); the
  input router does reverse paint-order hit-testing against the per-
  frame `Vec<HitTestEntry>` collected during the walk. ADR 0006
  documents the design (#56)
- **`WgpuRenderable` trait + `WgpuRendererRegistry`** in `mkui-wgpu`
  (backend-local placement per Codex round-7 Q1 ratification, mirrors
  `mkui-web::WebRendererRegistry`). Trait signature matches the Codex
  round-10 §"Concrete Shape" sketch: `render(&Node, &Value, &mut WgpuRenderCtx)
  -> Result<WgpuRenderOutcome, MkuiError>`. `WgpuRenderOutcome::{RecurseChildren,
  ChildrenHandled}` lets a renderer signal whether the walker should
  continue into the node's children. `WgpuRenderCtx<'a>` exposes the
  five round-10 fields (`tree`, `registry`, `scene`, `theme`, `hits`)
  plus three layout-state fields extension renderers need to position
  primitives in the walker's vertical flow. `with_defaults()` ships
  built-in `BadgeRenderer` + `DotRenderer` so the scene-primitive
  atoms ported in ADR 0004 stay accessible through the AppTree
  `NodeKind::Custom` slot. Custom-component + fallback tests in
  `crates/mkui-wgpu/src/bridge.rs` (#56)
- **`mkui-wgpu/src/walker.rs`** — `walk_app_tree(tree, registry, &WalkOptions)
  -> Result<WalkOutput, MkuiError>` AppTree → `Scene` walker matching
  the Codex round-10 §"Concrete Shape" sketch (`WalkOptions` carries
  viewport + theme; `WalkOutput` returns `scene` + `hit_tests` +
  `layouts` as a single move). Eager rebuild on
  `RuntimeCtx::RequestRedraw`; never indexed into the raw `nodes` vec
  (every lookup goes through `tree.get(id)` so the generation-counter
  staleness guard fires). Layout v1 is a deliberately minimal
  wgpu-local pass (top-down vertical flow + class-driven padding /
  gap / text-button sizing); a future shared `mkui-layout` module is
  the reserved seam for cross-binding layout parity (ADR 0006 §"Out
  of scope") (#56)
- **`mkui-wgpu/src/input.rs`** — press-to-arm pointer state machine
  (Codex round-10 Q4). Cursor latched from `WindowEvent::CursorMoved`;
  press hit-tests + arms the topmost node; release fires only if the
  release hit-tests the same armed node; `CursorLeft` and Escape
  clear the armed slot without firing. Logical/physical DPI
  conversion via `window.scale_factor()`. `window.request_redraw()`
  is called from the event-loop handler — never from inside action
  closures (Sprint 4 anti-pattern carry-forward) (#56)
- **`examples/atoms-on-wgpu`** re-introduced — 12-badge grid + dot
  showcase + title text built via `tree.push_custom("badge", …)` /
  `tree.push_custom("dot", …)`. The renderers ship in
  `WgpuRendererRegistry::with_defaults()` so the example needs no
  per-app registration (#56)
- **`examples/native-showcase`** — *added alongside* the existing
  `examples/native-window` HUD smoke (not a rename). Drives
  `examples/showcase-common::create_showcase_ui` end-to-end on the
  wgpu backend via `mkui::run!(create_showcase_ui, wgpu)`. The
  showcase function itself is byte-unchanged from main (Codex round-7
  Q6 audit-grade preservation) (#56)
- **`mkui::run!` wgpu arm** — the bridge crate now supports
  `mkui::run!(create_ui, wgpu)` alongside the existing `web` /
  `console` arms (#56)
- **`mkui-wgpu::Mkui::from_core(core)`** — wraps a pre-built
  `mkui_core::components::Mkui` so callers that constructed the
  `AppTree` directly (FFI bindings, the atoms-on-wgpu example) can
  hand it to the wgpu run loop (#56)
- **`mkui` bridge crate `wgpu` feature** — enables the wgpu backend
  through the unified `Mkui` type and the `mkui::run!` macro's `wgpu`
  arm (#56)
- **ADR 0006** — bridge design (walker, registry, input model,
  press-to-arm pointer activation), relationship to ADR 0005
  (consumes the substrate, doesn't extend it) and ADR 0004
  (tessellation pipeline preserved; bridge layers above), and
  `with_scene` retained as the documented low-level escape hatch
  (Codex round-10 Q5 ratification) (#56)

### Changed
- **`mkui-wgpu/Cargo.toml`** — adds `mkui-runtime` dependency. Sprint
  4 deliberately deferred this edge; Sprint 5 takes it (#56)
- **`mkui_wgpu::Mkui::with_scene` doc** — clarified as the retained
  low-level escape hatch for renderer tests, custom HUDs, headless
  tessellation demos, and future direct-GPU experiments (Slug,
  mkui-vector2d). Behaviour unchanged; the rewritten doc positions
  it alongside the declarative `Mkui::new` API as documented public
  API rather than a successor-pending path (#56)

## [0.5.0] — 2026-05-25

### Added
- `mkui-runtime` crate — portable application-tree substrate (`AppTree`,
  `NodeId`, `ActionId`, `NodeKind`, `ActionRegistry`, `RuntimeCtx`,
  `RuntimeSignal`, `StyleClass`, `ResolvedStyle`, JSON snapshots).
  Single arena every binding builds into; `(index, generation)` handles
  guard against use-after-free. ADR 0005 documents the design (#51)
- Runtime class parser owns `StyleClass` / `ResolvedStyle` for the
  Tailwind-shaped utility-class strings used by the showcase. 43 Tier-1
  tokens (the showcase set), 3 Tier-2 no-op patterns (`hover:*`, `sm:*`,
  `transition-colors`), Tier 3 → parse error with a helpful message
  naming the bad token and the tier system (#51)
- Canonical JSON snapshots of the `AppTree` (feature `snapshot`) — the
  parity gate that proves Rust / C / Python construction frontends
  produce byte-identical trees (#51)
- `mkui-runtime` `NodeKind::Custom { type_name, props }` extension slot
  + Sprint 4 `TestWidget` extension proof in the parity test suite
  (#51)
- **Byte-identical parity tests for Rust ↔ C ↔ Python** —
  `crates/mkui-c/tests/parity.rs` and `crates/mkui-py/tests/parity.rs`
  build the same non-trivial tree (nested View + Text + Button + class
  strings + action) through each binding's public surface and
  `assert_eq!` on the full canonical JSON string (Codex round-8 P1
  fix; the round-7 PR only did `contains(...)` substring matching on
  the C side and had no Python coverage at all) (#51)
- **`mkui-py-parity` CI job** — dedicated Linux job that builds mkui-py
  with PyO3 0.28.3 + sets up a real Python interpreter and runs the
  parity test. macOS hosts skip via `#[cfg(not(target_os = "macos"))]`
  because PyO3 cdylib link on macOS needs `maturin develop` (#51)
- **`cbindgen-header-clean` CI job** — runs `cargo build -p mkui-c`
  and asserts `git diff` on `crates/mkui-c/include/mkui_c.h` is empty.
  The checked-in header is the cbindgen output; drift between source
  and generated form is now a build failure instead of a silent
  problem caught downstream at link time (Codex round-8 P2 follow-up
  on audit Phase 2 Task 9) (#51)

### Changed
- `mkui-core::Mkui` / `View` / `Text` / `Button` internals now lower into
  an `mkui_runtime::AppTree` via the new `LoweringRegistry`. Public Rust
  ergonomic API unchanged — `examples/showcase-common/src/lib.rs`
  compiles byte-identical (#51)
- `mkui-core::components::Mkui::with_tree(tree)` constructor added so
  FFI bindings can hand a pre-built `AppTree` to a backend's `run` loop
  without rebuilding via `.child(...)` (#51)
- `mkui-console::Mkui::from_core(core)` constructor added — mkui-c and
  mkui-py route their `run_console` through this to invoke the real
  interactive backend (Codex round-8 P2: the round-7 PR shipped a stub
  `println!` summary in both bindings, dropping the v0.4.x capability)
  (#51)
- `mkui-core::headless::ButtonVariant` and `TextVariant` are now
  re-exports of the runtime types so every binding sees the same enum
  without going through `mkui-core` (#51)
- `mkui-web` consumes `AppTree` directly: built-in `View` / `Text` /
  `Button` render through fixed paths in `render::render_tree`;
  `WebRendererRegistry` keyed by `type_name` dispatches `NodeKind::Custom`
  to downstream-registered `CustomWebRenderable` implementations (#51)
- `mkui-web::high_level::fire_action_global` now **captures** the
  `RuntimeCtx` returned by `ActionRegistry::fire` and routes its
  `dirty` bit + `RequestRedraw` signals back to the tree (Codex
  round-8 P1: the round-7 PR dropped the ctx, silently breaking the
  substrate's redraw contract) (#51)
- `mkui-console` walks `AppTree` instead of the legacy
  `Vec<Box<dyn Component>>` shape. Actions fire through the runtime's
  `ActionRegistry` by id rather than via `Rc<dyn Fn()>` pointers, and
  the Enter/Space handler propagates the resulting `RuntimeCtx` dirty
  bit to the tree + rebuilds the layout so structural changes surface
  immediately (Codex round-8 P1 fix mirrors web's) (#51)
- `mkui-native` `NativeScene::collect` takes an `&AppTree` so the
  future wgpu bridge consumes the same shape as every other backend.
  Scope: this is the same one-line API rewire applied to every backend
  (web/console/wgpu); the broader `mkui-native` cleanup Codex round-7
  Q8 deferred is **not** touched here (#51)
- **`mkui-c` full rewrite** — flat `add_view` / `add_text` / `add_button`
  replaced by handle-based nested API: `mkui_app_view_child`,
  `mkui_app_text_child`, `mkui_app_button_child`,
  `mkui_app_register_callback`. New `MkuiNodeId` / `MkuiActionId` opaque
  handles (each carries `index` + `generation`). Every `unsafe` block
  carries a `// SAFETY:` annotation (audit Phase 1.1 fold-in). Each
  child constructor now validates `tree.get(parent).is_some()` before
  the runtime's `assert!`-on-invalid-parent path — a panic across
  `extern "C"` is undefined behaviour (Codex round-8 P1 fix) (#51)
- **`mkui-py` full rewrite** — flat `add_view` / `add_text` /
  `add_button` replaced by handle-based nested API on `App`:
  `app.view_child(parent, class)`, `app.button_child(parent, label,
  variant, class, callback_id)`. New `PyNodeId` / `PyActionId` classes.
  Stale parent handles surface as `PyValueError` instead of panicking
  across the PyO3 boundary (Codex round-8 P1 fix) (#51)
- `mkui-c/build.rs` now writes the cbindgen output to the **checked-in**
  `crates/mkui-c/include/mkui_c.h` (not just `target/include/...`), and
  cbindgen generation failure is fatal — drift between source and
  generated header surfaces at build time, not at downstream link time.
  Local-dev `MKUI_C_SKIP_CBINDGEN=1` and `DOCS_RS=1` opt-outs documented
  (Codex round-8 P2 follow-up on audit Phase 2 Task 9) (#51)
- `pyo3` 0.22 → 0.28.3 (unblocks Python 3.14; audit Phase 5 Task 24).
  Migrated to `Bound`-based API + `#[pyclass(unsendable)]` for the
  single-threaded runtime invariant (#51)
- `cbindgen` 0.26 → 0.29.2 (clears `atty` + `clap 3` + `bitflags 1` +
  `syn 1` transitive duplicates from the workspace dep graph). Replaces
  `mkui-c/build.rs`'s manual `cbindgen.toml` bypass with a real
  `cbindgen::Builder` invocation (audit Phase 2 Task 9 fold-in) (#51)
- `mkui-c` re-enters CI build-release + clippy gates — the handle-based
  rewrite + `// SAFETY:` annotations clear `not_unsafe_ptr_arg_deref` by
  design (#51)
- C and C++ examples + `bindings/cpp/mkui.hpp` rewritten for the new
  handle-based API. The C++ wrapper now includes the cbindgen-generated
  `mkui_c.h` directly (rather than hand-maintaining its own forward
  declarations, which drifted in v0.4.x and was Codex round-8 P2). New
  `mkui::App::registerCallback(std::function<void()>)` wraps the C
  callback table in a typed C++ surface (#51)
- README.md / bindings/README.md / per-example READMEs updated to show
  the new handle-based API in every quick-start snippet. The pre-Sprint-4
  flat `mkui_app_add_*` / `addView` / `addText` shapes are documented
  as removed; v0.4.x is the last release to ship them (#51)
- ADR 0005 added to `docs/architecture/` documenting the runtime crate.
  Does **not** supersede ADR 0001 — runtime is the contract-implementation
  layer, `mkui-core` remains the contract crate (#51)

### Removed
- **Breaking**: `mkui_web::ThemeSelector` re-export removed. The v0.4.x
  type implemented `WebRenderable` directly, which the substrate
  rewrite obsoleted. Restoring it as a real component lowering through
  `NodeKind::Custom` is Sprint 6+ scope alongside the shadcn theme
  picker. Downstream code should pin to v0.4.1 or build its own theme
  picker via `View` + `Button` + an action (#51)

### Tooling
- `cbindgen 0.29.2` upgrade prunes 3 of 4 advisory ignores from
  `deny.toml` / `.cargo/audit.toml` (`atty` / `paste` / `PyO3 0.22`
  cluster) — only the safer-ffi-via-`paste` ignore remains until the
  upstream releases an audit-clean revision (#51)
- `mkui-py` CI status: the main workspace `clippy` / `test` /
  `build-release` jobs still exclude `mkui-py`. The dedicated
  `mkui-py-parity` job covers the load-bearing snapshot equality
  assertion; full re-merge into the main jobs (rmkui-py participating
  in `cargo clippy --workspace`) is tracked as a Sprint 5
  follow-up — link-time PyO3 wiring on the macOS+Windows matrix
  needs `maturin develop` -shaped setup the workspace jobs do not
  provide today (#51)

## [0.4.1] — 2026-05-23

### Added
- CI hardening: `--locked` enforcement on every cargo invocation, `cargo test --doc`,
  `cargo deny check`, `cargo audit`, `rust-version = "1.84"` MSRV declaration (#36)
- `#![forbid(unsafe_code)]` on 7 Rust-only crates (#37)
- `#[non_exhaustive]` on 17 growing public enums across mkui-core, mkui-text, mkui-wgpu (#37)
- `docs/architecture/` with 4 ADRs documenting current architecture (#45)
- `CHANGELOG.md` at the workspace root, retroactively covering v0.1.0 through v0.4.1 (#46)

### Changed
- `MkuiError` migrated to `#[derive(thiserror::Error)]` with `#[from]` impls for
  `std::io::Error`, `mkui_text::TextError`, and (cfg-gated) `JsValue` (#38)
- `mkui_text::TextError` migrated to `#[derive(thiserror::Error)]` (#38)
- `mkui-text/Cargo.toml` adds `thiserror` as a deliberate exception to the
  zero-external-deps stance — the only Sprint-2-era external dep in mkui-text (#38)
- `ColorTheme::all()` now returns `&'static [ColorTheme]` (was `Vec`) (#37)
- `WebApp` caches the active theme class instead of recomputing per render (#37)
- Bridge `mkui/src/lib.rs` error conversions use `?` + `#[from]` chains instead of
  lossy `format!("{:?}", e).into()` paths (#38)
- README rewritten to reflect v0.4.0/v0.4.1 reality, including mkui-wgpu + mkui-text,
  the wgpu HUD pipeline, broken-on-Python-3.14 disclaimer, and dropped v0.2.0 framing (#7)

### Removed
- Workspace `[dependencies]` entries for `derive_more`, `tracing`, `tracing-subscriber`
  (all verified unused at sprint open) (#37)

## [0.4.0] — 2026-05-22

### Added
- `mkui-text` crate with `TextSystem` trait + `BitmapTextSystem` (5×7 ASCII bitmap
  prototype ported from upstream reference). Zero external text-stack deps (#19)
- `mkui-wgpu` 2D HUD rendering pipeline — real `wgpu::Surface` + MSAA picker +
  HUD pipeline, ported from a production reference renderer (3D scene / shadow / SSAO /
  selection outline / accumulator passes deliberately dropped from the port) (#20)
- `mkui-wgpu::App` winit `ApplicationHandler` shell — `Mkui::run()` opens a window
  via `Mkui::with_scene(scene).run()` in two lines (#20)
- `examples/native-window/` — minimal renderer smoke: clear color + single quad (#20)
- shadcn-aligned `Badge` (6 variants: Default, Destructive, Outline, Secondary, Ghost, Link)
  + `Dot` (status-color variants + halo + animation modifiers) (#21)

### Changed
- `mkui-wgpu` tessellation now delegates text glyph data to the `TextSystem` trait
  via `Arc<dyn TextSystem>` instead of inline bitmap function (#19 + #20)

### Fixed
- All 8 pre-existing `mkui-core` clippy errors (Default impls on three builders,
  `StyleClass::add` → `StyleClass::push_class`, `inherent_to_string` → `Display`,
  `ColorTheme::from_str` inherent → `FromStr` impl) (#18)
- `mkui-c/build.rs:5` unused `crate_dir` variable (#26)
- `mkui-wgpu` clippy debt: 19 doc-overindent + 4 field-reassign-with-default + 1
  too-many-args errors resolved (#25)
- Workspace `cargo fmt --all` drift swept (#27)

### Tooling
- `.github/workflows/ci.yml` introduced with fmt + clippy + test + build-release jobs;
  CI now gates every PR. Phased rollout: `clippy` + `build-release` initially commented
  out behind `BLOCKED-BY:` markers, uncommented in #31 after #18 + #25 + #26 cleared
  the pre-existing debt (#17, #31).

## [0.3.0] — 2026-05-20

### Added
- `mkui-wgpu` crate with scene primitives, theme tokens (cva-style ButtonVariant/Size/State),
  declarative builders (`UiBuilder<T>`, `NumberRow`, `ListRow`), and tessellation pipeline
  — upstreamed from the predecessor HUD crate's domain-neutral subset (#12)
- `mkui-console` real component tree renderer replacing the prior closed-set showcase
  path; `TextVariant`-driven Line styling (#13)
- `mkui-web` extensible component registry (`WebRendererRegistry`) replacing the prior
  closed-set downcast list — custom components can register render functions without
  patching mkui-web (#14)
- Three new test suites covering mkui-core component construction, mkui-web smoke,
  and bridge no-backend (#16)

### Changed
- `mkui-web`, `mkui-console`, `mkui-wgpu` aligned to the same 5-module template
  (`app` / `renderer` / `components` / `high_level` / `prelude`) (#15)

## [0.2.0] — 2026-05-12

### Added
- Workspace initial layout: `mkui-core`, `mkui-web`, `mkui-console`, `mkui-native`,
  `mkui-rsx`, `mkui-c`, `mkui-py`, `mkui` (bridge). Shared component contract via
  `mkui-core` (#1, #11)

## [0.1.0]

Initial commit.

---

## Format conventions

- **Versions** in `[major.minor.patch]` form, with date in ISO 8601 (YYYY-MM-DD).
- **Sections** within a version: Added / Changed / Deprecated / Removed / Fixed / Security
  / Tooling. Use only the sections that have entries.
- **References** to PRs/issues use `#N` after each bullet for trackability.
- **Pre-1.0 versioning**: breaking changes can land on minor bumps (v0.X.Y → v0.X+1.0).
  Once v1.0 ships, the project switches to strict SemVer.
