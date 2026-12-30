//! Scene-emitting UI components for mikui-graphics.
//! Components are small free functions that append primitives to a `Scene`.
//!
//! The surface mirrors [`miklabs/ui`] (`mikui-core::components`) and
//! [shadcn/ui]: every view is composed from `Card`, `Button`, `TextField`,
//! `Slider`, `Toggle`, `ChipGroup`, `SegmentedSelect`, `Scrollbar`, `Swatch`,
//! `Label`, `Text`. Each component takes a `variant` and a `size` and
//! resolves concrete colors through [`WgpuTheme`](crate::theme::WgpuTheme) —
//! the same cva-style shape shadcn uses for its `ButtonVariant` /
//! `ButtonSize`. State (`ButtonState::Idle` / `Active`) is orthogonal to
//! variant and supplied per-frame, because the underlying renderer is
//! immediate-mode and does not retain a component tree between frames.
//! `button`/`button_with`'s `disabled` / `focused` flags (#186) follow the
//! same per-frame, caller-supplied contract.
//!
//! Each component is a free function that mutates a `&mut Scene`, consuming a
//! [`WgpuTheme`](crate::theme::WgpuTheme) for style resolution. Components
//! compose: pass the result of one into another (e.g. [`panel`] returns the
//! inner rect for child placement). Related functions are grouped per file:
//!
//! - **primitives** — [`panel`] / [`titled_panel`] / [`glass_panel`], [`label`],
//!   [`button_with`].
//!   These take pre-resolved `PanelStyle` / `ButtonStyle` values and are the
//!   escape hatch when a caller needs a one-off style that isn't in the theme.
//! - **variant-driven widgets** — [`card`], [`button`], [`text_field`],
//!   [`text_field_editable`], [`slider`], [`slider_with_label`], [`toggle`],
//!   [`progress_bar`], [`chip_group`], [`segmented_select`], [`scrollbar`],
//!   [`scroll_area`], [`swatch`], [`heading`], [`text`], [`info_list`],
//!   [`toast_stack`], [`toast_history`], [`dialog`], [`titled_dialog`].
//!   Each takes a variant / size / state and pulls concrete colors from
//!   the theme. This is the layer view code calls.
//! - **atoms** — [`badge`], [`counter_chip`], [`tooltip`],
//!   [`popover`]. Self-contained shadcn-aligned signals. `tooltip`
//!   additionally needs caller-owned hover/focus state
//!   ([`crate::tooltip::TooltipState`]) to decide visibility — see that
//!   module and `components::tooltip`'s docs (#192). `popover` is built
//!   entirely from the shared overlay contract (#271,
//!   [`mikui_core::overlay`]): [`popover_rect`] shares `tooltip_rect`'s
//!   placement primitive, and open/close is the caller's
//!   [`mikui_core::overlay::PopoverState`] plus
//!   [`crate::input_router::InputRouter::push_overlay`] — see
//!   `components::popover`'s docs. A dropdown/select/combobox
//!   (`mikui_core::headless::Dropdown`/`Select`/`Combobox`) layers
//!   [`OverlayBinding`] on top of that same `push_overlay`/`pop_overlay`
//!   pair, to keep the headless state's own open/closed flag and the
//!   router's stack entry for it from going out of sync in either
//!   direction — see `components::overlay_binding`'s docs. Painting one
//!   is [`menu_rows`]: the same panel chrome placed at the same
//!   `popover_rect`, plus one row per [`MenuRow`] — see
//!   `components::menu`'s docs.
//!
//! Built-in components registered with `WgpuRendererRegistry` (see `bridge.rs`)
//! cover the shadcn-aligned atoms; custom components register via
//! `WgpuRenderable::render` (see `bridge::WgpuRenderable`).
//!
//! ## Keyboard/gamepad operability (#190)
//!
//! [`toggle`], [`slider`]/[`slider_with_label`], and [`chip_group`]/
//! [`segmented_select`] are pure render functions — they take whatever
//! `checked`/`fraction`/`selected` the caller holds this frame and draw it,
//! same as every other widget here. The actual keyboard/gamepad-driven state
//! transitions live in [`mikui_core::headless`] (`Toggle`, `Slider`,
//! `SegmentedSelect`): identical logic across every backend, which a future
//! gamepad-button mapping (#203) also calls into. See each module's doc
//! comment for the paired headless type.
//!
//! [shadcn/ui]: https://ui.shadcn.com/
//! [`miklabs/ui`]: https://github.com/mikbry/ui

pub(crate) mod accordion;
mod alert;
mod badge;
pub(crate) mod badge_nova;
mod breadcrumb;
mod button;
mod calendar;
mod card;
mod carousel;
mod checkbox;
mod chip_group;
pub(crate) mod choice_card;
mod collection;
mod counter_chip;
mod dialog;
pub(crate) mod kbd;
pub(crate) mod toggle_group;
pub(crate) use dialog::backdrop as dialog_backdrop;
mod dropdown_panel;
pub(crate) mod hover;
mod image;
mod info_list;
mod input_otp;
mod menu;
pub(crate) mod navigation_menu;
// `InputRouter` itself is native-only (#271's `OverlayBinding` has no
// reason to exist on `wasm32` — `mikui-web`'s own overlay-sync glue is a
// separate module, not this one).
pub(crate) mod chart;
#[cfg(any(native_shell, target_arch = "wasm32"))]
pub(crate) mod combobox;
#[cfg(not(target_arch = "wasm32"))]
mod overlay_binding;
mod panel;
mod popover;
pub(crate) mod progress_bar;
mod radio_group;
pub(crate) mod resizable;
mod rounded_chrome;

#[cfg(test)]
pub(crate) mod input_toast_chrome_tests;
mod scroll_area;
mod scrollbar;
mod segmented_select;
pub(crate) mod select;
pub(crate) mod skeleton;
// `pub(crate)`, not private: `walker.rs`'s own test for the real `Card`
// node's elevation shadow (#481) needs `shadow::layer_count_for` to compute
// the expected path count, and `walker` is a sibling of `components`, not a
// descendant, so a private `mod shadow` would be out of its reach.
pub(crate) mod shadow;
mod slider;
pub(crate) mod spinner;
mod swatch;
mod text;
mod text_field;
mod textarea;
mod toast;
pub(crate) mod toggle;
mod tooltip;
pub(crate) mod underline;

pub(crate) use alert::paint_alert_container;
pub use alert::{alert, AlertVariant};
pub use badge::badge;
pub use breadcrumb::breadcrumb;
pub use button::{button, button_with, ButtonRegions, MIN_TOUCH_TARGET_PX};
pub use calendar::{calendar, CalendarControl, CalendarDayRegion, CalendarRegions};
pub use carousel::{carousel, CarouselControl, CarouselRegions};
pub(crate) use input_otp::input_otp_in;
pub use input_otp::{input_otp, SLOT_GAP_PX as INPUT_OTP_SLOT_GAP_PX};
pub use navigation_menu::WgpuNavigationMenu;
// Crate-private: `walker::render_text_field` dims its own disabled chrome
// by this same nominal factor (#245/#270) — unaffected by #506's
// sRGB-correct `disabled_dim` used by buttons and retained sliders.
pub(crate) use button::DISABLED_ALPHA_FACTOR;
// Crate-private: `walker::render_button` reuses the exact same disabled-dim
// helper `components::button::button_with` applies (#506), instead of a
// second, independently-drifting copy of the correction.
pub(crate) use button::disabled_dim;
// Crate-private: `walker::render_button` resolves its border through this
// instead of a bare `disabled_dim` call (#533) — see that function's own
// doc for why the border needs its own, non-`slug`/`slug`-forked path.
pub(crate) use button::disabled_stroke_color;
pub(crate) use button::StrokeDrawShape;
// Crate-private: `walker::render_button` (#533 review round 2) reuses this
// exact nominal alpha — shadcn's own `disabled:opacity-50` — for the
// `SrgbDirect`-blend-space group-opacity trick (see that function's own
// doc), instead of a second, independently-drifting `0.5` literal.
pub(crate) use button::DISABLED_CSS_ALPHA_FACTOR;
// Crate-private: `walker::render_card`/`render_view` need this to keep
// `WgpuRenderCtx::current_background` (#506 review round 5) opaque at
// every ancestor transition — a Card's own fill is itself translucent in
// the default dark theme, so composing it over the *inherited* ambient
// background (rather than using its raw `(r, g, b)`) is the same
// backdrop-resolution step `disabled_dim` itself needs.
pub(crate) use button::composite_over;
// Public: `WalkOptions::blend_space`/`WgpuRenderCtx::blend_space` (#506
// review round 8) are themselves public fields, so this enum — which
// space `composite_over`/`disabled_dim` must blend in to match the render
// pipeline painting this frame — has to be at least as visible.
pub use button::BlendSpace;
// Crate-private: `walker::render_text_field` paints its own additive
// focus-ring halo with the exact same shape/alpha convention
// `walker::render_button` already uses via `emit_focus_ring` (#480).
pub(crate) use button::{
    clipped_button_box, emit_focus_ring, emit_focus_ring_with_radii, emit_inset_focus_ring,
    emit_ring, halo_color,
};
pub(crate) use button::{FOCUS_RING_HALO_ALPHA, FOCUS_RING_HALO_WIDTH_PX};
pub use card::card;
#[cfg(feature = "slug")]
pub use checkbox::checkbox_check_mark;
pub use checkbox::{checkbox, CheckboxRegions};
pub use chip_group::chip_group;
pub use collection::{
    collection_card, collection_grid, CollectionCard, CollectionCardState, CollectionGridLayout,
};
pub use counter_chip::{counter_chip, CounterChipRegions};
pub use dialog::{dialog, titled_dialog};
pub use dropdown_panel::{dropdown_panel, dropdown_panel_size, DropdownPanelRow};
pub use image::{fit_uv, image};
pub use info_list::info_list;
#[cfg(native_shell)]
pub(crate) use menu::menu_row_height;
pub use menu::{menu_rows, MenuRow};
#[cfg(not(target_arch = "wasm32"))]
pub use overlay_binding::{OverlayBinding, RouteDismissal};
pub use panel::{glass_panel, glass_panel_with_exterior_halo, panel, titled_panel};
pub use popover::{popover, popover_rect};
pub use progress_bar::progress_bar;
pub use radio_group::{
    radio_group, DEFAULT_ROW_HEIGHT_PX as RADIO_GROUP_ROW_HEIGHT_PX,
    DEFAULT_WIDTH_PX as RADIO_GROUP_WIDTH_PX,
};
pub use resizable::{ResizableRegions, WgpuResizable};
#[doc(hidden)]
pub use scroll_area::BarAxis;
#[doc(hidden)]
pub use scroll_area::{forget_painted_scroll_areas, painted_scroll_areas, painted_scroll_bars};
pub(crate) use scroll_area::{paint_bar, AreaBar, LaidBar};
pub use scroll_area::{scroll_area, scroll_area_regions, ScrollAreaRegions, ScrollAreaViewport};
pub use scrollbar::scrollbar;
pub(crate) use segmented_select::segmented_select_quads;
pub use segmented_select::{
    segmented_select, DEFAULT_HEIGHT_PX as SEGMENTED_SELECT_HEIGHT_PX,
    SEGMENT_WIDTH_PX as SEGMENTED_SELECT_SEGMENT_WIDTH_PX,
};
pub use select::{
    select, DEFAULT_OPTION_ROW_HEIGHT_PX as SELECT_OPTION_ROW_HEIGHT_PX,
    DEFAULT_TRIGGER_HEIGHT_PX as SELECT_TRIGGER_HEIGHT_PX, DEFAULT_WIDTH_PX as SELECT_WIDTH_PX,
};
pub use skeleton::skeleton;
pub use slider::{
    fraction_at as slider_fraction_at, slider, slider_with_label, SliderRegions,
    DEFAULT_HEIGHT_PX as SLIDER_HEIGHT_PX, DEFAULT_TRACK_HEIGHT_PX as SLIDER_TRACK_HEIGHT_PX,
    DEFAULT_WIDTH_PX as SLIDER_WIDTH_PX,
};
pub(crate) use slider::{paint_slider, retained_geometry as slider_geometry};
pub use swatch::swatch;
pub use text::{heading, label, text};
pub use text_field::line_left;
pub(crate) use text_field::{
    byte_index_for_char, field_label, line_spec, nearest_caret_column, text_field_with_edges,
};
pub use text_field::{
    caret_for_x, text_field, text_field_editable, word_click_byte_at_x, word_range_at,
};
#[cfg(target_os = "macos")]
pub(crate) use text_field::{field_text_rect, shown_x};
pub(crate) use textarea::textarea_composing;
pub use textarea::{
    byte_offset_for_line_and_column, scroll_offset_x as textarea_scroll_offset_x,
    scroll_offset_y as textarea_scroll_offset_y, textarea, DEFAULT_WIDTH_PX as TEXTAREA_WIDTH_PX,
};
pub(crate) use textarea::{caret_scroll_x as textarea_caret_scroll_x, line_origin_x};
#[cfg(native_shell)]
pub(crate) use toast::toast_rows;
pub use toast::{toast_history, toast_stack};
pub(crate) use toggle::{measure_label_width, toggle_label, ToggleMetrics};
pub use toggle::{
    toggle, toggle_state, toggle_with_label, ToggleRegions, ToggleState, TOGGLE_LABEL_GAP_PX,
};
pub use tooltip::{tooltip, tooltip_rect, TooltipPlacement, TOOLTIP_GAP_PX};
