#![forbid(unsafe_code)]
//! # mikui-core — shared component contract for every mikui backend
//!
//! `mikui-core` is the *contract crate* of the mikui workspace. It owns the
//! types every backend agrees on:
//!
//! - **Components** ([`components::Component`], [`components::View`],
//!   [`components::Text`], [`components::Button`], [`components::Card`],
//!   [`components::Image`], [`components::ScrollArea`]) — the renderable
//!   tree.
//! - **Headless logic** ([`headless`]) — state, events, and a11y helpers for
//!   interactive components that are identical across backends.
//! - **Theme contracts** ([`theme::Theme`], [`theme::ThemeMode`],
//!   [`theme::ColorTheme`]) — backend-agnostic theme values.
//! - **Layout contracts** ([`layout::Layout`], [`layout::FlexDirection`], ...)
//!   — abstract flex layout primitives.
//! - **Input contracts** ([`input::InputEvent`], [`input::Key`], ...) — the
//!   normalized event stream every backend feeds into headless components.
//!   [`input::Routed`] is the shared consumed/ignored vocabulary a
//!   backend's embedding-host input router reports per event (ADR 0011).
//! - **Style classes** ([`style::StyleClass`]) — the utility-class string
//!   format shared by every backend.
//! - **Error types** ([`error::MikuiError`]).
//! - **Application and window** ([`application::Application`],
//!   [`application::Window`]) — the shared state, each window's own tree and
//!   interaction state, and the run loop over a platform (ADR 0022).
//! - **State and tasks** ([`state::State`], [`state::Scope`],
//!   [`state::Task`], [`state::Remote`]) — typed values with an owner, async
//!   work that stops with it, and changes sent from other threads (ADR 0026).
//! - **Platform services** ([`platform::Platform`]) — the contract each
//!   environment implements for windows, the event loop, cross-thread wake,
//!   clipboard and the other services, so mikui touches no platform API
//!   itself. [`platform::TestPlatform`] implements it without a window system.
//!   [`platform::PlatformHost`] (clipboard and share only) stays until the
//!   last host is ported.
//! - **Animation primitive** ([`animation::Animation`], [`animation::advance`])
//!   — a backend-agnostic state-transition value type + pure per-tick
//!   driver (#425), re-exported from `mikui-runtime` the same way
//!   [`style::StyleClass`] is.
//! - **Overlay contract** ([`overlay::OverlayStack`], [`overlay::place_anchored`])
//!   — the shared layering, dismissal, and anchored-placement primitives
//!   every overlay-style surface (dialog, popover, dropdown, select,
//!   combobox) builds on, instead of each reinventing its own (#271). Its
//!   own small [`geometry::Rect`]/[`geometry::Point`]/[`geometry::Size`]
//!   mirror `mikui-layout`'s, for the same reason: no renderer-crate
//!   dependency here.
//!
//! ## What does *not* belong here
//!
//! `mikui-core` deliberately avoids depending on `wasm-bindgen`, `web-sys`,
//! `crossterm`, `wgpu`, or any other backend-facing crate. The
//! whole point of the contract crate is that each backend
//! (`mikui-web`, `mikui-console`, `mikui-graphics`, ...) can compile against the
//! same model without pulling the others in.
//!
//! Rendering logic, terminal styles, DOM construction, and GPU scene
//! plumbing live in their respective backend crates. If you find yourself
//! reaching for a backend type while editing `mikui-core`, that is the cue to
//! move the code out of core.

pub mod animation;
pub mod application;
pub mod components;
pub mod error;
pub mod event;
pub mod geometry;
pub mod headless;
pub mod image;
pub mod input;
pub mod interaction;
pub mod layout;
pub mod menu_conformance;
#[doc(hidden)]
pub mod origin;
pub mod overlay;
pub mod platform;
pub mod state;
pub mod style;
pub mod text_access;
#[doc(hidden)]
pub mod text_input_cases;
pub mod text_selection;
pub mod theme;
mod views;
pub mod world_anchor;

pub mod prelude {
    pub use crate::components::conversation::*;
    // Components (high-level cross-platform components)
    pub use crate::components::{
        Accordion, AccordionItem, Alert, AlertDialog, AlertVariant, AspectRatio, Avatar, Badge,
        BadgeSize, BadgeVariant, Breadcrumb, Button, ButtonGroup, ButtonGroupOrientation, Card,
        Chart, Checkbox, Collapsible, Combobox as ComboboxComponent, Command, Component,
        ContextMenu, DirectionProvider, Empty, Field, FieldControl, FieldGroup, FieldOrientation,
        FieldSet, Form, HoverCard, Icon, IconColor, IconLabel, IconStatus, Image, ImageFit,
        ImageSource, InputGroup, InputGroupAlign, InputOtp, InputOtpKey, Item, ItemGroup,
        ItemMedia, ItemSize, ItemVariant, Kbd, KbdGroup, Label, MenuList, Menubar, MenubarMenu,
        MenubarSelection, Mikui, Pagination, Popover, Progress, RadioGroup, ScrollArea,
        SegmentedSelect, Select as SelectComponent, SelectOption, Separator, SeparatorOrientation,
        Skeleton, Slider, Spinner, Switch, SwitchSize, Table, TableCell, TableRow, Tabs, Text,
        TextField, Textarea, TextureHandle, Toggle, ToggleGroup, ToggleGroupItem, Tooltip, View,
    };

    // Image decode support (#196) — `ImageDecodeError` is the fallible half
    // of `Image::from_encoded`'s contract.
    pub use crate::image::ImageDecodeError;

    // Headless components (logic-only, no rendering)
    pub use crate::headless::data_table::{DataTable, DataTableRow, PageSelection, TableSort};
    pub use crate::headless::{
        pagination_items, Accordion as HeadlessAccordion, AccordionBuilder,
        Button as HeadlessButton, ButtonBuilder, ButtonSize, ButtonVariant,
        Carousel as HeadlessCarousel, CarouselBuilder, CarouselEvent, CarouselOrientation,
        CarouselState, ChartCurve, ChartData, ChartError, ChartKind, ChartSelection, ChartSeries,
        Checkbox as HeadlessCheckbox, CheckboxBuilder, Combobox, ComboboxBuilder, Dialog,
        DialogCloseReason, DialogCloseRequest, DialogClosed, DialogOpenReason, DialogOpened,
        Drawer, DrawerDrag, DrawerDragSettled, Dropdown, DropdownBuilder, Focusable,
        InputOtp as HeadlessInputOtp, KeyboardInteractable, MenuList as HeadlessMenuList,
        MenuListBuilder, MenuListItem, Menubar as HeadlessMenubar, MenubarFocus, MenubarKeyResult,
        NavigationItem, NavigationKey, NavigationLayout, NavigationLink, NavigationMenu,
        NavigationOutcome, NavigationTarget, PaginationItem, PanelLimits,
        RadioGroup as HeadlessRadioGroup, RadioGroupBuilder, Resizable, ResizableError,
        ResizableOrientation, SegmentedSelect as HeadlessSegmentedSelect, SegmentedSelectBuilder,
        Select, Select as HeadlessSelect, SelectBuilder, Sheet, Sidebar, SidebarMode, SidebarSide,
        Slider as HeadlessSlider, SliderBuilder, Tabs as HeadlessTabs, TabsBuilder,
        Text as HeadlessText, TextAlign, TextBuilder, TextEditState, TextVariant, TextWeight,
        TextareaEditState, Toggle as HeadlessToggle, ToggleBuilder, ToggleGroupMode,
        ToggleGroupState, ToggleItemState, TooltipState,
    };

    // Overlay contract (#271) — shared layering/dismissal + anchored
    // placement. See the `overlay` module doc.
    pub use crate::overlay::{
        place_anchored, Anchor, DismissOn, OverlayEntry, OverlayStack, PopoverState, Side,
    };

    // Cross-backend composed-menu conformance script (#271) — see the
    // `menu_conformance` module doc.
    pub use crate::menu_conformance::{
        run_menu_conformance, MenuFocus, MenuHarness, MenuObservation,
    };

    // Error handling
    pub use crate::error::MikuiError;

    // Platform services (clipboard, native share) — see `platform` module docs.
    pub use crate::platform::{NoopPlatformHost, PlatformHost, ShareRequest};

    // Animation primitive (#425) — see `animation` module docs.
    pub use crate::animation::{
        advance, advance_decorative, caret_blink, caret_visible, ease_in_quad, ease_out_quad,
        linear, reduced_motion, set_reduced_motion, Animation, Easing, CARET_BLINK_HALF_PERIOD_MS,
    };

    // Other modules
    pub use crate::event::*;
    pub use crate::geometry::*;
    pub use crate::input::*;
    pub use crate::layout::*;
    pub use crate::state::ComponentState;
    pub use crate::style::*;
    pub use crate::theme::*;
}
