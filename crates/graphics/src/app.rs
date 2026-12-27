//! Winit `ApplicationHandler` shell that drives the mikui-graphics renderer.
//!
//! Sprint 5 (issue #56): the app shell now drives the
//! [`mikui_runtime::AppTree`] declarative path end-to-end. On each frame
//! it walks the tree into a `Scene`, hands the scene to the renderer,
//! and routes pointer input through the per-frame hit-test vector. The
//! `Scene`-only constructor (`WgpuApp::new`) is retained as the
//! low-level escape hatch — see [`crate::Mikui::with_scene`] and ADR
//! 0006 §"`with_scene` as the retained low-level escape hatch".

// #569: previously native-only (`not(wasm32)`-gated) — `theme_toggle_requested`
// and its setter/getter below use `Cell` unconditionally, matching
// `platform_host`/`theme_toggle_enabled`'s own "not cfg-gated" shape, so the
// import must be ungated too now.
use std::cell::Cell;
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

#[cfg(feature = "slug")]
use mikui_text::FontId;
use mikui_text::TextSystem;

use crate::bridge::WgpuRendererRegistry;
#[cfg(not(target_arch = "wasm32"))]
use crate::components::BlendSpace;
use crate::theme::WgpuTheme;
use crate::types::{Scene, Size};
#[cfg(not(target_arch = "wasm32"))]
use mikui_core::components::text_field::fire_action_reports;
#[cfg(not(target_arch = "wasm32"))]
use mikui_core::interaction::InteractionState;
use mikui_core::theme::ThemeMode;

#[cfg(not(target_arch = "wasm32"))]
#[path = "app_contrast.rs"]
mod contrast;
#[cfg(not(target_arch = "wasm32"))]
pub use contrast::{ContrastMode, ContrastPreference};

#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
#[path = "app_plain_font.rs"]
mod plain_font;
#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
pub use plain_font::{FontFaces, FontMode, FontPreference};

#[cfg(not(target_arch = "wasm32"))]
#[cfg(winit_shell)]
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow},
    window::{WindowAttributes, WindowId},
};

#[cfg(not(target_arch = "wasm32"))]
use crate::platform::{CursorIcon, Ime, MouseScrollDelta, Theme, Window};

#[cfg(not(target_arch = "wasm32"))]
use crate::platform::ElementState;
#[cfg(not(target_arch = "wasm32"))]
use crate::platform::MouseButton;
#[cfg(not(target_arch = "wasm32"))]
use crate::pointer::{left_button_state, KeyboardActivation, PointerCursor, PointerState};
#[cfg(not(target_arch = "wasm32"))]
use crate::render::{RenderOutcome, Renderer};
#[cfg(not(target_arch = "wasm32"))]
use crate::walker::{
    walk_app_tree_windowed_with_snapshot, HitTestEntry, NodeLayout, PreeditPaint, WalkCache,
    WalkOptions, WalkPaint, WalkSnapshot,
};
#[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
use crate::{
    bidi_text::GuardedBidiText,
    retained_label::{RetainedViewLabel, RetainedViewLabels, ViewLabelRequest},
};
#[cfg(not(target_arch = "wasm32"))]
use mikui_runtime::{ActionId, NodeId, NodeKind, RuntimeSignal};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod animation;
#[cfg(winit_shell)]
mod effects;
#[cfg(all(test, winit_shell))]
mod renderer_added_tests;
#[cfg(not(target_arch = "wasm32"))]
mod resizable;
#[cfg(not(target_arch = "wasm32"))]
mod retirement;
#[cfg(winit_shell)]
pub(crate) mod shell;
#[cfg(not(target_arch = "wasm32"))]
#[path = "app/text_selection.rs"]
mod text_pointer;

#[cfg(not(target_arch = "wasm32"))]
mod skipped_frames;
#[cfg(not(target_arch = "wasm32"))]
mod toast;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_owner_frame_tests.rs"]
mod owner_frame_tests;

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
mod appkit_accessibility;
#[cfg(all(test, target_os = "macos", feature = "appkit-host"))]
mod appkit_host_tests;
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
mod appkit_idle;
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
mod appkit_input;
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
pub use appkit_input::AppKitRetainedInput;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod combobox;
#[cfg(not(target_arch = "wasm32"))]
mod commands;
#[cfg(any(
    all(target_os = "macos", feature = "appkit-host"),
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility"),
    all(test, not(target_arch = "wasm32"))
))]
mod native_routes;
#[cfg(not(target_arch = "wasm32"))]
mod navigation_menu;
#[cfg(any(
    all(target_os = "macos", feature = "appkit-host"),
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility"),
    all(test, not(target_arch = "wasm32"))
))]
mod overlay_accessibility;
#[cfg(not(target_arch = "wasm32"))]
mod overlays;
#[cfg(not(target_arch = "wasm32"))]
mod sidebar;
#[cfg(not(target_arch = "wasm32"))]
mod tab;
// Windows and Linux take no writes yet; the module is theirs to use too.
#[cfg(any(
    all(target_os = "macos", feature = "appkit-host"),
    all(test, not(target_arch = "wasm32"))
))]
mod text_requests;
#[cfg(not(target_arch = "wasm32"))]
mod tree_binding;
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
pub use appkit_accessibility::{AppKitAccessibility, AppKitFrame};
#[cfg(any(
    all(target_os = "linux", feature = "linux-accessibility"),
    all(test, not(target_arch = "wasm32"))
))]
#[path = "app/linux_accessibility/mapping.rs"]
mod atspi_mapping;
#[cfg(all(target_os = "linux", feature = "linux-accessibility"))]
mod linux_accessibility;
#[cfg(any(
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility"),
    all(test, not(target_arch = "wasm32"))
))]
mod retained_accessibility;
#[cfg(all(target_os = "linux", feature = "linux-accessibility"))]
pub use linux_accessibility::LinuxAccessibility;
#[cfg(all(target_os = "windows", feature = "windows-accessibility"))]
mod windows_accessibility;
#[cfg(not(target_arch = "wasm32"))]
use crate::platform::{Key, KeyCode, PhysicalKey};
#[cfg(all(target_os = "windows", feature = "windows-accessibility"))]
pub use windows_accessibility::WindowsAccessibility;

#[cfg(not(target_arch = "wasm32"))]
mod context_menu;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod menubar;
#[cfg(not(target_arch = "wasm32"))]
mod popover;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_button_group_tests.rs"]
mod button_group_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_menu_list_tests.rs"]
mod menu_list_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_toggle_keyboard_tests.rs"]
mod toggle_keyboard_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_windowed_tab_tests.rs"]
mod windowed_tab_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_slider_chrome_tests.rs"]
mod slider_chrome_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_hit_transform_tests.rs"]
mod hit_transform_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app/interaction_store_tests.rs"]
mod interaction_store_tests;

// #1339: what assistive technology is given while an overlay is open.
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app/overlay_accessibility_tests.rs"]
mod overlay_accessibility_tests;

// #1206: select-all follows the logical key and the host's chord.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod select_all_tests;

#[cfg(all(winit_shell, target_os = "macos"))]
#[path = "macos_ime.rs"]
pub(crate) mod macos_ime;

// All native hosts publish the same live component state. A retained props
// update can leave the lowering-time role and status missing or out of date.
#[cfg(any(
    all(target_os = "macos", feature = "appkit-host"),
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility"),
    all(test, not(target_arch = "wasm32"))
))]
fn native_accessibility_tree(
    tree: &mikui_runtime::AppTree,
    walk: &WalkSnapshot,
    root: NodeId,
) -> mikui_a11y::AccessTree {
    use mikui_a11y::{compute_accessibility_subtree_with, ReadOnlyRange};
    use mikui_core::{components::progress, headless::progress_name};
    use mikui_runtime::{AccessRole, AccessSemantics};

    compute_accessibility_subtree_with(tree, &walk.layout, root, |node, semantics| {
        let NodeKind::Custom { type_name, props } = &node.kind else {
            return None;
        };
        if type_name != "progress" || !props.is_object() || !node.children.is_empty() {
            return None;
        }
        let state = progress::model(props);
        *semantics = AccessSemantics {
            role: AccessRole::ProgressBar,
            name: Some(progress_name(semantics.name.as_deref()).into()),
            description: Some(state.status()),
            disabled: semantics.disabled,
            ..Default::default()
        };
        Some(ReadOnlyRange {
            min: 0.0,
            max: state.max(),
            value: state.value(),
        })
    })
}

#[cfg(not(target_arch = "wasm32"))]
mod preedit;
#[cfg(not(target_arch = "wasm32"))]
use preedit::TextFieldPreedit;

/// The modifiers of a native shortcut chord.
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[derive(Clone, Copy, Default)]
struct AppKitChord {
    command: bool,
    control: bool,
    shift: bool,
    option: bool,
}

/// A physical left press can outlive its hit target, or be blocked before
/// arming one. Only a cancelled press owns an otherwise inert release.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default, PartialEq, Eq)]
enum LeftPress {
    #[default]
    Idle,
    Active,
    Cancelled,
}

#[cfg(not(target_arch = "wasm32"))]
mod hover_cards;
#[cfg(not(target_arch = "wasm32"))]
mod previews;

/// Real time, unless a test gives its own.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Default)]
struct Clock(Option<std::rc::Rc<dyn Fn() -> std::time::Instant>>);

#[cfg(not(target_arch = "wasm32"))]
impl Clock {
    fn now(&self) -> std::time::Instant {
        self.0
            .as_ref()
            .map_or_else(std::time::Instant::now, |read| read())
    }
}

/// Application shell. Owns the active scene + text system (for the
/// scene-only escape hatch path) and, when constructed via
/// [`WgpuApp::with_app_tree`], the runtime [`mikui_core::components::Mikui`]
/// + the [`WgpuRendererRegistry`] for custom-component dispatch.
///
/// Native targets additionally hold the `Renderer` state and the
/// per-frame hit-test buffer. Both are `Option` so the same struct shape
/// compiles on wasm consumers that don't pull in winit.
pub struct WgpuApp {
    /// The time every retained timer and deadline of this host reads.
    #[cfg(not(target_arch = "wasm32"))]
    clock: Clock,
    #[cfg(not(target_arch = "wasm32"))]
    comboboxes: combobox::Comboboxes,
    #[cfg(not(target_arch = "wasm32"))]
    navigation_menus: Vec<crate::components::navigation_menu::retained::mount::MountedMenu>,
    #[cfg(not(target_arch = "wasm32"))]
    /// Keep a cancelled navigation gesture's release from behaving like an outside click.
    navigation_pointer_press: bool,
    scene: Scene,
    #[cfg(not(target_arch = "wasm32"))]
    animations: animation::Animations,
    text_system: Arc<dyn TextSystem>,
    #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
    retained_view_labels: Option<ViewLabelRequest>,
    #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
    shaped_view_labels: Vec<(NodeId, GuardedBidiText)>,
    /// `FontId` component text should route through the Slug lane against
    /// (#311), or `None` to keep the bitmap lane — threaded into the native
    /// `Renderer` via [`Renderer::set_slug_font`] as soon as `resumed`
    /// constructs it. Carried alongside `text_system` rather than inferred
    /// from it: the renderer, not `WgpuApp`, owns the Slug/bitmap choice,
    /// and `text_system` alone doesn't say which registered face (if any)
    /// to prefer. `None` by default, so a plain `WgpuApp` stays on the
    /// bitmap lane until a caller (declaratively, via
    /// [`crate::Mikui::with_slug_font`]) opts a font in.
    #[cfg(feature = "slug")]
    slug_font_id: Option<FontId>,
    /// Bold-weight counterpart of `slug_font_id` (#434) — the registered
    /// face a `font-semibold`/`font-bold`-resolving
    /// [`crate::types::FontWeight::Bold`] run routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face. Threaded into the
    /// native `Renderer` via [`Renderer::set_slug_font_bold`] as soon as
    /// `resumed` constructs it, and into every per-frame `WalkOptions` so
    /// the walker measures against the same face the render pass paints
    /// with — same contract `slug_font_id` has. `None` by default. Set via
    /// [`WgpuApp::set_slug_font_id_bold`], declaratively via
    /// [`crate::Mikui::with_slug_font_weights`].
    #[cfg(feature = "slug")]
    slug_font_id_bold: Option<FontId>,
    /// Medium-weight counterpart of `slug_font_id` (#434) — the registered
    /// face a themed `Button` label (always
    /// [`crate::types::FontWeight::Medium`]) routes through, or `None` to
    /// fall back to `slug_font_id`'s own (regular) face. Same threading
    /// contract as `slug_font_id_bold`, via [`Renderer::set_slug_font_medium`]
    /// and [`WgpuApp::set_slug_font_id_medium`].
    #[cfg(feature = "slug")]
    slug_font_id_medium: Option<FontId>,
    #[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
    plain_font: Option<plain_font::Selection>,
    #[cfg(not(target_arch = "wasm32"))]
    contrast: Option<contrast::Selection>,
    theme: WgpuTheme,
    /// Which [`ThemeMode`] [`WgpuApp::theme`] is currently tracking (#555).
    /// `Light`/`Dark` are pinned — nothing but an explicit
    /// [`WgpuApp::set_theme`]/[`WgpuApp::set_theme_mode`]/
    /// [`WgpuApp::toggle_theme`] call changes `theme` while one of those
    /// is active. `System` instead follows the OS: resolved once at
    /// window creation from the real window's
    /// [`winit::window::Window::theme`], then kept in sync by
    /// `WindowEvent::ThemeChanged` for as long as `System` stays active.
    /// A direct `set_theme`/`toggle_theme` call leaves `System` (mirrors
    /// `mikui-web`'s `WebApp::set_theme_mode`'s own explicit-choice-wins
    /// contract), so the next OS change can't silently override a
    /// user's explicit pick.
    theme_mode: ThemeMode,
    /// System light/dark report from an owned host without a winit window.
    #[cfg(not(target_arch = "wasm32"))]
    host_system_dark: Option<bool>,
    /// Either a runtime tree (declarative path) or `None` (raw-scene
    /// escape hatch). When `Some`, `Renderer::render` is called against
    /// a tree-derived scene the app rebuilds per frame; when `None`, the
    /// original `scene` field is rendered verbatim.
    core: Option<Rc<RefCell<mikui_core::components::Mikui>>>,
    registry: Option<WgpuRendererRegistry>,
    #[cfg(not(target_arch = "wasm32"))]
    resizable_input: resizable::ResizableInput,
    #[cfg(not(target_arch = "wasm32"))]
    toasts: toast::RetainedToasts,
    #[cfg(not(target_arch = "wasm32"))]
    skipped_frames: skipped_frames::SkippedFrames,
    #[cfg(not(target_arch = "wasm32"))]
    surface_suspended: bool,
    #[cfg(not(target_arch = "wasm32"))]
    surface_occluded: bool,
    #[cfg(not(target_arch = "wasm32"))]
    surface_zero_sized: bool,
    /// Outlives every window in `state`, so a later one reuses its caches.
    #[cfg(not(target_arch = "wasm32"))]
    application_renderer: crate::render::ApplicationRenderer,
    #[cfg(not(target_arch = "wasm32"))]
    state: Option<WgpuAppState>,
    #[cfg(not(target_arch = "wasm32"))]
    window_title: String,
    #[cfg(not(target_arch = "wasm32"))]
    headless: bool,
    /// Most recent per-frame hit-test list. Replaced wholesale on each
    /// rebuild via [`crate::walker::walk_app_tree_cached`]'s `WalkOutput`;
    /// the input router reads this slice (no `&mut` is ever handed to a
    /// renderer or action closure).
    #[cfg(not(target_arch = "wasm32"))]
    hit_tests: Vec<HitTestEntry>,
    #[cfg(not(target_arch = "wasm32"))]
    menubars: menubar::Menubars,
    #[cfg(not(target_arch = "wasm32"))]
    context_popup: Option<context_menu::Popup>,
    /// The menus with `entries`. What the user checked in one outlives it.
    #[cfg(not(target_arch = "wasm32"))]
    rich_menus: crate::dropdowns::Dropdowns,
    #[cfg(not(target_arch = "wasm32"))]
    popovers: mikui_core::components::popover::Popovers,
    /// Most recent per-frame layout list (#388 review follow-up). Unlike
    /// `hit_tests`, `WalkOutput::layouts` is never scissor-filtered against
    /// an ancestor `ScrollArea`'s clip rect (see `render_scroll_area` in
    /// `walker.rs`) — it carries one real, always-translated-by-the-current-
    /// offset rect per built-in node regardless of whether that node is
    /// currently scrolled out of its `ScrollArea`'s viewport. Kept around so
    /// [`WgpuApp::scroll_into_view`] can compute how far a Tab-focused node
    /// sits outside its ancestor `ScrollArea`'s box without re-walking the
    /// tree. Replaced wholesale on each rebuild, same lifetime as `hit_tests`.
    #[cfg(not(target_arch = "wasm32"))]
    layouts: Vec<NodeLayout>,
    /// Per-subtree render cache (#229) backing [`WgpuApp::try_rebuild_scene_from_tree`].
    /// Lives for the whole app, not just one rebuild — see [`WalkCache`]'s
    /// own docs for what invalidates it (an `AppTree::epoch` bump, or a
    /// theme/viewport change).
    #[cfg(not(target_arch = "wasm32"))]
    walk_cache: WalkCache,
    /// The focused editor's painted caret, for the input method of a textarea.
    #[cfg(not(target_arch = "wasm32"))]
    caret_rect: Option<crate::types::Rect>,
    #[cfg(not(target_arch = "wasm32"))]
    pointer: PointerState,
    #[cfg(not(target_arch = "wasm32"))]
    left_press: LeftPress,
    /// True until the freshly-created window has produced its first
    /// successfully-`Drawn` frame. While set, a `Skipped` render outcome
    /// (surface not yet ready) reschedules another redraw instead of
    /// idling — otherwise the window stays blank-gray until the user
    /// resizes or interacts (#93 round-N+1).
    #[cfg(not(target_arch = "wasm32"))]
    first_paint_pending: bool,
    /// Remaining `Skipped`→retry reschedules allowed during first paint.
    /// Caps the retry loop so a genuinely occluded window doesn't spin
    /// redraws forever.
    #[cfg(not(target_arch = "wasm32"))]
    first_paint_skip_retries: u8,
    #[cfg(not(target_arch = "wasm32"))]
    presented_frame_count: u64,
    /// Resize-active redraw pump (#99). Armed to [`RESIZE_REDRAW_PUMP_TICKS`]
    /// on `Resized` + `ScaleFactorChanged`; `about_to_wait` requests redraws
    /// while armed, and successful `RenderOutcome::Drawn` frames decrement it
    /// until idle windows return to quiescence. Deliberately independent of
    /// the first-paint state machine — `RenderOutcome::Drawn` does NOT clear
    /// it (a drawn frame proves one frame presented, not that the live-resize
    /// gesture has gone quiet). See ADR 0006 §"Resize-active redraw pump".
    #[cfg(not(target_arch = "wasm32"))]
    resize_redraw_pending: u8,
    /// Monotonic frame counter, incremented once per `about_to_wait` tick
    /// (#101). Backs the active-resize-window guard
    /// ([`WgpuApp::in_active_resize_window`]) so the `CursorMoved` M2 bridge
    /// can be gated on a pump-state-independent timeout rather than the
    /// circular `resize_redraw_pending > 0` predicate (a drained pump would
    /// otherwise read as "not resizing" exactly when cursor-driven redraws
    /// are needed). Saturates rather than wraps — a window that never closes
    /// would take ~2 years at 60Hz to reach `u32::MAX`, well past any session.
    #[cfg(not(target_arch = "wasm32"))]
    frame_counter: u32,
    /// Frame index of the most recent resize arm (#101). `None` until the
    /// first `Resized` / `ScaleFactorChanged`; thereafter stamped to
    /// `frame_counter` on every arm. The active-resize window is open while
    /// `frame_counter - last_resize_frame < RESIZE_ACTIVE_WINDOW_FRAMES`.
    #[cfg(not(target_arch = "wasm32"))]
    last_resize_frame: Option<u32>,
    /// User-facing UI-scale (text/size) multiplier (#179), applied on top of
    /// the OS HiDPI `scale_factor` wherever a physical size is converted to
    /// the logical-pixel viewport the walker lays out against — see
    /// [`WgpuApp::set_ui_scale`] and ADR 0006 §"UI-scale setting". Not
    /// `cfg`-gated: it carries no winit dependency, so a future wasm/mobile
    /// host (#180) can read/write it even before that target gets its own
    /// resize plumbing.
    ui_scale: f32,
    #[cfg(not(target_arch = "wasm32"))]
    ime_target: Option<NodeId>,
    /// Outer `Some` queues a reset. The inner value is the next focused field.
    #[cfg(not(target_arch = "wasm32"))]
    pending_ime_target: Option<Option<NodeId>>,
    #[cfg(not(target_arch = "wasm32"))]
    ime_session_active: bool,
    #[cfg(not(target_arch = "wasm32"))]
    preedit: Option<TextFieldPreedit>,
    /// Compositions of a tree that was swapped out before they could end.
    #[cfg(not(target_arch = "wasm32"))]
    orphaned_compositions: Vec<(std::sync::Weak<()>, NodeId, Option<preedit::AreaState>)>,
    /// The real-OS-clipboard seam (#447) a focused `TextField`'s
    /// Ctrl/Cmd+C/X/V routes through, rather than this module calling an
    /// OS clipboard API inline — see
    /// [`mikui_core::platform::PlatformHost`]'s own module doc for why.
    ///
    /// `None` until [`WgpuApp::set_platform_host`] is called (a real
    /// clipboard is an embedding-host decision, same as
    /// [`WgpuApp::set_theme`]'s theme or [`WgpuApp::set_slug_font_id`]'s
    /// font — `mikui-graphics` ships no OS-touching implementation of its
    /// own) — deliberately **not**
    /// [`mikui_core::platform::NoopPlatformHost`]: that default always
    /// answers `copy_to_clipboard`/`paste_from_clipboard` with `Ok`,
    /// which (review follow-up on #447) would make
    /// [`WgpuApp::try_clipboard_shortcut`] treat every unconfigured
    /// `WgpuApp` as if it had a real, always-succeeding clipboard —
    /// Ctrl+X would delete the selection into a void, and Ctrl+V would
    /// paste an empty string over it, both silent data loss worse than
    /// this crate's pre-#447 Ctrl+C/X/V no-op. With no host configured,
    /// `try_clipboard_shortcut` returns `None` instead, so the key falls
    /// through to [`WgpuApp::apply_focused_text_field_key`]'s own #329
    /// unassigned-Ctrl-held-key guard and stays a true no-op.
    ///
    /// Not `cfg`-gated, matching `ui_scale` above: `PlatformHost` carries
    /// no winit dependency, even though today only the native
    /// (`cfg(not(wasm32))`) keyboard-handling methods below actually read
    /// it.
    platform_host: Option<Rc<dyn mikui_core::platform::PlatformHost>>,
    /// Set when a platform runs the window: what the code asks of the window
    /// is recorded there instead. See [`effects`].
    #[cfg(winit_shell)]
    outbox: Option<Rc<effects::Outbox>>,
    /// Opt-in F6 light/dark theme-toggle keybinding (#552) — `false` by
    /// default, matching `platform_host`/[`WgpuApp::set_theme`]'s own
    /// "the host decides, the library ships no default binding" shape.
    /// When enabled via [`WgpuApp::set_theme_toggle_enabled`], pressing F6
    /// swaps the active theme between [`WgpuTheme::default`] (light,
    /// #549) and [`WgpuTheme::dark`] via [`WgpuApp::toggle_theme`] — the
    /// native-window equivalent of `examples/shadcn-parity`'s own
    /// `set_canvas_theme` toggle. Not `cfg`-gated, matching `platform_host`
    /// above: the flag itself carries no winit dependency, even though
    /// only the native `WindowEvent::KeyboardInput` handling below reads
    /// it.
    theme_toggle_enabled: bool,
    /// Shared with a showcase's own visible theme-toggle button (#569) —
    /// a `Button::on_press` handler is a plain `Fn()` with no `RuntimeCtx`
    /// to emit a dedicated signal through (see [`Button::on_press`][bp]),
    /// and the button itself is built before this `WgpuApp` exists (the
    /// declarative `Mikui::new()?.child(...)` path builds the tree first),
    /// so there is no app handle to call [`WgpuApp::toggle_theme`] on
    /// directly either. A host obtains the shared handle via
    /// [`crate::Mikui::theme_toggle_flag`], hands it to the button's
    /// handler, and `fire_action` (private — the mouse-click dispatch
    /// path) drains it on the very same click. Gating lives at that drain
    /// site (behind `theme_toggle_enabled`), not here, so setting the flag
    /// on an app that never armed the feature is simply inert rather than
    /// a panic.
    ///
    /// [bp]: mikui_core::components::Button::on_press
    theme_toggle_requested: Rc<Cell<bool>>,
    /// Opt-in "modern Mac app" window chrome (#557) — `false` by default,
    /// matching `platform_host`/`theme_toggle_enabled`'s own "the host
    /// decides, the library ships no default" shape. When enabled,
    /// `window_attributes` (private — the window-creation builder)
    /// applies winit's own
    /// `WindowAttributesExtMacOS` recipe (`with_fullsize_content_view` +
    /// `with_titlebar_transparent` + `with_title_hidden`, all three
    /// together — a single flag alone leaves the titlebar bar visible)
    /// on macOS, so the window's traffic-light buttons sit directly in
    /// the content view instead of a separate opaque titlebar strip.
    /// `cfg`-gated (unlike the two fields above) because it is read only
    /// from the native, winit-owned window-creation path — there is no
    /// cross-wasm shared-handle wiring like #569's button needs.
    #[cfg(not(target_arch = "wasm32"))]
    embedded_titlebar: bool,
    /// Opt-in macOS window vibrancy (#558) — `false` by default, same
    /// "the host decides" shape as `embedded_titlebar` just above. When
    /// enabled, `resumed` (private — the winit window-creation path)
    /// installs a real `NSVisualEffectView` *behind* the just-created
    /// window's own content view via `mikui_native::install_vibrancy`,
    /// once, right after `event_loop.create_window` succeeds — unlike
    /// `embedded_titlebar`, this can't be expressed as a `WindowAttributes`
    /// flag at all; it's a post-creation AppKit call, which is also why
    /// it needs the live `Window` (via `apply_vibrancy`, not
    /// `window_attributes`). The window's content view itself is never
    /// touched (see `mikui_native::macos`'s own module doc for why that
    /// matters for a winit-owned view specifically) — the window and its
    /// `Renderer`/surface are separately made transparent instead (see
    /// `window_attributes`'s own `with_transparent` block and this
    /// struct's own `wants_transparent_surface`/`clear_color_for_theme`
    /// helpers), so the blur actually shows through wherever a rendered
    /// frame's own alpha is less than `1.0`. A no-op on every other
    /// target (same reason as `embedded_titlebar`: no non-macOS
    /// implementation exists).
    #[cfg(not(target_arch = "wasm32"))]
    vibrancy: bool,
    /// Most recent `(physical_width, physical_height, os_scale_factor)` an
    /// embedding host pushed via [`WgpuApp::set_surface_size`] (#179).
    /// `None` until the first call. Lets [`WgpuApp::set_ui_scale`] recompute
    /// the viewport on a UI-scale change alone, without the host having to
    /// re-report its surface size. Irrelevant on the winit-owned path (that
    /// path re-queries `state.window` directly instead).
    #[cfg(not(target_arch = "wasm32"))]
    last_surface_size: Option<(u32, u32, f64)>,
    /// Set by [`WgpuApp::set_ui_scale`] (review follow-up on #179):
    /// `about_to_wait` requests one redraw the next time it ticks, then
    /// clears this. A `ui_scale` change doesn't touch the
    /// renderer/surface config, so arming the full resize-jerk pump
    /// (#99/#101 — 60 ticks plus the macOS `CursorMoved` bridge window)
    /// would be using the wrong tool purely to get one redraw scheduled;
    /// this is a dedicated, minimal flag instead. Plain data — unlike a
    /// direct `state.window.request_redraw()` call, it's assertable from
    /// a unit test with no live window at all.
    #[cfg(not(target_arch = "wasm32"))]
    redraw_requested: bool,
    /// Live Shift-key state (#312), tracked from `WindowEvent::ModifiersChanged`
    /// — nothing on the declarative-tree path needed modifier state before
    /// a focused `TextField`'s Shift+Left/Right extend-selection gesture.
    #[cfg(not(target_arch = "wasm32"))]
    shift_held: bool,
    /// Live Ctrl-key state (#312), same provenance as `shift_held` — drives
    /// Ctrl+A select-all on a focused `TextField`.
    #[cfg(not(target_arch = "wasm32"))]
    ctrl_held: bool,
    /// Live Cmd/Super key for native shortcuts and text insertion guards.
    #[cfg(not(target_arch = "wasm32"))]
    cmd_held: bool,
    #[cfg(not(target_arch = "wasm32"))]
    alt_held: bool,
    #[cfg(not(target_arch = "wasm32"))]
    sidebar: Option<crate::sidebar::MountedSidebar>,
    /// Focus, hover, scroll offsets and text-gesture state of this window.
    #[cfg(not(target_arch = "wasm32"))]
    interaction: InteractionState,
    /// Where the selectable texts are and what of them is selected.
    #[cfg(not(target_arch = "wasm32"))]
    text_selection: crate::walker::selection::TextSelectionFrame,
    /// What the held primary button is doing with the selectable text.
    #[cfg(not(target_arch = "wasm32"))]
    text_gesture: Option<text_pointer::TextGesture>,
    /// How often text was looked up under the pointer.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    text_lookups: std::cell::Cell<usize>,
    /// Set when the tree was replaced or the hovered node changed, so the
    /// next frame rebuilds even if the tree is not dirty.
    #[cfg(not(target_arch = "wasm32"))]
    tree_repaint: bool,
    /// `(node, rect)` for every `ScrollArea` the last rebuild walked,
    /// in document order — `WindowEvent::MouseWheel` hit-tests the
    /// latched cursor against these to find which one to scroll; (#335)
    /// drag and keyboard-paging reuse the same vector.
    /// Replaced wholesale each rebuild, same lifetime as `hit_tests`.
    #[cfg(not(target_arch = "wasm32"))]
    scroll_areas: Vec<(NodeId, crate::types::Rect)>,
    /// Each live `ScrollArea`'s real content length as of the last
    /// rebuild (#335), from [`crate::walker::WalkOutput::scroll_content_lens`]
    /// — alongside `scroll_offsets`/`scroll_areas`, needed to recompute
    /// the exact track/thumb geometry
    /// [`crate::components::scroll_area_regions`] painted, for drag
    /// hit-testing and keyboard paging without re-walking the tree. Same
    /// population rule as `scroll_offsets`: one entry per live
    /// `ScrollArea`, written back wholesale on every rebuild.
    #[cfg(not(target_arch = "wasm32"))]
    scroll_content_lens: HashMap<NodeId, f32>,
    /// Each live `ScrollArea`'s unified border-inset geometry as of the
    /// last rebuild (#513 review round 8), from
    /// [`crate::walker::WalkOutput::scroll_viewports`] — the single
    /// computation `walker::apply_scroll_offsets` makes per `ScrollArea`,
    /// read here instead of drag/keyboard-paging/scroll-into-view each
    /// separately re-deriving it from the outer rect, the container's
    /// corner radius, and the border width at its own call site. Same
    /// population rule as `scroll_content_lens`: one entry per live
    /// `ScrollArea`, written back wholesale on every rebuild.
    #[cfg(not(target_arch = "wasm32"))]
    scroll_viewports: HashMap<NodeId, crate::components::ScrollAreaViewport>,
    /// In-progress scrollbar-thumb drag (#335): the dragged `ScrollArea`'s
    /// id and a live [`crate::scroll::ScrollState`] seeded from its
    /// content/viewport length and offset at the moment the drag began,
    /// carried across `CursorMoved` events so [`crate::scroll::ScrollState::drag_to`]
    /// tracks the grabbed point (not a re-center) the same way any other
    /// caller of that method gets. `None` when no drag is in progress.
    /// Cleared on `MouseInput::Released` and on `Escape`; deliberately
    /// **not** cleared on `CursorLeft` — the latched cursor position
    /// itself survives a `CursorLeft` for the same gesture-ownership
    /// reason [`crate::pointer::PointerState::physical_pos`] does, so a
    /// release that arrives after the cursor has left the window still
    /// ends the drag normally instead of leaving it stuck open.
    /// Defensively dropped in `try_rebuild_scene_from_tree` if the
    /// dragged id no longer appears in `scroll_areas`.
    #[cfg(not(target_arch = "wasm32"))]
    scroll_drag: Option<(NodeId, crate::scroll::ScrollState)>,
    /// Captured slider and pointer offset from the thumb center. Geometry
    /// itself is read from the current frame on every move.
    #[cfg(not(target_arch = "wasm32"))]
    slider_drag: Option<(NodeId, f32)>,
    /// `(node, cursor, instant, click_count)` from the most recent
    /// `MouseInput::Pressed` that resolved to a live, enabled `TextField`
    /// — a plain single click via [`WgpuApp::begin_text_field_drag`], a
    /// double-click's word-select via
    /// [`WgpuApp::select_word_at_text_field_click`], or a triple-click's
    /// select-all via [`WgpuApp::select_all_at_text_field_click`] (#571).
    /// `click_count` is `1`/`2`/`3`, capped at `3` — a single-line
    /// `TextField` has nothing further to extend to past "select
    /// everything". Compared against the *next* press by
    /// [`WgpuApp::press_click_count`] to decide whether that press
    /// continues this same click chain: same node, within
    /// [`WgpuApp::DOUBLE_CLICK_INTERVAL`] and
    /// [`WgpuApp::DOUBLE_CLICK_RADIUS`] logical pixels of this one. `None`
    /// whenever the most recent press missed every `TextField` (or hit a
    /// disabled one) — a miss must not let some unrelated later click on
    /// the same field be treated as a continuation of this chain.
    #[cfg(not(target_arch = "wasm32"))]
    last_press: Option<(NodeId, crate::types::Point, std::time::Instant, u8)>,
    /// The real pointer's currently-armed `NodeId` (#366), as last computed
    /// by [`WgpuApp::update_armed_node`] from [`crate::pointer::PointerState::armed`]
    /// — threaded into [`WalkOptions::armed_node`] every rebuild, same
    /// lifetime and filtering rationale as `hovered_node` above: only ever
    /// `Some` for an enabled `Button`, so an arm/disarm of anything else
    /// costs nothing.
    #[cfg(not(target_arch = "wasm32"))]
    armed_node: Option<NodeId>,
    /// The OS cursor icon last pushed to the live window (#445), as
    /// computed by [`WgpuApp::update_cursor_icon`] from
    /// [`crate::pointer::PointerState::cursor_icon`] at the latched
    /// cursor position. Tracked (rather than recomputing and comparing
    /// against the window's own, unreadable state every move) purely so
    /// `update_cursor_icon` only calls `winit::window::Window::set_cursor`
    /// on an actual change — unlike `hovered_node`/`armed_node`, this
    /// never feeds `WalkOptions` or gates a rebuild: the cursor icon is
    /// pure window chrome, nothing in the tree depends on it.
    #[cfg(not(target_arch = "wasm32"))]
    current_cursor: PointerCursor,
    /// Focused release target and physical key awaiting a matching release.
    /// Both input sources feed `armed_node` for pressed paint.
    #[cfg(not(target_arch = "wasm32"))]
    key_pressed_button: Option<(NodeId, PhysicalKey, KeyboardActivation)>,
    /// Anchor instant for the caret blink's phase (#351):
    /// [`mikui_runtime::animation::caret_visible`] toggles every
    /// [`mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS`] since this
    /// instant, so the blink phase is a pure function of elapsed time
    /// rather than a mutable toggle a frame could increment twice (or
    /// zero times) depending on how many `about_to_wait` ticks land
    /// inside one half-period. Set in [`WgpuApp::new`], and restarted by
    /// every call to [`WgpuApp::restart_caret_blink`] — see that method's
    /// own doc for the full list of call sites (focus transitions,
    /// applied edits, click-driven caret moves, and a successful
    /// clipboard cut/paste, #459) — matching common `<input>` UX, where
    /// typing, gaining focus, or moving the caret always shows it rather
    /// than leaving it to join whatever phase happens to already be
    /// running.
    #[cfg(not(target_arch = "wasm32"))]
    caret_blink_anchor: std::time::Instant,
    /// Blink phase as of the last `about_to_wait` tick that actually
    /// looked at it (#351) — `None` until a text field is first focused.
    /// Compared against the live phase on every tick so a redraw is only
    /// requested on an actual on/off transition, not on every tick that
    /// merely happens to land while a field is focused (e.g. continuous
    /// `CursorMoved` events already ticking `about_to_wait` far more often
    /// than the blink rate). Reset to `None` on blur so the next focus
    /// starts its own comparison fresh rather than comparing against a
    /// stale phase from a previous field.
    #[cfg(not(target_arch = "wasm32"))]
    caret_blink_last_visible: Option<bool>,
    /// One-shot flag (#351, mirrors [`WgpuApp::redraw_requested`]'s shape):
    /// set when `on_about_to_wait_tick` observes the blink phase actually
    /// flip, consumed by `WindowEvent::RedrawRequested` to force a scene
    /// rebuild even though the tree itself isn't dirty — `AppTree::is_dirty`
    /// has no way to see host-side blink-timer state, so without this the
    /// caret would never actually repaint on a toggle.
    #[cfg(not(target_arch = "wasm32"))]
    caret_blink_redraw_pending: bool,
    /// An owned host drives timers (caret, Toast, animation) from its own loop.
    #[cfg(not(target_arch = "wasm32"))]
    owner_loop: bool,
    /// The control that had focus when each held key went down, so a repeat
    /// that outlives a focus change never edits the newly focused control.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    appkit_key_owner: HashMap<PhysicalKey, Option<NodeId>>,
    /// The editor that a native text session types in.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    appkit_session_editor: Option<NodeId>,
    /// The `TextField` whose text is too long for a session, so that the keys
    /// type in it.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    appkit_long_field: Option<NodeId>,
    #[cfg(not(target_arch = "wasm32"))]
    hover_cards: hover_cards::HoverCards,
    #[cfg(not(target_arch = "wasm32"))]
    previews: previews::PreviewState,
    /// Shared flag a clipboard cut/paste callback sets once its mutation
    /// actually applies (#459 review follow-up). `PlatformHost::
    /// copy_to_clipboard_then`/`paste_from_clipboard` are callback-based
    /// specifically because a host is allowed to defer completion
    /// arbitrarily (`PlatformHost`'s own doc) — the callback closures
    /// `try_clipboard_shortcut` builds can only close over a cloned
    /// `Rc<RefCell<Mikui>>`, never `&mut WgpuApp` itself (same reason
    /// [`apply_clipboard_paste_to_core`] is a free function, not a method —
    /// see that function's own doc), so a callback firing after
    /// `try_clipboard_shortcut` has already returned has no way to touch
    /// `self.caret_blink_anchor` directly. This `Rc<Cell<bool>>` is the
    /// seam: every cut/paste callback sets it `true` on a successful
    /// mutation, and [`WgpuApp::drain_pending_caret_blink_restart`] is the
    /// *only* reader — called once right after dispatch (covers a host
    /// that completes synchronously, true of every native host this crate
    /// ships today) and again on every subsequent
    /// `on_about_to_wait_tick` (covers one that genuinely defers, even by
    /// a single tick) — so the restart fires exactly once however late the
    /// callback actually runs, rather than only when it happens to run
    /// before the dispatching call returns.
    #[cfg(not(target_arch = "wasm32"))]
    caret_blink_restart_pending: Rc<Cell<bool>>,
    /// Anchor instant for the text-field focus-ring color fade (#457, the
    /// second real consumer #425's own Scope section deferred): `Some(now)`
    /// from the moment a field *gains* focus, cleared back to `None` by
    /// `rebuild_scene_from_tree`'s `focus_ring_fade_delta` computation the
    /// instant [`mikui_runtime::animation::advance`] reports the fade
    /// `done` (mirrors `caret_blink_anchor`'s own anchor-plus-pure-driver
    /// shape, but drives a *oneshot*, non-boolean animation instead of a
    /// repeating boolean one). Fade-in only: losing focus clears this back
    /// to `None` rather than animating the reverse direction, so a blurred
    /// field's chrome snaps to idle instantly, exactly as it did before
    /// this field existed — see the #457 PR description's scope-decision
    /// note. Set on gaining focus and cleared on losing it at the same
    /// focus-transition call sites that restart/clear `caret_blink_anchor`
    /// for a focus transition (Tab, click, Escape) — unlike that field,
    /// this one is *not* also restarted by [`WgpuApp::restart_caret_blink`]'s
    /// other call sites (an applied edit, a click-driven caret move that
    /// doesn't change focus, a clipboard cut/paste, #459), since
    /// re-fading the ring on every one of those isn't the behavior being
    /// ported here — only an actual focus transition does.
    #[cfg(not(target_arch = "wasm32"))]
    focus_ring_fade_anchor: Option<std::time::Instant>,
}

/// Lower bound [`WgpuApp::set_ui_scale`] clamps to — small enough to still
/// read as "smaller" without shrinking controls below a usable hit target.
/// Pixel height of one wheel "line" (#328) — a desktop mouse reports wheel
/// motion in discrete notches (`MouseScrollDelta::LineDelta`), not pixels;
/// this is the conventional notch-to-pixel conversion most browsers use.
/// `MouseScrollDelta::PixelDelta` (precision trackpads) bypasses this
/// entirely — it already carries exact pixels.
#[cfg(not(target_arch = "wasm32"))]
const WHEEL_LINE_HEIGHT_PX: f32 = 20.0;

const MIN_UI_SCALE: f32 = 0.5;

/// Upper bound [`WgpuApp::set_ui_scale`] clamps to. Mirrors the 1x/2x/3x
/// HiDPI range the resolution acceptance criterion (#179) names, as a
/// reasonable ceiling for the same reason: `walker.rs`'s fixed-size atoms
/// (e.g. `BUTTON_HEIGHT_PX`) aren't clamped to `content_width`, so pushing
/// the effective viewport arbitrarily small by stacking a large `ui_scale`
/// onto a narrow window eventually overflows it for long enough content —
/// see `menu_content_stays_within_the_viewport_across_the_179_acceptance_matrix`
/// in `walker.rs` for where that boundary actually sits for realistic
/// content (not an unbounded one), and #194 (an existing, orthogonal gap)
/// for the scroll-area fix content long enough to need it is waiting on.
const MAX_UI_SCALE: f32 = 3.0;

/// Cap on first-paint `Skipped`→retry reschedules before giving up, so a
/// genuinely occluded or never-ready surface doesn't spin redraws forever
/// (#93 round-N+1).
#[cfg(not(target_arch = "wasm32"))]
const FIRST_PAINT_MAX_SKIP_RETRIES: u8 = 8;

/// Number of `about_to_wait` redraw ticks the resize-active pump drives
/// after each `Resized` / `ScaleFactorChanged` event (#99). Bounds the
/// pump so it bridges the Metal swapchain transition during live-resize
/// without spinning redraws on an idle window. Analogous to
/// [`FIRST_PAINT_MAX_SKIP_RETRIES`] — a cap that decays cleanly.
///
/// Tuned across Sprint 6.5 (#99 → #100) as operator visual verify narrowed
/// the residual symptom:
/// - **4** (round-N F4): kept up with slow drags but exhausted faster than
///   `Resized` events re-armed it during *fast* macOS live-resize, so the
///   jerk persisted on quick right→left / bottom→top gestures.
/// - **60** (round-N+1 BLOCK): matched an upstream wgpu+winit reference's
///   proven accumulation-frame cap; symptom dropped from a full jerk to a
///   small residual vibration on fast drags. **This is the value shipped.**
/// - **120** (round-N+2): tried to close the residual by doubling the
///   active-redraw window — but operator visual verify found 120 *worse*
///   than 60, refuting the "more budget = smoother" hypothesis. Likely the
///   pump over-fires redraws during fast drag, queueing frames against stale
///   surface configs and saturating the swapchain-transition cost. Reverted.
///
/// 60 hits the balance between "enough redraws to bridge swapchain
/// transitions" and "few enough not to saturate the GPU". After the last
/// `Resized` the pump decays in ~60 presented frames (~1s at 60Hz) back to
/// idle quiescence. The residual fast-drag vibration at 60 is NOT pump
/// exhaustion (refuted by the 120 result); it is tracked as #101 for a
/// shape change — a `CursorMoved`-armed bridge during the active-resize
/// window — not a further cap tune.
#[cfg(not(target_arch = "wasm32"))]
const RESIZE_REDRAW_PUMP_TICKS: u8 = 60;

/// Length, in `about_to_wait` frames, of the active-resize window that gates
/// the `CursorMoved` M2 redraw bridge (#101). The window opens on every
/// `Resized` / `ScaleFactorChanged` arm (stamped into `last_resize_frame`) and
/// closes this many frames later — independent of the resize pump's budget.
///
/// This guard is deliberately **not** `resize_redraw_pending > 0`: that
/// predicate is circular (a drained pump reads as "not resizing" exactly when
/// the residual fast-shrink vibration needs cursor-driven redraws — Codex
/// 2026-06-09 #101 review P1#2). A frame-counter timeout decouples "are we in
/// a live-resize gesture?" from "does the pump still have budget?".
///
/// 60 frames (~1s at 60Hz) mirrors [`RESIZE_REDRAW_PUMP_TICKS`]: long enough to
/// span the gap between successive `Resized` events during a fast drag (so the
/// cursor bridge stays live across the whole gesture), short enough that idle
/// pointer motion well after the drag stops does not resurrect redraws —
/// preserving the idle-quiescence invariant a UI framework requires.
#[cfg(not(target_arch = "wasm32"))]
const RESIZE_ACTIVE_WINDOW_FRAMES: u32 = 60;

/// Whether a `Custom` node is one of #581's new interactive form
/// controls — `"checkbox"`/`"radio_group"`/`"select"`/`"tabs"`/
/// `"textarea"` — with real keyboard operability (see each one's own
/// `mikui_core::headless` `KeyboardInteractable` impl), and so needs the
/// same "[`WgpuApp::focused_node`] tracks it" treatment `NodeKind::
/// TextField` already has. Shared by [`WgpuApp::focus_order`]'s own
/// `is_focusable`, [`WgpuApp::sync_focused_node_on_click`]'s click-vs-
/// `Button` distinction, and [`WgpuApp::apply_custom_control_key_down`]'s
/// own dispatch gate — one definition of "which `Custom` kinds this
/// applies to", rather than repeating (and risking drifting) the same
/// five-way match in each. `"textarea"` is the one kind of these five
/// that *also* drives the tree's separate `focused_text_field` singleton
/// (caret-blink visuals) alongside `self.focused_node` — see
/// `WgpuApp::handle_text_field_focus_click`'s own doc for that
/// additional, textarea-specific step.
#[cfg(not(target_arch = "wasm32"))]
use crate::walker::is_keyboard_focusable_custom;

/// Maps the shared pointer cursor onto the corresponding Winit icon.
#[cfg(not(target_arch = "wasm32"))]
fn winit_cursor_icon(cursor: PointerCursor) -> CursorIcon {
    match cursor {
        PointerCursor::Default => CursorIcon::Default,
        PointerCursor::Pointer => CursorIcon::Pointer,
        PointerCursor::Text => CursorIcon::Text,
    }
}

/// The next instant the caret blink's phase
/// ([`mikui_runtime::animation::caret_visible`]) flips, given it last
/// computed `elapsed` at `anchor + elapsed` (#351, ported onto the shared
/// animation primitive by #425) — used to arm `ControlFlow::WaitUntil` so
/// the event loop wakes exactly on the next transition instead of polling.
/// Stays local (not part of `mikui_runtime::animation`) since arming a
/// winit `ControlFlow` is native-only wake-scheduling, not part of the
/// portable primitive itself — see that module's own "Deferred" docs.
#[cfg(not(target_arch = "wasm32"))]
fn next_caret_blink_deadline(
    anchor: std::time::Instant,
    elapsed: std::time::Duration,
) -> std::time::Instant {
    let half_period_ms = mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS as u128;
    let periods_elapsed = elapsed.as_millis() / half_period_ms;
    let next_boundary_ms = (periods_elapsed + 1) * half_period_ms;
    anchor + std::time::Duration::from_millis(next_boundary_ms as u64)
}

/// `WalkOptions::root_backdrop` for this rebuild (#506 review round 6):
/// `has_window` is `self.state.is_some()` — the winit-owned path, the
/// only `WgpuApp` mode structurally guaranteed to render through this
/// app's own `Renderer` (`state.renderer.render`, which really does
/// clear to `clear_color` every frame as of #549 — see `Renderer::
/// clear_color`'s own doc comment). With no window, this method has no
/// way to know what — if anything — will actually clear the frame: a
/// host driving `WgpuApp` through `update_frame`/`set_surface_size`
/// renders `scene()` through its own renderer, which this crate can't
/// see, and the headless smoke walk (`resumed`'s `self.headless`
/// branch) never renders at all. Both honestly return `None` rather
/// than a false "known" value — exactly the unknowable case the #506
/// review round 6 identified for the embedded/web path, just on the
/// native side too. Extracted to a free function so this decision has
/// a regression test with no real window required.
///
/// `clear_color` must be the *real* clear color —
/// `WgpuApp::clear_color_for_theme`'s result, alpha included — not
/// `self.theme.tokens.surface` forced opaque (#558 vibrancy review
/// round 6). This
/// function used to force `a: 1.0` itself, which was correct *before*
/// #558: every `WgpuApp` window really did clear to a fully opaque
/// `surface` back then, so "the real clear color" and "surface, forced
/// opaque" were the same value. #558 made that false whenever vibrancy
/// is armed (`clear_color_for_theme` clears to alpha `0.0` instead),
/// but this function's own force was never updated to match — leaving
/// `WalkOptions::root_backdrop` (and so every `disabled_dim`/
/// `composite_over` call downstream, transitively, via the ambient
/// `bg-*`/`Card` cascade) believing the real window backdrop was still
/// fully opaque when it genuinely was not, flattening disabled controls
/// — and anything else dimming toward the ambient backdrop — fully
/// opaque over a window that was really showing the live blur through.
/// Trusting the caller's already-correct `clear_color` instead makes
/// this a pass-through again: bit-identical whenever vibrancy is off
/// (`clear_color_for_theme` still returns the theme's own opaque
/// `surface` then), and correctly transparent when it's on.
#[cfg(not(target_arch = "wasm32"))]
fn root_backdrop_for_window_state(
    has_window: bool,
    clear_color: crate::types::Color,
) -> Option<crate::types::Color> {
    has_window.then_some(clear_color)
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct WgpuAppState {
    /// Keeps the installed `NSVisualEffectView` alive for exactly as
    /// long as this window exists (#558 vibrancy review round 14,
    /// Finding 2) — dropping it (e.g. when this state is replaced or
    /// the app exits) removes and releases the view. `None` whenever
    /// vibrancy was never armed, or on every non-macOS target (`#[cfg]`
    /// would need gating this struct itself, not just the field, so it
    /// just stays `None` there instead — `mikui_native::VibrancyHandle`'s
    /// own `Drop` is already a no-op off macOS).
    ///
    /// Declared *first* deliberately: Rust drops struct fields in
    /// declaration order, and removing the effect view needs `window`'s
    /// real `NSWindow` still intact — dropped after `window`/`renderer`
    /// instead, `removeFromSuperview` would run against a view whose
    /// own window (and superview chain) winit had already torn down.
    ///
    /// Leading underscore: kept alive only for this Drop side effect,
    /// never otherwise read — same idiom `rustc`'s own `dead_code` lint
    /// recognizes for an unused local binding, applied here to a field.
    _vibrancy_handle: Option<mikui_native::VibrancyHandle>,
    window: Arc<Window>,
    renderer: Renderer,
}

/// The text system a default [`WgpuApp`] starts on: the shared Lato
/// composite under `slug` (#1197), the bitmap face otherwise (ADR 0002).
fn default_text_system() -> Arc<dyn TextSystem> {
    #[cfg(feature = "slug")]
    {
        crate::default_fonts::shared().0
    }
    #[cfg(not(feature = "slug"))]
    {
        Arc::new(mikui_text::BitmapTextSystem::new())
    }
}

impl WgpuApp {
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            #[cfg(not(target_arch = "wasm32"))]
            animations: Default::default(),
            text_system: default_text_system(),
            #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
            retained_view_labels: None,
            #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
            shaped_view_labels: Vec::new(),
            // #1197: a default app starts on the embedded Lato faces.
            #[cfg(feature = "slug")]
            slug_font_id: Some(crate::default_fonts::shared().1.regular),
            #[cfg(feature = "slug")]
            slug_font_id_bold: Some(crate::default_fonts::shared().1.bold),
            #[cfg(feature = "slug")]
            slug_font_id_medium: Some(crate::default_fonts::shared().1.medium),
            #[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
            plain_font: None,
            #[cfg(not(target_arch = "wasm32"))]
            contrast: None,
            theme: WgpuTheme::default(),
            // #555: light-first, matching `WgpuTheme::default()`'s own
            // light preset (#549/#550) — `System` is an explicit opt-in
            // via `set_theme_mode`, never the un-asked-for starting point.
            theme_mode: ThemeMode::Light,
            #[cfg(not(target_arch = "wasm32"))]
            host_system_dark: None,
            core: None,
            registry: None,
            #[cfg(not(target_arch = "wasm32"))]
            resizable_input: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            toasts: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            skipped_frames: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            surface_suspended: false,
            #[cfg(not(target_arch = "wasm32"))]
            surface_occluded: false,
            #[cfg(not(target_arch = "wasm32"))]
            surface_zero_sized: false,
            #[cfg(not(target_arch = "wasm32"))]
            application_renderer: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            state: None,
            #[cfg(not(target_arch = "wasm32"))]
            window_title: "mikui".to_string(),
            #[cfg(not(target_arch = "wasm32"))]
            headless: false,
            #[cfg(not(target_arch = "wasm32"))]
            hit_tests: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            menubars: menubar::Menubars::default(),
            #[cfg(not(target_arch = "wasm32"))]
            context_popup: None,
            #[cfg(not(target_arch = "wasm32"))]
            rich_menus: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            popovers: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            layouts: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            walk_cache: WalkCache::new(),
            #[cfg(not(target_arch = "wasm32"))]
            caret_rect: None,
            #[cfg(not(target_arch = "wasm32"))]
            pointer: PointerState::new(),
            #[cfg(not(target_arch = "wasm32"))]
            left_press: LeftPress::Idle,
            #[cfg(not(target_arch = "wasm32"))]
            first_paint_pending: true,
            #[cfg(not(target_arch = "wasm32"))]
            first_paint_skip_retries: FIRST_PAINT_MAX_SKIP_RETRIES,
            #[cfg(not(target_arch = "wasm32"))]
            presented_frame_count: 0,
            #[cfg(not(target_arch = "wasm32"))]
            resize_redraw_pending: 0,
            #[cfg(not(target_arch = "wasm32"))]
            frame_counter: 0,
            #[cfg(not(target_arch = "wasm32"))]
            last_resize_frame: None,
            ui_scale: 1.0,
            #[cfg(not(target_arch = "wasm32"))]
            ime_target: None,
            #[cfg(not(target_arch = "wasm32"))]
            pending_ime_target: None,
            #[cfg(not(target_arch = "wasm32"))]
            ime_session_active: false,
            #[cfg(not(target_arch = "wasm32"))]
            comboboxes: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            preedit: None,
            #[cfg(not(target_arch = "wasm32"))]
            orphaned_compositions: Vec::new(),
            platform_host: None,
            #[cfg(winit_shell)]
            outbox: None,
            theme_toggle_enabled: false,
            theme_toggle_requested: Rc::new(Cell::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            embedded_titlebar: false,
            #[cfg(not(target_arch = "wasm32"))]
            vibrancy: false,
            #[cfg(not(target_arch = "wasm32"))]
            last_surface_size: None,
            #[cfg(not(target_arch = "wasm32"))]
            redraw_requested: false,
            #[cfg(not(target_arch = "wasm32"))]
            shift_held: false,
            #[cfg(not(target_arch = "wasm32"))]
            ctrl_held: false,
            #[cfg(not(target_arch = "wasm32"))]
            navigation_pointer_press: false,
            #[cfg(not(target_arch = "wasm32"))]
            navigation_menus: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            cmd_held: false,
            #[cfg(not(target_arch = "wasm32"))]
            alt_held: false,
            #[cfg(not(target_arch = "wasm32"))]
            sidebar: None,
            #[cfg(not(target_arch = "wasm32"))]
            interaction: InteractionState::default(),
            #[cfg(not(target_arch = "wasm32"))]
            text_selection: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            text_gesture: None,
            #[cfg(all(test, not(target_arch = "wasm32")))]
            text_lookups: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            tree_repaint: false,
            #[cfg(not(target_arch = "wasm32"))]
            scroll_areas: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            scroll_content_lens: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            scroll_viewports: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            scroll_drag: None,
            #[cfg(not(target_arch = "wasm32"))]
            slider_drag: None,
            #[cfg(not(target_arch = "wasm32"))]
            last_press: None,
            #[cfg(not(target_arch = "wasm32"))]
            armed_node: None,
            #[cfg(not(target_arch = "wasm32"))]
            current_cursor: PointerCursor::default(),
            #[cfg(not(target_arch = "wasm32"))]
            key_pressed_button: None,
            #[cfg(not(target_arch = "wasm32"))]
            clock: Clock::default(),
            #[cfg(not(target_arch = "wasm32"))]
            caret_blink_anchor: std::time::Instant::now(),
            #[cfg(not(target_arch = "wasm32"))]
            caret_blink_last_visible: None,
            #[cfg(not(target_arch = "wasm32"))]
            caret_blink_redraw_pending: false,
            #[cfg(not(target_arch = "wasm32"))]
            owner_loop: false,
            #[cfg(all(target_os = "macos", feature = "appkit-host"))]
            appkit_key_owner: HashMap::new(),
            #[cfg(all(target_os = "macos", feature = "appkit-host"))]
            appkit_session_editor: None,
            #[cfg(all(target_os = "macos", feature = "appkit-host"))]
            appkit_long_field: None,
            #[cfg(not(target_arch = "wasm32"))]
            hover_cards: hover_cards::HoverCards::default(),
            #[cfg(not(target_arch = "wasm32"))]
            previews: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            caret_blink_restart_pending: Rc::new(Cell::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            focus_ring_fade_anchor: None,
        }
    }

    /// Build the app with an explicit text system. Renderer-side hosts that
    /// need to swap implementations (bitmap → Slug) construct via this entry
    /// rather than `new`.
    pub fn with_text_system(scene: Scene, text_system: Arc<dyn TextSystem>) -> Self {
        let mut app = Self::new(scene);
        app.set_text_system(text_system);
        app
    }

    /// Build a declarative-path app from a runtime [`mikui_core::components::Mikui`]
    /// plus a custom-component registry. The event loop rebuilds the scene
    /// from the tree on every dirty frame (Sprint 4 substrate contract, ADR
    /// 0006) — within that rebuild, an unchanged built-in subtree is
    /// spliced from a cache rather than re-walked (#229, ADR 0006's
    /// "Update (#229)" section).
    pub fn with_app_tree(
        core: mikui_core::components::Mikui,
        registry: WgpuRendererRegistry,
    ) -> Self {
        let mut app = Self::new(Scene::new(Size::new(1280.0, 720.0)));
        app.core = Some(Rc::new(RefCell::new(core)));
        app.registry = Some(registry);
        app
    }

    /// Build a declarative-path app that **retains an explicitly supplied text
    /// system** (#66). Identical to [`WgpuApp::with_app_tree`] except the
    /// renderer draws against `text_system` instead of the bitmap default.
    ///
    /// This is the declarative analogue of [`WgpuApp::with_text_system`]: a
    /// composite text system (bitmap + Slug + outline) handed in here survives
    /// `run` and every per-frame scene rebuild — the app never silently swaps
    /// in the bitmap default. See [`crate::Mikui::from_core_with_text_system`].
    pub fn with_app_tree_and_text_system(
        core: mikui_core::components::Mikui,
        registry: WgpuRendererRegistry,
        text_system: Arc<dyn TextSystem>,
    ) -> Self {
        let mut app = Self::with_app_tree(core, registry);
        app.set_text_system(text_system);
        app
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Hit regions from the same retained update as [`Self::scene`].
    /// Embedding hosts pass these to [`crate::input_router::InputRouter`]
    /// after [`Self::update_frame`], using viewport-local physical cursor
    /// coordinates and the combined host DPI × [`Self::ui_scale`].
    /// This is a borrowed snapshot, replaced on the next successful rebuild.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn hit_test_entries(&self) -> &[HitTestEntry] {
        &self.hit_tests
    }

    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.animations = Default::default();
        }
        #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
        {
            self.shaped_view_labels.clear();
        }
    }

    /// Select a noneditable Label/Text for guarded shaping on the next
    /// host-owned frame. Pass `None` to restore ordinary measurement and
    /// paint. Report the physical target using [`Self::set_surface_size`].
    /// The request uses the text system already installed on this app and
    /// applies only to the topology and scope documented by
    /// [`RetainedViewLabel`].
    #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
    pub fn set_retained_view_label(&mut self, request: Option<RetainedViewLabel>) {
        self.set_view_label_request(request.map(|request| ViewLabelRequest {
            node: Some(request.node),
            labels: RetainedViewLabels {
                system: request.system,
                candidates: request.candidates,
                direction: request.direction,
                scope: request.scope,
            },
        }));
    }

    /// Select all eligible Label/Text descendants of the supported View on the
    /// next host-owned frame. Replaces any prior label request. Pass `None`
    /// to restore ordinary measurement and paint. See [`RetainedViewLabels`]
    /// and report the physical target using [`Self::set_surface_size`].
    #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
    pub fn set_retained_view_labels(&mut self, request: Option<RetainedViewLabels>) {
        self.set_view_label_request(request.map(|labels| ViewLabelRequest { node: None, labels }));
    }

    #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
    fn set_view_label_request(&mut self, request: Option<ViewLabelRequest>) {
        self.retained_view_labels = request;
        if let Some(core) = &self.core {
            core.borrow_mut().tree_mut().mark_dirty();
        }
    }

    /// Source mapping and positioned measurement when exactly one label
    /// shaped in the last committed scene.
    #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
    pub fn shaped_view_label(&self) -> Option<(NodeId, &GuardedBidiText)> {
        let [(node, text)] = self.shaped_view_labels() else {
            return None;
        };
        Some((*node, text))
    }

    /// Shaped labels in the last committed scene, in depth-first paint order.
    /// Each label's source ranges are relative to its own original string.
    #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
    pub fn shaped_view_labels(&self) -> &[(NodeId, GuardedBidiText)] {
        &self.shaped_view_labels
    }

    pub fn text_system(&self) -> &Arc<dyn TextSystem> {
        &self.text_system
    }

    /// Swap the active text system. Also flushes the per-subtree
    /// [`WalkCache`] (#229) that backs the declarative-path rebuild: a
    /// cached subtree's `Text` primitives were
    /// measured (line count, wrapped height) against the *previous* text
    /// system, and nothing about that measurement is visible in
    /// `AppTree::subtree_revision` — reusing it after the swap would paint
    /// stale geometry under the new system's metrics.
    ///
    /// The Slug face ids (regular, bold, medium) belong to the system that
    /// registered them, so a swap resets them to `None` (the bitmap lane).
    /// Pair a Slug system with its ids by calling
    /// [`WgpuApp::set_slug_font_id`] (and the bold/medium setters) afterwards.
    pub fn set_text_system(&mut self, text_system: Arc<dyn TextSystem>) {
        self.text_system = text_system;
        #[cfg(feature = "slug")]
        {
            self.slug_font_id = None;
            self.slug_font_id_bold = None;
            self.slug_font_id_medium = None;
        }
        #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
        if self.retained_view_labels.is_some() {
            if let Some(core) = &self.core {
                core.borrow_mut().tree_mut().mark_dirty();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.walk_cache.flush();
        }
    }

    /// The `FontId` component text currently routes through the Slug lane
    /// against, or `None` for the bitmap default (#311).
    #[cfg(feature = "slug")]
    pub fn slug_font_id(&self) -> Option<FontId> {
        self.slug_font_id
    }

    /// Select the `FontId` component text should route through the Slug
    /// lane against, or `None` to fall back to the bitmap lane (#311). Takes
    /// effect the next time `resumed` constructs (or reconstructs) the
    /// native `Renderer`, which reads this via [`Renderer::set_slug_font`] —
    /// and immediately for layout, via the same field threaded into
    /// [`WgpuLeafMeasure`](crate::walker::WgpuLeafMeasure) through
    /// [`WalkOptions`] on the next rebuild.
    /// `font_id` must already be registered on whatever [`TextSystem`]
    /// `self.text_system` resolves to — this setter does not itself swap
    /// the text system, so pair it with [`WgpuApp::set_text_system`] (or
    /// construct via [`WgpuApp::with_app_tree_and_text_system`]) when
    /// `font_id` isn't already registered on the current one.
    ///
    /// Also flushes the per-subtree [`WalkCache`] (#229), same reasoning as
    /// [`WgpuApp::set_text_system`]: a cached subtree's `Text` primitives
    /// were measured against the *previous* font's metrics (bitmap, or a
    /// different Slug face), and nothing about that measurement is visible
    /// in `AppTree::subtree_revision` — reusing it after this swap would
    /// paint stale geometry sized for the old font.
    #[cfg(feature = "slug")]
    pub fn set_slug_font_id(&mut self, font_id: Option<FontId>) {
        self.slug_font_id = font_id;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.walk_cache.flush();
        }
    }

    /// The `FontId` a `font-semibold`/`font-bold`-resolving run currently
    /// routes through on the Slug lane, or `None` to fall back to
    /// [`WgpuApp::slug_font_id`]'s own (regular) face (#434).
    #[cfg(feature = "slug")]
    pub fn slug_font_id_bold(&self) -> Option<FontId> {
        self.slug_font_id_bold
    }

    /// Select the bold-weight counterpart of [`WgpuApp::set_slug_font_id`]
    /// (#434) — same take-effect timing (next `resumed`-constructed
    /// `Renderer`, immediately for layout) and same WalkCache-flush
    /// contract as that method; `font_id` must already be registered on
    /// whatever [`TextSystem`] `self.text_system` resolves to.
    #[cfg(feature = "slug")]
    pub fn set_slug_font_id_bold(&mut self, font_id: Option<FontId>) {
        self.slug_font_id_bold = font_id;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.walk_cache.flush();
        }
    }

    /// The `FontId` a themed `Button` label (always
    /// [`crate::types::FontWeight::Medium`]) currently routes through on
    /// the Slug lane, or `None` to fall back to [`WgpuApp::slug_font_id`]'s
    /// own (regular) face (#434).
    #[cfg(feature = "slug")]
    pub fn slug_font_id_medium(&self) -> Option<FontId> {
        self.slug_font_id_medium
    }

    /// Select the medium-weight counterpart of [`WgpuApp::set_slug_font_id`]
    /// (#434) — same take-effect timing and WalkCache-flush contract as
    /// [`WgpuApp::set_slug_font_id_bold`].
    #[cfg(feature = "slug")]
    pub fn set_slug_font_id_medium(&mut self, font_id: Option<FontId>) {
        self.slug_font_id_medium = font_id;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.walk_cache.flush();
        }
    }

    /// Effective theme, including the native opt-in contrast overlay when enabled.
    pub fn theme(&self) -> &WgpuTheme {
        &self.theme
    }

    /// Swap the active theme, without touching [`WgpuApp::theme_mode`] —
    /// the shared core both [`WgpuApp::set_theme`] (an explicit, mode-
    /// changing pick) and the `System`-only OS-driven resolve path
    /// (`resumed`'s initial resolve, `WindowEvent::ThemeChanged`) apply
    /// through. A no-op if `theme` is identical to the current one
    /// (`WgpuTheme: PartialEq`). Otherwise, when the app owns a runtime
    /// tree, marks it dirty so the next [`WgpuApp::update_frame`] (or the
    /// winit `RedrawRequested` dirty check) picks up the new theme on its
    /// next walk — a theme swap is not itself a tree mutation, so without
    /// this it would silently not redraw (#177).
    fn apply_theme(&mut self, theme: WgpuTheme) {
        #[cfg(not(target_arch = "wasm32"))]
        let theme = if let Some(selection) = self.contrast.as_mut() {
            selection.authored = theme;
            selection.resolve()
        } else {
            theme
        };
        self.apply_resolved_theme(theme);
    }

    fn apply_resolved_theme(&mut self, theme: WgpuTheme) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        // #549 review: keep a live window's real clear color (and the
        // disabled-dim root backdrop it feeds — see
        // `root_backdrop_for_window_state`) tracking whatever theme is
        // actually active now, not whichever theme was active when the
        // window/`Renderer` was first constructed.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let transparent = self
                .state
                .as_ref()
                .map_or(self.wants_transparent_surface(), |state| {
                    state.renderer.is_transparent()
                });
            let clear_color = self.clear_color_for_theme(transparent);
            if let Some(state) = self.state.as_mut() {
                state.renderer.set_clear_color(clear_color);
            }
        }
        if let Some(core) = self.core.as_ref() {
            core.borrow_mut().tree_mut().mark_dirty();
        }
    }

    /// `WgpuApp::apply_theme` to [`WgpuTheme::dark`] or
    /// [`WgpuTheme::default`] (#555), per a resolved light/dark boolean —
    /// the shared landing spot for both `resumed`'s initial `System`
    /// resolve and `WindowEvent::ThemeChanged`'s per-change resolve, so
    /// neither duplicates the preset choice.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_theme_preset(&mut self, dark: bool) {
        let theme = if dark {
            WgpuTheme::dark()
        } else {
            WgpuTheme::default()
        };
        self.apply_theme(theme);
    }

    /// Which [`ThemeMode`] [`WgpuApp::theme`] is currently tracking. See
    /// [`WgpuApp::set_theme_mode`].
    pub fn theme_mode(&self) -> ThemeMode {
        self.theme_mode
    }

    /// Opt into (or out of) following the OS light/dark preference (#555).
    /// `Light`/`Dark` apply immediately and pin `theme` there, exactly
    /// like [`WgpuApp::set_theme`] with the matching preset. `System`
    /// resolves immediately from the real window's current
    /// [`winit::window::Window::theme`] (light, if no window exists yet
    /// or the platform reports no preference — [`ThemeMode::resolve_dark`]'s
    /// own documented fallback), and — unlike `Light`/`Dark` — keeps
    /// resolving on every subsequent `WindowEvent::ThemeChanged` for as
    /// long as `System` stays the active mode.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.theme_mode = mode;
        let dark = mode.resolve_dark(self.current_system_dark());
        self.apply_theme_preset(dark);
    }

    /// The real window's current light/dark report, if a window exists
    /// yet (`resumed` resolves `System` before `self.state` is set, so
    /// this is legitimately `None` at that call site too — see
    /// [`ThemeMode::resolve_dark`]'s own no-signal fallback).
    #[cfg(not(target_arch = "wasm32"))]
    fn current_system_dark(&self) -> Option<bool> {
        self.state
            .as_ref()
            .and_then(|state| state.window.theme())
            .map(|theme| theme == Theme::Dark)
            .or(self.host_system_dark)
    }

    /// Record the owned host's system appearance. Only [`ThemeMode::System`]
    /// follows it; an explicit Light or Dark choice stays pinned.
    #[cfg(target_os = "macos")]
    pub fn set_host_system_dark(&mut self, dark: bool) {
        if self.host_system_dark.replace(dark) != Some(dark) && self.theme_mode == ThemeMode::System
        {
            self.apply_theme_preset(dark);
        }
    }

    /// Swap the authored theme (beneath any native contrast overlay).
    /// Goes through `WgpuApp::apply_theme` for
    /// the actual swap, then pins [`WgpuApp::theme_mode`] to whichever of
    /// `Light`/`Dark` the supplied theme matches (`Light`
    /// for any theme that isn't literally [`WgpuTheme::dark`] — `ThemeMode`
    /// has no "custom palette" variant of its own, so an arbitrary
    /// non-preset theme is tracked as `Light` the same way `toggle_theme`
    /// already treats "not currently dark" as the single non-dark case).
    /// Leaves `System`, matching `mikui-web`'s `WebApp::set_theme_mode`'s
    /// own explicit-choice-wins contract (#555) — see [`WgpuApp::theme_mode`]'s
    /// own doc.
    pub fn set_theme(&mut self, theme: WgpuTheme) {
        let dark = theme == WgpuTheme::dark();
        self.apply_theme(theme);
        self.theme_mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
    }

    /// Swap the active theme between [`WgpuTheme::default`] (light, #549)
    /// and [`WgpuTheme::dark`] — the catalog-sourced pair #552's F6
    /// keybinding toggles between, mirroring `examples/shadcn-parity`'s
    /// own `set_canvas_theme` toggle. Goes through [`WgpuApp::set_theme`],
    /// so it inherits that method's identical-theme no-op guard, its
    /// clear-color/tree-dirty side effects, and its "leaves `System`"
    /// contract. If some *other* custom theme is currently active (neither
    /// preset), this picks `WgpuTheme::dark()` — the same "not currently
    /// dark, so go dark" rule applied to every other non-dark starting
    /// point. With native contrast enabled, toggles the underlying authored
    /// palette while preserving the contrast preference.
    pub fn toggle_theme(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        let authored = self.contrast.as_ref().map_or(self.theme, |s| s.authored);
        #[cfg(target_arch = "wasm32")]
        let authored = self.theme;
        let next = if authored == WgpuTheme::dark() {
            WgpuTheme::default()
        } else {
            WgpuTheme::dark()
        };
        self.set_theme(next);
    }

    /// Current UI-scale (text/size) multiplier (#179). `1.0` is the
    /// default/no-op scale. See [`WgpuApp::set_ui_scale`].
    pub fn ui_scale(&self) -> f32 {
        self.ui_scale
    }

    /// The real-OS-clipboard seam (#447) a focused `TextField`'s
    /// Ctrl/Cmd+C/X/V currently routes through, if any. See
    /// [`WgpuApp::set_platform_host`] — and that method's own doc for
    /// why `None` (not [`mikui_core::platform::NoopPlatformHost`]) is
    /// the default.
    pub fn platform_host(&self) -> Option<&Rc<dyn mikui_core::platform::PlatformHost>> {
        self.platform_host.as_ref()
    }

    /// Supply the embedding host's own [`mikui_core::platform::PlatformHost`]
    /// implementation (#447) — e.g. an `arboard`-backed one for a native
    /// example app — so a focused `TextField`'s Ctrl/Cmd+C/X/V reaches a
    /// real OS clipboard instead of staying a pure in-memory
    /// [`crate::text_edit::TextEditState`] operation. Unset (`None`) by
    /// default on every `mikui-graphics` consumer until it opts in —
    /// matching [`WgpuApp::set_theme`]/`WgpuApp::set_slug_font_id`'s
    /// own "the host decides, the library ships no OS-touching default"
    /// shape, and deliberately not defaulting to
    /// [`mikui_core::platform::NoopPlatformHost`] — see the
    /// `platform_host` field's own doc for why that default would be
    /// silent data loss, not a safe no-op.
    pub fn set_platform_host(&mut self, host: Rc<dyn mikui_core::platform::PlatformHost>) {
        self.platform_host = Some(host);
    }

    /// Whether the F6 light/dark theme-toggle keybinding (#552) is
    /// currently armed. See [`WgpuApp::set_theme_toggle_enabled`].
    pub fn theme_toggle_enabled(&self) -> bool {
        self.theme_toggle_enabled
    }

    /// Whether the shared theme-toggle flag (#569) a showcase's visible
    /// button sets is currently pending — i.e. set but not yet drained by
    /// `fire_action` (private — the mouse-click dispatch path). Exposed
    /// for tests and introspection; the live event loop never reads it
    /// directly.
    pub fn theme_toggle_requested(&self) -> bool {
        self.theme_toggle_requested.get()
    }

    /// Arm (or disarm) the F6 light/dark theme-toggle keybinding (#552).
    /// `false` by default on every `mikui-graphics` consumer until it opts
    /// in — matching [`WgpuApp::set_platform_host`]'s own "the host
    /// decides, the library ships no default binding" shape. When armed,
    /// `WindowEvent::KeyboardInput`'s F6 branch calls
    /// [`WgpuApp::toggle_theme`] and requests a redraw.
    pub fn set_theme_toggle_enabled(&mut self, enabled: bool) {
        self.theme_toggle_enabled = enabled;
    }

    /// Install the shared flag a showcase's own visible theme-toggle
    /// button (#569) sets from its `on_press` handler. See
    /// `theme_toggle_requested`'s own doc for why a button needs this
    /// seam instead of calling [`WgpuApp::toggle_theme`] directly; a host
    /// built on the declarative `Mikui::new()?.child(...)` path gets the
    /// `Rc` to hand the button via `mikui_graphics::high_level::Mikui::theme_toggle_flag`,
    /// which `run`/`into_app` installs here on the live `WgpuApp` —
    /// including on the fresh instance `WgpuApp::with_app_tree` builds —
    /// so the two always share the same cell.
    pub fn set_theme_toggle_flag(&mut self, flag: Rc<Cell<bool>>) {
        self.theme_toggle_requested = flag;
    }

    /// Set the user-facing UI-scale multiplier, folded into the same
    /// logical-pixel viewport the OS HiDPI `scale_factor` divides into (ADR
    /// 0006 §"UI-scale setting"): doubling it halves `Scene::viewport` for a
    /// fixed physical surface size, which uniformly magnifies every
    /// primitive the walker (or a custom [`crate::bridge::WgpuRenderable`])
    /// emits — text, buttons, panels, everything — without any widget-level
    /// code reading this value itself.
    ///
    /// `ui_scale` is clamped to [`MIN_UI_SCALE`, `MAX_UI_SCALE`]; a
    /// non-finite input (NaN, ±inf) is ignored rather than clamped, since
    /// clamping NaN is itself undefined. A value identical to the current
    /// one (post-clamp) is a no-op — mirrors [`WgpuApp::set_theme`]'s
    /// no-redundant-work contract.
    ///
    /// On the winit-owned path this re-syncs against the live window size;
    /// on the host-embedding path (no window — see [`WgpuApp::set_surface_size`])
    /// it re-syncs against the most recently reported surface size, if any.
    /// Either way the runtime tree is marked dirty and the scene is eagerly
    /// rebuilt — the same "no stale layout frame" contract a resize gets.
    ///
    /// On the winit-owned path this also marks a redraw needed (review
    /// follow-up on #179): the rebuild above only replaces `self.scene` —
    /// nothing else schedules a repaint on an idle window, so without this
    /// the previous frame would stay on screen indefinitely while
    /// hit-testing had already moved on to the new coordinates.
    /// [`WgpuApp::about_to_wait`] is what turns this into the actual
    /// `request_redraw()` call on its next tick.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        if !ui_scale.is_finite() {
            return;
        }
        let ui_scale = ui_scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE);
        if (self.ui_scale - ui_scale).abs() < f32::EPSILON {
            return;
        }
        self.ui_scale = ui_scale;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.cancel_resizable_drag();
            self.toasts.cancel();
            self.resync_viewport_for_ui_scale_change();
            self.redraw_requested = true;
        }
    }

    /// Borrow the underlying core Mikui (and thus the runtime AppTree),
    /// if the app was constructed via [`WgpuApp::with_app_tree`]. Tests
    /// and FFI shims call this to inspect or mutate the tree without
    /// going through the event loop.
    pub fn core(&self) -> Option<&Rc<RefCell<mikui_core::components::Mikui>>> {
        self.core.as_ref()
    }

    pub fn registry(&self) -> Option<&WgpuRendererRegistry> {
        self.registry.as_ref()
    }

    /// The renderer state this application's windows share.
    #[cfg(not(target_arch = "wasm32"))]
    #[doc(hidden)]
    pub fn application_renderer(&self) -> &crate::render::ApplicationRenderer {
        &self.application_renderer
    }

    /// Override the window title used on the next `resumed` event.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_window_title(mut self, title: impl Into<String>) -> Self {
        self.window_title = title.into();
        self
    }

    /// The title the window is created with.
    #[cfg(any(test, all(target_os = "macos", feature = "appkit-host")))]
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn window_title(&self) -> &str {
        &self.window_title
    }

    /// Set the viewport the window is first created with.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_initial_viewport(&mut self, viewport: Size) {
        self.scene.viewport = viewport;
    }

    /// Whether the "modern Mac app" embedded-traffic-lights window chrome
    /// (#557) is armed for the next `resumed` event. See
    /// [`WgpuApp::set_embedded_titlebar`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn embedded_titlebar(&self) -> bool {
        self.embedded_titlebar
    }

    /// Arm (or disarm) the "modern Mac app" embedded-traffic-lights window
    /// chrome (#557) for the next `resumed` event — `false` by default on
    /// every `mikui-graphics` consumer until it opts in, matching
    /// [`WgpuApp::set_platform_host`]'s own "the host decides" shape. On
    /// macOS this makes `window_attributes` (private) apply winit's own
    /// `fullsize_content_view` + `titlebar_transparent` + `title_hidden`
    /// combination, so the window's traffic lights sit directly in the
    /// content view with no separate opaque titlebar strip; a no-op on
    /// every other target (winit's own `WindowAttributesExtMacOS` is
    /// macOS-only, and this crate doesn't try to fake the look elsewhere).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_embedded_titlebar(&mut self, enabled: bool) {
        self.embedded_titlebar = enabled;
    }

    /// Whether macOS window vibrancy (#558) is armed for the next
    /// `resumed` event. See [`WgpuApp::set_vibrancy`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn vibrancy(&self) -> bool {
        self.vibrancy
    }

    /// Arm (or disarm) macOS window vibrancy (#558) for the next
    /// `resumed` event — `false` by default on every `mikui-graphics`
    /// consumer until it opts in, matching [`WgpuApp::set_embedded_titlebar`]'s
    /// own "the host decides" shape. On macOS this installs a real
    /// `NSVisualEffectView` behind the window's own content view right
    /// after it's created (and makes the window/renderer transparent so
    /// it actually shows through), so the window's background becomes a
    /// translucent, frosted-glass layer that samples and blurs whatever
    /// is behind it; a no-op on every other target (no non-macOS
    /// implementation exists — `mikui_native::install_vibrancy`'s own
    /// doc covers why).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_vibrancy(&mut self, enabled: bool) {
        self.vibrancy = enabled;
    }

    /// Whether this window's `Renderer`/surface should actually be
    /// configured for alpha transparency (#558 vibrancy review Finding
    /// 2) — `self.vibrancy`, but only on macOS: elsewhere
    /// `mikui_native::install_vibrancy` is a no-op, so there would be
    /// nothing behind an otherwise-transparent window.
    #[cfg(not(target_arch = "wasm32"))]
    fn wants_transparent_surface(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.vibrancy
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// The color [`Renderer::set_clear_color`]/[`EmbeddedRenderer`]'s
    /// equivalent should clear to for the current theme — `self.theme`'s
    /// own `tokens.surface`, except its alpha is forced fully transparent
    /// (`0.0`) whenever `transparent` is true. A theme's `surface` token
    /// is authored opaque (`a: 1.0`) with no vibrancy in mind, so without
    /// this override every call site that re-applies the current theme's
    /// clear color (both the initial one in `resumed` and every later one
    /// in [`Self::apply_theme`]) would silently paint over the installed
    /// `NSVisualEffectView` again the moment a theme changes, even though
    /// `Renderer::new` was told this surface is transparent.
    ///
    /// `transparent` must be the renderer's own *effective* transparency
    /// ([`Renderer::is_transparent`]) once one exists — never
    /// [`Self::wants_transparent_surface`]'s raw intent (#558 vibrancy
    /// review round 10, Finding 1). `wants_transparent_surface` is what
    /// this app *asked* `Renderer::new` for; the surface may have fallen
    /// back to `wgpu::CompositeAlphaMode::Opaque` if it never advertised
    /// a real alpha-compositing mode — `PostMultiplied` on Metal,
    /// `PreMultiplied` everywhere else (`pick_alpha_mode`'s own doc,
    /// #558 vibrancy review round 15, Finding 1) — in which case the
    /// compositor ignores every pixel's alpha and shows its RGB
    /// unchanged. Clearing to `(theme_rgb, 0.0)` is fine on a surface that
    /// actually honors alpha; premultiplying that same clear on an
    /// `Opaque` surface instead zeroes out the RGB too (`set_clear_color`'s
    /// own premultiply), which paints a solid *black* window — the exact
    /// defect this parameter exists to prevent. Before any `Renderer`
    /// exists (no window yet), its result is discarded by every caller
    /// anyway (`root_backdrop_for_window_state`'s own `has_window` gate,
    /// `apply_theme`'s own `self.state.as_mut()` guard), so callers pass
    /// `self.wants_transparent_surface()` there as a harmless intent-only
    /// stand-in.
    ///
    /// `transparent: false` forces the result's alpha to `1.0`, even if
    /// `self.theme.tokens.surface` itself carries a different one (#558
    /// vibrancy review round 11, Finding 2) — a custom theme's `surface`
    /// token isn't contractually opaque the way the library default's is,
    /// and `Renderer::set_clear_color`'s own `premultiply_clear` already
    /// forces the *real* clear to `1.0` on a non-transparent renderer
    /// regardless of what `color` says. Returning the token's own,
    /// possibly-translucent alpha here instead would desync this
    /// function's two consumers from that real clear: `root_backdrop`
    /// would tell the walker the window is genuinely translucent when it
    /// is not (routing disabled controls through the layer-compositing
    /// path, and keeping `DisabledLayerCompositor`'s scratch textures
    /// allocated, for a window that never actually shows anything through
    /// its backdrop), while the renderer's own clear stays fully opaque.
    #[cfg(not(target_arch = "wasm32"))]
    fn clear_color_for_theme(&self, transparent: bool) -> crate::types::Color {
        if transparent {
            self.theme.tokens.surface.with_alpha(0.0)
        } else {
            self.theme.tokens.surface.with_alpha(1.0)
        }
    }

    /// `WalkOptions::root_backdrop` for this rebuild: the live window's real
    /// clear colour, alpha included (see [`root_backdrop_for_window_state`]).
    #[cfg(not(target_arch = "wasm32"))]
    fn walk_root_backdrop(&self) -> Option<crate::types::Color> {
        root_backdrop_for_window_state(
            self.state.is_some(),
            self.clear_color_for_theme(
                self.state
                    .as_ref()
                    .map_or(self.wants_transparent_surface(), |state| {
                        state.renderer.is_transparent()
                    }),
            ),
        )
    }

    /// #1240: the backdrop the chrome painted after the walk (menus, the
    /// combobox popup, toasts) solves its translucent borders against: the
    /// same root the walk seeds `current_background` from. A normal window
    /// clears to `surface` forced opaque, so the border is solved; a
    /// transparent (vibrancy) window clears to alpha 0, so the border keeps
    /// its token alpha (`theme::stroke_for_blend_space`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn chrome_backdrop(&self) -> crate::types::Color {
        crate::walker::seed_ambient_background(&self.theme, self.walk_root_backdrop())
    }

    /// Run the event loop in headless mode — build the scene once, then
    /// exit without opening a window. The `HEADLESS=1` smoke-test gate
    /// (acceptance criterion #18) routes through this path so CI can
    /// validate the bridge end-to-end without a display server.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_headless(mut self, headless: bool) -> Self {
        self.headless = headless;
        self
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_headless(&self) -> bool {
        self.headless
    }

    /// Borrow the live [`Renderer`] (#196), e.g. to read [`Renderer::device`]/
    /// [`Renderer::queue`] when building a GPU texture to hand to
    /// [`WgpuApp::register_texture`]. `None` until winit's `resumed` event
    /// has actually created one (and always `None` under `HEADLESS=1`,
    /// which exits before that point) — a host checks this before trying
    /// to register anything.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn renderer(&self) -> Option<&Renderer> {
        self.state.as_ref().map(|s| &s.renderer)
    }

    /// Number of frames submitted and presented by this app's native window.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn presented_frame_count(&self) -> u64 {
        self.presented_frame_count
    }

    /// Register a GPU texture the host already created on this app's own
    /// [`WgpuApp::renderer`] device/queue — "already in VRAM" (#196) —
    /// returning the handle an `mikui_core::components::Image::from_texture`
    /// call embeds into the tree. `None` if the renderer does not exist
    /// yet (see [`WgpuApp::renderer`]'s docs).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn register_texture(
        &mut self,
        view: &wgpu::TextureView,
    ) -> Option<mikui_runtime::TextureHandle> {
        self.state
            .as_mut()
            .map(|s| s.renderer.register_texture(view))
    }

    /// Drop a previously-registered texture's bind group — a no-op if the
    /// renderer does not exist (see [`WgpuApp::renderer`]'s docs) or
    /// `handle` was never registered.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn unregister_texture(&mut self, handle: mikui_runtime::TextureHandle) {
        if let Some(state) = self.state.as_mut() {
            state.renderer.unregister_texture(handle);
        }
    }

    /// Pull the runtime tree's `is_dirty` state, rebuild the scene from
    /// it via the walker, and clear the dirty flag. No-op when the app
    /// is in scene-only mode (the legacy `with_scene` path).
    ///
    /// Exposed so headless tests can drive the walker once without
    /// running the full event loop.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn rebuild_scene_from_tree(&mut self) {
        self.try_rebuild_scene_from_tree();
    }

    /// Same work as [`WgpuApp::rebuild_scene_from_tree`], but reports
    /// whether the scene was actually replaced. `false` on a
    /// `walk_app_tree` error: the previous `scene` / `hit_tests` are left
    /// in place and the tree's dirty bit is deliberately **not** cleared,
    /// so the next call retries rather than silently going quiet.
    ///
    /// [`WgpuApp::update_frame`] needs this bool (#177 review P2) — it
    /// must not report "rebuilt" to the host when nothing was actually
    /// replaced, or a custom-renderer error would make an embedded host
    /// believe its old frame is current and stop re-uploading it, or
    /// (if it instead always re-uploaded) spin re-uploading the same
    /// stale scene every frame on a false "changed" signal.
    #[cfg(not(target_arch = "wasm32"))]
    fn try_rebuild_scene_from_tree(&mut self) -> bool {
        self.try_rebuild_scene_with_snapshot(None)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn try_rebuild_scene_with_snapshot(
        &mut self,
        snapshot: Option<&mut Option<WalkSnapshot>>,
    ) -> bool {
        self.skipped_frames.changed();
        // Bind before anything reads the state, prune after every repair that
        // reads a dead id has run.
        self.bind_interaction();
        // Keys, a drag, an input method and assistive technology can all have
        // selected text in a field since the last walk.
        self.yield_text_selection();
        self.text_selection.lend(&mut self.interaction);
        let rebuilt = self.walk_scene_with_snapshot(snapshot);
        self.text_selection.give_back(&mut self.interaction);
        if let Some(core) = &self.core {
            self.interaction.prune(core.borrow().tree());
        }
        rebuilt
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn walk_scene_with_snapshot(
        &mut self,
        mut snapshot: Option<&mut Option<WalkSnapshot>>,
    ) -> bool {
        if let Some(snapshot) = snapshot.as_deref_mut() {
            *snapshot = None;
        }
        #[cfg(feature = "slug")]
        self.apply_font_preference();
        self.apply_contrast_preference();
        if self.core.is_none() || self.registry.is_none() {
            return false;
        }
        self.sync_sidebar();
        if let Some(core) = &self.core {
            // The retained tree can acquire responsive views between resizes.
            // Project the current width before reconciling visibility and layout.
            mikui_core::components::view_input::ViewInput::resize_all(
                core.borrow_mut().tree_mut(),
                self.scene.viewport.width,
            );
            self.popovers.reconcile(core.borrow().tree());
        }
        self.reconcile_overlays();
        // #473 review follow-up: a resize (or any other rebuild) can cross
        // an `sm:`/`md:` breakpoint and hide the currently-focused
        // `TextField` — directly, or via a `hidden sm:block` ancestor —
        // out from under a live edit session.
        // `WgpuApp::apply_focused_text_field_key` has no visibility check
        // of its own (only `!disabled`), so an invisible field kept
        // accepting keystrokes until this ran. Reuses
        // `WgpuApp::blur_focused_text_field` (#312/#388) — the same blur
        // path Escape and clicking away already use — rather than
        // inventing a second one. Checked against
        // `self.scene.viewport.width`, the exact width this same rebuild's
        // `WalkOptions` below resolves every node's `sm:`/`md:` override
        // against (`mikui_layout::flex`'s `viewport_width` threading,
        // `ResolvedStyle::at_viewport`), so this focus check and the
        // layout/paint pass that follows it always agree on the same
        // frame — never a stale width from the previous rebuild.
        // Disabling a focused field also ends its edit session. Re-enabling
        // it must not silently restore keyboard or accessibility focus.
        let unavailable_focus = match self.core.as_ref() {
            Some(core) => {
                let core_ref = core.borrow();
                let tree = core_ref.tree();
                match tree.focused_text_field() {
                    Some(id) => {
                        tree.is_hidden_at_viewport(id, self.scene.viewport.width)
                            || self.popovers.hidden_by_panel(tree, id)
                            || matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::TextField(field)) if field.disabled)
                    }
                    None => false,
                }
            }
            None => false,
        };
        if unavailable_focus {
            self.blur_focused_text_field();
        }
        // Comboboxes project nothing into an editor that still composes.
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_native_text_field_ime();
        self.prepare_comboboxes();
        if snapshot.is_some() {
            self.reconcile_owner_text_field_focus();
        }
        self.sync_native_text_field_ime();
        self.reconcile_keyboard_activation();
        // #588 review follow-up: the same idea, generalized to
        // `WgpuApp::focused_node` itself — the keyboard-focus bookkeeping
        // Enter/Space `Button` activation reads, not just the tree's own
        // `focused_text_field` slot `blur_focused_text_field` above
        // already keeps in sync for a `TextField`. A resize crossing a
        // breakpoint can just as easily hide the currently Tab-focused
        // `Button` (directly, or via a `hidden sm:block` ancestor) —
        // including mid-press, if a keyboard activation was armed before
        // the resize. Without this, `handle_activation_key`'s own
        // structural checks never ran again until the eventual `KeyUp`,
        // so the hidden button stayed both focused and activatable in the
        // meantime. `cancel_pending_activation_key` cancels any pending
        // press and refreshes the stale pressed visual in the same step.
        let hidden_node_focus = match (self.interaction.focused_node, self.core.as_ref()) {
            (Some(id), Some(core)) => {
                let core = core.borrow();
                core.tree()
                    .is_hidden_at_viewport(id, self.scene.viewport.width)
                    || self.popovers.hidden_by_panel(core.tree(), id)
                    || core.tree().get(id).is_some_and(|node| {
                        matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "slider")
                            && !crate::walker::is_keyboard_focusable(node)
                    })
                    || self.menubars.lost_focus_target(core.tree(), id)
            }
            _ => false,
        };
        if hidden_node_focus {
            self.set_focused_node(None);
            self.focus_ring_fade_anchor = None;
            self.cancel_pending_activation_key();
        }
        // #294 review follow-up (PR #360): a rebuild's own `hit_tests` can
        // move a different control under a *stationary* cursor (a
        // wheel/keyboard scroll, an action-fired layout change, a resize,
        // or any other dirty-tree rebuild) — the caller that triggered
        // this rebuild (`WindowEvent::MouseWheel`'s own arm, for one — the
        // original confirmed report) is not required to know to recheck
        // hover itself, so the loop below reruns `update_hovered_node`
        // against each walk's own fresh `hit_tests` and walks again under
        // the corrected value when that changed something, rather than
        // returning a stale-colored scene and relying on some future
        // event to fix it.
        //
        // This is bounded, not recursive (review round 2): `Custom`
        // renderers are an explicitly supported extension point for
        // `ctx.hovered_node` (see `WgpuRenderCtx::hovered_node`'s own
        // doc), so a `Custom` renderer whose own hit region depends on
        // whether some *other* node is currently hovered — e.g. a
        // hover-triggered overlay anchored so it covers its own anchor
        // control — can make the filtered hover result toggle forever
        // (button, then the overlay displaces it to `None`, then the
        // overlay's own region disappears once un-hovered, back to the
        // button, …). That is a genuine conflict in what the tree itself
        // describes, not something more walks could ever resolve, so
        // `MAX_HOVER_RECONCILE_PASSES` caps it: every ordinary tree (where
        // nothing's hit-testability depends on hover) settles within the
        // first one or two extra passes, same as the original unbounded
        // version's own reasoning claimed for *all* cases; an oscillating
        // tree just stops at this cap instead of overflowing the stack,
        // left with whichever pass's hover pick the loop last computed —
        // an arbitrary but harmless choice between two states a real
        // cursor position genuinely can't disambiguate further.
        const MAX_HOVER_RECONCILE_PASSES: u8 = 4;
        // #457: computed once, here, rather than inline in the loop's own
        // `WalkOptions` literal below — this is the single place that both
        // reads the fresh elapsed time *and* clears `focus_ring_fade_anchor`
        // back to `None` the instant `advance` reports the fade `done`, so
        // the frame that paints mix factor `1.0` and the write that stops
        // `on_about_to_wait_tick`/`RedrawRequested` from waking for this
        // fade again come from the exact same `elapsed()` read. Splitting
        // those across two separate calls (one to decide whether to
        // redraw, a later one to decide whether to keep polling) let the
        // two drift: a fade could finish between them and never actually
        // paint its `1.0` end state until some unrelated redraw happened
        // to land later.
        let focus_ring_fade_delta = match self.focus_ring_fade_anchor {
            None => 1.0,
            // No live winit window — no `about_to_wait` tick will ever
            // drive this fade further, so there's no partial frame worth
            // holding onto; settle (and clear) it immediately instead of
            // leaving it anchored forever waiting for a tick that never
            // comes. Same "steady, not frozen mid-fade" reasoning
            // `caret_visible` applies for a host with no driver.
            Some(_) if self.state.is_none() => {
                self.focus_ring_fade_anchor = None;
                1.0
            }
            Some(anchor) => {
                let (delta, done) = mikui_runtime::animation::focus_ring_fade_progress(
                    self.clock.now().saturating_duration_since(anchor),
                );
                if done {
                    self.focus_ring_fade_anchor = None;
                }
                delta
            }
        };
        for _ in 0..MAX_HOVER_RECONCILE_PASSES {
            // Re-borrowed fresh each pass (not hoisted above the loop):
            // `self.update_hovered_node()` below needs `&mut self`, and a
            // borrow of `self.core`/`self.registry` held across the whole
            // loop (rather than ending, via NLL, at this iteration's last
            // use of it) would conflict with that.
            let core = self.core.as_ref().expect("checked Some above");
            let registry = self.registry.as_ref().expect("checked Some above");
            let ring = self
                .core
                .as_ref()
                .and_then(|core| self.interaction.ring_focus(core.borrow().tree()));
            let options = WalkOptions {
                viewport: self.scene.viewport,
                theme: self.theme,
                text_system: self.text_system.as_ref(),
                // #311 review follow-up: the walker must measure against
                // the same font the render pass actually paints with, not
                // always the bitmap default — otherwise a wider/narrower
                // Slug face can silently truncate or re-wrap text the
                // walker measured against bitmap metrics.
                #[cfg(feature = "slug")]
                slug_font_id: self.slug_font_id,
                #[cfg(not(feature = "slug"))]
                slug_font_id: None,
                // #434: `WgpuApp` now carries its own bold/medium-face API
                // (`WgpuApp::set_slug_font_id_bold`/`set_slug_font_id_medium`,
                // declaratively via `Mikui::with_slug_font_weights`) — a
                // native caller that opts in now measures/paints
                // `FontWeight::Bold`/`Medium` runs (e.g. a Card title's
                // `font-semibold`, a themed Button's label) through the
                // registered face it selected, same as the web canvas pane
                // (`mikui_web::canvas::mount`) already did. Still falls
                // back to the regular face when the corresponding weight
                // isn't set, same no-op-when-absent contract as before.
                #[cfg(feature = "slug")]
                slug_font_id_bold: self.slug_font_id_bold,
                #[cfg(not(feature = "slug"))]
                slug_font_id_bold: None,
                #[cfg(feature = "slug")]
                slug_font_id_medium: self.slug_font_id_medium,
                #[cfg(not(feature = "slug"))]
                slug_font_id_medium: None,
                scroll_offsets: &self.interaction.scroll_offsets,
                hovered_node: self.interaction.hovered_node,
                armed_node: self.armed_node,
                focused_node: ring,
                // #351: freshly computed from wall-clock elapsed time on
                // every rebuild, not from `caret_blink_last_visible` (which
                // exists only to decide whether `on_about_to_wait_tick` owes
                // a redraw) — whatever triggered this particular rebuild,
                // the caret must paint the phase that's actually current
                // right now. `self.state.is_none()` — no live winit window —
                // means there is no `about_to_wait` tick driving the blink
                // (the host-embedding `update_frame` path, the scene-only
                // pre-`run()` state, and headless smoke mode all rebuild
                // through here with no window at all): without this guard
                // those hosts would get a caret whose visibility is an
                // arbitrary function of wall-clock time since construction,
                // frozen wherever it happened to land — a steady caret, as
                // before #351, is strictly better than that for a host with
                // no driver to ever toggle it again.
                caret_visible: (self.state.is_none() && !self.owner_loop)
                    || mikui_runtime::animation::caret_visible(self.caret_blink_elapsed()),
                focus_ring_fade_delta,
                #[cfg(not(target_arch = "wasm32"))]
                root_backdrop: self.walk_root_backdrop(),
                #[cfg(target_arch = "wasm32")]
                root_backdrop: None,
                // #506 review round 8: every `WgpuApp` mode (windowed,
                // host-embedding, windowless `capture_scene_rgba`) paints
                // through this crate's own native `Renderer`, which blends
                // in physically-correct linear light (ADR 0006) — see
                // `WalkOptions::blend_space`'s own doc for why this is
                // unconditional here, unlike `root_backdrop` above.
                blend_space: BlendSpace::Linear,
            };
            let mut pass_snapshot = None;
            #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
            let mut shaped_view_labels = Vec::new();
            // Row builders and evicted handlers may read the owner on drop.
            let mut retired = mikui_runtime::tree::Retired::default();
            // The retained transforms belong to this particular scene only.
            registry.animation_slots.replace(Some(Vec::new()));
            let (output, scroll_areas, menubar_closed) = {
                let mut core_ref = core.borrow_mut();
                self.menubars.reconcile(
                    core_ref.tree(),
                    options.viewport.width,
                    self.interaction.focused_node,
                );
                let menubars = self.owns_menubars().then_some(&self.menubars);
                // Only a live windowed Renderer can composite layer markers.
                let preedit = self
                    .preedit
                    .as_ref()
                    .filter(|preedit| preedit.visible && preedit.area.is_none())
                    .map(|preedit| PreeditPaint {
                        node: preedit.node,
                        state: &preedit.state,
                        show_caret: preedit.show_caret,
                    });
                let composing = self
                    .preedit
                    .as_ref()
                    .filter(|preedit| preedit.visible)
                    .and_then(|preedit| preedit.area.as_ref())
                    .map(|area| area.mark);
                #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
                #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
                let eligible = self.retained_view_labels.is_some()
                    && self.state.is_none()
                    && preedit.is_none()
                    && composing.is_none()
                    && self.sidebar_modal().is_none()
                    && self
                        .last_surface_size
                        .is_some_and(|(width, height, os_scale)| {
                            self.effective_scale_factor_for(os_scale) == 1.0
                                && options.viewport == Size::new(width as f32, height as f32)
                        });
                #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
                let request = self.retained_view_labels.as_ref().filter(|_| eligible);
                #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
                let shaped_walk = request.and_then(|request| {
                    let frame = request.try_walk(
                        core_ref.tree(),
                        registry,
                        &options,
                        &mut self.text_selection,
                    )?;
                    pass_snapshot = Some(frame.snapshot);
                    shaped_view_labels = frame.shaped;
                    Some(frame.walk)
                });
                #[cfg(not(all(feature = "opentype-shaping", not(target_arch = "wasm32"))))]
                let shaped_walk = None;
                let before_layout = core_ref.tree().subtree_revision(core_ref.tree().root());
                let mut out = if let Some(out) = shaped_walk {
                    out
                } else {
                    let walk = walk_app_tree_windowed_with_snapshot(
                        &mut retired.scope(core_ref.tree_mut()),
                        registry,
                        &options,
                        Some(&mut self.walk_cache),
                        {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                self.state.is_some()
                            }
                            #[cfg(target_arch = "wasm32")]
                            {
                                false
                            }
                        },
                        WalkPaint {
                            text_offsets: None,
                            preedit,
                            composing,
                            menubars,
                            popovers: Some(&self.popovers),
                            modal_viewport: None,
                            dismissed_tooltip: None,
                            logical_focus: Some(self.interaction.focused_node),
                            scrim_in_alpha: false,
                            anchor_viewport: None,
                            selection: Some(&mut self.text_selection),
                        },
                        snapshot.as_ref().map(|_| &mut pass_snapshot),
                    );
                    match walk {
                        Ok((out, _stats)) => out,
                        Err(err) => {
                            registry.animation_slots.take();
                            self.animations = Default::default();
                            // Layout may have retired rows before a later failure.
                            drop(core_ref);
                            self.clear_retired_focus();
                            eprintln!("mikui-graphics: walk_app_tree error: {err}");
                            return false;
                        }
                    }
                };
                // Accessibility follows the focus, not the ring.
                if let Some(pass) = &mut pass_snapshot {
                    pass.focused_node = self
                        .interaction
                        .focused_node
                        .filter(|&id| core_ref.tree().get(id).is_some());
                }
                // Windowed layout may have mounted Comboboxes after editor
                // preparation. Lay out their real editors before resolving Tab.
                let tree = core_ref.tree();
                if registry.combobox_geometry
                    && tree.subtree_revision(tree.root()) != before_layout
                    && tree
                        .nodes()
                        .any(|node| node.children.is_empty() && combobox::snapshot(node).is_some())
                {
                    registry.animation_slots.take();
                    drop(core_ref);
                    self.prepare_comboboxes();
                    continue;
                }
                // #328: retained for `WindowEvent::MouseWheel` hit-testing.
                // `out.layouts` is also kept whole, below, as `self.layouts`
                // (#388 review follow-up) — but the tree borrow needed to
                // check each layout entry's `NodeKind` only lives this long,
                // so the `ScrollArea` subset is copied out now rather than
                // re-filtered later against a tree no longer borrowed here.
                let scroll_areas: Vec<(NodeId, crate::types::Rect)> = out
                    .layouts
                    .iter()
                    .filter(|l| {
                        self.sidebar_allows(core_ref.tree(), l.node)
                            && matches!(
                                core_ref.tree().get(l.node).map(|n| &n.kind),
                                Some(NodeKind::ScrollArea(_))
                            )
                    })
                    .map(|l| (l.node, l.rect))
                    .collect();
                let metrics = crate::walker::menubar::Metrics {
                    theme: &options.theme,
                    text_system: options.text_system,
                    font: options.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP),
                };
                let backdrop =
                    crate::walker::seed_ambient_background(&options.theme, options.root_backdrop);
                let menubar_closed = self.menubars.paint_popup(
                    &mut out.scene,
                    &mut out.hit_tests,
                    &metrics,
                    self.interaction.focused_node,
                    backdrop,
                );
                context_menu::paint(
                    &mut self.context_popup,
                    &mut self.rich_menus,
                    core_ref.tree_mut(),
                    &mut out.scene,
                    &mut out.hit_tests,
                    &out.layouts,
                    &metrics,
                    self.interaction.focused_node,
                    backdrop,
                );
                (out, scroll_areas, menubar_closed)
            };
            registry
                .resizable
                .reconcile(core.borrow().tree(), &output.layouts);
            // The walk painted the ring; keys go to the focused divider.
            registry.resizable.set_focus(self.interaction.focused_node);
            self.record_overlay_extents(&output.layouts);
            // Clear dirty after the walk completes so a future action
            // firing mid-walk does not get its dirty bit clobbered.
            core.borrow_mut().tree_mut().clear_dirty();
            // Before the hover check below, so a change it finds on the last
            // pass still repaints on the next frame.
            self.tree_repaint = false;
            self.scene = output.scene;
            let surface = self
                .state
                .as_ref()
                .map(|state| state.renderer.size())
                .or_else(|| self.last_surface_size.map(|(w, h, _)| (w, h)));
            let pixel = surface.map_or(1.0, |(w, h)| {
                (self.scene.viewport.width / w as f32).max(self.scene.viewport.height / h as f32)
            });
            self.animations.mount(
                registry.animation_slots.take().unwrap_or_default(),
                &mut self.scene,
                pixel,
                self.clock.now(),
            );
            #[cfg(all(feature = "opentype-shaping", not(target_arch = "wasm32")))]
            {
                self.shaped_view_labels = shaped_view_labels;
            }
            // Replace the capture with precisely the pass that replaced the
            // scene, including hover reconciliation and cached render replay.
            if let Some(snapshot) = snapshot.as_deref_mut() {
                *snapshot = pass_snapshot;
            }
            self.hit_tests = output.hit_tests;
            self.hover_cards
                .reconcile(core.borrow_mut().tree_mut(), &self.hit_tests);
            self.layouts = output.layouts;
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.caret_rect = output.caret_rect;
            }
            self.sync_popover_bounds();
            self.scroll_areas = scroll_areas;
            // #328: write back the *clamped* offsets this walk used, so an
            // over-scroll does not accumulate. An area that was not laid out
            // keeps its offset; `prune` drops dead areas.
            self.interaction
                .scroll_offsets
                .extend(output.scroll_offsets);
            self.scroll_content_lens = output.scroll_content_lens;
            self.scroll_viewports = output.scroll_viewports;
            // #335: a `ScrollArea` being dragged can disappear from the
            // tree mid-gesture (e.g. an action fired by something else
            // rebuilds a different shape) — drop the drag rather than let
            // a later `CursorMoved` keep recomputing geometry against a
            // stale rect.
            if let Some((dragged_id, _)) = self.scroll_drag {
                if !self.scroll_areas.iter().any(|&(id, _)| id == dragged_id) {
                    self.scroll_drag = None;
                }
            }
            if self.slider_drag.is_some_and(|(id, _)| {
                !self
                    .hit_tests
                    .iter()
                    .any(|hit| hit.node == id && !hit.disabled)
            }) {
                self.cancel_pending_gestures();
            }
            let focus_repaint = self.clear_retired_focus() | self.reconcile_anchored_layout();
            self.paint_combobox();
            // Toast input is routed first, so its presented rows paint last.
            let core = self.core.as_ref().expect("checked Some above");
            let drawer_open = self.sidebar_modal().is_some();
            let backdrop = self.chrome_backdrop();
            let now = self.clock.now();
            self.toasts.paint(
                core.borrow().tree(),
                &mut self.scene,
                &self.theme,
                drawer_open,
                backdrop,
                now,
            );
            let navigation_changed = self.reconcile_navigation_layout();
            if !self.update_hovered_node()
                && !navigation_changed
                && !menubar_closed
                && !focus_repaint
            {
                // #445 follow-up (codex review): a rebuild's own fresh
                // `hit_tests` can move a different control under a
                // *stationary* cursor — same "the caller that triggered
                // this rebuild doesn't know to recheck" rationale as
                // `update_hovered_node`'s own call just above (#294
                // review follow-up), and the same confirmed repro shape:
                // scrolling a `Button` under a motionless pointer left a
                // stale I-beam/pointer/default cursor showing until the
                // next real `CursorMoved`, because `update_cursor_icon`
                // was only ever wired into `WindowEvent::CursorMoved`/
                // `CursorLeft`. Calling it here, against this pass's own
                // just-replaced `self.hit_tests`, covers every other
                // dirty-tree rebuild path (scroll, resize, focus, an
                // action firing a layout change, …) without scattering a
                // call into each of their own event handlers individually.
                self.update_cursor_icon();
                return true;
            }
        }
        self.update_cursor_icon();
        true
    }

    /// Per-frame entry point for a host that ticks mikui every frame of its
    /// own render loop, rather than winit's on-demand `RedrawRequested`
    /// (#177). Unlike [`WgpuApp::rebuild_scene_from_tree`], this method
    /// owns the dirty gate itself: it is safe to call unconditionally,
    /// every frame, and on a frame where nothing changed it returns
    /// `false` having performed no tree walk and no heap allocation —
    /// `self.scene` / `self.hit_tests` from the last rebuild are left in
    /// place for the host to keep drawing.
    ///
    /// Returns `true` when the scene changed and the host should
    /// re-tessellate / re-upload against the updated `scene()`.
    /// A due Spinner updates only its retained transform on a clean tree.
    /// Returns `false` when the tree and motion are idle, when the app is in
    /// scene-only mode (`with_scene` — no tree to be dirty), and when a
    /// custom renderer's `walk_app_tree` call errors (the tree stays
    /// dirty in that case, so the next frame's call retries).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn update_frame(&mut self) -> bool {
        self.refresh_toasts(self.clock.now());
        #[cfg(feature = "slug")]
        self.apply_font_preference();
        self.apply_contrast_preference();
        self.bind_interaction();
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        if !core.borrow().tree().is_dirty() && !self.tree_repaint {
            return self.animations.tick(&mut self.scene, self.clock.now());
        }
        self.try_rebuild_scene_from_tree()
    }

    /// Explicit update/flush boundary for a host-owned frame and an externally
    /// leased accessibility publication. Calls `invalidate` BEFORE `change`,
    /// with no app/core/tree borrow held by this function across either call.
    /// The host must clear native children, cached queries and pending requests
    /// in `invalidate`, and release its adapter/mailbox borrows before returning.
    /// `change` may run an already validated action after releasing all host
    /// borrows, or change tree, focus, scroll, viewport or native geometry.
    ///
    /// Then forces one normal rebuild and returns its final same-frame capture,
    /// including collection reconciliation, scroll, cached replay and hover
    /// reconciliation. Project it against the current core tree immediately,
    /// before another mutation. `None` means no publication: scene-only mode or
    /// a failed walk; a failed walk remains dirty for retry. The ordinary
    /// [`Self::update_frame`] clean-frame gate and capture-free behavior remain.
    ///
    /// This opt-in boundary installs no platform dispatch or native child lease.
    /// The caller owns main-thread admission, generation/tree identity checks,
    /// fresh action validation, redraw/presentation and notification ordering.
    /// Every mutation, including through shared `core()` aliases, must enter
    /// this boundary or invalidate separately BEFORE changing anything. It does
    /// not intercept winit events or make arbitrary native query reentry safe.
    /// Use only with a host-owned surface, before calling `run`/`resumed`.
    ///
    /// # Panics
    /// Panics if the app is already borrowed, or owns a live winit window.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn update_owner_frame<R>(
        app: &Rc<RefCell<Self>>,
        invalidate: impl FnOnce(),
        change: impl FnOnce() -> R,
    ) -> (R, Option<WalkSnapshot>) {
        assert!(
            app.borrow().state.is_none(),
            "owner frame requires a host-owned surface"
        );
        invalidate();
        let result = change();
        let mut app = app.borrow_mut();
        let mut snapshot = None;
        // Even a clean tree needs a capture after an owner-only change or an
        // eager rebuilding setter. Keep its revision/epoch for cached replay.
        let rebuilt = app.try_rebuild_scene_with_snapshot(Some(&mut snapshot));
        if !rebuilt {
            if let Some(core) = &app.core {
                core.borrow_mut().tree_mut().mark_dirty();
            }
        }
        (result, if rebuilt { snapshot } else { None })
    }

    /// Command-C, X, V and A on the owned AppKit host, through the same
    /// clipboard and select-all paths as the winit shell's Ctrl/Cmd chords,
    /// and the Command or Control+B sidebar shortcut. `shortcut_text` is the
    /// layout's character for the key (the snapshot's
    /// `charactersIgnoringModifiers`), which select-all reads (#1206).
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    fn appkit_shortcut_key(&mut self, code: u16, chord: AppKitChord, shortcut_text: Option<&str>) {
        // A live composition owns the keyboard until it commits.
        if self.preedit.is_some() {
            return;
        }
        let key = crate::platform::physical_key_from_mac_code(code);
        // The shared shortcuts read the held-modifier flags, so a chord with
        // Shift or Option must present them, as the winit shell would.
        let held = (
            std::mem::replace(&mut self.cmd_held, chord.command),
            std::mem::replace(&mut self.ctrl_held, chord.control),
            std::mem::replace(&mut self.shift_held, chord.shift),
            std::mem::replace(&mut self.alt_held, chord.option),
        );
        // The key's logical identity is the layout's character, so the
        // labelled A selects all on AZERTY and the physical A key does not.
        // Without an ASCII one (a non-Latin layout such as Russian reports
        // its own letter), the physical A key stands for the letter.
        let logical = match shortcut_text.filter(|text| text.is_ascii()) {
            Some(text) => Some(Key::Character(text.into())),
            None => (key == PhysicalKey::Code(KeyCode::KeyA)).then(|| Key::Character("a".into())),
        };
        match key {
            _ if logical
                .as_ref()
                .is_some_and(|logical| self.is_select_all_shortcut(logical)) =>
            {
                // The same select-all function as the winit shell.
                let logical = logical.as_ref();
                if logical
                    .and_then(|logical| self.try_select_all_text(logical))
                    .is_none()
                {
                    let _ = self.apply_focused_text_field_logical_key(key, logical, None)
                        || self.apply_focused_textarea_logical_key(key, logical, None)
                        || self.apply_focused_command_logical_key(key, logical, None, false);
                }
            }
            // Copy, cut, paste and the sidebar shortcut still match the
            // physical key.
            PhysicalKey::Code(code @ (KeyCode::KeyC | KeyCode::KeyX | KeyCode::KeyV))
                if chord.command =>
            {
                let text = match code {
                    KeyCode::KeyC => "c",
                    KeyCode::KeyX => "x",
                    _ => "v",
                };
                let _ = self.try_clipboard_shortcut(&Key::Character(text.into()));
            }
            PhysicalKey::Code(KeyCode::KeyB) => {
                // The sidebar shortcut, as in the winit shell.
                if self.apply_sidebar_shortcut(&Key::Character("b".into()), false, false) {
                    self.rebuild_scene_from_tree();
                    self.request_redraw();
                }
            }
            _ => {}
        }
        (
            self.cmd_held,
            self.ctrl_held,
            self.shift_held,
            self.alt_held,
        ) = held;
    }

    #[cfg(all(test, target_os = "macos", feature = "appkit-host"))]
    fn appkit_command_key(&mut self, code: u16) {
        self.appkit_shortcut_key(
            code,
            AppKitChord {
                command: true,
                ..Default::default()
            },
            None,
        );
    }

    /// Install `host` as the clipboard and share host unless the application
    /// already supplied one.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub(crate) fn install_default_platform_host(
        &mut self,
        host: Rc<dyn mikui_core::platform::PlatformHost>,
    ) {
        if self.platform_host.is_none() {
            self.platform_host = Some(host);
        }
    }

    /// Deliver primary pointer, scroll and keyboard navigation input inside
    /// an owned AppKit frame update. Pass None on key-window loss to cancel
    /// held gestures. The host owns the session and native event dispatch.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub fn apply_appkit_input(
        &mut self,
        session: &mikui_native::appkit::AppKitInputSession<'_>,
        snapshot: Option<&mikui_native::appkit::AppKitInputSnapshot>,
    ) {
        self.bind_interaction();
        use mikui_native::appkit::AppKitInput;

        let Some(snapshot) = snapshot else {
            self.drop_preedit();
            self.cancel_window_input();
            self.blur_focused_text_field();
            self.handle_cursor_left();
            // The same owners the winit shell resets when its window loses focus.
            self.appkit_key_owner.clear();
            self.toasts.cancel();
            self.reset_resizable_input();
            self.menubars
                .lose_window_focus(self.interaction.focused_node);
            if self.open_rich_trigger().is_some() {
                self.dismiss_context_popup();
            }
            return;
        };
        if !session.accepts(snapshot) {
            return;
        }
        let input = snapshot.input();
        match input {
            AppKitInput::Key {
                code,
                pressed: true,
                repeat: false,
            } if snapshot.modifiers().command()
                // Control+B is the sidebar shortcut where Command is not held.
                || (snapshot.modifiers().control() && code == 11) =>
            {
                let modifiers = snapshot.modifiers();
                self.appkit_shortcut_key(
                    code,
                    AppKitChord {
                        command: modifiers.command(),
                        control: modifiers.control(),
                        shift: modifiers.shift(),
                        option: modifiers.option(),
                    },
                    snapshot.shortcut_text(),
                )
            }
            AppKitInput::Key {
                code,
                pressed,
                repeat,
            } => {
                let _ = self.appkit_key_event(snapshot, code, pressed, repeat);
            }
            AppKitInput::PointerMoved { .. }
            | AppKitInput::PointerButton { .. }
            | AppKitInput::PointerLeft
            | AppKitInput::Scroll { .. } => {
                // Shift extends a text selection.
                let shift = snapshot.modifiers().shift();
                let held = std::mem::replace(&mut self.shift_held, shift);
                self.dispatch_appkit_pointer(input);
                self.shift_held = held;
            }
            _ => {}
        }
    }

    /// One AppKit pointer event, through the same layers as the winit shell.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub(crate) fn dispatch_appkit_pointer(&mut self, input: mikui_native::appkit::AppKitInput) {
        self.bind_interaction();
        use mikui_native::appkit::{AppKitInput, AppKitScrollDelta};

        if input == AppKitInput::PointerLeft {
            // Ordinary departure from a window that stays key. An active drag
            // keeps its owner and continues from the next outside coordinate.
            self.toasts.cancel();
            self.handle_cursor_left();
            return;
        }
        let position = match input {
            AppKitInput::PointerMoved { position }
            | AppKitInput::PointerButton {
                position,
                button: 0 | 1,
                ..
            }
            | AppKitInput::Scroll { position, .. } => position,
            _ => return,
        };
        // The host-owned app has no winit backing scale. AppKit already
        // supplies logical points, leaving only the UI zoom to apply.
        let [x, y] = position.logical;
        self.pointer.update_cursor_raw(x, y);
        let cursor = crate::Point::new(x as f32 / self.ui_scale, y as f32 / self.ui_scale);
        // AppKit has one pointer. The same layers the winit shell consults
        // before window shortcuts see it first: Toasts, then resize drags.
        let pointer = crate::components::resizable::retained::ResizePointer::Mouse(
            crate::platform::DeviceId::dummy(),
        );
        let device = crate::platform::DeviceId::dummy();
        match input {
            AppKitInput::PointerMoved { .. } => {
                // An outside coordinate is a departure unless a drag owns the
                // pointer; a drag keeps updating while it runs outside.
                let size = self.scene.viewport;
                let dragging = self.resizable_input.press.is_some()
                    || self.slider_drag.is_some()
                    || self.scroll_drag.is_some()
                    || self.interaction.text_field_drag.is_some()
                    || self.text_gesture.is_some();
                if !dragging
                    && (cursor.x < 0.0
                        || cursor.y < 0.0
                        || cursor.x > size.width
                        || cursor.y > size.height)
                {
                    self.handle_cursor_left();
                    return;
                }
                if self.move_resizable_drag(pointer, cursor) {
                    return;
                }
                if self.open_rich_trigger().is_some() {
                    self.hover_context_row(cursor);
                }
                self.hover_menubar(cursor);
                self.update_scroll_thumb_drag(cursor);
                self.update_slider_drag(cursor);
                self.extend_text_field_drag_selection(cursor.x);
                self.drag_selectable_text(cursor);
                self.update_navigation_hover();
                let previous = self.interaction.hovered_node;
                self.update_hovered_node();
                self.route_anchored_hover(previous);
                self.update_chart_hover();
                self.update_cursor_icon();
            }
            AppKitInput::PointerButton {
                button: 1,
                pressed: true,
                ..
            } => {
                // An active divider drag and a popup painted above the page
                // both own the press, as in the winit shell.
                if self.route_toast_mouse(device, None)
                    || self.resizable_input.press.is_some()
                    || self.over_combobox_popup(cursor)
                {
                    return;
                }
                // A context menu opens on press, like an OS one.
                self.dismiss_menubar_outside(cursor);
                self.handle_secondary_press(cursor);
            }
            AppKitInput::PointerButton { button: 1, .. } => {}
            AppKitInput::PointerButton { pressed: true, .. } => {
                if self.route_toast_mouse(device, Some(crate::platform::ElementState::Pressed))
                    || self.resizable_input.press.is_some()
                    || self.begin_resizable_drag(pointer, cursor)
                {
                    return;
                }
                self.handle_mouse_press(cursor, self.clock.now());
            }
            AppKitInput::PointerButton { pressed: false, .. } => {
                if self.route_toast_mouse(device, Some(crate::platform::ElementState::Released))
                    || self.end_resizable_drag(pointer, false)
                {
                    return;
                }
                self.handle_mouse_release(cursor);
            }
            AppKitInput::Scroll { delta, .. } => {
                use crate::scroll::WheelDelta;
                if self.route_toast_mouse(device, None) {
                    return;
                }
                let delta = match delta {
                    AppKitScrollDelta::Lines([_, y]) => WheelDelta::Lines(-y as f32),
                    AppKitScrollDelta::Points([_, y]) => {
                        WheelDelta::Pixels(-y as f32 / self.ui_scale)
                    }
                };
                self.apply_wheel_at(cursor, delta);
            }
            _ => {}
        }
    }

    /// Schedule a repaint from an owner-thread event handler, including a
    /// host's winit user-event handler after applying application data with
    /// tracked tree setters. Repeated requests coalesce until `about_to_wait`.
    /// That callback requests the window redraw; `RedrawRequested` rebuilds
    /// a dirty tree before painting. A clean tree simply repaints its scene.
    ///
    /// This does not wake a sleeping event loop itself. A producer on another
    /// thread must first wake the owner (for example with `EventLoopProxy`).
    /// Hosts that own their GPU frame continue to use [`Self::update_frame`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn request_redraw(&mut self) {
        self.redraw_requested = true;
        self.skipped_frames.changed();
    }

    /// Push a surface-size update from a host that owns its own
    /// window/surface and drives mikui through [`WgpuApp::update_frame`]
    /// rather than letting this app own a winit window (#179, the
    /// host-embedding path that [`WgpuApp::update_frame`] already
    /// documents — #177). Before this method existed, that path had no
    /// way at all to tell `WgpuApp` its surface had resized: the viewport
    /// stayed at whatever `with_app_tree`'s construction-time default was
    /// for the life of the app.
    ///
    /// `physical_width` / `physical_height` are the host's render target
    /// size in physical pixels; `scale_factor` is the OS HiDPI scale the
    /// host's own window reports (`1.0` if the host doesn't track one).
    /// Recomputes the logical scene viewport — honouring the current
    /// [`WgpuApp::ui_scale`] the same way the winit-owned path's
    /// `Resized`/`ScaleFactorChanged` handlers do — and queues the rebuild
    /// (`WgpuApp::queue_viewport_resize`: updates `Scene::viewport` and
    /// marks the tree dirty, but does **not** walk it here) so the very
    /// next [`WgpuApp::update_frame`] call is the one that actually
    /// rebuilds and returns `true`. Rebuilding eagerly inside this method
    /// instead — as the winit-owned resize handlers correctly do — would
    /// clear the dirty bit before the host's next `update_frame()` call
    /// ever sees it, so a host that (per that method's own contract) only
    /// re-tessellates/re-uploads on a `true` return would never learn the
    /// resize was applied: no stale layout frame survives, but the host
    /// would never be told to stop drawing the previous one either.
    ///
    /// No-op when: the app owns a winit window (`WgpuApp::with_app_tree` run
    /// through [`WgpuApp`]'s own `ApplicationHandler`/`run` loop) — that
    /// path's own `Resized`/`ScaleFactorChanged` handlers already own
    /// viewport sync and must stay the single writer; or the reported size
    /// is zero (a minimized/occluded host surface) — mirrors the existing
    /// `sync_renderer_to_current_window_size` zero-size guard.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_surface_size(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f32,
    ) {
        if self.state.is_some() {
            return;
        }
        if physical_width == 0 || physical_height == 0 {
            return;
        }
        let os_scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor as f64
        } else {
            1.0
        };
        self.last_surface_size = Some((physical_width, physical_height, os_scale_factor));
        let viewport = logical_viewport_from_physical_size(
            crate::platform::PhysicalSize::new(physical_width, physical_height),
            self.effective_scale_factor_for(os_scale_factor),
        );
        self.queue_viewport_resize(viewport);
    }

    /// Update `Scene::viewport` in place and mark the tree dirty, without
    /// walking it (#179). The host-embedding counterpart to
    /// `WgpuApp::resize_scene_viewport`'s eager rebuild: a host polling
    /// [`WgpuApp::update_frame`]'s return value must be the one to trigger
    /// the actual walk, or it never observes the `true` that tells it to
    /// re-upload. See [`WgpuApp::set_surface_size`]'s doc for why eager
    /// rebuild is wrong on this path.
    ///
    /// A no-op on the raw-scene escape hatch (`self.core` is `None`) beyond
    /// the viewport update itself — mirrors `resize_scene_viewport`'s
    /// raw-scene branch; there is no tree to mark dirty.
    #[cfg(not(target_arch = "wasm32"))]
    fn queue_viewport_resize(&mut self, new_viewport: Size) {
        if self.scene.viewport != new_viewport {
            self.menubars.cancel_press();
            self.cancel_context_press();
        }
        self.toasts.cancel();
        self.scene.viewport = new_viewport;
        if let Some(core) = self.core.as_ref() {
            core.borrow_mut().tree_mut().mark_dirty();
        }
    }

    /// Fold [`WgpuApp::ui_scale`] into an OS-reported `scale_factor` so every
    /// physical→logical conversion in this module (viewport AND cursor
    /// position) divides by the same combined factor (#179, ADR 0006
    /// §"UI-scale setting"). A mismatch between the two — e.g. the viewport
    /// honouring `ui_scale` while hit-testing didn't — would silently
    /// misalign clicks the moment `ui_scale != 1.0`.
    #[cfg(not(target_arch = "wasm32"))]
    fn effective_scale_factor_for(&self, os_scale_factor: f64) -> f64 {
        os_scale_factor * self.ui_scale as f64
    }

    /// The combined factor a latched `MouseInput` cursor position must
    /// divide by to land in the same logical-pixel space `hit_tests` was
    /// produced against (#179). Reads the live window's OS `scale_factor`
    /// when one exists (`1.0` on the scene-only/no-window path), then
    /// folds in [`WgpuApp::ui_scale`] via [`WgpuApp::effective_scale_factor_for`]
    /// — the same helper the viewport computation uses, so the two can
    /// never silently disagree.
    #[cfg(not(target_arch = "wasm32"))]
    fn cursor_scale_factor(&self) -> f64 {
        let os_scale_factor = self
            .state
            .as_ref()
            .map(|s| s.window.scale_factor())
            .unwrap_or(1.0);
        self.effective_scale_factor_for(os_scale_factor)
    }

    /// Re-sync the viewport after [`WgpuApp::set_ui_scale`] changes the
    /// scale alone (no accompanying resize event), or right after
    /// `resumed()` creates the window (to pick up a `ui_scale` the caller
    /// set before `run()` — see ADR 0006 §"UI-scale setting"). Re-derives
    /// the physical size from whichever path is active: the live window on
    /// the winit-owned path (eager rebuild — that path isn't gated by
    /// `update_frame`'s return value), or the most recent
    /// [`WgpuApp::set_surface_size`] report on the host-embedding path
    /// (queued, not eager — see that method's doc for why). A no-op if
    /// neither has a size yet (construction-time default viewport stands
    /// until the first resize).
    #[cfg(not(target_arch = "wasm32"))]
    fn resync_viewport_for_ui_scale_change(&mut self) {
        if let Some(state) = self.state.as_ref() {
            let size = state.window.inner_size();
            if size.width == 0 || size.height == 0 {
                return;
            }
            // Deliberately does NOT call `arm_resize_redraw_pump()`: that
            // pump exists to bridge an actual Metal swapchain transition
            // during a real `Renderer::resize` (#99/#101) — this branch
            // never touches the renderer/surface config, only the logical
            // viewport, so there is no transition to bridge. Arming it
            // here (an earlier revision of #179 did) forced ~60 redraws
            // and opened the macOS `CursorMoved` bridge window on every
            // `resumed()` call, since this method also runs once at
            // startup to pick up a `ui_scale` set before `run()`.
            let viewport = logical_viewport_from_physical_size(
                size,
                self.effective_scale_factor_for(state.window.scale_factor()),
            );
            self.resize_scene_viewport(viewport);
            // Scheduling the actual repaint is the caller's job (#179
            // review follow-up): `set_ui_scale` sets `redraw_requested`
            // after calling this method, and `about_to_wait` is what
            // turns that into a real `request_redraw()` call. `resumed()`
            // (this method's other caller) already requests one
            // unconditionally right after, so neither caller needs this
            // method itself to touch the window.
        } else if let Some((width, height, os_scale_factor)) = self.last_surface_size {
            let viewport = logical_viewport_from_physical_size(
                crate::platform::PhysicalSize::new(width, height),
                self.effective_scale_factor_for(os_scale_factor),
            );
            self.queue_viewport_resize(viewport);
        }
    }

    /// Update the held scene for a new viewport on `WindowEvent::Resized`,
    /// honouring the per-path resize contract (ADR 0006 §"Resize behaviour
    /// contract"):
    ///
    /// - **Declarative / AppTree path** (`self.core` is `Some`): the scene
    ///   is a per-frame projection of the runtime tree, so a resize wipes
    ///   it and eagerly rebuilds from the (now-dirty) tree against the new
    ///   viewport.
    /// - **Raw-scene escape hatch** (`with_scene`, `self.core` is `None`):
    ///   the user owns the scene and its contract is "I gave you primitives;
    ///   render them across resizes." Replacing it with a fresh empty scene
    ///   wiped the user's primitives before first paint (#93). We now only
    ///   update the viewport in place so the primitives survive.
    #[cfg(not(target_arch = "wasm32"))]
    fn resize_scene_viewport(&mut self, new_viewport: Size) {
        self.menubars.cancel_press();
        self.cancel_context_press();
        self.toasts.cancel();
        if self.core.is_some() {
            self.scene = Scene::new(new_viewport);
            if let Some(core) = self.core.as_ref() {
                core.borrow_mut().tree_mut().mark_dirty();
            }
            self.rebuild_scene_from_tree();
        } else {
            self.scene.viewport = new_viewport;
        }
    }

    /// Present one owner-hosted frame and record whether it reached the
    /// screen. Retained Toast coverage follows the presented frame, and a
    /// skipped frame keeps the previous coverage. The owned loop has no winit
    /// redraw handler to do this.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub(crate) fn present_owner_frame(
        app: &Rc<RefCell<Self>>,
        present: impl FnOnce(&Self) -> bool,
    ) -> bool {
        let drawn = present(&app.borrow());
        let mut app = app.borrow_mut();
        let at_once = app.handle_render_outcome_for_redraw(if drawn {
            RenderOutcome::Drawn
        } else {
            RenderOutcome::Skipped
        });
        // This host takes no retry at once from the answer, so pace it.
        if at_once && !drawn {
            let now = app.clock.now();
            app.retry_skipped_frame(now);
        }
        drawn
    }

    /// Advance first-paint retry state for a completed render outcome and
    /// report whether the caller should schedule another `request_redraw()`.
    ///
    /// Background (#93 round-N+1): `resumed()` schedules exactly one redraw
    /// after creating the window. wgpu returns [`RenderOutcome::Skipped`]
    /// when the surface isn't ready yet (Timeout / Occluded / Validation),
    /// and the event loop has no other redraw trigger on an idle UI — so a
    /// `Skipped` first frame left the window blank-gray until the user
    /// resized or interacted. The fix reschedules on `Skipped` **only while
    /// first paint is pending** (capped to avoid an occluded-window spin):
    ///
    /// - `Drawn`: first paint succeeded — clear the flag; also consume one
    ///   frame of the resize pump budget (#99: the pump decays on presented
    ///   frames, not `about_to_wait` ticks). Idle afterwards.
    /// - `Skipped`: retry at once while `first_paint_pending` and retries
    ///   remain, then at a slowing pace until a frame is drawn
    ///   ([`skipped_frames`]).
    ///   `Skipped` never touches the resize pump — skipped frames don't burn
    ///   its budget (like a redraw-on-demand pump).
    /// - `NeedsReconfigure`: surface was reconfigured by the caller; drive
    ///   another frame and keep first paint pending.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_render_outcome_for_redraw(&mut self, outcome: RenderOutcome) -> bool {
        self.record_render_outcome(outcome, self.clock.now())
    }

    /// [`handle_render_outcome_for_redraw`](Self::handle_render_outcome_for_redraw)
    /// at a given time.
    #[cfg(not(target_arch = "wasm32"))]
    fn record_render_outcome(&mut self, outcome: RenderOutcome, now: std::time::Instant) -> bool {
        match outcome {
            RenderOutcome::Drawn => {
                // First: what follows may ask for another frame.
                self.skipped_frames.reset();
                self.presented_frame_count += 1;
                self.present_toasts();
                self.rich_menus.presented();
                self.first_paint_pending = false;
                self.consume_resize_redraw_frame();
                false
            }
            RenderOutcome::Skipped => {
                if !self.first_paint_pending {
                    self.toasts.skipped(self.cursor_scale_factor(), now);
                }
                if self.first_paint_pending && self.first_paint_skip_retries > 0 {
                    self.first_paint_skip_retries -= 1;
                    true
                } else {
                    self.retry_skipped_frame(now);
                    false
                }
            }
            RenderOutcome::NeedsReconfigure => true,
        }
    }

    /// Arm the resize-active redraw pump (#99). Called from the `Resized`
    /// and `ScaleFactorChanged` handlers. Subsequent arms reset the counter
    /// to the cap rather than stacking (Codex Q2) — a fresh resize event
    /// renews the recovery window, it doesn't extend it unbounded.
    ///
    /// Also stamps `last_resize_frame` with the current `frame_counter` (#101)
    /// to (re)open the active-resize window that gates the `CursorMoved` M2
    /// bridge. The two pieces of state are armed together but decay
    /// independently: the pump drains on presented `Drawn` frames, while the
    /// active-resize window expires on a frame-count timeout.
    #[cfg(not(target_arch = "wasm32"))]
    fn arm_resize_redraw_pump(&mut self) {
        self.resize_redraw_pending = RESIZE_REDRAW_PUMP_TICKS;
        self.last_resize_frame = Some(self.frame_counter);
    }

    /// True while inside the active-resize window (#101): a live-resize
    /// gesture armed `last_resize_frame` within the last
    /// [`RESIZE_ACTIVE_WINDOW_FRAMES`] frames. Gates the `CursorMoved` M2
    /// redraw bridge.
    ///
    /// Deliberately independent of `resize_redraw_pending`: encoding this guard
    /// as `resize_redraw_pending > 0` is circular (a drained pump reads as "not
    /// resizing" exactly when the residual fast-shrink vibration needs
    /// cursor-driven redraws — Codex 2026-06-09 #101 review P1#2). The
    /// frame-counter timeout closes the window even if the pump is still armed,
    /// and keeps it open even if the pump has drained — they track orthogonal
    /// questions ("is the gesture recent?" vs "does the pump have budget?").
    #[cfg(not(target_arch = "wasm32"))]
    fn in_active_resize_window(&self) -> bool {
        match self.last_resize_frame {
            None => false,
            Some(armed_at) => {
                self.frame_counter.saturating_sub(armed_at) < RESIZE_ACTIVE_WINDOW_FRAMES
            }
        }
    }

    /// Whether a `CursorMoved` event should drive the M2 redraw bridge this
    /// tick (#101). The active-resize-window state machine
    /// ([`WgpuApp::in_active_resize_window`]) is **shared infra** — armed,
    /// decayed, and unit-tested identically on every native target — but the
    /// cursor-driven redraw it gates is **macOS-only**: only macOS exhibits
    /// the fast-shrink residual vibration #101 fixes, and the brief scopes the
    /// fix to macOS ("macos fast-resize residual vibration"). On Windows/Linux
    /// the bridge folds to a constant `false` at compile time (`#[cfg]`, not a
    /// runtime `cfg!` branch), so ordinary cursor motion during a resize stays
    /// quiescent there — no behavior change on those platforms.
    ///
    /// The shared predicate is still evaluated on every target so the state
    /// machine and its backing fields stay live (and identically exercised by
    /// the cross-platform unit tests); only the *bridge action* gates on the
    /// platform.
    #[cfg(not(target_arch = "wasm32"))]
    fn cursor_moved_should_request_redraw(&self) -> bool {
        let in_active_resize = self.in_active_resize_window();
        #[cfg(target_os = "macos")]
        {
            in_active_resize
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = in_active_resize;
            false
        }
    }

    /// True while the resize pump is armed — i.e. `about_to_wait` should
    /// drive another redraw this tick. A pure read: the pump is *not*
    /// drained by being asked whether to redraw (a budgeted resize-redraw pump — the
    /// budget is measured in presented frames, not event-loop ticks).
    #[cfg(not(target_arch = "wasm32"))]
    fn resize_redraw_pump_armed(&self) -> bool {
        self.resize_redraw_pending > 0
    }

    /// True while the text-field focus-ring fade (#457) still has an
    /// anchor to drive. Reports presence (`focus_ring_fade_anchor.is_some()`),
    /// not "not yet done": the one read of
    /// [`mikui_runtime::animation::advance`]'s `done` that actually matters
    /// happens inside `rebuild_scene_from_tree` itself, which is also what
    /// clears the anchor back to `None` — this method and that clear must
    /// never race off two separate `elapsed()` reads, or the fade's own
    /// final `1.0` frame could be dropped (polled here as "already done,
    /// skip the redraw" microseconds before a rebuild would have painted
    /// it). Used both to keep driving redraws every `about_to_wait` tick
    /// while a fade is anchored (same `request_redraw` call the resize
    /// pump shares) and to force `RedrawRequested` to rebuild the scene
    /// each of those ticks, since `AppTree::is_dirty` has no way to see
    /// this host-side timer either (same reasoning as
    /// `caret_blink_redraw_pending`, but computed fresh here instead of
    /// edge-triggered, because every tick's interpolated color is new, not
    /// just the on/off transitions a boolean blink has).
    #[cfg(not(target_arch = "wasm32"))]
    fn focus_ring_fade_in_progress(&self) -> bool {
        self.focus_ring_fade_anchor.is_some()
    }

    /// Consume one frame of the resize pump budget. Called only on a
    /// successful `RenderOutcome::Drawn` (operator's 2026-06-09
    /// deep-read): the active-redraw window measures *presented* frames, so
    /// `Skipped` frames under GPU pressure during fast resize do not burn the
    /// budget — otherwise the bridge exhausts before the gesture ends and the
    /// jerk persists. The saturating check prevents underflow at `0`.
    #[cfg(not(target_arch = "wasm32"))]
    fn consume_resize_redraw_frame(&mut self) {
        if self.resize_redraw_pending > 0 {
            self.resize_redraw_pending -= 1;
        }
    }

    /// Last chance sync before drawing. During fast macOS live-resize the
    /// platform layer can advance before the matching `Resized` event has
    /// drained through winit. If we acquire/present against the stale surface
    /// config in that window, CoreAnimation may scale the previous drawable
    /// for a frame. Query the authoritative window size at redraw time and
    /// bring both renderer config and logical scene viewport forward before
    /// we build vertices.
    #[cfg(not(target_arch = "wasm32"))]
    fn sync_renderer_to_current_window_size(&mut self) {
        let ui_scale = self.ui_scale;
        let new_viewport = {
            let Some(state) = self.state.as_mut() else {
                return;
            };
            let size = state.window.inner_size();
            if size.width == 0 || size.height == 0 {
                return;
            }
            if state.renderer.size() == (size.width, size.height) {
                return;
            }
            state.renderer.resize(size.width, size.height);
            logical_viewport_from_physical_size(size, state.window.scale_factor() * ui_scale as f64)
        };
        self.resize_scene_viewport(new_viewport);
        self.arm_resize_redraw_pump();
    }

    #[cfg(all(winit_shell, not(target_arch = "wasm32")))]
    fn window_attributes(&self) -> WindowAttributes {
        let viewport = self.scene.viewport;
        let attrs = Window::default_attributes()
            .with_title(self.window_title.clone())
            .with_inner_size(crate::platform::LogicalSize::new(
                viewport.width as f64,
                viewport.height as f64,
            ));
        #[cfg(target_os = "macos")]
        let attrs = if self.embedded_titlebar {
            apply_embedded_titlebar(attrs)
        } else {
            attrs
        };
        // #558 vibrancy review Finding 2: `install_vibrancy` only installs
        // the `NSVisualEffectView` behind the window's content — nothing
        // shows through it unless the window itself (and, separately, the
        // renderer's surface/clear — see `resumed`'s own `Renderer::new`
        // call) is actually configured for transparency. Gated to macOS
        // (not just `self.vibrancy`): elsewhere `install_vibrancy` is a
        // documented no-op, so an always-transparent window there would
        // just be see-through with no blur behind it.
        #[cfg(target_os = "macos")]
        let attrs = if self.vibrancy {
            attrs.with_transparent(true)
        } else {
            attrs
        };
        attrs
    }

    /// Fire the action attached to `click_hit` through the tree's
    /// `ActionRegistry`. Returns true if a redraw signal was raised.
    /// Caller must have already resolved `click_hit` via the press-to-
    /// arm state machine (see [`crate::pointer::PointerState::on_release`]).
    #[cfg(not(target_arch = "wasm32"))]
    fn fire_action(
        &mut self,
        click_hit: crate::pointer::ClickHit,
        cursor: crate::types::Point,
    ) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        // #1205: measure the click against the entry in its own layout space.
        let cursor = click_hit.local_cursor.unwrap_or(cursor);

        // #580/#597/#598: a dynamically-activated Custom node
        // (`"toggle"`, `"segmented_select"`, …) has a `HitTestEntry` that
        // carries no `action` at render time — the real action isn't
        // known until the click/drag has actually run, and (for
        // `"segmented_select"`) depends on exactly where within the
        // entry's own `rect` the release landed. `dispatch_custom_click`
        // resolves it through the node's own core write-back helper (the
        // same one every backend's activation path calls) instead of
        // reimplementing it here; `None` means `click_hit.node` isn't one
        // of those, so fall back to the ordinary fixed action.
        let (dispatch_result, clicked_a_select) = {
            let mut core_mut = core.borrow_mut();
            let clicked_a_select = matches!(
                core_mut.tree().get(click_hit.node).map(|n| &n.kind),
                Some(NodeKind::Custom { type_name, .. }) if type_name == "select"
            );
            let dispatch_result =
                crate::pointer::dispatch_custom_hit(core_mut.tree_mut(), click_hit, cursor);
            (dispatch_result, clicked_a_select)
        };
        let action_id = match dispatch_result {
            Some(action_id) => {
                // #581 review round 11: "Closing a keyboard-opened
                // Select can leave its focused trigger entirely
                // offscreen." A pointer click closes a Select the exact
                // same two ways a key can — an option row
                // (`select::select`) or re-clicking its own trigger
                // while open (`select::toggle`) — and leaves
                // `self.focused_node` on it just like Enter/Space/
                // Escape do (`WgpuApp::sync_focused_node_on_click`
                // already focused it on the preceding press), with the
                // identical "list scrolled deep, trigger now offscreen"
                // risk. Mirrors
                // `WgpuApp::apply_custom_control_key_down`'s own round
                // 11 fix — including its "still open" branch, which
                // additionally fixes a pointer click *opening* the list
                // (clicking the trigger, or `select::select` on an
                // already-closed one — neither reachable in practice,
                // but harmless) never having scrolled its newly-open
                // highlight into view at all, unlike every keyboard
                // path since round 9.
                if clicked_a_select && self.interaction.focused_node == Some(click_hit.node) {
                    self.rebuild_scene_from_tree();
                    if self.select_is_open(click_hit.node) {
                        self.scroll_select_highlight_into_view(click_hit.node);
                    } else {
                        self.scroll_into_view(click_hit.node);
                    }
                }
                // Already marked dirty by `dispatch_custom_click`. A
                // dynamically-activated node with nothing registered
                // to fire (e.g. a toggle with no `on_change`) still
                // redraws — don't fall through to the plain
                // "no action, no redraw" `false` below.
                if action_id.is_none() {
                    return true;
                }
                action_id
            }
            None => click_hit.action,
        };
        let Some(action_id) = action_id else {
            return false;
        };
        self.fire_action_id(action_id)
    }

    /// Fire `action_id` through the tree's `ActionRegistry`. Returns true
    /// if a redraw signal was raised. The `ActionId`-taking half of
    /// [`WgpuApp::fire_action`], split out so [`WgpuApp::handle_activation_key`]
    /// (#588 — a keyboard Enter/Space activating the focused `Button`) can
    /// reach the exact same firing path a mouse click does without first
    /// needing a [`crate::pointer::ClickHit`], which only a real hit-test
    /// ever produces.
    #[cfg(not(target_arch = "wasm32"))]
    fn fire_action_id(&mut self, action_id: ActionId) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };

        // A command may replace its own subtree. Keep the action alive
        // through dispatch without holding a borrow of the tree.
        let action = core.borrow().tree().actions().get(action_id).cloned();
        let mut ctx = mikui_runtime::RuntimeCtx::default();
        if let Some(action) = action {
            if let Ok(mut handler) = action.try_borrow_mut() {
                handler(&mut ctx);
            }
        }
        self.finish_local_action(ctx)
    }

    /// Fire the change handlers that user edits queued, for the event paths
    /// that hold `&mut self`. Call with no borrow of `core` held.
    #[cfg(not(target_arch = "wasm32"))]
    fn fire_action_reports(&mut self) {
        if let Some(core) = &self.core {
            fire_action_reports(core);
        }
        // A handler may have asked for the theme toggle.
        self.finish_local_action(Default::default());
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn finish_local_action(&mut self, mut ctx: mikui_runtime::RuntimeCtx) -> bool {
        if ctx.is_dirty() {
            if let Some(core) = &self.core {
                core.borrow_mut().tree_mut().mark_dirty();
            }
        }
        // #569: a showcase's visible theme-toggle button just fired (its
        // `on_press` handler, run above via `actions().fire`, has no
        // `RuntimeCtx` to signal through — see `theme_toggle_requested`'s
        // doc). `take` unconditionally, even if the feature isn't armed —
        // a stray `true` left behind from a click while disarmed must not
        // then fire on some later click after the host arms it.
        let theme_toggle_requested = self.theme_toggle_requested.take();
        if self.theme_toggle_enabled && theme_toggle_requested {
            self.toggle_theme();
        }
        ctx.drain_emitted()
            .iter()
            .any(|s| matches!(s, RuntimeSignal::RequestRedraw))
    }

    /// Innermost `ScrollArea` (smallest viewport rect, matching
    /// `apply_wheel_to_scroll_area`'s #328 tie-break) whose viewport
    /// contains `cursor`, if any. Shared routing rule: `apply_key_to_scroll_area`
    /// (#335) reuses it for arrow/Page Up/Down keys so hover-routed
    /// keyboard input lands on the same `ScrollArea` wheel input would.
    #[cfg(not(target_arch = "wasm32"))]
    fn scroll_area_at(&self, cursor: crate::types::Point) -> Option<(NodeId, crate::types::Rect)> {
        self.scroll_areas
            .iter()
            .copied()
            .filter(|(id, rect)| {
                crate::types::rect_contains(*rect, cursor)
                    && self.overlay_allows_scroll_at(*id, cursor)
            })
            .min_by(|(_, a), (_, b)| {
                (a.size.width * a.size.height).total_cmp(&(b.size.width * b.size.height))
            })
    }

    /// Routes wheel input to the Combobox or Menubar popup under the cursor, otherwise
    /// to the innermost `ScrollArea` (#328) — see [`Self::scroll_area_at`].
    /// Returns `true` when the caller should rebuild and redraw.
    ///
    /// The *real* clamp against content/viewport length runs at the next
    /// rebuild's `apply_scroll_offsets` pass (`walker.rs`) against freshly
    /// computed layout — this method has no layout data of its own to
    /// clamp against, so it only floors the stored offset at zero (via a
    /// throwaway [`ScrollState`] with a deliberately unbounded
    /// `content_len`) and otherwise lets it move freely; an over-scroll
    /// recorded here is silently re-clamped down on the next rebuild,
    /// never visible to a frame that actually paints.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_wheel_to_scroll_area(&mut self, delta: MouseScrollDelta) -> bool {
        let Some(cursor) = self.pointer.cursor_logical(self.cursor_scale_factor()) else {
            return false;
        };
        let wheel_delta = match delta {
            // Dimensionless notches, not a physical quantity — no DPI
            // conversion needed; `WHEEL_LINE_HEIGHT_PX` below is already a
            // fixed logical-pixel constant.
            MouseScrollDelta::LineDelta(_, y) => crate::scroll::WheelDelta::Lines(-y),
            // #341: winit reports `PixelDelta` (precision trackpad) in
            // *physical* pixels, but every other quantity here — cursor
            // position, layout rects, `ScrollState`'s own offset — is in
            // logical pixels (the same space `cursor_scale_factor()`
            // converts into for hit-testing just above). Dividing by that
            // same effective factor keeps a wheel-driven scroll the same
            // visual distance regardless of display/UI scaling; without
            // it, a 20px trackpad delta at 2x scaling moved content 40
            // logical pixels instead of 20.
            MouseScrollDelta::PixelDelta(pos) => {
                crate::scroll::WheelDelta::Pixels(-(pos.y / self.cursor_scale_factor()) as f32)
            }
        };
        self.apply_wheel_at(cursor, wheel_delta)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_wheel_at(
        &mut self,
        cursor: crate::Point,
        wheel_delta: crate::scroll::WheelDelta,
    ) -> bool {
        self.bind_interaction();
        if self.combobox_wheel(cursor, wheel_delta) {
            return true;
        }
        if let Some(changed) = self.context_wheel(cursor, wheel_delta) {
            return changed;
        }
        if self.hover_card_surface_at(cursor) {
            return false;
        }
        if let Some(changed) = self.menubars.wheel(cursor, wheel_delta) {
            return changed;
        }
        if let Some(core) = &self.core {
            let popup =
                crate::pointer::ChoiceScroll::at(core.borrow().tree(), &self.hit_tests, cursor);
            if let Some(popup) = popup {
                popup.wheel(core.borrow_mut().tree_mut(), wheel_delta);
                return true;
            }
        }
        let Some((scroll_id, _)) = self.scroll_area_at(cursor) else {
            return false;
        };
        let current = self
            .interaction
            .scroll_offsets
            .get(&scroll_id)
            .copied()
            .unwrap_or(0.0);
        let mut state = crate::scroll::ScrollState::new(f32::MAX / 4.0, 0.0);
        state.scroll_to(current);
        state.apply_wheel(wheel_delta, WHEEL_LINE_HEIGHT_PX);
        let new_offset = state.offset();
        if (new_offset - current).abs() < f32::EPSILON {
            return false;
        }
        self.interaction
            .scroll_offsets
            .insert(scroll_id, new_offset);
        true
    }

    /// Every live `ScrollArea` the last rebuild walked, in document order
    /// (outermost-first for nested areas) — the public counterpart of the
    /// private hit-test list `WindowEvent::MouseWheel` routes through, for
    /// a host that drives scrolling from outside the winit event stream
    /// (a gamepad, a scripted tour, an accessibility bridge) and so has no
    /// cursor to pick an area with. Pair with [`WgpuApp::scroll_area_by`].
    /// Empty before the first rebuild. Generic: nothing here knows which
    /// input device the host reads.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn scroll_area_ids(&self) -> Vec<NodeId> {
        // `scroll_areas` is in walker completion order (children before
        // their ancestors), so the documented document order is rebuilt
        // from a pre-order walk of the tree.
        let Some(core) = self.core.as_ref() else {
            return self.scroll_areas.iter().map(|&(id, _)| id).collect();
        };
        let core = core.borrow();
        let tree = core.tree();
        let live: std::collections::HashSet<NodeId> =
            self.scroll_areas.iter().map(|&(id, _)| id).collect();
        let mut out = Vec::with_capacity(live.len());
        let mut stack = vec![tree.root()];
        while let Some(id) = stack.pop() {
            if live.contains(&id) {
                out.push(id);
            }
            if let Some(node) = tree.get(id) {
                stack.extend(node.children.iter().rev().copied());
            }
        }
        out
    }

    /// Scroll the `ScrollArea` `node` by `delta` logical pixels (positive
    /// scrolls content up, i.e. reveals what is further down), then
    /// rebuilds the scene and schedules a redraw — the same
    /// offset-write + rebuild a `WindowEvent::MouseWheel` over that area
    /// performs, minus the cursor hit-test. Returns `true` if the stored
    /// offset changed; `false` for an unknown `node`, a non-finite
    /// `delta`, or an offset already pinned at the top or bottom (or content
    /// that fits its viewport). The offset is
    /// floored at zero here and clamped against the real content length
    /// by the rebuild's `apply_scroll_offsets` pass, exactly like wheel
    /// input.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn scroll_area_by(&mut self, node: NodeId, delta: f32) -> bool {
        self.bind_interaction();
        if !delta.is_finite() {
            return false;
        }
        let Some(&(_, rect)) = self.scroll_areas.iter().find(|&&(id, _)| id == node) else {
            return false;
        };
        // Clamp against the real scroll limit (border-inset viewport and
        // content length from the last rebuild — same inputs
        // `apply_key_to_scroll_area` uses), so an already-pinned bottom or
        // content that fits its viewport reports `false` instead of
        // rebuilding and redrawing an unchanged scene.
        let viewport_height = self
            .scroll_viewports
            .get(&node)
            .copied()
            .unwrap_or_else(|| {
                crate::components::ScrollAreaViewport::new(
                    rect,
                    self.theme.scroll_area_container().corner_radius,
                    self.theme.tokens.spacing.stroke_width_hairline,
                )
            })
            .rect
            .size
            .height;
        let content_len = self
            .scroll_content_lens
            .get(&node)
            .copied()
            .unwrap_or(viewport_height);
        let current = self
            .interaction
            .scroll_offsets
            .get(&node)
            .copied()
            .unwrap_or(0.0);
        let mut state = crate::scroll::ScrollState::new(content_len, viewport_height);
        state.scroll_to(current);
        let clamped_current = state.offset();
        state.scroll_by(delta);
        let new_offset = state.offset();
        if (new_offset - clamped_current).abs() < f32::EPSILON {
            return false;
        }
        self.interaction.scroll_offsets.insert(node, new_offset);
        self.rebuild_scene_from_tree();
        self.redraw_requested = true;
        true
    }

    /// Begin a scrollbar-thumb drag if `cursor` lands on a live
    /// `ScrollArea`'s painted thumb rect (#335), recomputing that rect
    /// via [`crate::components::scroll_area_regions`] — the same pure
    /// geometry `render_scroll_area` draws from — against the content/
    /// viewport length and offset the last rebuild stored. Only a
    /// `ScrollArea` the renderer actually drew a scrollbar for
    /// (`ScrollState::is_scrollable`) can be hit; the walker skips
    /// painting one at all otherwise, so a cursor "inside" its track rect
    /// must not arm a drag against chrome nothing rendered. Returns
    /// `true` if a drag began — the caller must not also run its normal
    /// press-to-arm click handling for this press.
    ///
    /// Iterates `scroll_areas` in **reverse**: `render_scroll_area`
    /// (`walker.rs`) paints a `ScrollArea`'s own scrollbar *after*
    /// recursing into its children, so for two nested, visually-
    /// overlapping `ScrollArea`s (e.g. an inner one flush against its
    /// ancestor's edge, both scrollbars sharing the same screen column)
    /// the *outer* one's chrome paints last — on top — even though its
    /// `NodeLayout` entry (and so its `scroll_areas` position) is pushed
    /// after the inner one's for the same completion-order reason. A
    /// forward scan would match the inner (visually covered) thumb first;
    /// reverse order checks the most-recently-painted (topmost) one
    /// first, mirroring [`crate::pointer::hit_entry`]'s own "iterate in
    /// reverse, latest-painted wins" convention for ordinary hit-testing.
    #[cfg(not(target_arch = "wasm32"))]
    fn begin_scroll_thumb_drag(&mut self, cursor: crate::types::Point) -> bool {
        for &(scroll_id, rect) in self.scroll_areas.iter().rev() {
            if !self.overlay_allows_scroll_at(scroll_id, cursor) {
                continue;
            }
            // #513 review round 8: `viewport` is the walk's *one*
            // computation of the border-inset content space
            // (`walker::apply_scroll_offsets`), published through
            // `WalkOutput::scroll_viewports` — `ScrollState`'s own extent
            // and `scroll_area_regions`'s track/thumb geometry both read
            // from it, never separately re-deriving it from the outer
            // `rect` the way this function and `render_scroll_area` used
            // to disagree (round 4's paint-vs-hit-test drift, recurring).
            let viewport = self
                .scroll_viewports
                .get(&scroll_id)
                .copied()
                .unwrap_or_else(|| {
                    crate::components::ScrollAreaViewport::new(
                        rect,
                        self.theme.scroll_area_container().corner_radius,
                        self.theme.tokens.spacing.stroke_width_hairline,
                    )
                });
            let content_len = self
                .scroll_content_lens
                .get(&scroll_id)
                .copied()
                .unwrap_or(viewport.rect.size.height);
            let mut state = crate::scroll::ScrollState::new(content_len, viewport.rect.size.height);
            state.scroll_to(
                self.interaction
                    .scroll_offsets
                    .get(&scroll_id)
                    .copied()
                    .unwrap_or(0.0),
            );
            if !state.is_scrollable() {
                continue;
            }
            let regions = crate::components::scroll_area_regions(
                viewport.rect,
                crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
                viewport.corner_radius,
                &state,
                self.theme.scrollbar().min_thumb_len,
            );
            if !crate::types::rect_contains(regions.thumb_rect, cursor) {
                continue;
            }
            // The outside-press path has already handled dismissal. Only
            // scrollbars in the receiving panel can preempt its controls.
            if let (Some(panel), Some(core)) = (self.popovers.top(), &self.core) {
                if !panel.contains(core.borrow().tree(), scroll_id) {
                    continue;
                }
            }
            let track_origin_y = regions.track_rect.origin.y;
            let thumb_pos = regions.thumb_rect.origin.y - track_origin_y;
            state.begin_drag(
                cursor.y - track_origin_y,
                thumb_pos,
                regions.thumb_rect.size.height,
            );
            self.scroll_drag = Some((scroll_id, state));
            return true;
        }
        false
    }

    /// Continue an in-progress scrollbar-thumb drag to `cursor` (#335);
    /// a no-op returning `false` if no drag is in progress. Recomputes
    /// the dragged `ScrollArea`'s current rect/content length each call
    /// (not just once at drag start) via [`ScrollState::set_extent`] and
    /// [`crate::components::scroll_area_regions`], so a window resize
    /// mid-drag re-clamps against fresh geometry instead of a stale
    /// snapshot — the grab offset itself (`ScrollState`'s own internal
    /// `drag_grab`) still anchors to wherever the thumb was first
    /// grabbed, exactly as [`ScrollState::drag_to`] already guarantees
    /// for any other caller.
    #[cfg(not(target_arch = "wasm32"))]
    fn update_scroll_thumb_drag(&mut self, cursor: crate::types::Point) -> bool {
        let Some((scroll_id, state)) = self.scroll_drag.as_mut() else {
            return false;
        };
        let scroll_id = *scroll_id;
        let Some(&(_, rect)) = self.scroll_areas.iter().find(|&&(id, _)| id == scroll_id) else {
            // The dragged ScrollArea dropped out of the tree mid-gesture;
            // stop rather than drag against stale geometry.
            self.scroll_drag = None;
            return false;
        };
        let viewport = self
            .scroll_viewports
            .get(&scroll_id)
            .copied()
            .unwrap_or_else(|| {
                crate::components::ScrollAreaViewport::new(
                    rect,
                    self.theme.scroll_area_container().corner_radius,
                    self.theme.tokens.spacing.stroke_width_hairline,
                )
            });
        let content_len = self
            .scroll_content_lens
            .get(&scroll_id)
            .copied()
            .unwrap_or(viewport.rect.size.height);
        state.set_extent(content_len, viewport.rect.size.height);
        let regions = crate::components::scroll_area_regions(
            viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            state,
            self.theme.scrollbar().min_thumb_len,
        );
        state.drag_to(
            regions.track_rect.size.height,
            regions.thumb_rect.size.height,
            cursor.y - regions.track_rect.origin.y,
        );
        self.interaction
            .scroll_offsets
            .insert(scroll_id, state.offset());
        true
    }

    /// Recompute `interaction.hovered_node` from the live cursor against the
    /// last rebuild's `hit_tests` (#294) and update it if it changed.
    /// Returns `true` exactly when it changed — the caller's signal to
    /// rebuild. Hover is view state the tree does not hold, so the tree is
    /// not dirtied: a repaint is requested and [`WalkCache`] drops only the
    /// entries the change can reach.
    ///
    /// Only nodes with hover chrome are admitted: a shared hover
    /// presentation on an enabled node, or one of the cases below. For
    /// sliders the thumb has a halo, but the wider track is just a target.
    #[cfg(not(target_arch = "wasm32"))]
    fn update_hovered_node(&mut self) -> bool {
        let scale = self.cursor_scale_factor();
        let raw_hover = self.page_hover(scale);
        let filtered_hover = raw_hover.filter(|&id| {
            let Some(core) = self.core.as_ref() else {
                return false;
            };
            let core_ref = core.borrow();
            let Some(node) = core_ref.tree().get(id) else {
                return false;
            };
            if let NodeKind::Custom { type_name, props } = &node.kind {
                if type_name == "slider" {
                    let Some(point) = self.pointer.cursor_logical(scale) else {
                        return false;
                    };
                    return self
                        .hit_tests
                        .iter()
                        .find(|hit| hit.node == id)
                        .is_some_and(|hit| {
                            let point = match hit.transform.as_ref().and_then(|t| t.inverse()) {
                                Some(inverse) => inverse.apply(point),
                                None if hit.transform.is_some() => return false,
                                None => point,
                            };
                            self.slider_grab_offset(props, hit.rect, point).is_some()
                        });
                }
            }
            crate::components::hover::reacts(core_ref.tree(), id)
                || matches!(&node.kind, NodeKind::Button(b) if !b.disabled)
                || matches!(&node.kind, NodeKind::Custom {type_name, ..} if type_name == "hover_card_trigger" || type_name == "chart")
                || mikui_core::components::overlay::routed(core_ref.tree(), id)
                || node.resolved.hover.is_some()
        });
        if filtered_hover == self.interaction.hovered_node {
            return false;
        }
        self.interaction.hovered_node = filtered_hover;
        self.tree_repaint = true;
        true
    }

    /// Recompute [`WgpuApp::armed_node`] from [`crate::pointer::PointerState::armed`]
    /// *or* [`WgpuApp::key_pressed_button`] (#588 — a real mouse press and a
    /// held keyboard Enter/Space both arm the same visual, so the renderer
    /// never needs to know which one is live) and update it if it changed
    /// (#366) — mirrors [`WgpuApp::update_hovered_node`] exactly, including
    /// the enabled Button/Toggle filter. Unlike hover, a change calls
    /// `mark_dirty`: `armed_node` rides `WalkCache`'s epoch flush. Returns
    /// `true` exactly when it changed — the caller's signal to rebuild.
    #[cfg(not(target_arch = "wasm32"))]
    fn update_armed_node(&mut self) -> bool {
        let raw_armed = self
            .pointer
            .armed()
            .or_else(|| self.key_pressed_button.as_ref().map(|&(id, _, _)| id));
        let filtered_armed = raw_armed.filter(|&id| {
            let Some(core) = self.core.as_ref() else {
                return false;
            };
            let core_ref = core.borrow();
            matches!(core_ref.tree().get(id).map(|node| &node.kind), Some(NodeKind::Button(b)) if !b.disabled)
                || KeyboardActivation::is_actionable(core_ref.tree(), id, self.scene.viewport.width)
        });
        if filtered_armed == self.armed_node {
            return false;
        }
        self.armed_node = filtered_armed;
        if let Some(core) = self.core.as_ref() {
            core.borrow_mut().tree_mut().mark_dirty();
        }
        true
    }

    /// Ask the window for one more frame.
    #[cfg(not(target_arch = "wasm32"))]
    fn redraw_window(&self) {
        #[cfg(winit_shell)]
        if let Some(outbox) = &self.outbox {
            outbox.push(effects::Effect::Redraw);
            return;
        }
        if let Some(state) = self.state.as_ref() {
            state.window.request_redraw();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn set_window_cursor(&self, cursor: PointerCursor) {
        #[cfg(winit_shell)]
        if let Some(outbox) = &self.outbox {
            outbox.push(effects::Effect::Cursor(match cursor {
                PointerCursor::Default => mikui_core::platform::CursorKind::Default,
                PointerCursor::Pointer => mikui_core::platform::CursorKind::Pointer,
                PointerCursor::Text => mikui_core::platform::CursorKind::Text,
            }));
            return;
        }
        if let Some(state) = self.state.as_ref() {
            state.window.set_cursor(winit_cursor_icon(cursor));
        }
    }

    /// Switch the input method. Off also drops the marked text on macOS.
    #[cfg(not(target_arch = "wasm32"))]
    fn set_window_ime(&self, on: bool) {
        #[cfg(winit_shell)]
        if let Some(outbox) = &self.outbox {
            outbox.push(effects::Effect::Ime(on));
            return;
        }
        if let Some(state) = self.state.as_ref() {
            state.window.set_ime_allowed(on);
            #[cfg(all(winit_shell, target_os = "macos"))]
            if !on {
                macos_ime::discard_marked_text(&state.window);
            }
        }
    }

    /// The platform's clipboard when one runs the window, else the host's.
    #[cfg(not(target_arch = "wasm32"))]
    fn clipboard_host(&self) -> Option<Rc<dyn mikui_core::platform::PlatformHost>> {
        #[cfg(winit_shell)]
        if let Some(outbox) = &self.outbox {
            return Some(Rc::clone(outbox) as Rc<dyn mikui_core::platform::PlatformHost>);
        }
        self.platform_host.clone()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn clipboard_may_be_late(&self) -> bool {
        #[cfg(winit_shell)]
        return self.outbox.is_some();
        #[cfg(not(winit_shell))]
        false
    }

    /// Recompute [`WgpuApp::current_cursor`] from
    /// [`crate::pointer::PointerState::cursor_icon`] at the live cursor
    /// position and push it to the window if it changed (#445). Unlike
    /// [`WgpuApp::update_hovered_node`]/[`WgpuApp::update_armed_node`],
    /// never calls `mark_dirty` or reports a change to the caller — the
    /// cursor icon is pure window chrome, not something any tree subtree
    /// or `WalkCache` entry depends on, so there is nothing here that
    /// needs a rebuild.
    #[cfg(not(target_arch = "wasm32"))]
    fn update_cursor_icon(&mut self) {
        let scale = self.cursor_scale_factor();
        let desired = match self.core.as_ref() {
            _ if self.over_toast() => PointerCursor::Pointer,
            _ if self.dragging_text() => PointerCursor::Text,
            Some(core) => {
                let core_ref = core.borrow();
                match self
                    .pointer
                    .cursor_icon(core_ref.tree(), &self.hit_tests, scale)
                {
                    PointerCursor::Default if self.over_selectable_text(scale) => {
                        PointerCursor::Text
                    }
                    cursor => cursor,
                }
            }
            None => PointerCursor::Default,
        };
        if desired == self.current_cursor {
            return;
        }
        self.current_cursor = desired;
        self.set_window_cursor(desired);
    }

    /// Keyboard Tab order for the current frame (#388, extended by #390,
    /// #581): every enabled, actionable `Button` (one with a live
    /// `on_press`, matching the same "something Enter/Space could fire"
    /// bar a real `<button>` with no handler wouldn't meaningfully stop
    /// at), every enabled `TextField`, every non-empty `ScrollArea`
    /// (#390 — the `<div tabindex="0">`-style scroll-container stop;
    /// gamepad/D-pad traversal stays #203, out of scope), and every
    /// enabled `"checkbox"`/`"radio_group"`/`"select"`/`"tabs"`/
    /// `"textarea"` `Custom` node ([`is_keyboard_focusable_custom`]), in
    /// document order.
    ///
    /// A pre-order walk of [`mikui_runtime::AppTree`]'s own `Node::children`
    /// from the root, not a plain filter over `self.layouts` in its own
    /// iteration order (#390 — the pre-#390 implementation, when it only
    /// ever listed leaf `Button`/`TextField` nodes): `render_scroll_area`/
    /// `render_view` push a container's own `NodeLayout` entry *after*
    /// walking its children (see `render_scroll_area`'s doc), so once
    /// `ScrollArea` itself can be a Tab stop, reusing `self.layouts`'
    /// iteration order would land it *after* every control nested inside
    /// it — the opposite of a real `<div tabindex="0">`, whose own Tab
    /// stop comes at its position in the document, before its children.
    /// `self.layouts` is still consulted, but only as a `HashSet` filter
    /// (`walked` below) for "did the walker actually visit this node this
    /// frame" — the same role `#388 review follow-up`'s doc explains
    /// `self.layouts` plays over `self.hit_tests`: `hit_tests` is the
    /// walker's *pointer*-hit-test list, and `render_scroll_area` (#349)
    /// scissors out whichever of its descendants' hit entries fall outside
    /// its own clipped viewport (dropping one entirely once no part of it
    /// can be visible — see that function's own "Drop entirely" comment),
    /// so a control scrolled out of view inside a `ScrollArea` would never
    /// show up in `self.hit_tests` at all, even though it's still a
    /// perfectly real, focusable node. `self.layouts`' own entries are
    /// never filtered that way — walker.rs's `walk_node_dispatch` pushes
    /// one `NodeLayout` per visited node, `Custom` included (#581 review
    /// round 5, fixing the review's own repro: a `Textarea` fully scrolled
    /// out of its `ScrollArea` previously vanished from this method's
    /// output entirely) — so `walked` alone is enough for every node kind
    /// now, with no separate hit-test-based fallback needed for `Custom`.
    /// `WgpuApp::scroll_into_view` reads the very same `self.layouts` entry
    /// to bring a Tab-focused-but-off-screen control back on screen. The
    /// `walked` filter also still rules out a `Custom` renderer's subtree
    /// the walker skipped outright via
    /// [`crate::bridge::WgpuRenderOutcome::ChildrenHandled`] (see
    /// `bridge.rs`'s own doc): nothing under it ever gets a `NodeLayout`
    /// this frame, so nothing under it is ever in `walked` either, however
    /// deep this recursion walks into it.
    ///
    /// Checks `NodeKind` directly (via `ButtonProps::on_press`/
    /// `TextFieldProps::disabled`/`Node::children`, not a hit-test entry's
    /// `action`) — same filter `update_hovered_node`/`update_armed_node`
    /// already apply.
    #[cfg(not(target_arch = "wasm32"))]
    fn focus_order(&self) -> Vec<NodeId> {
        use std::collections::HashSet;

        let Some(core) = self.core.as_ref() else {
            return Vec::new();
        };
        let core_ref = core.borrow();
        let tree = core_ref.tree();
        let panel = mikui_core::components::overlay::modal_panel(tree);
        // #672 round 2: while an `AlertDialog` is open, Tab is trapped
        // to its own two buttons — a real modal dialog's focus never
        // reaches the rest of the page at all. Reusing this same
        // function (rather than a separate wrap-around helper) for the
        // modal case means `apply_tab_press`'s existing wrap-at-both-
        // ends logic already cycles Cancel↔Action correctly for free,
        // with no second copy of that arithmetic to keep in sync.
        if let Some(trigger_id) = mikui_core::components::alert_dialog::open_trigger_ids(tree)
            .into_iter()
            .next()
        {
            if mikui_core::components::dialog::is_dialog(tree, trigger_id) {
                return mikui_core::components::dialog::focus_stops(tree, trigger_id);
            }
            return [
                mikui_core::components::alert_dialog::description_link_id(tree, trigger_id),
                mikui_core::components::alert_dialog::cancel_button_id(tree, trigger_id),
                mikui_core::components::alert_dialog::action_button_id(tree, trigger_id),
            ]
            .into_iter()
            .flatten()
            .collect();
        }
        // Use the allocated box before clipping. A Slider below the viewport
        // still needs a Tab stop so scroll_into_view can reveal it.
        let walked: HashSet<NodeId> = self
            .layouts
            .iter()
            .filter(|layout| Self::has_focus_bounds(tree, layout))
            .map(|layout| layout.node)
            .collect();

        fn visit(
            tree: &mikui_runtime::AppTree,
            id: NodeId,
            width: f32,
            walked: &HashSet<NodeId>,
            out: &mut Vec<NodeId>,
        ) {
            let Some(node) = tree.get(id) else {
                return;
            };
            // A retirement callback can hide a subtree after layout.
            if tree.is_node_hidden_at(node, width) {
                return;
            }
            // A count change takes effect immediately, even though layout
            // won't unmount the old window until the next frame.
            let collection = tree.windowed_rows(id);
            if collection.is_some_and(|spec| spec.count == 0) {
                return;
            }
            let interactive_view = matches!(node.kind, NodeKind::View(_))
                && mikui_core::components::view_input::ViewInput::focus_target(tree, id)
                    == Some(id);
            if walked.contains(&id) && (interactive_view || crate::walker::is_tab_stop(tree, node))
            {
                out.push(id);
            }
            if let Some(spec) = collection {
                for &(index, row) in tree.mounted_windowed_rows(id) {
                    if index < spec.count {
                        visit(tree, row, width, walked, out);
                    }
                }
                return;
            }
            for &child in &node.children {
                visit(tree, child, width, walked, out);
            }
        }

        let mut walked = walked;
        if !self.owns_menubars() {
            // An explicit renderer owns its own focus handling.
            walked.retain(|&id| crate::walker::menubar::props(tree, id).is_none());
        }
        for menu in self
            .navigation_menus
            .iter()
            .filter(|menu| menu.bounds.is_some() && menu.is_live(tree))
        {
            walked.extend(
                menu.model
                    .targets()
                    .filter_map(|target| menu.node(target))
                    .filter(|&id| !tree.is_hidden_at_viewport(id, self.scene.viewport.width)),
            );
        }
        let mut order = Vec::new();
        visit(
            tree,
            panel
                .or_else(|| self.sidebar_modal())
                .unwrap_or_else(|| tree.root()),
            self.scene.viewport.width,
            &walked,
            &mut order,
        );
        if order.is_empty() {
            order.extend(panel.filter(|id| walked.contains(id)));
        }
        order
    }

    /// Both native hosts must retire open popups and held input on window blur.
    #[cfg(not(target_arch = "wasm32"))]
    fn cancel_window_input(&mut self) -> bool {
        self.cancel_pending_gestures()
            | self.blur_navigation_menus()
            | self.blur_combobox()
            | self.close_all_open_hover_cards()
            | self.cancel_previews()
    }

    /// Cancel held input when focus or modal ownership changes. A delayed
    /// release must not run click-miss handling against the new focus.
    #[cfg(not(target_arch = "wasm32"))]
    fn cancel_pending_gestures(&mut self) -> bool {
        let scroll_ended = self.end_scroll_thumb_drag();
        self.cancel_gestures_except_scroll_drag() || scroll_ended
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn cancel_gestures_except_scroll_drag(&mut self) -> bool {
        self.cancel_context_press();
        if self.left_press == LeftPress::Active && self.scroll_drag.is_none() {
            self.left_press = LeftPress::Cancelled;
        }
        self.comboboxes.press = None;
        self.pointer.cancel();
        self.interaction.text_field_drag = None;
        self.interaction.text_field_click_gesture = None;
        self.text_gesture = None;
        self.key_pressed_button = None;
        let slider_ended = self.end_slider_drag();
        self.update_armed_node() || slider_ended
    }

    /// Apply a real `Escape` `KeyDown` — user-driven cancel. Clears the
    /// mouse's armed slot without firing, blurs any focused text field
    /// (#312), ends an in-progress scrollbar drag (#335), and (#588)
    /// cancels an in-progress keyboard Enter/Space activation press on a
    /// focused `Button` — so a stray release (mouse or key) can't
    /// resurrect any of them. Returns `true` if anything changed — the
    /// caller's signal to rebuild + redraw. Split out of `window_event`'s
    /// `WindowEvent::KeyboardInput` match arm (mirroring
    /// [`WgpuApp::apply_tab_press`]'s own shape) so it's callable directly
    /// from a unit test — `winit::event::KeyEvent` can't be constructed
    /// outside winit itself.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_escape_press(&mut self) -> bool {
        self.bind_interaction();
        self.menubars.cancel_press();
        if self.preedit.is_some() {
            self.reset_native_text_field_ime(self.ime_target);
            return true;
        }
        if self.escape_rich_submenu()
            || self.dismiss_context_popup()
            || (self.comboboxes.overlay.escape_target().is_some() && self.dismiss_combobox())
        {
            self.cancel_pending_gestures();
            return true;
        }
        if !self.has_open_alert_dialog() {
            // As on the canvas, an open list or `Popover::new` takes Escape
            // before a preview does, also one that it stands inside. Context
            // menus and a Combobox came first above.
            if self.popovers.top().is_none()
                && (self.close_select_beside_preview() || self.escape_preview())
            {
                return true;
            }
            self.cancel_pending_previews(None);
        }
        if self.popovers.top().is_some() && !self.has_open_alert_dialog() {
            if self.close_focused_open_select() || self.close_all_open_context_menus() {
                return true;
            }
            return self.close_popover();
        }
        if !self.has_open_alert_dialog()
            && self.has_fixed_overlay()
            && (self.close_focused_open_select() || self.dismiss_overlay(false))
        {
            return true;
        }
        if self.sidebar_modal().is_some() && !self.has_open_alert_dialog() {
            // Only a focused disclosure inside this drawer can consume its
            // Escape. A hover preview elsewhere must not delay dismissal.
            if self.dismiss_drawer_navigation() || self.close_sidebar_modal() {
                return true;
            }
        }
        let gestures_cancelled = self.cancel_pending_gestures();
        if !self.has_open_alert_dialog() && self.hover_cards.owns_escape() {
            return self.close_all_open_hover_cards() || gestures_cancelled;
        }
        // #581 review round 3: Escape also closes a focused, open
        // `"select"` without committing its highlight — the one key
        // `apply_custom_control_key_down` deliberately leaves to this
        // method instead (mirroring `mikui_core::headless::select`'s own
        // `Escape → close` contract, see that module's doc).
        let navigation_closed = self.dismiss_navigation_menus();
        let select_closed = self.close_focused_open_select();
        // #581 review round 11: "Closing a keyboard-opened Select can
        // leave its focused trigger entirely offscreen." Unlike Tab-away
        // (`set_focused_node`, which closes the select focus is
        // *leaving* and then `apply_tab_press` scrolls the *new* target
        // into view), Escape leaves focus on the very same, now-closed
        // select — nothing ever scrolled *it* back into view. An open
        // select scrolled far down a long list (e.g. toward its last
        // option) can leave the trigger itself — which stays at the
        // list's own top, well above wherever the list scrolled to —
        // entirely outside the viewport; closing collapses the list back
        // to the trigger's own short height, but at the very same scroll
        // offset, so the trigger can still be offscreen once there's no
        // open list left to have scrolled toward at all. Rebuilds layout
        // first (closing shrinks the measured height, same stale-
        // geometry lesson round 8's `apply_tab_press` fix already
        // applied) before scrolling the trigger itself into view.
        if select_closed {
            self.rebuild_scene_from_tree();
            if let Some(focused) = self.interaction.focused_node {
                self.scroll_into_view(focused);
            }
        }
        // #582: and closes every open `ContextMenu` — the one Escape-
        // driven cancel here that *isn't* undone by the fallthrough
        // `is_none()` guard a plain field/drag clear would need, since
        // `close_context_menu` already no-ops on an already-closed menu.
        let context_menu_closed = self.close_all_open_context_menus();
        // #672 round 2: and force-closes every open `AlertDialog`,
        // refocusing its trigger — a real modal dialog's Escape both
        // dismisses it *and* returns focus to whatever opened it, unlike
        // `ContextMenu`/`HoverCard` above (neither manages focus on
        // close at all) — see `close_all_open_alert_dialogs`'s own doc.
        let alert_dialog_closed = self.close_all_open_alert_dialogs();
        self.blur_focused_text_field()
            || select_closed
            || gestures_cancelled
            || navigation_closed
            || context_menu_closed
            || alert_dialog_closed
    }

    /// Closes every currently-open `ContextMenu`, unconditionally — the
    /// shared half [`Self::apply_escape_press`] and
    /// [`Self::close_open_context_menus_elsewhere`] both reduce to (that
    /// one additionally exempts whichever trigger a click just landed
    /// on; Escape has no such exemption to make).
    #[cfg(not(target_arch = "wasm32"))]
    fn close_all_open_context_menus(&mut self) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let mut core_mut = core.borrow_mut();
        let tree = core_mut.tree_mut();
        let mut changed = false;
        for trigger_id in mikui_core::components::open_trigger_ids(tree) {
            changed |= mikui_core::components::close_context_menu(tree, trigger_id);
        }
        changed
    }

    /// Closes every currently-open `AlertDialog`, unconditionally, and
    /// (unlike `close_all_open_context_menus`/`close_all_open_hover_
    /// cards` above) refocuses the last one's own trigger — restoring
    /// focus to where it was before the dialog opened, same as a real
    /// modal's Escape. Per `AlertDialog`'s own "no nested dialogs" scope
    /// decision, there's realistically at most one open to iterate.
    #[cfg(not(target_arch = "wasm32"))]
    fn close_all_open_alert_dialogs(&mut self) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let core = Rc::clone(core);
        let mut changed = false;
        let mut last_trigger = None;
        {
            let mut core_mut = core.borrow_mut();
            let tree = core_mut.tree_mut();
            for trigger_id in mikui_core::components::alert_dialog::open_trigger_ids(tree) {
                if mikui_core::components::alert_dialog::close_alert_dialog(tree, trigger_id) {
                    changed = true;
                    last_trigger = Some(trigger_id);
                }
            }
        }
        if let Some(trigger_id) = last_trigger {
            self.restore_modal_focus(Some(trigger_id));
        }
        changed
    }

    /// Opens `node_id`'s dialog if it's a (closed, enabled)
    /// `"alert_dialog_trigger"` — a left click or focused-trigger Enter
    /// both route here (see [`Self::handle_mouse_release`]/[`Self::
    /// apply_focused_alert_dialog_key`]), unlike `ContextMenu`'s
    /// right-click-only open. Also blurs any focused `TextField` and
    /// moves keyboard focus to the dialog's own Cancel button — the
    /// Radix convention this component's own doc cites, and the anchor
    /// [`Self::focus_order`]'s own modal restriction (while this dialog
    /// stays open) cycles Tab from.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_alert_dialog_if_trigger(&mut self, node_id: NodeId) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let core = Rc::clone(core);
        let is_trigger = {
            let core_ref = core.borrow();
            matches!(
                core_ref.tree().get(node_id).map(|n| &n.kind),
                Some(NodeKind::Custom { type_name, .. }) if type_name == "alert_dialog_trigger"
            )
        };
        if !is_trigger {
            return false;
        }
        let opened = mikui_core::components::alert_dialog::open_alert_dialog(
            core.borrow_mut().tree_mut(),
            node_id,
        );
        if opened {
            self.cancel_pending_gestures();
            self.blur_focused_text_field();
            // The modal owns input: a pending or visible background preview must not stay above Cancel or Action.
            self.retire_hover_cards_for_modal();
            let cancel_id = {
                let core_ref = core.borrow();
                if mikui_core::components::dialog::is_dialog(core_ref.tree(), node_id) {
                    mikui_core::components::dialog::focus_stops(core_ref.tree(), node_id)
                        .first()
                        .copied()
                } else {
                    mikui_core::components::alert_dialog::cancel_button_id(core_ref.tree(), node_id)
                }
            };
            self.restore_modal_focus(cancel_id.or(Some(node_id)));
            if let Some(id) = cancel_id {
                if matches!(
                    core.borrow().tree().get(id).map(|node| &node.kind),
                    Some(NodeKind::TextField(_))
                ) {
                    core.borrow_mut().tree_mut().focus_text_field(id);
                }
            }
        }
        opened
    }

    /// If `button_id` is the Cancel or Action `Button` inside an open
    /// `AlertDialog`'s content, closes that dialog and refocuses its
    /// trigger. A no-op for any other node — see [`Self::
    /// handle_mouse_release`]/[`Self::handle_activation_key`], both of
    /// which call this unconditionally right after firing whatever
    /// action (if any) the clicked/activated button itself carries,
    /// same "caller closes it, not the button's own `on_press`" shape
    /// `ContextMenu`'s own doc explains.
    #[cfg(not(target_arch = "wasm32"))]
    fn close_alert_dialog_if_button_is_its_own(&mut self, button_id: NodeId) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let core = Rc::clone(core);
        let trigger_id = {
            let core_ref = core.borrow();
            mikui_core::components::alert_dialog::trigger_for(core_ref.tree(), button_id)
        };
        let Some(trigger_id) = trigger_id else {
            return false;
        };
        if !mikui_core::components::alert_dialog::should_close_after_button(
            core.borrow().tree(),
            trigger_id,
            button_id,
        ) {
            return false;
        }
        let closed = mikui_core::components::alert_dialog::close_alert_dialog(
            core.borrow_mut().tree_mut(),
            trigger_id,
        );
        if closed {
            self.cancel_pending_gestures();
        }
        self.restore_modal_focus(Some(trigger_id));
        closed
    }

    /// Toggles `node_id`'s disclosure (a [`mikui_core::components::
    /// Collapsible`] or [`mikui_core::components::AccordionItem`]
    /// trigger) if it is one — a left click or focused-trigger Enter/
    /// Space both route here (#582 round 4), the same two call sites
    /// [`Self::open_alert_dialog_if_trigger`] has. `false` (a no-op) for
    /// any other node, a disabled trigger, or a stale `NodeId`. Fires
    /// whatever `on_toggle` action `mikui_core::components::disclosure::
    /// toggle_disclosure` returns right after the tree mutation it
    /// already performed — same two-step contract `mikui_core::
    /// components::toggle::activate` already has.
    #[cfg(not(target_arch = "wasm32"))]
    fn toggle_disclosure_if_trigger(&mut self, node_id: NodeId) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let core = Rc::clone(core);
        let Some(action) = mikui_core::components::disclosure::toggle_disclosure(
            core.borrow_mut().tree_mut(),
            node_id,
        ) else {
            return false;
        };
        if let Some(action) = action {
            core.borrow().tree().actions().fire(action);
        }
        true
    }

    /// Whether a real `MouseButton::Left` press/right-click at `cursor`
    /// should be allowed to do anything at all, given whatever
    /// `AlertDialog` (if any) is currently open (#672 round 2) — `true`
    /// whenever none is open; while one is, `true` only for a hit
    /// landing inside that dialog's own trigger-plus-content subtree.
    /// Modality is enforced this way rather than by blocking every
    /// input channel: wheel scrolling/hovering elsewhere on the page
    /// isn't gated (see [`mikui_core::components::AlertDialog`]'s own
    /// "Scope decisions"), only the press that would otherwise arm a
    /// click or open a second trigger/context menu underneath the modal.
    #[cfg(not(target_arch = "wasm32"))]
    fn mouse_input_allowed_given_open_alert_dialog(&self, cursor: crate::types::Point) -> bool {
        let Some(core) = self.core.as_ref() else {
            return true;
        };
        let core_ref = core.borrow();
        let tree = core_ref.tree();
        let open_ids = mikui_core::components::alert_dialog::open_trigger_ids(tree);
        if open_ids.is_empty() {
            return true;
        }
        let Some(hit) = crate::pointer::hit_test(&self.hit_tests, cursor) else {
            return false;
        };
        open_ids.iter().any(|&trigger_id| {
            mikui_core::components::alert_dialog::trigger_for(tree, hit.node) == Some(trigger_id)
        })
    }

    /// Whether `node` is a `"select"` `Custom` node currently open —
    /// shared by [`WgpuApp::close_select_if_open`]'s own check and
    /// [`WgpuApp::apply_custom_control_key_down`]'s post-action check
    /// (#581 review round 11), so neither re-derives this independently.
    #[cfg(not(target_arch = "wasm32"))]
    fn select_is_open(&self, node: NodeId) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let core_ref = core.borrow();
        matches!(
            core_ref.tree().get(node).map(|n| &n.kind),
            Some(NodeKind::Custom { type_name, props })
                if type_name == "select"
                    && props.get("open").and_then(|v| v.as_bool()).unwrap_or(false)
        )
    }

    /// Close `node` if it's a `"select"` `Custom` node currently open,
    /// via [`mikui_core::components::select::close`] — the Escape half
    /// of [`WgpuApp::apply_custom_control_key_down`]'s own select
    /// handling, split out so [`WgpuApp::apply_escape_press`] (which
    /// already has its own unconditional, no-focused-node-required
    /// shape) can call it without duplicating the "is this node a
    /// focused, open select" check. Returns `false` (not just "no
    /// change") when `node` isn't a `"select"` or it isn't open —
    /// `close`'s own unconditional dirty-marking (see
    /// `select::activate_with`'s doc) only actually matters once this
    /// confirms there's a real open select to close.
    ///
    /// Takes an explicit `node` rather than reading `self.focused_node`
    /// (#581 review round 7: "WebGPU Select stays expanded when focus
    /// moves away") — [`WgpuApp::set_focused_node`] needs to close the
    /// node focus is *leaving*, which by the time it runs is no longer
    /// `self.focused_node` (that already holds the new target).
    #[cfg(not(target_arch = "wasm32"))]
    fn close_select_if_open(&mut self, node: NodeId) -> bool {
        if !self.select_is_open(node) {
            return false;
        }
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let core = Rc::clone(core);
        let action_id = mikui_core::components::select::close(core.borrow_mut().tree_mut(), node);
        if let Some(action_id) = action_id {
            self.fire_action_id(action_id);
        }
        true
    }

    /// Close a focused, open `"select"` via [`WgpuApp::close_select_if_
    /// open`] — thin wrapper for [`WgpuApp::apply_escape_press`], the
    /// one caller that still wants the old no-focused-node-required,
    /// reads-`self.focused_node`-itself shape.
    #[cfg(not(target_arch = "wasm32"))]
    fn close_focused_open_select(&mut self) -> bool {
        match self.interaction.focused_node {
            Some(focused) => self.close_select_if_open(focused),
            None => false,
        }
    }

    /// The one place `self.focused_node` is ever assigned a *different*
    /// value — every other write site in this file now goes through
    /// this setter (#581 review round 7: "WebGPU Select stays expanded
    /// when focus moves away"). Before overwriting, closes the
    /// node focus is leaving if it's an open `"select"` — otherwise
    /// a second `Select`, opened and Tab-focused while a first one was
    /// still open from an earlier Tab-away, left *both* expanded: Escape
    /// only ever reaches whichever one `self.focused_node` currently
    /// points at, so the first one had no way to close at all. A no-op
    /// (no close attempted) when `new_focus` is the same node already
    /// focused — nothing actually left it.
    #[cfg(not(target_arch = "wasm32"))]
    ///
    /// Returns whether the focus change can affect layout. A caller that
    /// scrolls the new target into view must rebuild first in that case.
    fn set_focused_node(&mut self, new_focus: Option<NodeId>) -> bool {
        if new_focus == self.interaction.focused_node {
            return false;
        }
        let combo_closed =
            self.comboboxes.overlay.focus_loss_dismisses(new_focus) && self.dismiss_combobox();
        let closed_a_select = match self.interaction.focused_node {
            Some(leaving) => self.close_select_if_open(leaving),
            None => false,
        };
        let closed_a_menu =
            self.menubars.close(self.interaction.focused_node) | self.dismiss_context_popup();
        self.interaction.focused_node = new_focus;
        self.text_selection.focus_moved();
        if self.navigation_pointer_press && self.pointer.armed().is_some() {
            self.pointer.cancel();
            self.update_armed_node();
        }
        self.cancel_pending_activation_key();
        let navigation_closed = self.navigation_focus_changed(new_focus);
        // Focusing a retained menu row can change which rows fit in its
        // bounds. Rebuild before Tab uses those bounds to scroll its ancestor.
        navigation_closed
            || combo_closed
            || closed_a_select
            || closed_a_menu
            || new_focus.is_some_and(|id| self.navigation_menu_index(id).is_some())
    }

    /// A pressed key turns the focus ring on, unless it is Escape, a modifier
    /// or part of a shortcut.
    #[cfg(all(winit_shell, not(target_arch = "wasm32")))]
    fn note_focus_key(&mut self, key: &crate::platform::Key) {
        use crate::platform::{Key, NamedKey};
        let quiet = matches!(
            key,
            Key::Named(
                NamedKey::Escape
                    | NamedKey::Shift
                    | NamedKey::Control
                    | NamedKey::Alt
                    | NamedKey::Super
                    | NamedKey::CapsLock
            )
        );
        if !(quiet || self.ctrl_held || self.cmd_held) {
            self.note_focus_input(None);
        }
    }

    /// Record which input the focus ring follows, a pointer press on the node
    /// in `press` or else a key: see [`InteractionState::ring_focus`].
    #[cfg(not(target_arch = "wasm32"))]
    fn note_focus_input(&mut self, press: Option<Option<NodeId>>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let mut core = core.borrow_mut();
        let before = self.interaction.ring_focus(core.tree());
        match press {
            Some(target) => self.interaction.pointer_input(target),
            None => self.interaction.keyboard_input(),
        }
        // Retained paint does not track the focus. A key that only reveals the
        // ring moves nothing else, so the frame is asked for here.
        if self.interaction.ring_focus(core.tree()) != before {
            core.tree_mut().mark_dirty();
            self.request_redraw();
        }
    }

    /// Modal open/close/restore focus assignment. Sets focus directly (the
    /// modal owns it, so no blur side effects) and invalidates retained paint,
    /// since button paint reads `focused_node` without a tracked mutation.
    #[cfg(not(target_arch = "wasm32"))]
    fn restore_modal_focus(&mut self, new_focus: Option<NodeId>) {
        self.interaction.focused_node = new_focus;
        self.text_selection.focus_moved();
        self.invalidate_focus_paint();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn invalidate_focus_paint(&self) {
        // Button paint reads focused_node without a tracked tree mutation.
        // Invalidate retained paint for both the old and new focus targets.
        if let Some(core) = &self.core {
            core.borrow_mut().tree_mut().mark_dirty();
        }
    }

    /// Cancel an in-progress keyboard Enter/Space activation press, if
    /// any, and refresh [`WgpuApp::armed_node`] to match (#588 review) —
    /// so a later `KeyUp` cannot fire it. Returns `true` if a press was
    /// actually cancelled.
    #[cfg(not(target_arch = "wasm32"))]
    fn cancel_pending_activation_key(&mut self) -> bool {
        if self.key_pressed_button.take().is_none() {
            return false;
        }
        self.update_armed_node();
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn has_focus_bounds(tree: &mikui_runtime::AppTree, layout: &NodeLayout) -> bool {
        let size = layout.rect.size;
        (size.width > 0.0 && size.height > 0.0 && size.width.is_finite() && size.height.is_finite())
            || !matches!(tree.get(layout.node).map(|node| &node.kind),
                Some(NodeKind::Custom { type_name, .. }) if type_name == "slider")
    }

    // Windowed layout and Tab probing can retire a row after the pre-walk
    // checks. Only drop dead targets, after releasing the mutable tree borrow.
    // A clipped or temporarily retained row can still own a live composition.
    #[cfg(not(target_arch = "wasm32"))]
    fn clear_retired_focus(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let retired = |id| core.borrow().tree().get(id).is_none();
        let focus_retired = self.interaction.focused_node.is_some_and(|id| {
            let core = core.borrow();
            let tree = core.tree();
            tree.get(id).is_none_or(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "slider")
                    && !self
                        .layouts
                        .iter()
                        .any(|layout| layout.node == id && Self::has_focus_bounds(tree, layout))
            })
        });
        if self
            .pending_ime_target
            .unwrap_or(self.ime_target)
            .is_some_and(retired)
        {
            self.sync_native_text_field_ime();
        }
        if !focus_retired {
            return false;
        }
        // The walker already painted without the dead node. Only a menu
        // closing or a pending press being cancelled needs another pass.
        let armed = self.armed_node;
        self.focus_ring_fade_anchor = None;
        self.set_focused_node(None) || armed != self.armed_node
    }

    // A host can focus or blur a built-in editor through AppTree alone.
    // Align keyboard focus before painting so the walk, caret and IME agree.
    #[cfg(not(target_arch = "wasm32"))]
    fn reconcile_owner_text_field_focus(&mut self) {
        let Some(core) = &self.core else { return };
        let focus = {
            let core = core.borrow();
            let tree = core.tree();
            let editor = tree.focused_text_field().filter(|&id| {
                matches!(
                    tree.get(id).map(|node| &node.kind),
                    Some(NodeKind::TextField(_))
                )
            });
            editor.or_else(|| {
                self.interaction.focused_node.filter(|&id| {
                    tree.get(id)
                        .is_some_and(|node| !matches!(node.kind, NodeKind::TextField(_)))
                })
            })
        };
        if focus != self.interaction.focused_node {
            self.set_focused_node(focus);
            self.focus_ring_fade_anchor = None;
            self.invalidate_focus_paint();
        }
    }

    // Keep every enabled item independently addressable to native
    // accessibility while Tab visits only one button per group.
    #[cfg(not(target_arch = "wasm32"))]
    fn tab_order(&self) -> Vec<NodeId> {
        use mikui_core::components::toggle_group;
        let mut order = self.focus_order();
        if let Some(core) = &self.core {
            let core = core.borrow();
            let tree = core.tree();
            let mut stops = std::collections::HashMap::new();
            order.retain(|&id| {
                toggle_group::group(tree, id).is_none_or(|parent| {
                    let stop = stops.entry(parent).or_insert_with(|| {
                        self.interaction
                            .focused_node
                            .filter(|&focused| {
                                toggle_group::group(tree, focused) == Some(parent)
                                    && toggle_group::enabled(tree, focused)
                            })
                            .or_else(|| toggle_group::tab_stop(tree, parent))
                    });
                    *stop == Some(id)
                })
            });
        }
        order
    }

    /// Current keyboard location. A retained host can capture it before
    /// replacing a subtree and restore focus to the corresponding new stop.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn focused_node(&self) -> Option<NodeId> {
        let Some(core) = &self.core else {
            return self.interaction.focused_node;
        };
        // A caller can hold the tree mutably; the stored id is all there is then.
        core.try_borrow()
            .map_or(self.interaction.focused_node, |core| {
                self.interaction.focused(core.tree())
            })
    }

    /// Move keyboard focus to a Tab stop in the current layout. After changing
    /// the tree, call [`Self::update_frame`] first. Returns whether the host
    /// needs to redraw. Disabled, unmounted and out-of-scope targets are ignored.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn focus_node(&mut self, node: NodeId) -> bool {
        self.bind_interaction();
        self.focus_order().contains(&node) && self.focus_tab_stop(node)
    }

    /// Move keyboard focus to the next (`shift == false`) or
    /// previous (`shift == true`, i.e. Shift+Tab) entry in
    /// the current focus order, wrapping at both ends — ordinary browser
    /// Tab behavior (#388). Also syncs the tree's own `TextField` focus
    /// (#312): landing on a `TextField` *or* a `"textarea"` `Custom` node
    /// (#581 round 3) focuses it for typing exactly the way a click would
    /// (mirrors `handle_text_field_focus_click`'s own rule, including its
    /// blink-phase restart); leaving either blurs it. `focus_order` itself
    /// also now includes the other four #581 controls (`checkbox`/
    /// `radio_group`/`select`/`tabs`); Tab landing on one of those sets
    /// `focused_node` the same as any other stop, but doesn't touch this
    /// separate text-editing singleton. Returns `true` when the caller
    /// should rebuild and redraw. Even if focus wraps to the same stop,
    /// scrolling it into view or a callback editing the tree during a
    /// windowed probe can change the frame and its hit targets.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn apply_tab_press(&mut self, shift: bool) -> bool {
        self.note_focus_input(None);
        self.bind_interaction();
        self.menubars.cancel_press();
        let closed_anchor = self.dismiss_anchored_on_tab();
        // #588: Tab explicitly moves focus — cancel any in-flight keyboard
        // Enter/Space activation press the same way Escape already cancels
        // a mouse press ([`crate::pointer::PointerState::cancel`]), rather
        // than leaving a stale [`WgpuApp::key_pressed_button`] that could
        // still fire on a later `KeyUp` after focus (and so the intended
        // target) has already moved elsewhere.
        self.key_pressed_button = None;
        let armed_changed = self.update_armed_node();
        let previous = self.interaction.focused_node;
        let (target, edited) = self.tab_target(shift);
        let changed = match target {
            Some(id) => {
                let changed = self.focus_tab_stop(id);
                self.sync_native_text_field_ime();
                changed
            }
            None => self.clear_tab_focus(),
        };
        closed_anchor
            || changed
            || previous != self.interaction.focused_node
            || armed_changed
            || edited
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn clear_tab_focus(&mut self) -> bool {
        let focused = self.interaction.focused_node.is_some();
        self.set_focused_node(None);
        let blurred = self.handle_text_field_focus_click(None);
        self.sync_native_text_field_ime();
        if focused || blurred {
            self.invalidate_focus_paint();
        }
        focused || blurred
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn focus_tab_stop(&mut self, new_focus: NodeId) -> bool {
        self.dismiss_popovers_for_focus(new_focus);
        self.text_selection.focus_moved();
        if Some(new_focus) == self.interaction.focused_node {
            // #388 review follow-up: this is the single-focusable-entry
            // wrap-around case (Tab lands back on the node that's already
            // focused). The tree-level focus state genuinely doesn't need
            // to change, but the node may have scrolled out of view since
            // the last Tab press (e.g. the user scrolled its ancestor
            // `ScrollArea` by wheel/keyboard without moving focus) — still
            // bring it back on screen, and report whether that actually
            // changed anything rather than unconditionally returning
            // `false`, so a caller that only redraws on `true` doesn't miss
            // the scroll.
            return self.scroll_into_view(new_focus);
        }
        if self.set_focused_node(Some(new_focus)) {
            // #581 review round 8: closing the select focus just left
            // changed its own measured height, which can shift
            // `new_focus`'s own layout position — recompute before
            // deciding how far (if at all) to scroll it into view below,
            // or that call would read `self.layouts` as it stood *while
            // the list was still open*, scrolling against where
            // `new_focus` used to sit rather than where it actually
            // ends up once the list collapses.
            self.rebuild_scene_from_tree();
            // Closing a control can itself run callbacks or retire rows.
            // Don't start another traversal if this last stop disappeared.
            if self.interaction.focused_node != Some(new_focus)
                || !self.focus_order().contains(&new_focus)
            {
                self.clear_tab_focus();
                return true;
            }
        }
        // #388 review follow-up: `new_focus` may be a real, focusable node
        // that `focus_order` found in `self.layouts`, but which currently
        // sits scrolled out of its ancestor `ScrollArea`'s own viewport —
        // bring it on screen the same way a browser scrolls a newly-
        // `Tab`bed-to control into a scrolled container's view.
        self.scroll_into_view(new_focus);

        self.handle_text_field_focus_click(Some(new_focus));
        self.invalidate_focus_paint();
        true
    }

    /// Current release-activation target, read from live runtime state.
    #[cfg(not(target_arch = "wasm32"))]
    fn focused_activation_target(&self) -> Option<NodeId> {
        let id = self.interaction.focused_node?;
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        if (self.ctrl_held || self.alt_held || self.shift_held || self.cmd_held)
            && tree
                .get(id)
                .is_some_and(crate::components::navigation_menu::retained::enabled)
        {
            return None;
        }
        (self.overlay_allows(tree, id)
            && KeyboardActivation::is_actionable(tree, id, self.scene.viewport.width))
        .then_some(id)
    }

    /// Cancel on eligibility/kind/generation or focus loss observed by the
    /// projection. Checked values and handlers remain live until release.
    #[cfg(not(target_arch = "wasm32"))]
    fn reconcile_keyboard_activation(&mut self) {
        let invalid = self
            .key_pressed_button
            .as_ref()
            .is_some_and(|(id, _, press)| {
                self.core.as_ref().is_none_or(|core| {
                    !press.is_valid(
                        core.borrow().tree(),
                        *id,
                        self.interaction.focused_node,
                        self.scene.viewport.width,
                    )
                })
            });
        if invalid {
            self.cancel_pending_activation_key();
        }
    }

    /// Button, Toggle and MenuList share matching-key release semantics and
    /// repeat suppression. Immediate headless callers keep their key-down API.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_activation_key(
        &mut self,
        physical_key: PhysicalKey,
        key: &str,
        pressed: bool,
        repeat: bool,
    ) -> bool {
        self.bind_interaction();
        if pressed {
            if repeat || self.key_pressed_button.is_some() {
                return false;
            }
            let Some(id) = self.focused_activation_target() else {
                return false;
            };
            let press = self.core.as_ref().and_then(|core| {
                KeyboardActivation::new(core.borrow().tree(), id, self.scene.viewport.width, key)
            });
            let Some(press) = press else { return false };
            self.key_pressed_button = Some((id, physical_key, press));
            self.update_armed_node()
        } else {
            if self.key_pressed_button.as_ref().map(|&(_, key, _)| key) != Some(physical_key) {
                return false;
            }
            let Some((id, _, press)) = self.key_pressed_button.take() else {
                return false;
            };
            let armed_changed = self.update_armed_node();
            let Some(core) = self.core.as_ref() else {
                return armed_changed;
            };
            let outcome = press.release(
                core.borrow_mut().tree_mut(),
                id,
                self.interaction.focused_node,
                self.scene.viewport.width,
                key,
            );
            let Some(action) = outcome else {
                return armed_changed;
            };
            let before = self.tree_identity();
            if let Some(action) = action {
                self.fire_action_id(action);
            }
            if self.same_tree(&before) {
                self.finish_button_activation(id);
            }
            // A Toggle can mutate even without a handler or a visual arm
            // change (for example while the pointer holds the same target).
            true
        }
    }

    /// What an activated button does after its own handler ran: navigation,
    /// menu-item close, AlertDialog close, Sidebar and Popover toggles. The
    /// keyboard release and the retained accessibility Press both end here so
    /// they cannot drift apart.
    #[cfg(not(target_arch = "wasm32"))]
    fn finish_button_activation(&mut self, id: NodeId) {
        self.activate_navigation_control(id);
        self.close_context_menu_for_item(id);
        self.close_alert_dialog_if_button_is_its_own(id);
        self.activate_sidebar(id);
        self.activate_popover(id);
        self.activate_overlay(id);
    }

    /// The identity of the current tree, to tell whether a handler replaced it.
    #[cfg(not(target_arch = "wasm32"))]
    fn tree_identity(&self) -> Option<std::sync::Weak<()>> {
        self.core
            .as_ref()
            .map(|core| core.borrow().tree().identity())
    }

    /// What a native accessibility Press on `id` does before the button's own
    /// handler runs. On the focused button it is Enter and focus stays;
    /// elsewhere focus moves as a click on `id` moves it, also before the
    /// handler, so a handler that focuses an editor keeps it focused. Returns
    /// [`Self::tree_identity`] for [`Self::finish_native_press`].
    #[cfg(any(
        all(target_os = "macos", feature = "appkit-host"),
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility"),
        all(test, not(target_arch = "wasm32"))
    ))]
    fn begin_native_press(&mut self, id: NodeId) -> Option<std::sync::Weak<()>> {
        self.bind_interaction();
        if self.interaction.focused_node != Some(id) {
            self.sync_focused_node_on_click(Some(id));
            self.handle_text_field_focus_click(Some(id));
        }
        self.tree_identity()
    }

    /// What a native accessibility Press on `id` does after the button's own
    /// handler ran: the same follow-up as Enter and a click. `before` is what
    /// [`Self::begin_native_press`] returned. If the handler replaced the
    /// tree, `id` may name another control in the new one, so nothing more
    /// happens.
    #[cfg(any(
        all(target_os = "macos", feature = "appkit-host"),
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility"),
        all(test, not(target_arch = "wasm32"))
    ))]
    fn finish_native_press(&mut self, id: NodeId, before: Option<std::sync::Weak<()>>) {
        if self.same_tree(&before) {
            self.finish_button_activation(id);
        }
    }

    /// Whether `before`, a [`Self::tree_identity`], still names the current tree.
    #[cfg(not(target_arch = "wasm32"))]
    fn same_tree(&self, before: &Option<std::sync::Weak<()>>) -> bool {
        match (before, self.tree_identity()) {
            (Some(before), Some(after)) => before.ptr_eq(&after),
            (None, None) => true,
            _ => false,
        }
    }

    /// Dismisses the activated item's menu and returns focus to its trigger.
    #[cfg(not(target_arch = "wasm32"))]
    fn close_context_menu_for_item(&mut self, button_id: NodeId) -> bool {
        use mikui_core::components::context_menu::{close_context_menu, trigger_for};

        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let Some(trigger_id) = trigger_for(tree, button_id) else {
            return false;
        };
        let closed = close_context_menu(tree, trigger_id);
        drop(core);
        if closed {
            self.restore_modal_focus(Some(trigger_id));
        }
        closed
    }

    /// Decides whether a real `WindowEvent::KeyboardInput` is this
    /// crate's Enter/Space activation gesture at all, and if so, routes it
    /// to [`WgpuApp::handle_activation_key`] (#588). Split out of
    /// `window_event`'s `WindowEvent::KeyboardInput` match arm so the
    /// *routing decision* — which real winit `KeyEvent`s this module can't
    /// construct in a unit test — is testable from a plain
    /// [`PhysicalKey`], same shape as [`WgpuApp::apply_tab_press`]/
    /// [`WgpuApp::apply_escape_press`].
    ///
    /// Returns `None` for any key other than `Enter`/`NumpadEnter`/`Space`,
    /// *and* for one of those three when there's nothing to do with it:
    /// on `KeyDown`, no focused actionable Button/Toggle; on `KeyUp`, no
    /// pending [`WgpuApp::key_pressed_button`] to resolve. `None` means
    /// "fall through, untouched" — critically, Space must still reach a
    /// focused `TextField` as an ordinary character, not be swallowed
    /// here. `KeyUp` is deliberately *not* gated on
    /// [`WgpuApp::focused_activation_target`] the same way `KeyDown` is —
    /// it must still be able to resolve (and correctly refuse to fire) a
    /// pending press whose button went disabled, lost focus to something
    /// other than `Tab`/`Escape`/a mouse click, or belongs to a
    /// *different* physical key than the one that armed it — see
    /// [`WgpuApp::handle_activation_key`]'s own doc for that last case.
    ///
    /// Returns `Some(changed)` once it decides to handle the key at all —
    /// `changed` is [`WgpuApp::handle_activation_key`]'s own return value,
    /// the caller's signal to rebuild + redraw.
    #[cfg(not(target_arch = "wasm32"))]
    fn route_activation_key(
        &mut self,
        physical_key: PhysicalKey,
        pressed: bool,
        repeat: bool,
        is_synthetic: bool,
    ) -> Option<bool> {
        self.bind_interaction();
        // #588 review: winit synthesizes a `KeyDown` for keys already held
        // when a window *gains* focus, and (on X11) a synthetic `KeyUp` for
        // keys still held when it *loses* focus — neither is a real
        // physical press the user just made over this window. Treating
        // either as ours would arm (or silently fire) a Button the user
        // never actually pressed/released while this window had focus.
        // `WgpuApp::window_event`'s `WindowEvent::Focused(false)` arm is
        // what actually cancels a pending press on focus loss; rejecting
        // the synthetic event here just stops it being misread as that
        // real release in the first place.
        if is_synthetic {
            return None;
        }
        let key = match physical_key {
            PhysicalKey::Code(KeyCode::Space) => " ",
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => "Enter",
            _ => return None,
        };
        let should_handle = if pressed {
            self.focused_activation_target().is_some()
        } else {
            self.key_pressed_button.is_some()
        };
        if !should_handle {
            return None;
        }
        Some(self.handle_activation_key(physical_key, key, pressed, repeat))
    }

    /// Every enclosing `ScrollArea` ancestor of `id` — innermost first, via
    /// repeated `Node::parent` walks — each paired with its last-rebuild
    /// viewport rect from `self.scroll_areas` (#388 review follow-up).
    /// Unlike [`WgpuApp::scroll_area_for_key`]'s own single-ancestor walk
    /// (arrow/Page-key routing only ever targets the one `ScrollArea` a
    /// focused field or hovered cursor sits in), [`WgpuApp::scroll_into_view`]
    /// needs every one of them: a node nested two `ScrollArea`s deep needs
    /// both adjusted to actually become visible.
    #[cfg(not(target_arch = "wasm32"))]
    fn ancestor_scroll_areas(&self, id: NodeId) -> Vec<(NodeId, crate::types::Rect)> {
        let Some(core) = self.core.as_ref() else {
            return Vec::new();
        };
        let core_ref = core.borrow();
        let tree = core_ref.tree();
        let mut areas = Vec::new();
        let mut id = id;
        while let Some(node) = tree.get(id) {
            if tree
                .presentation::<mikui_runtime::view_geometry::OutOfFlow>(id)
                .is_some()
                || matches!(&node.kind, NodeKind::Custom {type_name, ..} if type_name == mikui_core::components::popover::TYPE_NAME)
            {
                break;
            }
            if matches!(node.kind, NodeKind::ScrollArea(_)) {
                if let Some(&entry) = self.scroll_areas.iter().find(|&&(sid, _)| sid == id) {
                    areas.push(entry);
                }
            }
            let Some(parent) = node.parent else {
                break;
            };
            id = parent;
        }
        areas
    }

    /// Scroll every ancestor `ScrollArea` of `target`, innermost first,
    /// just far enough that `target`'s focus rect — as of the last rebuild,
    /// in `self.layouts` — lands fully inside each one's viewport (#388
    /// review follow-up): ordinary browser `Tab`-into-a-scrolled-container
    /// behavior, so a Tab-focused control never sits off screen painting a
    /// ring nobody can see. Use the effective enabled row for MenuList
    /// and the divider for Resizable, since their full boxes can exceed
    /// the viewport. A no-op
    /// (returns `false`) when `target` has no
    /// `ScrollArea` ancestor, is already fully visible in all of them, or
    /// its rect isn't known yet (no rebuild has run).
    ///
    /// `self.layouts`' rect for `target` reflects every ancestor
    /// `ScrollArea`'s *current* offset (it's the real, walked, on-screen
    /// rect). After adjusting the innermost one, `target_rect` is shifted
    /// by that same change (`NodeLayout::rect` tracks a *translated*
    /// position — see `apply_scroll_offsets`'s `layout.translate` call in
    /// `walker.rs`, which moves a descendant's `y` by `-offset_delta` — so
    /// this mirrors it exactly) before the next, outer `ScrollArea` is
    /// checked against the now-current rect, rather than the stale one the
    /// inner adjustment already invalidated.
    #[cfg(not(target_arch = "wasm32"))]
    fn scroll_into_view(&mut self, target: NodeId) -> bool {
        let areas = self.ancestor_scroll_areas(target);
        if areas.is_empty() {
            return false;
        }
        let Some(mut target_rect) = self
            .layouts
            .iter()
            .find(|l| l.node == target)
            .map(|l| l.rect)
        else {
            return false;
        };
        if let Some(core) = self.core.as_ref() {
            let core = core.borrow();
            if let Some(NodeKind::Custom { type_name, props }) =
                core.tree().get(target).map(|node| &node.kind)
            {
                if type_name == crate::components::resizable::retained::TYPE_NAME {
                    let Some(divider) = self
                        .registry
                        .as_ref()
                        .and_then(|registry| registry.resizable.divider_rect(target))
                    else {
                        return false;
                    };
                    target_rect = divider;
                } else if type_name == "chart" {
                    // When the plot is taller than the viewport keep its live
                    // readout visible. Repeated arrows must not alternate
                    // between aligning the top and the bottom of the plot.
                    for (area, _) in &areas {
                        if let Some(viewport) = self.scroll_viewports.get(area) {
                            target_rect.size.height =
                                target_rect.size.height.min(viewport.rect.size.height);
                        }
                    }
                } else if type_name == "menu_list" {
                    let Some(index) =
                        mikui_core::components::menu_list::model(props).selected_index()
                    else {
                        return false;
                    };
                    // Match MenuListRenderer/menu_rows, using the unclipped
                    // layout: offscreen rows have no usable hit entry yet.
                    target_rect = target_rect.inset(self.theme.panel_compact().padding);
                    let row_height = self.theme.body_style().line_height_px + 8.0;
                    target_rect.origin.y += index as f32 * row_height;
                    target_rect.size.height = row_height;
                }
            }
        }
        self.scroll_rect_into_view(&areas, target_rect)
    }

    /// The shared scroll-adjustment loop [`WgpuApp::scroll_into_view`] and
    /// [`WgpuApp::scroll_select_highlight_into_view`] both drive, factored
    /// out so the latter can scroll toward a sub-rect it computes itself
    /// (an open `Select`'s *highlighted option row*, not the whole
    /// control's own `self.layouts` entry) using the exact same ancestor-
    /// `ScrollArea`-adjustment semantics `scroll_into_view` already had.
    #[cfg(not(target_arch = "wasm32"))]
    fn scroll_rect_into_view(
        &mut self,
        areas: &[(NodeId, crate::types::Rect)],
        mut target_rect: crate::types::Rect,
    ) -> bool {
        let mut changed = false;
        for &(scroll_id, outer_rect) in areas {
            // #513 review round 8: `outer_rect` (from `self.scroll_areas`)
            // is the box's own border box — `target_rect` (from
            // `self.layouts`) is a *descendant*'s rect, laid out relative
            // to the border-inset content viewport (`render_scroll_area`'s
            // own shift), not the outer box. Comparing it against the
            // outer box's bounds directly disagreed with where the
            // content clip (and so real visibility) actually falls,
            // reporting a freshly Tab-focused control as still landing
            // past the box's own bottom edge by exactly the border width.
            let viewport = self
                .scroll_viewports
                .get(&scroll_id)
                .copied()
                .unwrap_or_else(|| {
                    crate::components::ScrollAreaViewport::new(
                        outer_rect,
                        self.theme.scroll_area_container().corner_radius,
                        self.theme.tokens.spacing.stroke_width_hairline,
                    )
                })
                .rect;
            let viewport_top = viewport.origin.y;
            let viewport_bottom = viewport_top + viewport.size.height;
            let target_top = target_rect.origin.y;
            let target_bottom = target_top + target_rect.size.height;
            let current = self
                .interaction
                .scroll_offsets
                .get(&scroll_id)
                .copied()
                .unwrap_or(0.0);
            // As CSS `nearest`: nothing moves for a target that is inside the
            // viewport or covers all of it. Otherwise the smallest move brings
            // it inside, or, for a taller one, makes it cover the viewport.
            let above = target_top < viewport_top;
            let below = target_bottom > viewport_bottom;
            if above == below {
                continue;
            }
            let taller = target_rect.size.height > viewport.size.height;
            let desired = if above != taller {
                current + (target_top - viewport_top)
            } else {
                current + (target_bottom - viewport_bottom)
            };
            let content_len = self
                .scroll_content_lens
                .get(&scroll_id)
                .copied()
                .unwrap_or(viewport.size.height);
            let mut state = crate::scroll::ScrollState::new(content_len, viewport.size.height);
            state.scroll_to(desired);
            let new_offset = state.offset();
            let applied = new_offset - current;
            if applied.abs() < f32::EPSILON {
                continue;
            }
            self.interaction
                .scroll_offsets
                .insert(scroll_id, new_offset);
            target_rect.origin.y -= applied;
            changed = true;
        }
        changed
    }

    /// Scroll every ancestor `ScrollArea` of `select_id` just far enough
    /// that its *currently highlighted option row* — not the whole
    /// trigger-plus-list box [`WgpuApp::scroll_into_view`] would use —
    /// lands fully inside each one's viewport (#581 review round 9):
    /// "the Select highlight can move outside its scroll viewport…
    /// Arrow/Down-Up moving the highlight and redraw[ing] without
    /// scrolling it into view[,] can [let] Enter commit an option the
    /// user cannot see." `select`'s in-flow expansion
    /// ([`crate::bridge::builtins::SelectRenderer`]'s own doc) means the
    /// whole open box can fit a `ScrollArea`'s viewport while the
    /// highlighted row still doesn't — e.g. a tall list scrolled so only
    /// its top rows show, with the highlight several `ArrowDown`s past
    /// them. Computes the row's own rect from `select_id`'s own
    /// `self.layouts` entry (the box's `(x, y)` origin) plus
    /// [`crate::components::SELECT_TRIGGER_HEIGHT_PX`] and
    /// `highlighted * `[`crate::components::SELECT_OPTION_ROW_HEIGHT_PX`]
    /// — the exact same arithmetic
    /// [`crate::bridge::builtins::SelectRenderer::render`] itself uses to
    /// position each row — rather than reading a `NodeLayout` of its
    /// own, since an option row is painted, not a separate tree node. A
    /// no-op (returns `false`) for a closed or non-`"select"` node, or
    /// one with no `ScrollArea` ancestor.
    #[cfg(not(target_arch = "wasm32"))]
    fn scroll_select_highlight_into_view(&mut self, select_id: NodeId) -> bool {
        let areas = self.ancestor_scroll_areas(select_id);
        if areas.is_empty() {
            return false;
        }
        let Some(select_rect) = self
            .layouts
            .iter()
            .find(|l| l.node == select_id)
            .map(|l| l.rect)
        else {
            return false;
        };
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let Some(option_rect) =
            crate::walker::select_highlight_rect(core.borrow().tree(), select_id, select_rect)
        else {
            return false;
        };
        self.scroll_rect_into_view(&areas, option_rect)
    }

    /// Decide and apply a mouse click's consequence for
    /// [`WgpuApp::focused_node`] (#388), alongside
    /// [`WgpuApp::handle_text_field_focus_click`]'s own, separate
    /// text-editing-focus decision for the very same click — `clicked`
    /// is the same `NodeId` that call is handed. A click landing on an
    /// enabled `TextField`, a common-component trigger or input, or one of #581's keyboard-operable `Custom`
    /// controls ([`is_keyboard_focusable_custom`] — `checkbox`/
    /// `radio_group`/`select`/`tabs`/`textarea`), sets `focused_node` to
    /// it, keeping a later Tab press's "current position" in sync with
    /// what the click just focused, and a later arrow/Space/Enter key
    /// ([`WgpuApp::apply_custom_control_key_down`]) routed to the right
    /// node — review finding (round 3): without this, clicking e.g. a
    /// `RadioGroup` left `focused_node` unset, so arrow keys right after
    /// the click did nothing, and the *next* Tab press restarted the
    /// cycle from the beginning instead of advancing from it (the same
    /// bug the review's own textarea repro hit). Any other outcome — a
    /// miss, a `Button`, anything else — clears it, so a Tab-focused
    /// `Button`'s ring never lingers once the mouse clicks elsewhere:
    /// real `:focus-visible` convention is that a mouse-driven focus
    /// change shows no ring of its own. Also cancels an in-progress
    /// keyboard activation press
    /// (#588 review): without this, holding Space on a focused `Button`
    /// and then clicking empty space (or another control) to move focus
    /// away left the now-unfocused button visibly pressed until the key
    /// was eventually released — `handle_activation_key`'s `KeyUp` guard
    /// already refuses to *fire* it once focus has moved, but did nothing
    /// about the stale pressed visual in the meantime. Returns whether
    /// `focused_node` actually changed — the caller's signal to rebuild.
    #[cfg(not(target_arch = "wasm32"))]
    fn sync_focused_node_on_click(&mut self, clicked: Option<NodeId>) -> bool {
        let new_focus = clicked.filter(|&id| {
            let Some(core) = self.core.as_ref() else {
                return false;
            };
            let core_ref = core.borrow();
            core_ref
                .tree()
                .get(id)
                .is_some_and(|node| match &node.kind {
                    NodeKind::Button(_) if self.sidebar_modal().is_some() => {
                        crate::walker::is_keyboard_focusable(node)
                    }
                    NodeKind::TextField(f) => !f.disabled,
                    NodeKind::View(_) => self.view_input_owner(core_ref.tree(), id).is_some(),
                    NodeKind::Custom { type_name, props } => {
                        is_keyboard_focusable_custom(type_name, props)
                    }
                    _ => false,
                })
        });
        if let Some(sidebar) = self.sidebar.as_ref().filter(|sidebar| sidebar.is_modal()) {
            if new_focus.is_none() {
                // A blank click blurs an editor. Keep keyboard focus in
                // the drawer without leaving it on the blurred field.
                let editing = self
                    .core
                    .as_ref()
                    .and_then(|core| core.borrow().tree().focused_text_field());
                if editing.is_some() && editing == self.interaction.focused_node {
                    self.focus_sidebar_button(sidebar.close);
                    return true;
                }
                return false;
            }
        }
        if new_focus == self.interaction.focused_node {
            return false;
        }
        self.set_focused_node(new_focus);
        self.invalidate_focus_paint();
        true
    }

    /// End an in-progress scrollbar-thumb drag, if any (#335). Returns
    /// `true` if a drag was actually ended — the caller's signal that
    /// this press/release pair was a scrollbar gesture, not a normal
    /// click: `WindowEvent::MouseInput`'s `Released` arm must return
    /// early rather than also running click-fire / text-field-blur logic
    /// against whatever (if anything) the release happens to land on.
    #[cfg(not(target_arch = "wasm32"))]
    fn end_scroll_thumb_drag(&mut self) -> bool {
        self.scroll_drag.take().is_some()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_chart_key(&mut self, key: PhysicalKey) -> bool {
        let key = match key {
            PhysicalKey::Code(KeyCode::ArrowRight) => "ArrowRight",
            PhysicalKey::Code(KeyCode::ArrowDown) => "ArrowDown",
            PhysicalKey::Code(KeyCode::ArrowLeft) => "ArrowLeft",
            PhysicalKey::Code(KeyCode::ArrowUp) => "ArrowUp",
            PhysicalKey::Code(KeyCode::Home) => "Home",
            PhysicalKey::Code(KeyCode::End) => "End",
            PhysicalKey::Code(KeyCode::Escape) => "Escape",
            _ => return false,
        };
        let (Some(core), Some(focused)) = (&self.core, self.interaction.focused_node) else {
            return false;
        };
        if !mikui_core::components::chart::select_key(core.borrow_mut().tree_mut(), focused, key) {
            return false;
        }
        self.scroll_into_view(focused);
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn update_chart_hover(&self) -> bool {
        if self.slider_drag.is_some()
            || self.scroll_drag.is_some()
            || self.interaction.text_field_drag.is_some()
            || self.dragging_text()
            || self.over_toast()
        {
            return false;
        }
        let (Some(core), Some(cursor)) = (
            &self.core,
            self.pointer.cursor_logical(self.cursor_scale_factor()),
        ) else {
            return false;
        };
        let Some(hit) = crate::pointer::hit_test(&self.hit_tests, cursor) else {
            return false;
        };
        if hit.value_rect.is_some()
            || !matches!(core.borrow().tree().get(hit.node).map(|node| &node.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "chart")
            || !self.mouse_input_allowed_given_open_alert_dialog(cursor)
        {
            return false;
        }
        crate::components::chart::point_at(
            core.borrow_mut().tree_mut(),
            hit.node,
            hit.rect,
            hit.local_cursor.unwrap_or(cursor),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn enabled_slider<'a>(
        &self,
        tree: &'a mikui_runtime::AppTree,
        id: NodeId,
    ) -> Option<&'a serde_json::Value> {
        let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
            return None;
        };
        (type_name == "slider"
            && is_keyboard_focusable_custom(type_name, props)
            && !tree.is_hidden_at_viewport(id, self.scene.viewport.width)
            && self.sidebar_allows(tree, id))
        .then_some(props)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn slider_grab_offset(
        &self,
        props: &serde_json::Value,
        bounds: crate::types::Rect,
        cursor: crate::types::Point,
    ) -> Option<f32> {
        let (_, travel, diameter) = crate::components::slider_geometry(
            bounds,
            self.theme().retained_slider().thumb_diameter,
        );
        let fraction = mikui_core::components::slider::model(props).fraction();
        let offset = cursor.x - (travel.origin.x + fraction * travel.size.width);
        let dy = cursor.y - (travel.origin.y + travel.size.height * 0.5);
        (offset.hypot(dy) <= diameter * 0.5).then_some(offset)
    }

    /// Track presses jump immediately. Grabbing a thumb near its edge
    /// preserves the grab point, even when the value grid is very fine.
    #[cfg(not(target_arch = "wasm32"))]
    fn begin_slider_drag(&mut self, cursor: crate::types::Point) -> bool {
        let Some(hit) = crate::pointer::hit_test(&self.hit_tests, cursor) else {
            return false;
        };
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let Some(props) = self.enabled_slider(tree, hit.node) else {
            return false;
        };
        let travel = hit.value_rect.unwrap_or(hit.rect);
        let cursor = hit.local_cursor.unwrap_or(cursor);
        let grab = if let Some(offset) = self.slider_grab_offset(props, hit.rect, cursor) {
            offset
        } else {
            crate::pointer::dispatch_custom_click(tree, hit.node, travel, cursor);
            0.0
        };
        drop(core);
        self.handle_text_field_focus_click(None);
        self.sync_focused_node_on_click(Some(hit.node));
        self.slider_drag = Some((hit.node, grab));
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn update_slider_drag(&mut self, mut cursor: crate::types::Point) -> bool {
        let Some((id, offset)) = self.slider_drag else {
            return false;
        };
        let Some(entry) = self.hit_tests.iter().find(|e| e.node == id && !e.disabled) else {
            self.cancel_pending_gestures();
            return false;
        };
        let Some(core) = &self.core else { return false };
        if self.enabled_slider(core.borrow().tree(), id).is_none() {
            self.cancel_pending_gestures();
            return false;
        }
        let travel = entry.value_rect.unwrap_or(entry.rect);
        // #1205: drag position in the slider's own layout space.
        if let Some(inverse) = entry.transform.as_ref().and_then(|t| t.inverse()) {
            cursor = inverse.apply(cursor);
        }
        cursor.x -= offset;
        crate::pointer::dispatch_custom_click(core.borrow_mut().tree_mut(), id, travel, cursor);
        true
    }

    /// A recognized key stays with the slider even at a clamped endpoint,
    /// so holding it cannot start scrolling the containing panel.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_slider_key(&mut self, key: PhysicalKey) -> bool {
        use mikui_core::components::slider;
        let adjust = match key {
            PhysicalKey::Code(KeyCode::ArrowRight | KeyCode::ArrowUp) => slider::increment,
            PhysicalKey::Code(KeyCode::ArrowLeft | KeyCode::ArrowDown) => slider::decrement,
            PhysicalKey::Code(KeyCode::Home) => slider::jump_to_min,
            PhysicalKey::Code(KeyCode::End) => slider::jump_to_max,
            PhysicalKey::Code(KeyCode::PageUp) => slider::page_increment,
            PhysicalKey::Code(KeyCode::PageDown) => slider::page_decrement,
            _ => return false,
        };
        let (Some(core), Some(id)) = (&self.core, self.interaction.focused_node) else {
            return false;
        };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        if self.ctrl_held
            || self.alt_held
            || self.cmd_held
            || self.enabled_slider(tree, id).is_none()
        {
            return false;
        }
        adjust(tree, id);
        true
    }

    /// End an in-progress `Slider` drag, if any (#580/#598). Returns
    /// `true` if a drag was actually ended — the caller's signal that
    /// this press/release pair was a slider gesture, not a normal click,
    /// mirroring [`WgpuApp::end_scroll_thumb_drag`] exactly. The value at
    /// release time was already written by the drag's own last
    /// [`WgpuApp::update_slider_drag`] (or, for a press with no
    /// subsequent move, by [`WgpuApp::begin_slider_drag`] itself) — there
    /// is nothing further to commit here.
    #[cfg(not(target_arch = "wasm32"))]
    fn end_slider_drag(&mut self) -> bool {
        self.slider_drag.take().is_some()
    }

    /// Resolves which `ScrollArea` an arrow/Page Up/Down/Home/End key
    /// event targets, highest-priority match first:
    ///
    /// 1. (#390) [`WgpuApp::focused_node`] itself, when Tab last focused a
    ///    `ScrollArea` directly — the real scroll-area focus model #335's
    ///    own scope note deferred (and #388 left out, see #390's origin
    ///    issue): a `ScrollArea` that is itself the Tab stop should page
    ///    under arrow/Page keys the same way a focused `<div tabindex="0">`
    ///    scroll container does, regardless of where the cursor happens to
    ///    be hovering.
    /// 2. (#335) The nearest `ScrollArea` ancestor of the currently-focused
    ///    `TextField`, if any — so paging a long form scrolls it the same
    ///    way a native page would — walked via [`mikui_runtime::Node::parent`].
    /// 3. (#328) Whichever `ScrollArea` the cursor currently hovers,
    ///    mirroring [`Self::scroll_area_at`]'s wheel-input routing rule —
    ///    the fallback once neither of the above applies.
    #[cfg(not(target_arch = "wasm32"))]
    fn scroll_area_for_key(&self) -> Option<(NodeId, crate::types::Rect)> {
        if let Some(core) = self.core.as_ref() {
            let core_ref = core.borrow();
            let tree = core_ref.tree();

            if let Some(focused) = self.interaction.focused_node {
                if self.overlay_allows(tree, focused)
                    && matches!(
                        tree.get(focused).map(|node| &node.kind),
                        Some(NodeKind::ScrollArea(_))
                    )
                {
                    if let Some(hit) = self.scroll_areas.iter().find(|&&(sid, _)| sid == focused) {
                        return Some(*hit);
                    }
                }
            }

            if let Some(mut id) = tree.focused_text_field() {
                while let Some(node) = tree.get(id) {
                    if tree
                        .presentation::<mikui_runtime::view_geometry::OutOfFlow>(id)
                        .is_some()
                    {
                        break;
                    }
                    if matches!(node.kind, NodeKind::ScrollArea(_)) && self.overlay_allows(tree, id)
                    {
                        if let Some(hit) = self.scroll_areas.iter().find(|&&(sid, _)| sid == id) {
                            return Some(*hit);
                        }
                        break;
                    }
                    let Some(parent) = node.parent else { break };
                    id = parent;
                }
            }
        }
        let cursor = self.pointer.cursor_logical(self.cursor_scale_factor())?;
        self.scroll_area_at(cursor)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_view_input_key(&mut self, physical_key: PhysicalKey, repeat: bool) -> bool {
        use mikui_core::components::view_input::ViewEvent;
        if self.alt_held || self.ctrl_held || self.cmd_held {
            return false;
        }
        let key = match physical_key {
            PhysicalKey::Code(KeyCode::ArrowRight) => "ArrowRight",
            PhysicalKey::Code(KeyCode::ArrowLeft) => "ArrowLeft",
            PhysicalKey::Code(KeyCode::ArrowDown) => "ArrowDown",
            PhysicalKey::Code(KeyCode::ArrowUp) => "ArrowUp",
            PhysicalKey::Code(KeyCode::Home) => "Home",
            PhysicalKey::Code(KeyCode::End) => "End",
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) if !repeat => "Enter",
            PhysicalKey::Code(KeyCode::Space) if !repeat => " ",
            _ => return false,
        };
        self.interaction
            .focused_node
            .is_some_and(|id| self.dispatch_view_input(id, ViewEvent::Key(id, key)))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn view_input_owner(&self, tree: &mikui_runtime::AppTree, id: NodeId) -> Option<NodeId> {
        if !self.overlay_allows(tree, id)
            || crate::walker::view_disabled(tree, id)
            || tree.is_hidden_at_viewport(id, self.scene.viewport.width)
        {
            return None;
        }
        crate::walker::view_input_owner(tree, id)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn dispatch_view_input(
        &mut self,
        id: NodeId,
        event: mikui_core::components::view_input::ViewEvent<'_>,
    ) -> bool {
        use mikui_core::components::view_input::{ViewInput, ViewResponse};

        let Some(core) = &self.core else { return false };
        let (next, overlay_changed, notify) = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let Some(root) = self.view_input_owner(tree, id) else {
                return false;
            };
            let response = tree.binding::<ViewResponse>(root).cloned();
            if !ViewInput::dispatch(tree, root, event, self.scene.viewport.width) {
                return false;
            }
            let target = response
                .as_ref()
                .and_then(ViewResponse::take_focus)
                .or_else(|| ViewInput::focus_target(tree, id));
            let next = target.filter(|&target| {
                self.overlay_allows(tree, target)
                    && !tree.is_hidden_at_viewport(target, self.scene.viewport.width)
                    && !crate::walker::view_disabled(tree, target)
            });
            (
                next,
                response
                    .as_ref()
                    .is_some_and(ViewResponse::take_overlay_change),
                response.and_then(|response| response.take_notification()),
            )
        };
        if overlay_changed {
            self.rebuild_scene_from_tree();
        }
        if let Some(next) = next.filter(|&next| Some(next) != self.interaction.focused_node) {
            self.focus_tab_stop(next);
        }
        if let Some(notify) = notify {
            notify();
        }
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn navigate_toggle_group(&mut self, physical_key: PhysicalKey) -> bool {
        use mikui_core::input::Key;
        let key = match physical_key {
            PhysicalKey::Code(KeyCode::ArrowRight) => Key::Right,
            PhysicalKey::Code(KeyCode::ArrowLeft) => Key::Left,
            PhysicalKey::Code(KeyCode::ArrowDown) => Key::Down,
            PhysicalKey::Code(KeyCode::ArrowUp) => Key::Up,
            PhysicalKey::Code(KeyCode::Home) => Key::Home,
            PhysicalKey::Code(KeyCode::End) => Key::End,
            _ => return false,
        };
        let (Some(focused), Some(core)) = (self.focused_activation_target(), &self.core) else {
            return false;
        };
        let target = mikui_core::components::toggle_group::navigate(
            core.borrow_mut().tree_mut(),
            focused,
            key,
        );
        let Some(target) = target else { return false };
        self.cancel_pending_activation_key();
        self.focus_tab_stop(target);
        true
    }

    /// Routes a real keyboard key to the Tab-focused `checkbox`/
    /// `radio_group`/`select`/`tabs` `Custom` node's own tree-level
    /// write-back (#581 review round 3) — the same functions a mouse
    /// click already dispatches through
    /// ([`crate::pointer::dispatch_custom_click`]'s own per-`type_name`
    /// arms), reused here so Tab-focusing one of these controls and
    /// using the keyboard actually works, not only a mouse. Must run
    /// before [`Self::apply_key_to_scroll_area`] in the caller's own
    /// OR-chain (mirroring where [`Self::apply_focused_text_field_key`]/
    /// `apply_focused_textarea_key` already sit) — an arrow/Home/End key
    /// aimed at a focused control must reach it, not an enclosing/
    /// hovered `ScrollArea` instead.
    ///
    /// Key semantics mirror each control's own `mikui_core::headless`
    /// `KeyboardInteractable` impl (and `mikui-web`'s own real keyboard
    /// handling, `crates/web/src/render.rs`'s `TabsAction`/radio-group
    /// arrow dispatch): `checkbox` Space toggles; `radio_group`/`tabs`
    /// Arrow Right/Down and Left/Up cycle next/previous (wrapping);
    /// `tabs` additionally supports Home/End (its own tree-level
    /// `select_first`/`select_last` — unlike `radio_group`, which never
    /// exposed those at the component layer, so Home/End stays out of
    /// scope there, consistent with every existing backend); `select`
    /// Enter/Space confirms the highlight if open, else opens, and
    /// Arrow Down/Up moves the highlight if open, else opens (Escape's
    /// own close-if-open path is [`Self::apply_escape_press`]'s, not
    /// this method's).
    ///
    /// `repeat` suppresses `checkbox` Space and `select` Enter/Space —
    /// a held key auto-repeating would otherwise toggle/re-confirm on
    /// every OS repeat tick — the same convention the F6 theme-toggle
    /// handler's own `!event.repeat` guard uses in `window_event`. Arrow/
    /// Home/End keys are deliberately *not* gated on `repeat`: holding
    /// one to cycle through several options is ordinary, expected
    /// navigation.
    ///
    /// Every write-back call below already marks the tree dirty
    /// unconditionally once its node is confirmed enabled (see e.g.
    /// `components::select::activate_with`'s own doc) whether or not the
    /// control's value actually changed, so once a key is recognized as
    /// this control kind's own gesture, this always returns `true` —
    /// mirroring `fire_action`'s own "already marked dirty… still
    /// redraws" rule for a dynamically-activated node with nothing
    /// registered to fire.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_custom_control_key_down(&mut self, physical_key: PhysicalKey, repeat: bool) -> bool {
        let Some(focused) = self.interaction.focused_node else {
            return false;
        };
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let core = Rc::clone(core);
        let (type_name, is_open) = {
            let core_ref = core.borrow();
            match core_ref.tree().get(focused).map(|node| &node.kind) {
                Some(NodeKind::Custom { type_name, props })
                    if matches!(
                        type_name.as_str(),
                        "chart"
                            | "menu_list"
                            | "toggle_button"
                            | "checkbox"
                            | "radio_group"
                            | "select"
                            | "tabs"
                    ) =>
                {
                    let is_open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
                    (type_name.clone(), is_open)
                }
                _ => return false,
            }
        };
        let action_id = match type_name.as_str() {
            "toggle_button" => return self.navigate_toggle_group(physical_key),
            "menu_list" => {
                use mikui_core::input::NavigationIntent;
                if self.focused_activation_target() != Some(focused) {
                    return false;
                }
                let intent = match physical_key {
                    PhysicalKey::Code(KeyCode::ArrowDown) => NavigationIntent::Next,
                    PhysicalKey::Code(KeyCode::ArrowUp) => NavigationIntent::Previous,
                    _ => return false,
                };
                self.cancel_pending_activation_key();
                let consumed = mikui_core::components::menu_list::navigate(
                    core.borrow_mut().tree_mut(),
                    focused,
                    intent,
                )
                .is_consumed();
                if consumed {
                    // Props may have changed since the last frame. Refresh
                    // row geometry and content limits before scrolling,
                    // just as the Select highlight path below does.
                    self.rebuild_scene_from_tree();
                    self.scroll_into_view(focused);
                    // The measurement rebuild consumed the dirty flag;
                    // project the resulting scroll offsets on the next frame.
                    core.borrow_mut().tree_mut().mark_dirty();
                }
                return consumed;
            }
            "checkbox" => match physical_key {
                PhysicalKey::Code(KeyCode::Space) if !repeat => {
                    mikui_core::components::checkbox::activate(
                        core.borrow_mut().tree_mut(),
                        focused,
                    )
                }
                _ => return false,
            },
            "chart" => return self.apply_chart_key(physical_key),
            "radio_group" => match physical_key {
                PhysicalKey::Code(KeyCode::ArrowRight | KeyCode::ArrowDown) => {
                    mikui_core::components::radio_group::select_next(
                        core.borrow_mut().tree_mut(),
                        focused,
                    )
                }
                PhysicalKey::Code(KeyCode::ArrowLeft | KeyCode::ArrowUp) => {
                    mikui_core::components::radio_group::select_previous(
                        core.borrow_mut().tree_mut(),
                        focused,
                    )
                }
                _ => return false,
            },
            "tabs" => match physical_key {
                PhysicalKey::Code(KeyCode::ArrowRight | KeyCode::ArrowDown) => {
                    mikui_core::components::tabs::select_next(core.borrow_mut().tree_mut(), focused)
                }
                PhysicalKey::Code(KeyCode::ArrowLeft | KeyCode::ArrowUp) => {
                    mikui_core::components::tabs::select_previous(
                        core.borrow_mut().tree_mut(),
                        focused,
                    )
                }
                PhysicalKey::Code(KeyCode::Home) => mikui_core::components::tabs::select_first(
                    core.borrow_mut().tree_mut(),
                    focused,
                ),
                PhysicalKey::Code(KeyCode::End) => {
                    mikui_core::components::tabs::select_last(core.borrow_mut().tree_mut(), focused)
                }
                _ => return false,
            },
            "select" => {
                let key =
                    match physical_key {
                        PhysicalKey::Code(
                            KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter,
                        ) if !repeat => "Enter",
                        PhysicalKey::Code(KeyCode::ArrowDown) => "ArrowDown",
                        PhysicalKey::Code(KeyCode::ArrowUp) => "ArrowUp",
                        PhysicalKey::Code(KeyCode::Home) if is_open => "Home",
                        PhysicalKey::Code(KeyCode::End) if is_open => "End",
                        _ => return false,
                    };
                mikui_core::components::select::key_down(core.borrow_mut().tree_mut(), focused, key)
            }
            _ => return false,
        };
        if let Some(action_id) = action_id {
            self.fire_action_id(action_id);
        }
        // #581 review round 9: an ArrowDown/ArrowUp that just opened the
        // select or moved its highlight can leave the highlighted row
        // outside an enclosing `ScrollArea`'s own viewport even though
        // the rest of the open list is visible — see
        // `WgpuApp::scroll_select_highlight_into_view`'s own doc. Its
        // own return value is folded into this method's unconditional
        // `true` below regardless (every other branch already always
        // redraws once a key is recognized, per this method's own doc),
        // so nothing is lost by not threading it through separately.
        //
        // #581 review round 10: "Enter and Space open the list without
        // attempting to scroll. Arrow Up and Arrow Down attempt to
        // scroll before the layout rebuild, so the closed list's
        // content height still caps the scroll offset." Two gaps in
        // round 9's own fix: first, the condition above only ever
        // fired for `ArrowDown`/`ArrowUp`, so Enter/Space *opening* the
        // list (seeding the highlight at `selected`, which may already
        // be the last option) never scrolled at all. Second —
        // regardless of which key opened or moved the highlight —
        // `scroll_select_highlight_into_view` reads `self.layouts` and
        // `self.scroll_content_lens`, both only ever refreshed by
        // `rebuild_scene_from_tree` (never called yet at this point in
        // the key handler), so both still reflected the list's *last
        // rebuilt* shape: closed (zero rows) the first time a select
        // opens, or simply one `ArrowDown`/`ArrowUp` behind once it's
        // already open. Scrolling against that stale, shorter content
        // height clamps the achievable offset below what the real,
        // now-taller list needs. Fixed the same way
        // `WgpuApp::apply_tab_press`'s own round 8 fix already handles
        // an analogous stale-geometry risk: rebuild before computing
        // where to scroll, not after. Broadened from the `ArrowDown`/
        // `ArrowUp`-only gate to every recognized `"select"` key —
        // `scroll_select_highlight_into_view` is already a no-op once
        // the select ends up closed (`confirm`), so there is nothing
        // to guard beyond "this was a `\"select\"` key at all".
        //
        // #581 review round 11: "Closing a keyboard-opened Select can
        // leave its focused trigger entirely offscreen." Enter/Space on
        // an *open* select confirms the highlight and closes the list
        // (`select::confirm`) without moving focus away — the same
        // "trigger can have scrolled off-screen while the list was
        // open, and nothing ever scrolls it back" gap
        // `WgpuApp::apply_escape_press`'s own round 11 fix closes for
        // Escape. `scroll_select_highlight_into_view` is a no-op once
        // closed (there's no highlighted row left to scroll toward), so
        // this branches on the post-action, post-rebuild open state:
        // still open (Enter/Space opening it, or either Arrow key) keeps
        // round 10's own highlight-row scroll; closed (confirm) scrolls
        // the now-collapsed trigger itself into view instead.
        if type_name == "select" {
            self.rebuild_scene_from_tree();
            if self.select_is_open(focused) {
                self.scroll_select_highlight_into_view(focused);
            } else {
                self.scroll_into_view(focused);
            }
        }
        true
    }

    /// Apply one arrow/Page Up/Down/Home/End key press as scroll input
    /// (#335) to [`Self::scroll_area_for_key`]'s target. Returns `true`
    /// if the stored offset actually changed. The caller must only call
    /// this once [`Self::apply_focused_text_field_key`] has already
    /// returned `false` for the same key — whenever a `TextField` is
    /// focused, Home/End stay its own caret-move keys (handled there,
    /// not re-derived here), and arrow keys carry no composed `text` so
    /// that method already falls through for them regardless.
    ///
    /// Unlike [`Self::apply_wheel_to_scroll_area`]'s deliberately
    /// unbounded floor-only clamp, the real content length is available
    /// here (`scroll_content_lens`, #335), so this clamps
    /// `scroll_pages`/`scroll_to_end` against the actual content length
    /// rather than leaving an overscroll for the next rebuild to quietly
    /// correct.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_key_to_scroll_area(&mut self, physical_key: PhysicalKey) -> bool {
        let Some((scroll_id, rect)) = self.scroll_area_for_key() else {
            return false;
        };
        // #513 review round 8: clamps against the border-inset viewport
        // height, matching `apply_scroll_offsets`'s own authoritative
        // scroll limit — `rect` alone (the outer box) used to let Page/
        // Home/End/arrow-key scrolling stop short of (or past) the real
        // max offset the next rebuild would then clamp to anyway.
        let viewport_height = self
            .scroll_viewports
            .get(&scroll_id)
            .copied()
            .unwrap_or_else(|| {
                crate::components::ScrollAreaViewport::new(
                    rect,
                    self.theme.scroll_area_container().corner_radius,
                    self.theme.tokens.spacing.stroke_width_hairline,
                )
            })
            .rect
            .size
            .height;
        let content_len = self
            .scroll_content_lens
            .get(&scroll_id)
            .copied()
            .unwrap_or(viewport_height);
        let current = self
            .interaction
            .scroll_offsets
            .get(&scroll_id)
            .copied()
            .unwrap_or(0.0);
        let mut state = crate::scroll::ScrollState::new(content_len, viewport_height);
        state.scroll_to(current);
        match physical_key {
            PhysicalKey::Code(KeyCode::ArrowDown) => state.scroll_lines(1, WHEEL_LINE_HEIGHT_PX),
            PhysicalKey::Code(KeyCode::ArrowUp) => state.scroll_lines(-1, WHEEL_LINE_HEIGHT_PX),
            PhysicalKey::Code(KeyCode::PageDown) => state.scroll_pages(1),
            PhysicalKey::Code(KeyCode::PageUp) => state.scroll_pages(-1),
            PhysicalKey::Code(KeyCode::Home) => state.scroll_to_start(),
            PhysicalKey::Code(KeyCode::End) => state.scroll_to_end(),
            _ => return false,
        }
        let new_offset = state.offset();
        if (new_offset - current).abs() < f32::EPSILON {
            return false;
        }
        self.interaction
            .scroll_offsets
            .insert(scroll_id, new_offset);
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn caret_blink_elapsed(&self) -> std::time::Duration {
        self.clock
            .now()
            .saturating_duration_since(self.caret_blink_anchor)
    }

    /// Restarts the caret blink phase (#351/#459): resets
    /// [`WgpuApp::caret_blink_anchor`] to "now" and clears
    /// [`WgpuApp::caret_blink_last_visible`] so the next
    /// `on_about_to_wait_tick` comparison starts fresh rather than
    /// comparing against a phase anchored before this call. Shared by
    /// every site that needs the caret to read as visible right now
    /// instead of silently joining whatever phase already happens to be
    /// running (which could be "off"): a focus transition
    /// (`handle_text_field_focus_click`, `apply_tab_press`), an applied
    /// edit (`apply_focused_text_field_key`), a click-driven caret move
    /// within an already-focused field that doesn't itself change focus
    /// (`begin_text_field_drag`, `extend_text_field_drag_selection`,
    /// `select_word_at_text_field_click`,
    /// `select_all_at_text_field_click`), and a clipboard cut/paste that
    /// actually mutates the field (#459, `try_clipboard_shortcut`) — the
    /// two gaps #459 itself was filed for.
    #[cfg(not(target_arch = "wasm32"))]
    fn restart_caret_blink(&mut self) {
        self.caret_blink_anchor = self.clock.now();
        self.caret_blink_last_visible = None;
    }

    /// Drains [`WgpuApp::caret_blink_restart_pending`] (#459 review
    /// follow-up): if a clipboard cut/paste callback set it since the
    /// last drain, clears it back to `false` and restarts the blink;
    /// otherwise a no-op. Returns whether it actually restarted, so a
    /// caller that also needs to request a redraw (`on_about_to_wait_tick`)
    /// knows to do so.
    ///
    /// Called from two places so the restart fires exactly once however
    /// late the callback actually runs: right after
    /// `try_clipboard_shortcut` dispatches the cut/paste (covers a host
    /// whose callback already fired by the time the dispatching call
    /// returns — true of every native `PlatformHost` this crate ships
    /// today), and again on every subsequent `on_about_to_wait_tick`
    /// (covers a host that genuinely defers completion, even by a single
    /// tick — `PlatformHost`'s own doc explicitly permits this, and a
    /// one-shot check immediately after dispatch alone would silently
    /// miss it, the exact gap this method closes). `Cell::replace` reads
    /// and clears in one step so a callback firing concurrently with a
    /// drain (not possible single-threaded today, but cheap to get right)
    /// can never have its `true` silently dropped between a read and a
    /// separate clear.
    #[cfg(not(target_arch = "wasm32"))]
    fn drain_pending_caret_blink_restart(&mut self) -> bool {
        if self.caret_blink_restart_pending.replace(false) {
            self.restart_caret_blink();
            // A clipboard edit's handler may have asked for the theme toggle.
            self.finish_local_action(Default::default());
            true
        } else {
            false
        }
    }

    /// Decide and apply the click-to-focus/blur consequence of a mouse
    /// release (#312). `clicked` is whatever `NodeId` the press-to-arm
    /// gesture resolved to (`None` on a miss). Focuses `clicked` if it
    /// names a live, enabled `TextField` **or** `"textarea"` `Custom`
    /// node (#581 — the same shared `focused_text_field` singleton, see
    /// `AppTree::focus_text_field`'s own doc for why that's not a second,
    /// textarea-specific slot); otherwise blurs whichever field (if any)
    /// was focused — covering both "clicked empty space" and "clicked
    /// some other control" the same way a real `<input>`/`<textarea>`
    /// loses focus to a click anywhere else on the page. Returns whether
    /// the tree's focus state actually changed (the caller's signal to
    /// rebuild + redraw).
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_text_field_focus_click(&mut self, clicked: Option<NodeId>) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let focusable = clicked.filter(|id| {
            core.borrow().tree().get(*id).is_some_and(|node| {
                matches!(&node.kind, NodeKind::TextField(f) if !f.disabled)
                    || matches!(&node.kind, NodeKind::Custom { type_name, props }
                        if type_name == "textarea"
                            && !props.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false))
            })
        });
        let newly_focused = focusable.is_some();
        let changed = {
            let mut core_mut = core.borrow_mut();
            let tree = core_mut.tree_mut();
            match focusable {
                Some(id) => tree.focus_text_field(id),
                None => tree.blur_text_field(),
            }
        };
        if changed && newly_focused {
            // #351: restart the blink phase so a newly-focused field's
            // caret starts visible instead of silently joining whatever
            // phase already happens to be running (which could be "off").
            self.restart_caret_blink();
            // #457: start this field's focus-ring fade from idle chrome.
            self.focus_ring_fade_anchor = Some(self.clock.now());
        } else if changed {
            // #457: clicked away from a text field (empty space or another
            // control) — no fade to animate into idle chrome.
            self.focus_ring_fade_anchor = None;
        }
        changed
    }

    /// The `FontId` [`WgpuApp::begin_text_field_drag`]/
    /// [`WgpuApp::extend_text_field_drag_selection`] measure a `TextField`'s
    /// glyph positions against (#446) — the same `slug_font_id.unwrap_or(FontId::BITMAP)`
    /// the `rebuild_scene_from_tree` `WalkOptions` construction above
    /// resolves, under the identical `feature = "slug"` cfg split, so a
    /// click/drag hit-test always measures against the exact font the
    /// render pass actually painted that field's caret with.
    #[cfg(not(target_arch = "wasm32"))]
    fn text_field_font_id(&self) -> mikui_text::FontId {
        #[cfg(feature = "slug")]
        {
            self.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP)
        }
        #[cfg(not(feature = "slug"))]
        {
            mikui_text::FontId::BITMAP
        }
    }

    /// #446: resolve a `MouseInput::Pressed`'s armed node (from
    /// [`crate::pointer::PointerState::on_press`]) to a caret position
    /// inside its `TextField`, if `armed` names a live, enabled one —
    /// writing the resolved caret straight into the tree via
    /// `AppTree::edit_text_field`, collapsing any prior selection
    /// (`anchor: None`), matching a plain, non-Shift click. Previously only
    /// [`WgpuApp::handle_text_field_focus_click`] (on release) touched a
    /// clicked field at all, and only to focus it — never to move the
    /// caret under the click point. Returns `Some((armed, caret))` to seed
    /// `interaction.text_field_drag`'s anchor, or `None` when `armed` missed
    /// every `TextField` (nothing to drag-select) or no tree is mounted.
    /// Shares the actual hit-test with `mikui-web`'s `canvas::CanvasApp::
    /// begin_text_field_drag` via [`crate::pointer::text_field_caret_hit`]
    /// rather than reimplementing it here.
    ///
    /// #459: restarts the caret blink whenever this actually moves the
    /// caret (`edit_text_field`'s own `bool` return — the "did the
    /// caret's position actually change" signal, independent of whether
    /// focus itself changed). A click within a field that's *already*
    /// focused reaches this same path but never touches
    /// `handle_text_field_focus_click`'s `changed && newly_focused` gate
    /// (focus itself didn't change), so without this the caret could land
    /// mid-click on the hidden half of the blink cycle and stay invisible.
    #[cfg(not(target_arch = "wasm32"))]
    fn begin_text_field_drag(&mut self, armed: Option<NodeId>, x: f32) -> Option<(NodeId, usize)> {
        let core = self.core.as_ref()?;
        let font_id = self.text_field_font_id();
        let hit = {
            let core_ref = core.borrow();
            crate::pointer::text_field_caret_hit(
                core_ref.tree(),
                &self.hit_tests,
                self.text_system.as_ref(),
                font_id,
                &self.theme,
                self.scene.viewport.width,
                armed,
                x,
            )
        };
        let (node_id, value, caret) = hit?;
        let changed = core
            .borrow_mut()
            .tree_mut()
            .edit_text_field(node_id, &value, caret, None);
        if changed {
            self.restart_caret_blink();
        }
        Some((node_id, caret))
    }

    /// Place a `"textarea"` node's caret at `cursor`'s resolved
    /// line/column (#581) — the textarea counterpart of
    /// [`WgpuApp::begin_text_field_drag`], but with no drag-selection
    /// tracking of its own (documented v1 scope limit, see
    /// `crate::components::textarea`'s own module doc): a click places
    /// the caret; it never seeds a selection-extending drag the way a
    /// `TextField` press does. Focus itself is handled separately, on
    /// release, by [`WgpuApp::handle_text_field_focus_click`] (already
    /// extended to admit an enabled `"textarea"` node) — this only moves
    /// the caret, matching `begin_text_field_drag`'s own "#446: positions
    /// its caret under the pointer immediately" contract.
    #[cfg(not(target_arch = "wasm32"))]
    fn place_textarea_caret(
        &mut self,
        armed: Option<NodeId>,
        cursor: crate::types::Point,
    ) -> Option<NodeId> {
        let core = self.core.as_ref()?;
        let font_id = self.text_field_font_id();
        let hit = {
            let core_ref = core.borrow();
            crate::pointer::textarea_caret_hit_for_viewport(
                core_ref.tree(),
                &self.hit_tests,
                self.text_system.as_ref(),
                font_id,
                &self.theme,
                armed,
                cursor.x,
                cursor.y,
                self.scene.viewport.width,
            )
        };
        let (node_id, caret) = hit?;
        let changed = {
            let mut core_mut = core.borrow_mut();
            mikui_core::components::textarea::edit(core_mut.tree_mut(), node_id, |state| {
                let text = state.text().to_string();
                *state = mikui_core::headless::TextareaEditState::from_parts(text, caret, None);
            })
        };
        if changed {
            self.restart_caret_blink();
        }
        Some(node_id)
    }

    /// Standard double-click interval (#571) — the OS doesn't expose its
    /// own double-click timing/distance thresholds to winit, so this
    /// mirrors the common default (Windows' own default is 500ms) rather
    /// than inventing an unrelated value.
    #[cfg(not(target_arch = "wasm32"))]
    const DOUBLE_CLICK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

    /// Standard double-click radius in logical pixels (#571) — a second
    /// click has to land close to the first to count, or an unrelated
    /// click/drag elsewhere in the same field right after a first click
    /// would wrongly select a word under the second click.
    #[cfg(not(target_arch = "wasm32"))]
    const DOUBLE_CLICK_RADIUS: f32 = 4.0;

    /// Fields and selectable texts count their presses here.
    ///
    /// #571: how many consecutive clicks the press landing on `armed` at
    /// `cursor` continues — `1` for a plain click, `2` when it lands on
    /// the same node as [`WgpuApp::last_press`] within
    /// [`WgpuApp::DOUBLE_CLICK_INTERVAL`]/[`WgpuApp::DOUBLE_CLICK_RADIUS`]
    /// of it (a double-click), `3` when it does the same again right
    /// after that (a triple-click) — capped at `3`, since a single-line
    /// `TextField` has nothing further to extend to past "select
    /// everything". Resets to `1` whenever `armed` is `None` (missed
    /// everything), the node differs from the last press, or no prior
    /// press resolved to a `TextField` at all.
    #[cfg(not(target_arch = "wasm32"))]
    fn press_click_count(
        &self,
        armed: Option<NodeId>,
        cursor: crate::types::Point,
        now: std::time::Instant,
    ) -> u8 {
        let Some(node) = armed else {
            return 1;
        };
        let Some((last_node, last_cursor, last_time, last_count)) = self.last_press else {
            return 1;
        };
        let continues = node == last_node
            && now.saturating_duration_since(last_time) <= Self::DOUBLE_CLICK_INTERVAL
            && (cursor.x - last_cursor.x).abs() <= Self::DOUBLE_CLICK_RADIUS
            && (cursor.y - last_cursor.y).abs() <= Self::DOUBLE_CLICK_RADIUS;
        if continues {
            last_count.saturating_add(1).min(3)
        } else {
            1
        }
    }

    /// #571: a detected double-click's own effect — select the whole
    /// word (or, symmetrically, the whole run of non-word characters,
    /// e.g. whitespace) at the clicked byte offset, rather than placing a
    /// bare caret there the way a plain single click
    /// ([`WgpuApp::begin_text_field_drag`]) does. Resolves the click via
    /// [`crate::pointer::text_field_word_click_hit`] — the clicked
    /// glyph's own byte offset, not `begin_text_field_drag`'s nearest-
    /// boundary one, since a double-click must select the word under
    /// the glyph the user actually clicked even when that lands past the
    /// glyph's own midpoint — then expands it with
    /// [`crate::components::word_range_at`] and writes the resulting
    /// `anchor`/`caret` span straight into the tree. Returns `Some(node)`
    /// when the click landed on a live, enabled `TextField` — same "did
    /// this resolve at all" contract `begin_text_field_drag` has — and
    /// deliberately returns no anchor byte offset of its own: unlike a
    /// plain click, a word-select never seeds
    /// `interaction.text_field_drag` (the issue's own fix bullet — "rather
    /// than starting a drag from a single caret position").
    ///
    /// #459: restarts the caret blink whenever this actually changes the
    /// selection — same "did the caret move" signal
    /// [`WgpuApp::begin_text_field_drag`] uses, for the identical reason:
    /// a double-click within an already-focused field never changes
    /// `focus_text_field`'s own return value either.
    #[cfg(not(target_arch = "wasm32"))]
    fn select_word_at_text_field_click(&mut self, armed: Option<NodeId>, x: f32) -> Option<NodeId> {
        let core = self.core.as_ref()?;
        let font_id = self.text_field_font_id();
        let hit = {
            let core_ref = core.borrow();
            crate::pointer::text_field_word_click_hit(
                core_ref.tree(),
                &self.hit_tests,
                self.text_system.as_ref(),
                font_id,
                &self.theme,
                self.scene.viewport.width,
                armed,
                x,
            )
        };
        let (node_id, value, at) = hit?;
        let (start, end) = crate::components::word_range_at(&value, at);
        let anchor = (start != end).then_some(start);
        let changed = core
            .borrow_mut()
            .tree_mut()
            .edit_text_field(node_id, &value, end, anchor);
        if changed {
            self.restart_caret_blink();
        }
        Some(node_id)
    }

    /// #571: a detected triple-click's own effect — select the field's
    /// entire value, the issue's own "consider triple-click... if cheap"
    /// bullet. A single-line `TextField` has no separate "select
    /// line"/"select paragraph" tier the way a multi-line editor does,
    /// so triple-click and select-all collapse to the same gesture here.
    /// Unlike [`WgpuApp::select_word_at_text_field_click`]/
    /// [`WgpuApp::begin_text_field_drag`], this needs no x-position hit
    /// test at all — selecting everything doesn't depend on where in the
    /// field the third click landed, only that it landed on a live,
    /// enabled `TextField` at all (`armed` itself, re-checked directly
    /// against the tree). Returns `Some(node)` on success, `None` on a
    /// miss or a disabled field, same contract as its siblings.
    ///
    /// #459: restarts the caret blink whenever this actually changes the
    /// selection, same reason and same signal as
    /// [`WgpuApp::select_word_at_text_field_click`].
    #[cfg(not(target_arch = "wasm32"))]
    fn select_all_at_text_field_click(&mut self, armed: Option<NodeId>) -> Option<NodeId> {
        let core = self.core.as_ref()?;
        let node_id = armed?;
        let value = {
            let core_ref = core.borrow();
            match core_ref.tree().get(node_id).map(|node| &node.kind) {
                Some(NodeKind::TextField(field)) if !field.disabled => field.value.clone(),
                _ => return None,
            }
        };
        let anchor = (!value.is_empty()).then_some(0);
        let changed =
            core.borrow_mut()
                .tree_mut()
                .edit_text_field(node_id, &value, value.len(), anchor);
        if changed {
            self.restart_caret_blink();
        }
        Some(node_id)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn input_group_addon_target(&self, id: NodeId) -> Option<NodeId> {
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        mikui_core::components::input_group::addon_target(tree, tree.get(id)?)
            .filter(|target| self.layouts.iter().any(|layout| layout.node == *target))
    }

    /// `WindowEvent::MouseInput`'s `ElementState::Pressed` arm's full
    /// decision, factored out (#571, same rationale as
    /// [`WgpuApp::handle_mouse_release`]) so the click-count path —
    /// [`WgpuApp::press_click_count`] choosing between
    /// [`WgpuApp::begin_text_field_drag`],
    /// [`WgpuApp::select_word_at_text_field_click`], and
    /// [`WgpuApp::select_all_at_text_field_click`], and the
    /// [`WgpuApp::last_press`] bookkeeping each leaves behind
    /// — is driven by real presses through the one method the event
    /// handler itself calls, rather than a test re-implementing that
    /// wiring by hand and silently drifting from it. `now` is taken as a
    /// parameter (rather than read via `Instant::now()` internally)
    /// purely so a test can control click timing deterministically; the
    /// real event handler always passes `Instant::now()`. Returns
    /// whether the caller should rebuild the scene and request a redraw.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_mouse_press(&mut self, cursor: crate::types::Point, now: std::time::Instant) -> bool {
        let target = crate::pointer::hit_test(&self.hit_tests, cursor).map(|hit| hit.node);
        self.note_focus_input(Some(target));
        self.bind_interaction();
        // Keep ownership of this press even after resetting marked text.
        // The popup still shows results for the last committed query.
        let had_preedit = self.preedit.is_some();
        // A plain add-on for the composing editor moves neither focus nor
        // the caret. Buttons and presses outside that group still reset IME.
        if self.preedit.as_ref().is_some_and(|preedit| {
            crate::pointer::hit_test(&self.hit_tests, cursor)
                .and_then(|hit| self.input_group_addon_target(hit.node))
                != Some(preedit.node)
        }) {
            self.reset_native_text_field_ime(self.ime_target);
        }
        let key_cancelled = self.cancel_pending_activation_key();
        // A fresh press supersedes a release lost while unfocused.
        self.left_press = LeftPress::Active;
        self.text_gesture = None;
        self.navigation_pointer_press = false;
        // #672 round 2: a press outside an open `AlertDialog`'s own
        // trigger-plus-content subtree cannot arm a pointer gesture — checked
        // first, ahead of even the scrollbar-thumb/`Slider` press checks
        // below, since those aren't exempt from the modal either (see
        // `mouse_input_allowed_given_open_alert_dialog`'s own doc).
        if !self.mouse_input_allowed_given_open_alert_dialog(cursor) {
            // Cancelling a held activation key still needs to repaint
            // the button without its pressed chrome.
            return self.cancel_pending_gestures() || key_cancelled || had_preedit;
        }
        // The Combobox popup paints above the preview and owns its release.
        if self.combobox_press(cursor, had_preedit) {
            self.close_all_open_hover_cards();
            return true;
        }
        if let Some(changed) = self.press_context_row(cursor) {
            return changed || key_cancelled;
        }
        if self.popover_outside(cursor) {
            // An outside gesture dismisses only the innermost popup.
            if self.combobox_outside_press(cursor) {
                self.cancel_pending_gestures();
                return true;
            }
            return self.close_popover();
        }
        let combobox_closed = self.combobox_outside_press(cursor);
        if self.hover_card_surface_at(cursor) {
            self.left_press = LeftPress::Cancelled;
            self.pointer.cancel();
            return self.update_armed_node() || key_cancelled || had_preedit || combobox_closed;
        }
        let preview_closed = self.dismiss_hover_card_outside(cursor);
        let pressed = crate::pointer::hit_test(&self.hit_tests, cursor).map(|hit| hit.node);
        self.cancel_pending_previews(pressed);
        let popup_closed =
            combobox_closed | self.dismiss_menubar_outside(cursor) | self.dismiss_context_popup();
        if popup_closed {
            // Refresh the hit list before routing the same press to the page.
            self.rebuild_scene_from_tree();
        }
        let needs_redraw = key_cancelled || had_preedit || popup_closed || preview_closed;
        // The drawer clips its controls, but a Menubar popup paints above
        // that clip. Let its visible hits claim the press before the backdrop.
        if let Some(changed) = self.route_menubar_press(cursor) {
            return changed || needs_redraw;
        }
        let needs_redraw = match self.overlay_outside_press(cursor) {
            std::ops::ControlFlow::Break(changed) => return changed || needs_redraw,
            std::ops::ControlFlow::Continue(changed) => {
                if changed {
                    self.left_press = LeftPress::Active;
                }
                changed || needs_redraw
            }
        };
        if self.sidebar_outside(cursor) && self.popovers.top().is_none() {
            return self.close_sidebar_modal() || needs_redraw;
        }
        // #335: a press on a scrollbar thumb begins a drag instead of
        // the normal press-to-arm click gesture — it must not also arm a
        // tree node, and (matching this arm's pre-#571 behavior) triggers
        // no rebuild of its own.
        if self.begin_scroll_thumb_drag(cursor) {
            return needs_redraw;
        }
        // #580/#598: same reasoning as the scrollbar-thumb check above,
        // for a `Slider` press — it also immediately jumps the value to
        // the press position, so the caller's rebuild/redraw is already
        // covered by that write-back, not by the plain "nothing changed
        // on press" `false` the scrollbar case returns.
        if self.begin_slider_drag(cursor) {
            self.drop_text_selection();
            return true;
        }
        // Press-to-arm: record the topmost-hit node; never fire on press
        // (Codex round-10 Q4).
        let armed = {
            let core = self.core.as_ref().map(|core| core.borrow());
            self.pointer.on_press_with_tree(
                &self.hit_tests,
                cursor,
                core.as_ref().map(|core| core.tree()),
            )
        };
        self.navigation_pointer_press =
            armed.is_some_and(|id| self.navigation_menu_index(id).is_some());
        let navigation_closed =
            !self.navigation_pointer_press && self.navigation_focus_changed(None);
        let click_count = self.press_click_count(armed, cursor, now);
        // #571: a 2nd/3rd press within the double-click interval/radius
        // of the last one that landed on this same `TextField` selects
        // the whole word/entire value under the pointer instead of just
        // moving the caret there — and, per the issue's own fix bullet,
        // never seeds `text_field_drag` the way a plain single-click
        // press does below.
        let text_field_hit = match click_count {
            1 => {
                // #446: a press landing on an enabled `TextField`
                // positions its caret under the pointer immediately —
                // not just once release's own click-to-focus decision
                // runs — and seeds `text_field_drag` so a drag before
                // release extends a selection from this same point.
                self.interaction.text_field_drag = self.begin_text_field_drag(armed, cursor.x);
                self.interaction.text_field_drag.map(|(node, _)| node)
            }
            2 => {
                self.interaction.text_field_drag = None;
                self.select_word_at_text_field_click(armed, cursor.x)
            }
            _ => {
                self.interaction.text_field_drag = None;
                self.select_all_at_text_field_click(armed)
            }
        };
        let text = self.press_selectable_text(cursor, now);
        self.last_press = text_field_hit
            .map(|node| (node, cursor, now, click_count))
            .or(text.counted);
        // #571 follow-up: record this press's field, independent of
        // whether it began a drag, so a release landing outside the
        // field still knows which one to keep focused — see
        // `text_field_click_gesture`'s own doc.
        self.interaction.text_field_click_gesture = text_field_hit;
        // #581: a press landing on an enabled `"textarea"` node places
        // its caret immediately, same reasoning as the `TextField` case
        // above — but with no drag-selection/double-click tracking of
        // its own (`place_textarea_caret`'s own doc), so there is
        // nothing to seed into `text_field_click_gesture` here: an
        // ordinary click's ambient press-then-release-on-the-same-node
        // flow already focuses it on release
        // (`handle_text_field_focus_click`, extended to admit this node
        // kind) with no extra bookkeeping needed.
        let textarea_hit = self.place_textarea_caret(armed, cursor);
        // #366: repaint the newly-armed button's `active_*` press
        // feedback immediately, rather than waiting for the eventual
        // release/action rebuild.
        self.update_armed_node()
            || text_field_hit.is_some()
            || textarea_hit.is_some()
            || text.changed
            || needs_redraw
            || navigation_closed
    }

    /// #446: while `interaction.text_field_drag` holds a `(node, anchor)`
    /// from the matching `MouseInput::Pressed`, every subsequent
    /// `CursorMoved` before release extends the field's selection from
    /// that fixed anchor to the drag's current position — the same
    /// anchor/caret mechanics keyboard Shift+Arrow already drives through
    /// `TextEditState`, just driven by mouse position instead of a key
    /// repeat. Returns whether the tree's caret/selection actually
    /// changed — same "caller decides whether to rebuild + request a
    /// redraw" contract [`WgpuApp::update_scroll_thumb_drag`] already
    /// uses for its own `CursorMoved`-driven drag.
    ///
    /// #459: restarts the caret blink whenever the drag actually moves the
    /// caret, same signal/reasoning as [`WgpuApp::begin_text_field_drag`]
    /// — a drag never changes focus itself, so without this a selection
    /// dragged to a stop could leave the caret stuck on the hidden half of
    /// the blink cycle right where the user's attention is.
    #[cfg(not(target_arch = "wasm32"))]
    fn extend_text_field_drag_selection(&mut self, x: f32) -> bool {
        let Some((node_id, anchor)) = self.interaction.text_field_drag else {
            return false;
        };
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let font_id = self.text_field_font_id();
        let hit = {
            let core_ref = core.borrow();
            crate::pointer::text_field_caret_hit(
                core_ref.tree(),
                &self.hit_tests,
                self.text_system.as_ref(),
                font_id,
                &self.theme,
                self.scene.viewport.width,
                Some(node_id),
                x,
            )
        };
        let Some((node_id, value, caret)) = hit else {
            return false;
        };
        let changed =
            core.borrow_mut()
                .tree_mut()
                .edit_text_field(node_id, &value, caret, Some(anchor));
        if changed {
            self.restart_caret_blink();
        }
        changed
    }

    /// `WindowEvent::MouseInput`'s `ElementState::Released` arm's full
    /// decision, factored out so it's callable from a unit test without a
    /// live `ActiveEventLoop`/window (same rationale as
    /// [`WgpuApp::on_about_to_wait_tick`]) — the regression this exists
    /// for (#446 follow-up) only reproduces by actually driving this
    /// release logic with a cursor outside the dragged field's own rect,
    /// not by poking [`WgpuApp::begin_text_field_drag`]/
    /// [`WgpuApp::extend_text_field_drag_selection`] directly. Returns
    /// whether the caller should rebuild the scene and request a redraw.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_mouse_release(&mut self, cursor: crate::types::Point) -> bool {
        self.bind_interaction();
        // Retire both owners before any early return or dispatch. A release
        // can itself toggle the Sidebar or dismiss a dialog and cancel input.
        let navigation_press = std::mem::take(&mut self.navigation_pointer_press);
        if std::mem::take(&mut self.left_press) == LeftPress::Cancelled {
            return false;
        }
        if let Some(changed) = self.release_selectable_text(cursor) {
            return changed;
        }
        // A press accepted on Cancel/Action can still drag outside the
        // dialog. Clear its arm without firing or changing modal focus.
        if !self.mouse_input_allowed_given_open_alert_dialog(cursor) {
            self.pointer.cancel();
            return self.update_armed_node();
        }
        if !self.overlay_allows_point(cursor) {
            return self.cancel_pending_gestures();
        }
        if self.combobox_release(cursor) {
            return true;
        }
        if let Some(changed) = self.release_context_row(cursor) {
            return changed;
        }
        // #446 regression: a release that ends a text-field drag can
        // land outside the field's own rect (dragging past its edge) —
        // capture which field (if any) was mid-drag BEFORE clearing, so
        // that case is handled as completing the drag rather than
        // falling through to the ordinary click-miss path below, which
        // would otherwise blur it.
        let drag_node = self
            .interaction
            .text_field_drag
            .take()
            .map(|(node, _)| node);
        // #571 follow-up: a word-/select-all-click (double-/triple-
        // click) never sets `text_field_drag` (see
        // `WgpuApp::handle_mouse_press`'s own doc) — without this
        // separate token, a release landing outside the field after one
        // of those gestures had no way to know which field to keep
        // focused, and fell through to the click-miss path below,
        // wrongly blurring the field and dropping the selection the
        // double-/triple-click had just made.
        let gesture_node = self.interaction.text_field_click_gesture.take();
        // #335: ending a drag is not a click — it must not fire an
        // action or blur a focused text field just because the release
        // landed outside every hit-test entry.
        if self.end_scroll_thumb_drag() {
            return false;
        }
        if self.end_slider_drag() {
            // Focus transferred on press. Releasing outside must not blur
            // the slider or activate the control under the pointer.
            return false;
        }
        if drag_node.is_none() && gesture_node.is_none() {
            if let Some(changed) = self.route_menubar_release(cursor) {
                return changed;
            }
        }
        let (pressed_node, click) = {
            let core = self.core.as_ref().map(|core| core.borrow());
            self.pointer.on_release_with_tree(
                &self.hit_tests,
                cursor,
                core.as_ref().map(|core| core.tree()),
            )
        };
        if navigation_press
            && click.is_none_or(|hit| self.navigation_menu_index(hit.node).is_none())
        {
            return self.update_armed_node();
        }
        // #582: any `ContextMenu` whose trigger isn't where this release
        // landed closes — covers both "clicked an item" (select, then
        // close, since an item `Button`'s own `on_press` has no tree
        // access to call `close_context_menu` itself — see
        // `mikui_core::components::ContextMenu`'s own doc) and "clicked
        // elsewhere entirely" (the `None`-click miss case just below).
        // Runs before `fire_action` so closing never undoes whatever
        // dirty/redraw state an item's own action just set.
        let context_menu_closed = self.close_open_context_menus_elsewhere(click.map(|c| c.node));
        // #366: `on_release` clears the armed slot unconditionally (win
        // or lose) — fold that into this release's own rebuild decision
        // below.
        let armed_changed = self.update_armed_node();
        // #312/#446: a click on a `TextField` focuses it instead of
        // firing (text fields never carry an action); a click anywhere
        // else — a `None` miss, or a hit on some other node — blurs
        // whichever field was focused, matching a real `<input>` losing
        // focus to a click elsewhere on the page. A release that
        // completes a text-field drag or word-/select-all-click
        // (`gesture_node`, falling back to `drag_node` for a caller that
        // pokes `text_field_drag` directly without going through
        // `handle_mouse_press`) always resolves to that same field
        // instead of `click`'s node — `on_release` only fires when the
        // release lands back on the armed node, so this only ever
        // overrides the miss case, never disagrees with a real hit.
        // A Select keeps focus across rows, even when they don't match.
        // Redirect a plain Input Group add-on only after a completed click.
        let focus_target = gesture_node.or(drag_node).or_else(|| {
            click
                .and_then(|hit| self.input_group_addon_target(hit.node))
                .or(pressed_node)
        });
        // #388: a click's keyboard-focus consequence, independent of
        // `focus_changed`'s text-editing one above — see
        // `sync_focused_node_on_click`'s own doc for why a Button click
        // still clears a stale Tab-focus ring even though it changes
        // nothing `handle_text_field_focus_click` cares about.
        if focus_target.is_none()
            && crate::pointer::hit_entry(&self.hit_tests, cursor).is_some_and(|hit| {
                hit.disabled
                    && self.core.as_ref().is_some_and(|core| {
                        use mikui_core::components::view_input::PreservePointerFocus;
                        let core = core.borrow();
                        self.overlay_allows(core.tree(), hit.node)
                            && core
                                .tree()
                                .presentation::<PreservePointerFocus>(hit.node)
                                .is_some()
                    })
            })
        {
            return armed_changed || context_menu_closed;
        }
        let keyboard_focus_changed = self.sync_focused_node_on_click(focus_target);
        let focus_changed = self.handle_text_field_focus_click(focus_target);
        let Some(click) = click else {
            // Release on different node / empty space / after cancel —
            // armed slot already cleared inside `on_release`. Nothing to
            // fire, but a drag/gesture that just completed (or a
            // focus/armed change) still needs a repaint.
            return focus_changed
                || keyboard_focus_changed
                || armed_changed
                || drag_node.is_some()
                || gesture_node.is_some()
                || context_menu_closed;
        };
        // Resolve the item's trigger before its action runs: the action may
        // replace the tree, and the old ids then name unrelated nodes.
        let menu_trigger = context_menu_closed
            .then(|| self.trigger_of_menu_item(click.node))
            .flatten()
            .map(|trigger| (trigger, self.tree_identity()));
        let before = self.tree_identity();
        let fired = self.open_combobox(click.node)
            || self.activate_navigation_control(click.node)
            || self.dispatch_view_input(
                click.node,
                mikui_core::components::view_input::ViewEvent::Activate(click.node),
            )
            || self.fire_action(click, cursor);
        // #672 round 2: a click on a (closed) `AlertDialog` trigger
        // opens it; a click on an open dialog's own Cancel/Action
        // closes it — both after `fire_action` above, so closing never
        // undoes whatever dirty/redraw state the clicked button's own
        // action just set (same ordering reasoning `context_menu_closed`
        // above already follows for `ContextMenu`'s own items).
        let alert_dialog_opened = self.open_alert_dialog_if_trigger(click.node);
        let alert_dialog_closed = self.close_alert_dialog_if_button_is_its_own(click.node);
        // #582 round 4: a click on a disclosure trigger (`Collapsible`/
        // `AccordionItem`) toggles it, same ordering as the `AlertDialog`
        // open/close calls just above.
        let disclosure_toggled = self.toggle_disclosure_if_trigger(click.node);
        let sidebar_toggled = self.activate_sidebar(click.node);
        let popover_toggled = self.activate_popover(click.node);
        let overlay_changed = self.same_tree(&before) && self.activate_overlay(click.node);
        // The click already closed the menu above, before this item's action
        // ran. Like Enter and a native Press, it hands focus back to the trigger.
        let menu_focus_restored = match menu_trigger {
            Some((trigger, before)) if self.same_tree(&before) => {
                self.restore_modal_focus(Some(trigger));
                true
            }
            _ => false,
        };
        fired
            || focus_changed
            || keyboard_focus_changed
            || armed_changed
            || context_menu_closed
            || alert_dialog_opened
            || alert_dialog_closed
            || disclosure_toggled
            || sidebar_toggled
            || popover_toggled
            || overlay_changed
            || menu_focus_restored
    }

    /// The trigger of the menu that owns the item `node`. `None` for any
    /// other node, including the trigger itself.
    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_of_menu_item(&self, node: NodeId) -> Option<NodeId> {
        use mikui_core::components::context_menu::{item_ids, trigger_for};
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        trigger_for(tree, node).filter(|&trigger| item_ids(tree, trigger).contains(&node))
    }

    /// Closes every open `ContextMenu` whose trigger `clicked` isn't —
    /// deliberately comparing against the trigger's own `NodeId`
    /// directly, not [`mikui_core::components::trigger_for`]'s resolved
    /// one: a click on an *item* must still close its menu (right after
    /// firing that item's own action — see `ContextMenu`'s own doc for
    /// why that can't happen inside the item's `on_press` itself), so
    /// `trigger_for`'s "resolve up to the owning trigger" would wrongly
    /// exempt it here. `clicked` being `None` (an outside-click miss)
    /// closes every open menu, with nothing to exempt. A full-tree scan
    /// via [`mikui_core::components::open_trigger_ids`] finds the menus
    /// that need to close.
    #[cfg(not(target_arch = "wasm32"))]
    fn close_open_context_menus_elsewhere(&mut self, clicked: Option<NodeId>) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let mut core_mut = core.borrow_mut();
        let tree = core_mut.tree_mut();
        let mut changed = false;
        for trigger_id in mikui_core::components::open_trigger_ids(tree) {
            if clicked != Some(trigger_id) {
                changed |= mikui_core::components::close_context_menu(tree, trigger_id);
            }
        }
        changed
    }

    /// `WindowEvent::CursorLeft`'s full decision, factored out so it's
    /// testable without a live window — same rationale as
    /// [`WgpuApp::handle_mouse_release`]. Cancels any armed press without
    /// firing (Codex round-10 Q4 — drag-cancel affordance) and marks the
    /// cursor itself absent via [`crate::pointer::PointerState::on_cursor_left`]
    /// (not the plain `cancel` this used before #294), so
    /// [`crate::pointer::PointerState::hovered`] stops reporting the last
    /// node under the (now-stale) latched position once the pointer has
    /// actually left the window — without this, a `hover:` override
    /// painted just before the mouse left would stick forever (`cancel`
    /// alone never clears `cursor_present`).
    ///
    /// Deliberately does NOT clear `interaction.text_field_drag` (#446
    /// follow-up, codex review): a real text-selection drag (as in a
    /// browser or native `<input>`) survives moving briefly outside the
    /// window while the button is still held. Dropping it here meant
    /// moving back in and releasing over the dragged field failed to
    /// extend or complete the selection, and could blur the field via
    /// the ordinary click-miss path instead ([`PointerState::on_release`]
    /// already can't fire a click once `on_cursor_left` just cleared the
    /// armed slot, but [`WgpuApp::handle_mouse_release`]'s `drag_node`
    /// still takes priority over that `None` miss). No `CursorMoved`
    /// arrives while the cursor is actually outside the window, so the
    /// selection simply stops growing until the cursor returns — never
    /// drops the gesture outright. Returns whether the caller should
    /// rebuild the scene and request a redraw.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_cursor_left(&mut self) -> bool {
        self.bind_interaction();
        if self.comboboxes.press.take().is_some() {
            self.left_press = LeftPress::Cancelled;
        }
        self.menubars.cancel_press();
        self.pointer.on_cursor_left();
        // #366: `on_cursor_left` also clears the armed slot (no fire —
        // see its own doc) — `update_armed_node` must run alongside
        // `update_hovered_node` so a button that was mid-press when the
        // cursor left repaints back to idle.
        let hover_changed = self.update_hovered_node();
        let armed_changed = self.update_armed_node();
        // #445: `cursor_icon`'s own `cursor_present` guard (just cleared by
        // `on_cursor_left` above) resets this to `Default` — a cursor left
        // mid-hover over a `TextField`/`Button` must not leave the window
        // showing an I-beam/pointer the OS is no longer actually painting
        // over this window at all.
        self.update_cursor_icon();
        self.update_navigation_hover() || hover_changed || armed_changed
    }

    /// Blur whichever `TextField` is focused, if any (#312). Returns
    /// whether anything actually changed.
    ///
    /// Also clears [`WgpuApp::focused_node`] when it does (#388 review
    /// follow-up): within `WgpuApp`'s own production call sites, this was
    /// the only one that could clear the tree's text-field focus without
    /// already keeping `focused_node` in sync with it itself
    /// (`apply_tab_press`/`sync_focused_node_on_click`/
    /// `handle_text_field_focus_click` each update both together).
    /// `mikui-web`'s `canvas.rs` is a structurally separate app with its
    /// own `focused_node` field (#391) and ports this exact fix as its own
    /// `blur_focused_text_field` free function. Without this, `Escape` on a
    /// lone Tab-focused `TextField` cleared the tree's own text-editing
    /// focus but left `focused_node` still pointing at it; the next Tab
    /// press's `apply_tab_press` would then compute the very same node as
    /// `new_focus` (nothing else is focusable), see it equal
    /// `self.focused_node`, and early-return as a same-node no-op —
    /// permanently refusing to re-focus a field `Escape` had just blurred.
    #[cfg(not(target_arch = "wasm32"))]
    fn blur_focused_text_field(&mut self) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let changed = core.borrow_mut().tree_mut().blur_text_field();
        if changed {
            self.set_focused_node(None);
            // #457: no fade to animate into idle chrome on an Escape blur.
            self.focus_ring_fade_anchor = None;
        }
        changed
    }

    /// Route a keystroke to `self.focused_node` if it's an `"input_otp"`
    /// Custom node, through [`crate::pointer::dispatch_custom_key`] —
    /// the keyboard analogue of how `"toggle"`/`"segmented_select"`
    /// clicks go through `dispatch_custom_click`. `false` whenever
    /// `dispatch_custom_key` returns `None` (nothing focused, or the
    /// focused node isn't `"input_otp"`) — the caller's cue to try the
    /// next handler in its own `||` chain, same contract
    /// `apply_focused_text_field_key` has.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_input_otp_key(
        &mut self,
        physical_key: PhysicalKey,
        text: Option<&str>,
    ) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let Some(id) = self.interaction.focused_node else {
            return false;
        };
        // #329, mirrored from `apply_focused_text_field_key`'s own
        // identical guard: a Ctrl/Cmd-held key with no shortcut of its
        // own here (there is none for `"input_otp"`) must be a no-op,
        // not insert — composed `text` still carries a digit for e.g.
        // Cmd+1 regardless of the modifier (winit doesn't suppress it),
        // so without this an app-level shortcut would silently type into
        // a focused OTP. Backspace is exempt, same as that function's
        // own `KeyCode::Backspace` arm sits *before*, not behind, its
        // guard — Ctrl/Cmd+Backspace still deletes.
        if (self.ctrl_held || self.cmd_held)
            && physical_key != PhysicalKey::Code(KeyCode::Backspace)
        {
            return false;
        }
        let core = Rc::clone(core);
        let outcome = crate::pointer::dispatch_custom_key(
            core.borrow_mut().tree_mut(),
            id,
            physical_key,
            text,
        );
        let Some(action) = outcome else {
            return false;
        };
        if let Some(action) = action {
            self.fire_action_id(action);
        }
        true
    }

    /// Apply one key press to the focused `TextField`, if any (#312).
    /// Reuses [`crate::text_edit::TextEditState`]'s existing, already-
    /// tested editing operations — the exact same logic #185 shipped,
    /// driven through a transient state built fresh from the node's
    /// current `value`/`caret`/`anchor` (`TextEditState::from_parts`)
    /// rather than a caller-owned instance — so this promotion adds a new
    /// *entry path* into that logic, not a parallel reimplementation of
    /// it. `text` is the key event's composed character input (`None` for
    /// a bare named key like an arrow or Backspace). Returns `false`
    /// (nothing applied — the caller must not rebuild/redraw) when
    /// nothing is focused, the focused node is disabled or has gone
    /// stale, or the key isn't one this path handles (every unhandled key
    /// — including every control-bound key the embedding-host
    /// [`crate::input_router::InputRouter`] contract separately swallows
    /// — simply falls through to the host/gameplay layer, same as before
    /// this promotion).
    ///
    /// This function itself has no Ctrl+C/X/V shortcut — called directly
    /// with one of those three, it falls into the same #329 unassigned-
    /// Ctrl-held-key no-op guard below as e.g. Ctrl+Z. In real usage
    /// (#447), [`WgpuApp::try_clipboard_shortcut`] intercepts all three
    /// *before* this function is ever called for them, routing through
    /// `self.platform_host` instead of wiring an OS clipboard crate in
    /// here directly — see that method's own doc, and
    /// [`mikui_core::platform::PlatformHost`]'s module doc, for why.
    /// The native event loop delivers composition separately through `WindowEvent::Ime`.
    #[cfg(not(target_arch = "wasm32"))]
    // The no-logical-key form is used by the AppKit host and the tests only.
    #[cfg_attr(
        not(any(test, all(target_os = "macos", feature = "appkit-host"))),
        allow(dead_code)
    )]
    fn apply_focused_text_field_key(
        &mut self,
        physical_key: PhysicalKey,
        text: Option<&str>,
    ) -> bool {
        self.apply_focused_text_field_logical_key(physical_key, None, text)
    }

    /// [`Self::apply_focused_text_field_key`] with the key's logical
    /// identity, which select-all reads (#1206).
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_text_field_logical_key(
        &mut self,
        physical_key: PhysicalKey,
        logical_key: Option<&Key>,
        text: Option<&str>,
    ) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let Some(id) = core.borrow().tree().focused_text_field() else {
            return false;
        };
        let Some((value, caret, anchor)) = ({
            let core_ref = core.borrow();
            core_ref.tree().get(id).and_then(|node| match &node.kind {
                NodeKind::TextField(f) if !f.disabled => Some((f.value.clone(), f.caret, f.anchor)),
                _ => None,
            })
        }) else {
            return false;
        };

        let mut state = crate::text_edit::TextEditState::from_parts(value, caret, anchor);
        let extend = self.shift_held;
        match physical_key {
            PhysicalKey::Code(KeyCode::ArrowLeft) => state.move_left(extend),
            PhysicalKey::Code(KeyCode::ArrowRight) => state.move_right(extend),
            PhysicalKey::Code(KeyCode::Home) => state.move_home(extend),
            PhysicalKey::Code(KeyCode::End) => state.move_end(extend),
            PhysicalKey::Code(KeyCode::Backspace) => state.backspace(),
            PhysicalKey::Code(KeyCode::Delete) => state.delete(),
            _ if logical_key.is_some_and(|key| self.is_select_all_shortcut(key)) => {
                return self.select_all_text_field()
            }
            // #329: a Ctrl/Cmd-held key with no assigned shortcut above
            // must be a no-op, not fall through to insertion. Without
            // this guard, e.g. Ctrl+C still carries composed text "c"
            // (winit doesn't suppress it just because Ctrl is held), so
            // an unimplemented shortcut silently overwrote the field
            // instead of doing nothing.
            _ if self.ctrl_held || self.cmd_held => return false,
            _ => match text {
                // A "control character" composed text (Tab, Enter, Esc,
                // Backspace itself on some layouts) isn't an insertion —
                // only genuinely printable composed text is.
                Some(text) if !text.is_empty() && !text.chars().any(|c| c.is_control()) => {
                    state.insert_str(text)
                }
                _ => return false,
            },
        }

        core.borrow_mut().tree_mut().edit_text_field(
            id,
            state.text(),
            state.caret(),
            state.anchor(),
        );
        self.fire_action_reports();
        // #351: restart the blink phase on every applied edit, so the
        // caret is visible right at the insertion point instead of
        // silently invisible for up to half a blink period purely because
        // of when the key happened to land.
        self.restart_caret_blink();
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn text_field_ime_target(&self) -> Option<(NodeId, u64)> {
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        let node = tree.focused_text_field()?;
        let NodeKind::TextField(field) = &tree.get(node)?.kind else {
            return None;
        };
        if field.disabled || tree.is_hidden_at_viewport(node, self.scene.viewport.width) {
            return None;
        }
        Some((node, tree.subtree_revision(node)?))
    }

    /// The focused editor that an input method writes in: a `TextField`, or a
    /// textarea, which composes in the tree. Combobox and popover code asks
    /// [`Self::text_field_ime_target`], for a field only.
    #[cfg(not(target_arch = "wasm32"))]
    fn input_editor_target(&self) -> Option<(NodeId, u64)> {
        self.text_field_ime_target().or_else(|| {
            let core = self.core.as_ref()?.borrow();
            let tree = core.tree();
            let node = tree.focused_text_field()?;
            let NodeKind::Custom { type_name, props } = &tree.get(node)?.kind else {
                return None;
            };
            if type_name != "textarea"
                || props["disabled"] == true
                || tree.is_hidden_at_viewport(node, self.scene.viewport.width)
            {
                return None;
            }
            Some((node, tree.subtree_revision(node)?))
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn is_textarea(&self, node: NodeId) -> bool {
        self.core.as_ref().is_some_and(|core| {
            matches!(
                core.borrow().tree().get(node).map(|node| &node.kind),
                Some(NodeKind::Custom { type_name, .. }) if type_name == "textarea"
            )
        })
    }

    /// Keep marked text local to this window. A focus change, the end of its
    /// composition or a user's edit under it drops it; a program's write of the
    /// field does not.
    #[cfg(not(target_arch = "wasm32"))]
    fn sync_native_text_field_ime(&mut self) {
        let target = self.input_editor_target();
        let requested_target = self.pending_ime_target.unwrap_or(self.ime_target);
        let live_target = target.map(|(node, _)| node).filter(|node| {
            self.state
                .as_ref()
                .map_or(requested_target == Some(*node), |state| {
                    // This handoff uses AppKit's text input context.
                    cfg!(target_os = "macos") && state.window.has_focus()
                })
        });
        let stale_preedit = self.preedit.as_ref().is_some_and(|preedit| {
            target.map(|(node, _)| node) != Some(preedit.node) || !self.preedit_holds(preedit.node)
        });
        if stale_preedit || requested_target != live_target {
            self.reset_native_text_field_ime(live_target);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn reset_native_text_field_ime(&mut self, target: Option<NodeId>) {
        self.drop_preedit();
        // A new AppKit marked-text session announces itself with Ime::Enabled.
        // Ignore queued text events from the previous session during handoff.
        self.ime_session_active = false;
        self.pending_ime_target = Some(target);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn flush_native_text_field_ime(&mut self) {
        // A program confirmed or cancelled the composition: discard the native
        // marked text too.
        if self
            .preedit
            .as_ref()
            .is_some_and(|preedit| !self.preedit_holds(preedit.node))
        {
            self.reset_native_text_field_ime(self.ime_target);
            self.redraw_requested = true;
        }
        // Winit delivers the synthetic clear from inside AppKit's insertText:
        // callback, before the commit and before Winit updates its IME state.
        // Touch the native input context only after that callback has unwound.
        let Some(target) = self.pending_ime_target.take() else {
            // A clear with no corresponding commit in this turn was a cancel.
            if self
                .preedit
                .as_ref()
                .is_some_and(|preedit| !preedit.visible)
            {
                self.drop_preedit();
                self.redraw_requested = true;
            }
            return;
        };
        if self.ime_target.is_some() {
            self.set_window_ime(false);
        }
        if target.is_some() {
            self.set_window_ime(true);
        }
        self.ime_target = target;
        self.update_ime_cursor_area();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn update_ime_cursor_area(&self) {
        if self.pending_ime_target.is_some() {
            return;
        }
        // AppKit can ask for the candidate position during the first key
        // event, before winit delivers the enabled notification.
        let Some(target) = self.ime_target else {
            return;
        };
        if let Some(layout) = self.layouts.iter().find(|layout| layout.node == target) {
            // The candidate window of a textarea follows its painted caret.
            let rect = self
                .caret_rect
                .filter(|_| self.is_textarea(target))
                .unwrap_or(layout.rect);
            #[cfg(winit_shell)]
            if let Some(outbox) = &self.outbox {
                // The platform takes the window's logical pixels, which the
                // UI scale is part of.
                let scale = self.ui_scale;
                outbox.push(effects::Effect::CaretArea(mikui_core::geometry::Rect::new(
                    mikui_core::geometry::Point::new(rect.origin.x * scale, rect.origin.y * scale),
                    mikui_core::geometry::Size::new(
                        rect.size.width * scale,
                        rect.size.height * scale,
                    ),
                )));
                return;
            }
            let Some(state) = self.state.as_ref() else {
                return;
            };
            let scale = self.cursor_scale_factor();
            state.window.set_ime_cursor_area(
                crate::platform::PhysicalPosition::new(
                    rect.origin.x as f64 * scale,
                    rect.origin.y as f64 * scale,
                ),
                crate::platform::PhysicalSize::new(
                    rect.size.width as f64 * scale,
                    rect.size.height as f64 * scale,
                ),
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_text_field_ime(&mut self, event: Ime) -> bool {
        self.bind_interaction();
        if self.pending_ime_target.is_some() {
            return false;
        }
        if event == Ime::Disabled {
            self.ime_session_active = false;
            return self.drop_preedit();
        }
        let Some((node, _)) = self
            .input_editor_target()
            .filter(|(node, _)| self.ime_target == Some(*node))
        else {
            return false;
        };
        if event == Ime::Enabled {
            self.ime_session_active = true;
            return false;
        }
        if !self.ime_session_active {
            return false;
        }
        if self
            .preedit
            .as_ref()
            .is_some_and(|preedit| !self.preedit_holds(preedit.node) || preedit.node != node)
        {
            self.reset_native_text_field_ime(Some(node));
            return true;
        }

        // winit sends an empty preedit immediately before a commit, and
        // also when the user cancels. In either case restore the display
        // of the committed value and keep the original insertion point.
        if matches!(&event, Ime::Preedit(text, _) if text.is_empty()) {
            return self.hide_preedit();
        }

        if matches!(&event, Ime::Commit(text) if text.is_empty()) {
            return self.drop_preedit();
        }
        if self.is_textarea(node) {
            return self.apply_textarea_ime(node, event);
        }
        let core = self.core.clone().expect("a focused text field has a tree");
        let preview = self.preedit.take();
        let mut edit = if let Some(preview) = &preview {
            preview.state.clone()
        } else {
            let core = core.borrow();
            let Some(NodeKind::TextField(field)) = core.tree().get(node).map(|node| &node.kind)
            else {
                return false;
            };
            crate::text_edit::TextEditState::from_parts(&field.value, field.caret, field.anchor)
        };
        match event {
            Ime::Preedit(text, cursor) => {
                edit.set_composing_with_cursor_range(&text, cursor);
                self.show_preedit(node, preview, edit, cursor.is_some());
            }
            Ime::Commit(text) => {
                edit.commit_composing(&text);
                core.borrow_mut().tree_mut().edit_text_field(
                    node,
                    edit.text(),
                    edit.caret(),
                    edit.anchor(),
                );
                // Written while composing, so a field made read-only takes it.
                if let Some(preview) = &preview {
                    self.end_composition(preview);
                }
                self.restart_caret_blink();
                self.fire_action_reports();
            }
            Ime::Enabled | Ime::Disabled => unreachable!(),
        }
        true
    }

    /// A composing text or a commit for the focused textarea, written into
    /// the tree by the same rules as on the canvas.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_textarea_ime(&mut self, node: NodeId, event: Ime) -> bool {
        use mikui_core::platform::{apply_composition, CompositionEvent};
        let core = self.core.clone().expect("a focused textarea has a tree");
        match event {
            Ime::Preedit(text, cursor) => {
                let shown = CompositionEvent::Update {
                    text: text.clone(),
                    selection: cursor,
                };
                if !apply_composition(core.borrow_mut().tree_mut(), &shown) {
                    return false;
                }
                let from = core
                    .borrow()
                    .tree()
                    .text_composition_start(node)
                    .map_or(0, |(_, caret, anchor)| caret.min(anchor.unwrap_or(caret)));
                self.show_area_preedit(crate::walker::Composing {
                    node,
                    range: (from, from + text.len()),
                    selection: cursor.map(|(start, end)| (from + start, from + end)),
                });
            }
            Ime::Commit(text) => {
                let commit = CompositionEvent::Commit(text);
                apply_composition(core.borrow_mut().tree_mut(), &commit);
                self.preedit = None;
                self.restart_caret_blink();
                self.fire_action_reports();
            }
            Ime::Enabled | Ime::Disabled => unreachable!(),
        }
        true
    }

    /// Keyboard dispatch for a focused `"command_query"` node (#582) —
    /// widens [`Self::apply_focused_text_field_key`]'s own shape with
    /// `ArrowUp`/`ArrowDown` (move the highlighted item, not the caret)
    /// and `Enter` (confirm it), since a `Command` is a list first, a
    /// text field second. Reads `self.focused_node` (the generic Tab
    /// target `"input_otp"` already shares, not `tree.focused_text_
    /// field()` — a `Command`'s query box is a `Custom` leaf, not a
    /// `NodeKind::TextField`).
    #[cfg(not(target_arch = "wasm32"))]
    // The no-logical-key form is used by the AppKit host and the tests only.
    #[cfg_attr(
        not(any(test, all(target_os = "macos", feature = "appkit-host"))),
        allow(dead_code)
    )]
    fn apply_focused_command_key(
        &mut self,
        physical_key: PhysicalKey,
        text: Option<&str>,
        repeat: bool,
    ) -> bool {
        self.apply_focused_command_logical_key(physical_key, None, text, repeat)
    }

    /// [`Self::apply_focused_command_key`] with the key's logical
    /// identity, which select-all reads (#1206).
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_command_logical_key(
        &mut self,
        physical_key: PhysicalKey,
        logical_key: Option<&Key>,
        text: Option<&str>,
        repeat: bool,
    ) -> bool {
        use mikui_core::components::command::CommandKey;

        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let Some(id) = self.interaction.focused_node else {
            return false;
        };
        let is_command_query = {
            let core_ref = core.borrow();
            matches!(
                core_ref.tree().get(id).map(|n| &n.kind),
                Some(NodeKind::Custom { type_name, .. }) if type_name == "command_query"
            )
        };
        if !is_command_query {
            return false;
        }

        if physical_key == PhysicalKey::Code(KeyCode::Enter) {
            // #1203: a held Enter confirms once; OS key-repeat is
            // swallowed (consumed, so it reaches no other handler).
            // Arrows/Backspace/typing below stay repeatable.
            if repeat {
                return true;
            }
            let core = Rc::clone(core);
            let outcome =
                mikui_core::components::command::confirm_highlighted(core.borrow().tree(), id);
            let Some(action) = outcome else {
                return false;
            };
            if let Some(action) = action {
                self.fire_action_id(action);
            }
            return true;
        }

        let extend = self.shift_held;
        let key = match physical_key {
            PhysicalKey::Code(KeyCode::ArrowUp) => CommandKey::Up,
            PhysicalKey::Code(KeyCode::ArrowDown) => CommandKey::Down,
            PhysicalKey::Code(KeyCode::ArrowLeft) => CommandKey::MoveLeft(extend),
            PhysicalKey::Code(KeyCode::ArrowRight) => CommandKey::MoveRight(extend),
            PhysicalKey::Code(KeyCode::Home) => CommandKey::MoveHome(extend),
            PhysicalKey::Code(KeyCode::End) => CommandKey::MoveEnd(extend),
            PhysicalKey::Code(KeyCode::Backspace) => CommandKey::Backspace,
            PhysicalKey::Code(KeyCode::Delete) => CommandKey::Delete,
            _ if logical_key.is_some_and(|key| self.is_select_all_shortcut(key)) => {
                return self.select_all_command_query()
            }
            // #329, same guard as `apply_focused_text_field_key`'s own.
            _ if self.ctrl_held || self.cmd_held => return false,
            _ => match text {
                Some(text) => {
                    let mut chars = text.chars();
                    match (chars.next(), chars.next()) {
                        (Some(ch), None) if !ch.is_control() => CommandKey::Insert(ch),
                        _ => return false,
                    }
                }
                None => return false,
            },
        };

        let core = Rc::clone(core);
        let changed =
            mikui_core::components::command::apply_query_key(core.borrow_mut().tree_mut(), id, key);
        if changed == Some(true) {
            self.restart_caret_blink();
        }
        changed.unwrap_or(false)
    }

    /// Keyboard dispatch for a focused `"context_menu_trigger"` node
    /// (#582). `Enter` opens a closed menu, or confirms the highlighted
    /// item and closes an open one (mirrors a mouse click's own "select,
    /// then close" shape — see [`mikui_core::components::ContextMenu`]'s
    /// own doc for why closing can't happen inside the item's `on_press`
    /// itself). `ArrowDown`/`Shift+F10`/the dedicated `ContextMenu` key
    /// both open a closed menu and move the highlight down on an open
    /// one ([`mikui_core::components::ContextMenuKey::Open`]'s own doc);
    /// `ArrowUp` only moves — a closed menu ignores it, matching a real
    /// keyboard user reaching for `ArrowDown`/`Enter` to open instead.
    /// No `Escape` arm here: [`Self::apply_escape_press`] already closes
    /// every open menu unconditionally, the same centralized place every
    /// other Escape-driven cancel in this file lives, checked *before*
    /// this function is ever reached — see
    /// [`Self::route_overlay_key`]. Reads `self.focused_node`, same
    /// convention [`Self::apply_focused_command_key`] uses for its own
    /// `Custom` leaf.
    ///
    /// Review (request-changes): `repeat` (the window event's own
    /// `event.repeat`, same field the `F6` theme-toggle handler already
    /// reads) must be checked for `Enter` specifically — without it,
    /// holding Enter down opened the menu on the real keydown, then the
    /// very next OS auto-repeat keydown (the same physical hold, no
    /// release in between) immediately confirmed the highlighted item
    /// too, collapsing "open" and "confirm the default item" into one
    /// continuous hold. `ArrowUp`/`ArrowDown`/`ContextMenu`/`Shift+F10`
    /// don't need this: holding one of those only keeps navigating or
    /// re-opening an already-open menu (a no-op), never confirms
    /// anything by itself.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_context_menu_key(&mut self, physical_key: PhysicalKey, repeat: bool) -> bool {
        use mikui_core::components::ContextMenuKey;

        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let Some(id) = self.interaction.focused_node else {
            return false;
        };
        let is_trigger = {
            let core_ref = core.borrow();
            matches!(
                core_ref.tree().get(id).map(|n| &n.kind),
                Some(NodeKind::Custom { type_name, .. }) if type_name == "context_menu_trigger"
            )
        };
        let rich = context_menu::is_rich(core.borrow().tree(), id);
        if !is_trigger && !rich {
            return false;
        }

        if self.ctrl_held || self.cmd_held || self.alt_held {
            return false;
        }
        if rich {
            return self.rich_menu_key(id, physical_key, repeat);
        }
        if physical_key == PhysicalKey::Code(KeyCode::ContextMenu) && !self.shift_held
            || physical_key == PhysicalKey::Code(KeyCode::F10) && self.shift_held
        {
            return !repeat && self.invoke_context_popup(id, None);
        }
        if self.context_popup.is_some() {
            return self.context_popup_key(physical_key, repeat);
        }
        if physical_key == PhysicalKey::Code(KeyCode::Enter) {
            if repeat {
                return false;
            }
            let core = Rc::clone(core);
            if !mikui_core::components::is_context_menu_open(core.borrow().tree(), id) {
                return mikui_core::components::open_context_menu(core.borrow_mut().tree_mut(), id);
            }
            let outcome =
                mikui_core::components::context_menu::confirm_highlighted(core.borrow().tree(), id);
            let Some(action) = outcome else {
                return false;
            };
            if let Some(action) = action {
                self.fire_action_id(action);
            }
            mikui_core::components::close_context_menu(core.borrow_mut().tree_mut(), id);
            return true;
        }

        let key = match physical_key {
            PhysicalKey::Code(KeyCode::ArrowDown) => ContextMenuKey::Open,
            PhysicalKey::Code(KeyCode::ArrowUp) => ContextMenuKey::Up,
            _ => return false,
        };
        let core = Rc::clone(core);
        let changed =
            mikui_core::components::apply_trigger_key(core.borrow_mut().tree_mut(), id, key);
        changed.unwrap_or(false)
    }

    /// Keyboard dispatch for a focused `"alert_dialog_trigger"` node
    /// (#672 round 2): `Enter` opens it (same single key `ContextMenu`'s
    /// own equivalent arm uses, see [`Self::apply_focused_context_menu_
    /// key`]'s own doc for why only `Enter`, not `Space`, here too). No
    /// `Escape` arm, same reason that function has none: [`Self::
    /// apply_escape_press`] already closes every open `AlertDialog`
    /// unconditionally, checked earlier in `window_event`'s dispatch.
    /// Once open, Cancel/Action are real focused `Button`s and go
    /// through the ordinary [`Self::handle_activation_key`] path
    /// instead — this function only ever concerns the *closed* trigger
    /// itself.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_alert_dialog_key(&mut self, physical_key: PhysicalKey) -> bool {
        if physical_key != PhysicalKey::Code(KeyCode::Enter) {
            return false;
        }
        let Some(id) = self.interaction.focused_node else {
            return false;
        };
        self.open_alert_dialog_if_trigger(id)
    }

    /// Keyboard dispatch for a focused `"disclosure_trigger"` node (#582
    /// round 4): `Enter` or `Space` toggles it, same `Enter`-and-`Space`
    /// pair a real `Button` accepts (unlike `AlertDialog`'s/`ContextMenu`'s
    /// own triggers above, which each take only one special-purpose key —
    /// a disclosure trigger has no modal/menu semantics of its own, it
    /// just shows or hides its content, so both activation keys apply).
    /// No press-then-release arming dance like [`Self::
    /// handle_activation_key`]'s `Button` path: same immediate-on-
    /// key-down shape [`Self::apply_focused_alert_dialog_key`]/[`Self::
    /// apply_focused_context_menu_key`] already use for every other
    /// `Custom`-leaf trigger.
    ///
    /// Review (request-changes adversarial self-review, same class as
    /// [`Self::apply_focused_context_menu_key`]'s own `Enter`-repeat
    /// finding): unlike [`Self::handle_activation_key`]'s own `Button`
    /// path (which already checks `repeat` — see its own `if repeat ||
    /// ... return false`), this toggles unconditionally on every
    /// keydown, including the OS's own auto-repeat ones fired while
    /// Enter/Space stays physically held. Since a toggle (unlike
    /// `ContextMenu`'s idempotent "already open" open step) flips state
    /// every single call, holding the key down made the content flap
    /// open/closed repeatedly instead of toggling once per genuine
    /// press. `repeat` now suppresses exactly that, requiring an actual
    /// release-then-press to toggle again.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_disclosure_key(&mut self, physical_key: PhysicalKey, repeat: bool) -> bool {
        if repeat {
            return false;
        }
        if !matches!(
            physical_key,
            PhysicalKey::Code(KeyCode::Enter) | PhysicalKey::Code(KeyCode::Space)
        ) {
            return false;
        }
        let Some(id) = self.interaction.focused_node else {
            return false;
        };
        self.toggle_disclosure_if_trigger(id)
    }

    /// Apply one key press to the focused `"textarea"` node, if any
    /// (#581) — the textarea counterpart of
    /// [`WgpuApp::apply_focused_text_field_key`], mirroring its exact
    /// structure (same early-return shape, same Ctrl/Cmd-held-with-no-
    /// shortcut no-op guard, same "declines and falls through to
    /// `apply_key_to_scroll_area` for anything it doesn't handle"
    /// contract) over [`mikui_core::headless::TextareaEditState`] instead
    /// of [`crate::text_edit::TextEditState`]. Two differences: `ArrowUp`/
    /// `ArrowDown` move between explicit lines (`TextareaEditState::
    /// move_up`/`move_down`'s own sticky-column behavior — this is why
    /// the write-back goes through `mikui_core::components::
    /// textarea::edit`, which round-trips `preferred_column`, not a
    /// hand-rolled direct prop write), and `Enter` inserts a line break
    /// rather than falling through as an unhandled control character.
    #[cfg(not(target_arch = "wasm32"))]
    // The no-logical-key form is used by the AppKit host and the tests only.
    #[cfg_attr(
        not(any(test, all(target_os = "macos", feature = "appkit-host"))),
        allow(dead_code)
    )]
    fn apply_focused_textarea_key(
        &mut self,
        physical_key: PhysicalKey,
        text: Option<&str>,
    ) -> bool {
        self.apply_focused_textarea_logical_key(physical_key, None, text)
    }

    /// [`Self::apply_focused_textarea_key`] with the key's logical
    /// identity, which select-all reads (#1206).
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_textarea_logical_key(
        &mut self,
        physical_key: PhysicalKey,
        logical_key: Option<&Key>,
        text: Option<&str>,
    ) -> bool {
        // The input method owns the keys of its marked text: a Return that
        // confirms adds no line.
        if self.preedit.as_ref().is_some_and(|p| p.area.is_some()) {
            return true;
        }
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let Some(id) = core.borrow().tree().focused_text_field() else {
            return false;
        };
        let Some((value, caret, anchor, preferred_column)) = ({
            let core_ref = core.borrow();
            core_ref.tree().get(id).and_then(|node| match &node.kind {
                mikui_runtime::NodeKind::Custom { type_name, props } if type_name == "textarea" => {
                    let disabled = props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if disabled {
                        return None;
                    }
                    let value = props
                        .get("value")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let anchor = props
                        .get("anchor")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize);
                    let preferred_column = props
                        .get("preferred_column")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize);
                    Some((value, caret, anchor, preferred_column))
                }
                _ => None,
            })
        }) else {
            return false;
        };

        let mut state = mikui_core::headless::TextareaEditState::from_parts(value, caret, anchor)
            .with_preferred_column(preferred_column);
        let extend = self.shift_held;
        match physical_key {
            PhysicalKey::Code(KeyCode::ArrowLeft) => state.move_left(extend),
            PhysicalKey::Code(KeyCode::ArrowRight) => state.move_right(extend),
            PhysicalKey::Code(KeyCode::ArrowUp) => state.move_up(extend),
            PhysicalKey::Code(KeyCode::ArrowDown) => state.move_down(extend),
            PhysicalKey::Code(KeyCode::Home) => state.move_home(extend),
            PhysicalKey::Code(KeyCode::End) => state.move_end(extend),
            PhysicalKey::Code(KeyCode::Backspace) => state.backspace(),
            PhysicalKey::Code(KeyCode::Delete) => state.delete(),
            PhysicalKey::Code(KeyCode::Enter) => state.insert_newline(),
            _ if logical_key.is_some_and(|key| self.is_select_all_shortcut(key)) => {
                return self.select_all_textarea()
            }
            _ if self.ctrl_held || self.cmd_held => return false,
            _ => match text {
                Some(text) if !text.is_empty() && !text.chars().any(|c| c.is_control()) => {
                    state.insert_str(text)
                }
                _ => return false,
            },
        }

        mikui_core::components::textarea::edit(core.borrow_mut().tree_mut(), id, |s| {
            *s = state;
        });
        self.fire_action_reports();
        self.restart_caret_blink();
        true
    }

    /// The one select-all chord (#1206), read by the text field, textarea
    /// and command query: the logical character `a` (any case, so Shift
    /// is harmless) with the host's select-all modifier held — Command on
    /// macOS, Control elsewhere. The other modifier must not be held, so
    /// Ctrl+A on macOS and Super+A elsewhere stay unassigned shortcuts
    /// (the #329 guard). Reading the logical key keeps it on the labelled
    /// key on non-QWERTY layouts.
    #[cfg(not(target_arch = "wasm32"))]
    fn is_select_all_shortcut(&self, logical_key: &Key) -> bool {
        let Key::Character(ch) = logical_key else {
            return false;
        };
        if !ch.eq_ignore_ascii_case("a") {
            return false;
        }
        #[cfg(target_os = "macos")]
        {
            self.cmd_held && !self.ctrl_held
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.ctrl_held && !self.cmd_held
        }
    }

    /// Ctrl/Cmd+C's and +X's shared read-only half (#447): read the
    /// focused `TextField`'s selection via `TextEditState::copy`, same
    /// `from_parts`-on-the-node's-current-value shape as
    /// [`Self::apply_focused_text_field_key`]. Never mutates `self.core`
    /// — Ctrl+C never needs to, and Ctrl+X's destructive half is the
    /// separate [`delete_focused_editable_selection_if_unchanged`],
    /// kept apart so [`Self::try_clipboard_shortcut`] can order the real
    /// clipboard write between the two. Returns `None` in the same cases
    /// [`Self::apply_focused_text_field_key`] returns `false` in (nothing
    /// focused, the focused node disabled/stale) — plus when there's no
    /// selection, same as a real OS text field's Ctrl+C/X with nothing
    /// selected.
    ///
    /// #581: extended to a focused `Textarea` (a `"textarea"` `Custom`
    /// node) via `TextareaEditState::copy`, same shape — `focused_text_
    /// field()` itself doesn't check kind (its own doc), so the match
    /// still falls through to `None` for anything else it might someday
    /// be made to focus.
    #[cfg(not(target_arch = "wasm32"))]
    fn copy_focused_editable_selection(&self) -> Option<String> {
        let core = self.core.as_ref()?;
        let core_ref = core.borrow();
        let id = core_ref.tree().focused_text_field()?;
        match core_ref.tree().get(id).map(|n| &n.kind) {
            Some(NodeKind::TextField(f)) if !f.disabled => {
                crate::text_edit::TextEditState::from_parts(f.value.clone(), f.caret, f.anchor)
                    .copy()
            }
            Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
                let disabled = props
                    .get("disabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if disabled {
                    return None;
                }
                let value = props.get("value").and_then(|v| v.as_str()).unwrap_or("");
                let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let anchor = props
                    .get("anchor")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize);
                mikui_core::headless::TextareaEditState::from_parts(value, caret, anchor).copy()
            }
            _ => None,
        }
    }

    /// Ctrl/Cmd+C's/+X's/+V's full interception (#447): checked *before*
    /// [`Self::apply_focused_text_field_key`] in
    /// [`Self::window_event`]'s `WindowEvent::KeyboardInput` handling,
    /// same reason Escape/Tab are checked before it there — that
    /// function's own #329 guard would otherwise treat all three as just
    /// another unassigned Ctrl/Cmd-held key and no-op them, so nothing
    /// would ever reach `self.platform_host` at all.
    ///
    /// Matches on `logical_key` (`winit::keyboard::Key`), not
    /// `PhysicalKey` — review follow-up on #447: `PhysicalKey::Code`
    /// names a QWERTY-labeled physical key position, independent of the
    /// active keyboard layout. On a non-QWERTY layout (Dvorak, AZERTY,
    /// …) the physical position matched here doesn't necessarily type a
    /// 'c'/'x'/'v' at all, so matching on it would make Ctrl+C/X/V fail
    /// to copy/cut/paste on those layouts (and could fire a clipboard
    /// shortcut from whichever letter actually occupies that physical
    /// position instead). `logical_key`'s `Key::Character` already
    /// carries the actual composed character, layout applied — matching
    /// it case-insensitively is both layout-correct and immune to a
    /// layout's Shift-shifted punctuation reusing the same physical key.
    ///
    /// Returns `None` when `logical_key` isn't one of the three (the
    /// caller falls through to [`Self::apply_focused_text_field_key`]) or
    /// when no `TextField` is focused. Returns `Some(mutated)` once a
    /// field is focused and the key matches — `mutated` tells the caller
    /// whether to redraw.
    ///
    /// Ctrl/Cmd+X's `platform_host.copy_to_clipboard_then` call happens
    /// before [`delete_focused_editable_selection_if_unchanged`] (#447
    /// review follow-up), and that delete only runs once the callback
    /// reports the write actually *succeeded* — `copy_to_clipboard`'s
    /// plain `Ok` only means the write was dispatched, not that it was
    /// received (`copy_to_clipboard_then`'s own doc); unlike the pre-#447
    /// no-op, deleting a selection the host never actually received
    /// would be silent data loss. Callback-based for the exact same
    /// reason Ctrl/Cmd+V below is: every `PlatformHost` this crate ships
    /// fires it synchronously today, but the trait allows a host not
    /// to, and this must stay correct either way — mirroring
    /// `mikui-web`'s own `spawn_clipboard_cut`.
    ///
    /// Ctrl/Cmd+V's `platform_host.paste_from_clipboard` is callback-based
    /// (`PlatformHost`'s own doc explains why: a web host's real
    /// clipboard read is `Promise`-based) — the callback here closes only
    /// over a cloned `Rc<RefCell<mikui_core::components::Mikui>>`, a
    /// snapshot of the focused field taken before the call, a shared
    /// dirty flag, and a clone of [`WgpuApp::caret_blink_restart_pending`]
    /// — never `self` itself, so it stays valid whether the host invokes
    /// it immediately (true of every `PlatformHost` this crate ships) or
    /// later. A later-firing callback still correctly mutates the tree —
    /// but only if the focused field still matches that snapshot exactly
    /// ([`apply_clipboard_paste_to_core`]'s own doc; review follow-up on
    /// #447) — and, as of #459's review follow-up, still gets its redraw
    /// and caret-blink restart too: it can't call `self.restart_caret_blink()`
    /// directly, so it only sets the shared flag, but
    /// [`WgpuApp::drain_pending_caret_blink_restart`] drains that flag
    /// and requests a redraw again on every subsequent
    /// `on_about_to_wait_tick`, not only right after this call returns.
    ///
    /// Returns `None` — same as "not intercepted, fall through" — when no
    /// `platform_host` is configured at all (review follow-up on #447):
    /// without this check, every unconfigured `WgpuApp` would otherwise
    /// silently reach [`mikui_core::platform::NoopPlatformHost`]-shaped
    /// behavior nowhere (there is no such default to reach — see the
    /// `platform_host` field's own doc), but *would* reach a real,
    /// always-`Ok` host the moment one is configured for literally any
    /// reason, including one that only wants `share`. Falling through
    /// lets [`Self::apply_focused_text_field_key`]'s own #329 guard treat
    /// Ctrl+C/X/V as the unassigned-shortcut no-op they were before this
    /// issue, exactly preserving pre-#447 behavior until a host is
    /// actually supplied.
    #[cfg(not(target_arch = "wasm32"))]
    fn try_clipboard_shortcut(&mut self, logical_key: &Key) -> Option<bool> {
        if !(self.ctrl_held || self.cmd_held) {
            return None;
        }
        let Key::Character(ch) = logical_key else {
            return None;
        };
        // A field's range, else the selected ordinary text.
        let selected = (ch.eq_ignore_ascii_case("c") && self.clipboard_host().is_some())
            .then(|| self.text_for_copy())
            .flatten();
        let core = self.core.as_ref()?;
        let platform_host = self.clipboard_host()?;

        // #582: Ctrl/Cmd+V against a focused `"input_otp"` node, checked
        // before the `TextField`-only early return just below — an OTP
        // has no selection to copy/cut (no Ctrl/Cmd+C/X arm here either;
        // shadcn's own `input-otp` has no copy affordance), only a
        // paste to accept, through the exact same `replace_value`
        // filter-then-truncate-then-maybe-fire pass `mikui-web`'s own
        // native `<input>`'s `oninput` drives (its own doc explains why
        // that, not `apply_key`, is the right entry point for "a whole
        // string just arrived, not one keystroke").
        if ch.eq_ignore_ascii_case("v") {
            let otp_target = self.interaction.focused_node.filter(|&id| {
                core.borrow().tree().get(id).is_some_and(|node| {
                    matches!(&node.kind, NodeKind::Custom { type_name, props } if type_name == "input_otp"
                        && !props.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false))
                })
            });
            if let Some(id) = otp_target {
                let current_value = {
                    let core_ref = core.borrow();
                    let NodeKind::Custom { props, .. } = &core_ref.tree().get(id).unwrap().kind
                    else {
                        unreachable!("otp_target's own filter already confirmed this is Custom")
                    };
                    props
                        .get("value")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string()
                };
                let core = Rc::clone(core);
                let dirty = Rc::new(Cell::new(false));
                let dirty_flag = Rc::clone(&dirty);
                // A platform's read can end after the value has changed.
                let may_be_late = self.clipboard_may_be_late();
                platform_host.paste_from_clipboard(Box::new(move |result| {
                    let Ok(pasted) = result else {
                        return;
                    };
                    if may_be_late && otp_value(&core, id).as_deref() != Some(&*current_value) {
                        return;
                    }
                    let combined = format!("{current_value}{pasted}");
                    let outcome = mikui_core::components::input_otp::replace_value(
                        core.borrow_mut().tree_mut(),
                        id,
                        &combined,
                    );
                    let Some(action) = outcome else {
                        return;
                    };
                    dirty_flag.set(true);
                    if let Some(action_id) = action {
                        let mut ctx = core.borrow().tree().actions().fire(action_id);
                        if ctx.is_dirty() {
                            core.borrow_mut().tree_mut().mark_dirty();
                        }
                        ctx.drain_emitted();
                    }
                }));
                return Some(dirty.get());
            }
        }

        if let Some(text) = selected {
            let _ = platform_host.copy_to_clipboard(&text);
            return Some(false);
        }

        let focused = core.borrow().tree().focused_text_field()?;
        if (ch.eq_ignore_ascii_case("c") || ch.eq_ignore_ascii_case("x"))
            && matches!(core.borrow().tree().get(focused).map(|node| &node.kind),
                Some(NodeKind::TextField(field)) if field.kind == mikui_runtime::TextFieldKind::Password)
        {
            return Some(false);
        }
        if ch.eq_ignore_ascii_case("c") {
            // Nothing is selected: `selected` has a field's range too.
            Some(false)
        } else if ch.eq_ignore_ascii_case("x") {
            // #447 review regression: `copy_to_clipboard`'s `Ok` only
            // means the write was *dispatched*, not that it actually
            // succeeded — see `copy_to_clipboard_then`'s own doc. The
            // snapshot here is what
            // `delete_focused_editable_selection_if_unchanged`
            // re-checks once that callback actually resolves, same
            // reason the Ctrl/Cmd+V arm above needs one.
            let Some(snapshot) = focused_editable_snapshot(core) else {
                return Some(false);
            };
            let Some(text) = snapshot.cut_text() else {
                return Some(false);
            };
            let core = Rc::clone(core);
            let dirty = Rc::new(Cell::new(false));
            let dirty_flag = Rc::clone(&dirty);
            // #459 review follow-up: a *separate* handle on the same
            // shared flag `drain_pending_caret_blink_restart` reads —
            // `dirty`/`dirty_flag` above exist only to compute this
            // call's own `Some(bool)` return and die with this stack
            // frame, so they can't carry a genuinely deferred callback's
            // result anywhere; this one outlives the call via `self`.
            let blink_pending = Rc::clone(&self.caret_blink_restart_pending);
            platform_host.copy_to_clipboard_then(
                &text,
                Box::new(move |result| {
                    if result.is_ok()
                        && delete_focused_editable_selection_if_unchanged(&core, &snapshot)
                    {
                        dirty_flag.set(true);
                        blink_pending.set(true);
                    }
                }),
            );
            // #459: drains `blink_pending` right now in case the callback
            // above already ran synchronously (true of every native
            // `PlatformHost` this crate ships today) — restarting the
            // blink immediately rather than waiting for the next tick.
            // A host that genuinely defers completion (`PlatformHost`'s
            // own doc explicitly permits this) still gets the restart:
            // `on_about_to_wait_tick` drains the same flag on every
            // subsequent tick, so a callback firing even a tick later
            // than this call is never silently missed.
            self.drain_pending_caret_blink_restart();
            Some(dirty.get())
        } else if ch.eq_ignore_ascii_case("v") {
            // #447 review regression: captured here, before the
            // callback below may fire later — see
            // `apply_clipboard_paste_to_core`'s own doc for why it
            // must still match once that callback actually runs.
            let Some(snapshot) = focused_editable_snapshot(core) else {
                return Some(false);
            };
            let core = Rc::clone(core);
            let dirty = Rc::new(Cell::new(false));
            let dirty_flag = Rc::clone(&dirty);
            let blink_pending = Rc::clone(&self.caret_blink_restart_pending);
            platform_host.paste_from_clipboard(Box::new(move |result| {
                if let Ok(text) = result {
                    if apply_clipboard_paste_to_core(&core, &snapshot, &text) {
                        dirty_flag.set(true);
                        blink_pending.set(true);
                    }
                }
            }));
            // #459: same reasoning as the Ctrl/Cmd+X arm above — drains
            // `blink_pending` now for a synchronous host, and
            // `on_about_to_wait_tick` drains the same flag again on every
            // later tick for one that genuinely defers.
            self.drain_pending_caret_blink_restart();
            Some(dirty.get())
        } else {
            None
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn otp_value(core: &Rc<RefCell<mikui_core::components::Mikui>>, id: NodeId) -> Option<String> {
    match &core.borrow().tree().get(id)?.kind {
        NodeKind::Custom { props, .. } => Some(
            props
                .get("value")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ),
        _ => None,
    }
}

/// Snapshots the focused editable node's `(id, value, caret, anchor)`
/// (#447 review follow-up), mirroring `mikui-web`'s
/// `FocusedTextFieldSnapshot`/`focused_text_field_snapshot` — the seam
/// that lets [`apply_clipboard_paste_to_core`] tell whether the field
/// it's about to mutate is still in exactly the state
/// [`WgpuApp::try_clipboard_shortcut`]'s Ctrl/Cmd+V arm captured it in,
/// rather than blindly trusting that nothing changed while
/// `platform_host.paste_from_clipboard`'s callback was in flight. Every
/// native `PlatformHost` this crate ships fires that callback
/// synchronously, so this can't yet be observed to matter in practice —
/// but the trait itself is callback-based specifically because a host
/// is allowed to defer it (`PlatformHost`'s own doc), and `mikui-web`'s
/// identical risk is real today, so this guards the same contract on
/// both backends rather than leaving native looking safe only by
/// accident of every host it currently ships being synchronous.
///
/// #581: a plain struct before this issue (`FocusedTextFieldSnapshot`),
/// now an enum so the same snapshot/compare/apply contract covers a
/// focused `Textarea` (a `"textarea"` `Custom` node) too — the two
/// variants carry the same four fields because `TextEditState` and
/// `TextareaEditState`'s own `copy`/`cut`/`paste` share that shape; only
/// which `EditState` type and which tree write-back
/// (`edit_text_field` vs. `components::textarea::edit`) applies
/// them differs, which is why [`apply_clipboard_paste_to_core`] and
/// [`delete_focused_editable_selection_if_unchanged`] below each match
/// on the variant.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, PartialEq, Debug)]
enum FocusedEditableSnapshot {
    TextField {
        field: NodeId,
        value: String,
        caret: usize,
        anchor: Option<usize>,
    },
    Textarea {
        field: NodeId,
        value: String,
        caret: usize,
        anchor: Option<usize>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
impl FocusedEditableSnapshot {
    /// What the cut will remove, which can be more than what is selected.
    fn cut_text(&self) -> Option<String> {
        match self {
            Self::TextField {
                value,
                caret,
                anchor,
                ..
            } => crate::text_edit::TextEditState::from_parts(value.clone(), *caret, *anchor).cut(),
            Self::Textarea {
                value,
                caret,
                anchor,
                ..
            } => {
                mikui_core::headless::TextareaEditState::from_parts(value.clone(), *caret, *anchor)
                    .cut()
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focused_editable_snapshot(
    core: &Rc<RefCell<mikui_core::components::Mikui>>,
) -> Option<FocusedEditableSnapshot> {
    let core_ref = core.borrow();
    let field = core_ref.tree().focused_text_field()?;
    match core_ref.tree().get(field).map(|n| &n.kind) {
        Some(NodeKind::TextField(f)) if !f.disabled => Some(FocusedEditableSnapshot::TextField {
            field,
            value: f.value.clone(),
            caret: f.caret,
            anchor: f.anchor,
        }),
        Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if disabled {
                return None;
            }
            Some(FocusedEditableSnapshot::Textarea {
                field,
                value: props
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                caret: props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                anchor: props
                    .get("anchor")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize),
            })
        }
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focused_composes(core: &Rc<RefCell<mikui_core::components::Mikui>>) -> bool {
    let core = core.borrow();
    let tree = core.tree();
    tree.focused_text_field()
        .is_some_and(|field| tree.is_composing(field))
}

/// Ctrl/Cmd+V's post-callback half (#447): apply clipboard `text` at the
/// focused editable node's caret via `TextEditState::paste` (`TextField`)
/// or `TextareaEditState::paste` (`Textarea`, #581), same
/// `from_parts`/write-back shape as
/// [`WgpuApp::apply_focused_text_field_key`]/[`WgpuApp::apply_focused_textarea_key`].
/// A free function (not a `WgpuApp` method) because
/// [`WgpuApp::try_clipboard_shortcut`]'s `platform_host.paste_from_clipboard`
/// callback can only close over a cloned
/// `Rc<RefCell<mikui_core::components::Mikui>>`, never `&mut WgpuApp`
/// itself — see that method's own doc for why. Returns whether anything
/// was applied, same cases as
/// [`delete_focused_editable_selection_if_unchanged`].
///
/// Only applies when the focused node's current `(id, value, caret,
/// anchor)` still matches `snapshot` *exactly* (review follow-up on
/// #447) — without this, a callback that fires after the user has
/// blurred, refocused a different field, or retyped would apply
/// `text` to whichever node happens to be focused *now*, not the one
/// Ctrl/Cmd+V was actually pressed in. Also a no-op for an empty `text`
/// (same review follow-up, mirroring `mikui-web`'s
/// `paste_into_focused_text_field`): a real paste with nothing selected
/// is still a valid insertion, but an empty clipboard read is not a
/// "paste empty string over the selection, deleting it" instruction —
/// no native `PlatformHost` this crate ships can actually produce this
/// case today (`arboard::Clipboard::get_text` returns `Err`, not `Ok("")`,
/// for non-text clipboard content), but the guard belongs here rather
/// than relying on every future native host to reimplement it.
#[cfg(not(target_arch = "wasm32"))]
fn apply_clipboard_paste_to_core(
    core: &Rc<RefCell<mikui_core::components::Mikui>>,
    snapshot: &FocusedEditableSnapshot,
    text: &str,
) -> bool {
    if text.is_empty() {
        return false;
    }
    if focused_editable_snapshot(core).as_ref() != Some(snapshot) || focused_composes(core) {
        return false;
    }
    match snapshot {
        FocusedEditableSnapshot::TextField {
            field,
            value,
            caret,
            anchor,
        } => {
            let mut state =
                crate::text_edit::TextEditState::from_parts(value.clone(), *caret, *anchor);
            state.paste(text);
            core.borrow_mut().tree_mut().edit_text_field(
                *field,
                state.text(),
                state.caret(),
                state.anchor(),
            );
            fire_action_reports(core);
        }
        FocusedEditableSnapshot::Textarea { field, .. } => {
            mikui_core::components::textarea::edit(core.borrow_mut().tree_mut(), *field, |s| {
                s.paste(text);
            });
            fire_action_reports(core);
        }
    }
    true
}

/// Ctrl/Cmd+X's deferred destructive half (#447 review follow-up),
/// used by [`WgpuApp::try_clipboard_shortcut`]'s Ctrl/Cmd+X arm once
/// `platform_host.copy_to_clipboard_then`'s callback actually reports
/// the write succeeded, rather than merely having been dispatched —
/// `copy_to_clipboard`'s plain `Ok` can't tell the two apart
/// (`copy_to_clipboard_then`'s own doc) — mirroring `mikui-web`'s
/// `delete_focused_text_field_selection_if_unchanged`/
/// `spawn_clipboard_cut`. A free function, not a `WgpuApp` method, for
/// the same reason [`apply_clipboard_paste_to_core`] is: the callback
/// can only close over a cloned
/// `Rc<RefCell<mikui_core::components::Mikui>>`, never `&mut WgpuApp`.
///
/// Only deletes when the focused node's current `(id, value, caret,
/// anchor)` still matches `snapshot` *exactly* — by the time the
/// callback fires, the user may have blurred, retyped, or re-selected,
/// and deleting "whatever is currently selected" at that point could
/// delete text the clipboard write was never actually about. Returns
/// `false` in that case, and in the same cases
/// [`WgpuApp::copy_focused_editable_selection`] returns `None` in.
///
/// #581: the `Textarea` arm builds its own `TextareaEditState` from the
/// snapshot (rather than re-reading the tree, which `focused_editable_
/// snapshot`'s own equality check above already confirmed matches) and
/// writes it back wholesale via `components::textarea::edit`, the same
/// `*s = state` replace shape [`WgpuApp::place_textarea_caret`] uses.
#[cfg(not(target_arch = "wasm32"))]
fn delete_focused_editable_selection_if_unchanged(
    core: &Rc<RefCell<mikui_core::components::Mikui>>,
    snapshot: &FocusedEditableSnapshot,
) -> bool {
    // A composing editor keeps what it shows.
    if focused_editable_snapshot(core).as_ref() != Some(snapshot) || focused_composes(core) {
        return false;
    }
    match snapshot {
        FocusedEditableSnapshot::TextField {
            field,
            value,
            caret,
            anchor,
        } => {
            let mut state =
                crate::text_edit::TextEditState::from_parts(value.clone(), *caret, *anchor);
            if state.cut().is_none() {
                return false;
            }
            core.borrow_mut().tree_mut().edit_text_field(
                *field,
                state.text(),
                state.caret(),
                state.anchor(),
            );
            fire_action_reports(core);
            true
        }
        FocusedEditableSnapshot::Textarea {
            field,
            value,
            caret,
            anchor,
        } => {
            let mut state =
                mikui_core::headless::TextareaEditState::from_parts(value.clone(), *caret, *anchor);
            if state.cut().is_none() {
                return false;
            }
            mikui_core::components::textarea::edit(core.borrow_mut().tree_mut(), *field, |s| {
                *s = state;
            });
            fire_action_reports(core);
            true
        }
    }
}

impl std::fmt::Debug for WgpuApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut builder = f.debug_struct("WgpuApp");
        builder
            .field("scene", &self.scene)
            .field("text_system", &"Arc<dyn TextSystem>")
            .field("has_core", &self.core.is_some())
            .field("has_registry", &self.registry.is_some());
        #[cfg(not(target_arch = "wasm32"))]
        builder
            .field("state", &self.state)
            .field("window_title", &self.window_title)
            .field("headless", &self.headless)
            .field("hit_tests", &self.hit_tests.len());
        builder.finish()
    }
}

/// Convert a physical-pixel window size into the logical-pixel viewport
/// that `Scene::viewport` carries (ADR 0006 §"Viewport units contract").
///
/// wgpu configures its surface in physical pixels, but scene primitives are
/// authored in logical pixels (matching web's CSS-pixel and console's
/// character-grid conventions), so the resize/scale-change boundary divides
/// the physical size by `scale_factor`. Free function, not a method, per the
/// helper-not-API convention (#96): it has no `self` dependency and keeps the
/// `physical / scale_factor` conversion in one testable place. Fractional
/// scale factors (e.g. 1.5×) are preserved as f32 — we do not round to
/// integer logical pixels (Codex Q8).
///
/// `scale_factor` is whatever divisor the caller wants folded into the
/// viewport — every call site in this module now passes the OS
/// `scale_factor` already combined with [`WgpuApp::ui_scale`] (#179, via
/// the private `WgpuApp::effective_scale_factor_for` helper) rather than
/// the raw OS value, so this function itself stays agnostic to where the
/// factor came from.
#[cfg(not(target_arch = "wasm32"))]
fn logical_viewport_from_physical_size(
    size: crate::platform::PhysicalSize<u32>,
    scale_factor: f64,
) -> Size {
    let scale = (scale_factor as f32).max(f32::EPSILON);
    Size::new(size.width as f32 / scale, size.height as f32 / scale)
}

/// Applies the "modern Mac app" embedded-traffic-lights recipe (#557) to a
/// `WindowAttributes` builder: `with_fullsize_content_view` +
/// `with_titlebar_transparent` + `with_title_hidden`, all three together
/// — issue #557's own research (a tao PR comment) found that any single
/// one of these alone leaves the titlebar bar visible, and
/// `crates/graphics/tests/macos_embedded_titlebar.rs` exercises the full
/// combination against a real `NSWindow` rather than trusting that
/// secondhand. Deliberately **not** `with_titlebar_hidden`: winit's macOS
/// backend (`platform_impl::macos::window_delegate`) drops
/// `NSWindowStyleMask::Titled`/`Closable` for that flag, which removes
/// the traffic-light buttons entirely rather than embedding them — that
/// same test file's `titlebar_hidden` control reproduces this on a real
/// window too, confirming it is not just a reading of winit's source.
///
/// A free function (not a `WgpuApp` method) so
/// [`__debug_embedded_titlebar_window_attributes`] can build the exact same
/// `WindowAttributes` production code does, without needing a live
/// `WgpuApp` to call it on — see that function's own doc for why a test
/// needs this seam at all. `window_attributes` (private — the
/// window-creation builder) applies this *after* `with_title`/
/// `with_inner_size` and never calls `with_decorations` at all, leaving
/// it at winit's own `true` default. Winit's own `WindowAttributesExtMacOS`
/// doc warns titlebar properties are "overwritten by `with_decorations`";
/// reading winit 0.30.13's actual implementation (confirmed by this file's
/// own `decorations_false`/`decorations_true` test controls) shows the
/// real mechanism is value-based, not order-based — `with_decorations`
/// itself is a plain field setter, and
/// `platform_impl::macos::window_delegate` picks its style mask from
/// `attrs.decorations` at window-creation time regardless of when that
/// field was last set. So the actual constraint this crate must hold is
/// "never call `with_decorations(false)`", not "call it only before the
/// titlebar flags".
#[cfg(all(winit_shell, target_os = "macos"))]
fn apply_embedded_titlebar(attrs: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attrs
        .with_fullsize_content_view(true)
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
}

/// Test-only seam (#557): the exact `WindowAttributes` a `WgpuApp` with
/// `embedded_titlebar` armed would request, built without needing a live
/// `WgpuApp` instance. Not part of this crate's public contract
/// (`#[doc(hidden)]`, re-exported from `lib.rs` gated the same way) — same
/// shape as `mikui-native`'s own `__debug_*` re-exports, and for the same
/// reason: `crates/graphics/tests/macos_embedded_titlebar.rs` needs to drive a
/// real winit event loop to get a real `NSWindow` to inspect, and doing
/// that through this exact seam — rather than reimplementing the flag
/// combination in the test — is what makes the test actually verify
/// production code instead of its own copy of it.
#[cfg(all(winit_shell, target_os = "macos"))]
#[doc(hidden)]
pub fn __debug_embedded_titlebar_window_attributes() -> WindowAttributes {
    apply_embedded_titlebar(Window::default_attributes())
}

/// Applies macOS window vibrancy (#558) to a just-created, live `window`:
/// a real `NSVisualEffectView` installed *behind* its own content view
/// (never replacing it) via `mikui_native::install_vibrancy` — see that
/// function's own doc for the exact AppKit recipe and for why it
/// deliberately diverges from the `window-vibrancy` crate's own
/// content-view-replacing recipe (informed by its source, not depended
/// on) specifically because this `window` is winit-owned, plus a pointer
/// to the deliberately unimplemented `NSGlassEffectView` Liquid Glass
/// material. This function alone only installs the blur layer — making
/// the window/renderer's surface actually transparent so it shows
/// through is handled separately, by `window_attributes`'s
/// `with_transparent` block and `WgpuApp::wants_transparent_surface`/
/// `clear_color_for_theme`.
///
/// Unlike [`apply_embedded_titlebar`], this can't be expressed as a
/// `WindowAttributes` flag at all — vibrancy has no `WindowAttributesExtMacOS`
/// equivalent, so it needs a live `Window` to pull a real
/// `RawWindowHandle::AppKit` out of, after `event_loop.create_window`
/// already ran. A free function (not a method), mirroring
/// `apply_embedded_titlebar`, so [`__debug_apply_vibrancy`] can drive it
/// against a real window without a live `WgpuApp` to call it on.
///
/// Silently returns without calling into `mikui_native` if `window`'s
/// raw handle isn't the `AppKit` variant (should be unreachable — this
/// is only ever called from the `#[cfg(target_os = "macos")]` call site
/// in `resumed` below — but there is no sound way to turn an unexpected
/// `RawWindowHandle` variant into a `*mut c_void` to pass on regardless).
/// Returns the [`mikui_native::VibrancyHandle`] the caller must keep
/// alive for as long as the installed effect should stay visible (#558
/// vibrancy review round 14, Finding 2) — `None` if `window`'s raw
/// handle isn't the `AppKit` variant (see this function's own doc
/// above for why that's unreachable in practice). `resumed` below
/// threads this into `WgpuAppState` so it lives exactly as long as the
/// window itself; dropping it immediately instead would remove the
/// installed view right away.
#[cfg(all(winit_shell, target_os = "macos"))]
#[allow(unsafe_code)] // second FFI seam in the crate — see crate-root `deny` rationale
#[must_use = "dropping the returned handle immediately removes the installed NSVisualEffectView"]
fn apply_vibrancy(window: &Window) -> Option<mikui_native::VibrancyHandle> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    let ns_view = handle.ns_view.as_ptr().cast();
    // SAFETY: `ns_view` comes straight from winit's own `RawWindowHandle`
    // for this live `window`, so it is a valid, non-null `NSView*`
    // already installed in a real `NSWindow` for as long as `window`
    // itself stays alive — which outlives this call (`resumed` keeps
    // `window` in `WgpuAppState` afterward). `install_vibrancy`'s own
    // doc covers the rest of its safety contract (main thread, already
    // installed in a window) — both already hold here: `resumed` only
    // ever runs on winit's main thread, and `window_handle()` having
    // just succeeded on a live window already implies the latter.
    unsafe {
        Some(mikui_native::install_vibrancy(
            ns_view,
            mikui_native::VibrancyMaterial::default(),
            mikui_native::VibrancyState::default(),
        ))
    }
}

/// Test-only seam (#558): drives [`apply_vibrancy`] against a real window
/// without a live `WgpuApp` instance. Not part of this crate's public
/// contract (`#[doc(hidden)]`) — same shape, and same reason, as
/// [`__debug_embedded_titlebar_window_attributes`]: a real-AppKit test
/// needs to exercise the exact production call, not a reimplementation
/// of it. The caller must keep the returned handle alive — see
/// [`apply_vibrancy`]'s own doc.
#[cfg(all(winit_shell, target_os = "macos"))]
#[doc(hidden)]
#[must_use = "dropping the returned handle immediately removes the installed NSVisualEffectView"]
pub fn __debug_apply_vibrancy(window: &Window) -> Option<mikui_native::VibrancyHandle> {
    apply_vibrancy(window)
}

/// Why the loop that drives a window has to end.
#[cfg(winit_shell)]
enum ShellEnd {
    /// The user closed the window.
    Close,
    /// The window or its renderer could not start.
    Start(String),
    /// A frame could not be drawn.
    Render(String),
}

#[cfg(winit_shell)]
fn end_event_loop(event_loop: &ActiveEventLoop, end: Option<ShellEnd>) {
    match end {
        None => return,
        Some(ShellEnd::Close) => {}
        Some(ShellEnd::Start(error) | ShellEnd::Render(error)) => {
            eprintln!("mikui-graphics: {error}");
        }
    }
    event_loop.exit();
}

#[cfg(all(winit_shell, not(target_arch = "wasm32")))]
impl ApplicationHandler for WgpuApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let mut end = None;
        self.shell_resumed(
            |attributes| {
                event_loop
                    .create_window(attributes)
                    .map(Arc::new)
                    .map_err(|error| error.to_string())
            },
            &mut end,
        );
        end_event_loop(event_loop, end);
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.set_surface_suspended(true);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let mut end = None;
        self.shell_window_event(window_id, event, &mut end);
        end_event_loop(event_loop, end);
    }

    #[cfg(winit_shell)]
    /// Resize-active redraw pump (#99). macOS fires `Resized` continuously
    /// during a live-resize gesture; between events the OS may present a
    /// frame at the new layer size before the next rendered frame catches
    /// up, producing a visible scale-snap jerk on shrinking gestures. While
    /// the pump is armed (set on `Resized` / `ScaleFactorChanged`), drive a
    /// burst of redraws so frames keep pace with the Metal swapchain
    /// transition, then let the pump decay so idle windows stay quiescent.
    /// The pump decays on *presented* frames (consumed in
    /// `handle_render_outcome_for_redraw` on `Drawn`), not on these ticks —
    /// see ADR 0006 §"Resize-active redraw pump".
    ///
    /// This tick also advances `frame_counter` (#101), the monotonic clock the
    /// active-resize-window guard (`WgpuApp::in_active_resize_window`) reads
    /// to expire the `CursorMoved` M2 bridge a fixed number of frames after the
    /// last `Resized` — keeping that bridge live across a fast gesture without
    /// redrawing on idle pointer motion afterward.
    ///
    /// Also the sole consumer of `redraw_requested` (#179 review
    /// follow-up): [`WgpuApp::set_ui_scale`] sets it on the winit-owned
    /// path instead of arming the full resize pump (a `ui_scale` change
    /// doesn't touch the renderer/surface config, so it needs one redraw,
    /// not a 60-tick swapchain-transition bridge). Cleared unconditionally
    /// every tick — a one-shot ask, not a standing need.
    ///
    /// Sleep until the earliest Spinner frame, caret or HoverCard transition,
    /// Toast expiry or presentation retry. Without a deadline the window
    /// can wait indefinitely.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let next_deadline = self.on_about_to_wait_tick();
        event_loop.set_control_flow(match next_deadline {
            Some(deadline) => ControlFlow::WaitUntil(deadline),
            None => ControlFlow::Wait,
        });
    }
}

#[cfg(all(winit_shell, not(target_arch = "wasm32")))]
impl WgpuApp {
    /// The body of `resumed`. `open` creates the window, or hands over the one
    /// the platform already made.
    fn shell_resumed(
        &mut self,
        open: impl FnOnce(WindowAttributes) -> Result<Arc<Window>, String>,
        end: &mut Option<ShellEnd>,
    ) {
        // Headless mode: walk once for the smoke gate, then exit without
        // ever creating a window or wgpu surface. Lets CI validate the
        // walker + registry wiring end-to-end on machines without a
        // display server (acceptance criterion #18).
        if self.headless {
            self.rebuild_scene_from_tree();
            *end = Some(ShellEnd::Close);
            return;
        }

        // `resumed` can fire more than once on Android-style lifecycles;
        // bail out if we already have a window so we don't drop the
        // current renderer.
        self.set_surface_suspended(false);
        if self.state.is_some() {
            return;
        }
        let window = match open(self.window_attributes()) {
            Ok(window) => window,
            Err(error) => {
                *end = Some(ShellEnd::Start(format!("failed to create window: {error}")));
                return;
            }
        };
        // #558: install real AppKit window vibrancy, if armed, right
        // after the window exists — this has no `WindowAttributes`
        // equivalent (see `apply_vibrancy`'s own doc), so it can't be
        // folded into `window_attributes()` the way `embedded_titlebar`
        // is. The returned handle is threaded into `WgpuAppState` below
        // (#558 vibrancy review round 14, Finding 2) so it stays alive
        // for exactly as long as this window does — binding it to a
        // discarded local here would remove the view again immediately.
        #[cfg(target_os = "macos")]
        let vibrancy_handle = if self.vibrancy {
            apply_vibrancy(&window)
        } else {
            None
        };
        #[cfg(not(target_os = "macos"))]
        let vibrancy_handle = None;
        // #555: resolve `System` from the real window's own initial
        // light/dark report before the renderer is constructed, so the
        // `renderer.set_clear_color(self.theme.tokens.surface)` call
        // below (inside the `Ok(renderer)` arm) already sees the
        // OS-resolved theme rather than the library default it would
        // otherwise clear to for one frame. `Light`/`Dark` are no-ops
        // here (`apply_theme_preset`'s identical-theme guard).
        if self.theme_mode == ThemeMode::System {
            let dark = self
                .theme_mode
                .resolve_dark(window.theme().map(|theme| theme == Theme::Dark));
            self.apply_theme_preset(dark);
        }
        // pollster: deliberate sync init — wgpu adapter/device resolution is a
        // one-shot at window creation, not a per-frame cost, so blocking the
        // resumed-event handler here is cheaper than threading an async runtime
        // through the winit `ApplicationHandler` (ADR 0004).
        match pollster::block_on(Renderer::new_in(
            &self.application_renderer,
            window.clone(),
            self.wants_transparent_surface(),
        )) {
            Ok(renderer) => {
                // #311: thread the declarative bridge's selected Slug font
                // (if any — `None` keeps the bitmap lane, the pre-#311
                // default) into the freshly constructed renderer. This is
                // the runtime half #324 left undone: that PR flipped the
                // `slug` Cargo *feature* default through the bridge, but no
                // code anywhere actually called `set_slug_font`, so
                // component text stayed on the bitmap lane regardless.
                // Mirrors `host-embed-wgpu`'s hand-wired
                // `EmbeddedRenderer::set_slug_font` call in its own
                // `resumed` (#259), but through the bridge instead of a
                // host bypassing it.
                #[cfg(feature = "slug")]
                let renderer = {
                    let mut renderer = renderer;
                    renderer.set_slug_font(self.slug_font_id);
                    // #434: thread the bold/medium counterparts (if any)
                    // alongside the regular face above — same one-shot,
                    // `resumed`-construction-time timing.
                    renderer.set_slug_font_bold(self.slug_font_id_bold);
                    renderer.set_slug_font_medium(self.slug_font_id_medium);
                    renderer
                };
                // #549 review: sync the freshly constructed renderer's clear
                // color to this app's *own* theme right away — `Renderer::
                // new`'s own un-overridden default is the library default
                // theme's surface (#549 follow-up review), which won't
                // match `self.theme` for any app that sets a non-default
                // theme before its first window — see `Renderer::
                // clear_color`'s own doc comment.
                let mut renderer = renderer;
                renderer.set_clear_color(self.clear_color_for_theme(renderer.is_transparent()));
                self.state = Some(WgpuAppState {
                    _vibrancy_handle: vibrancy_handle,
                    window,
                    renderer,
                });
                if self.core.is_some() {
                    // Re-derive the viewport from the window's real
                    // inner_size()/scale_factor() rather than trusting
                    // whatever `self.scene.viewport` held before the window
                    // existed — the OS may not have honoured
                    // `window_attributes()`'s requested size exactly, and a
                    // caller may have set `ui_scale` before calling `run()`
                    // (#179). Without this, the first frame lays out at a
                    // stale/unscaled viewport while `MouseInput` already
                    // hit-tests against the correct one, misaligning clicks
                    // until the next `Resized` event happens to arrive.
                    self.resync_viewport_for_ui_scale_change();
                }
                self.redraw_window();
            }
            Err(error) => {
                *end = Some(ShellEnd::Start(format!(
                    "failed to initialize renderer: {error}"
                )));
            }
        }
    }

    /// The body of `window_event`.
    fn shell_window_event(
        &mut self,
        window_id: WindowId,
        event: WindowEvent,
        end: &mut Option<ShellEnd>,
    ) {
        if self
            .state
            .as_ref()
            .is_some_and(|state| state.window.id() == window_id)
        {
            self.own_window_event(event, end);
        }
    }

    /// An event of this host's own window.
    fn own_window_event(&mut self, event: WindowEvent, end: &mut Option<ShellEnd>) {
        self.bind_interaction();
        if self.route_toast(&event)
            || self.route_resizable(&event)
            || self.route_menubar_event(&event)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => *end = Some(ShellEnd::Close),
            WindowEvent::Destroyed => {
                self.set_surface_suspended(true);
                self.toasts.clear_presentation();
            }
            WindowEvent::Occluded(occluded) => {
                self.surface_occluded = occluded;
                if !occluded {
                    self.skipped_frames.reset();
                    self.request_redraw();
                }
            }
            // #555: the OS flipped light/dark (System Settings, or a
            // scheduled appearance change) — winit surfaces this
            // regardless of platform; only `ThemeMode::System` acts on
            // it, matching `set_theme`/`toggle_theme`'s own "an explicit
            // pick leaves System" contract (`WgpuApp::theme_mode`'s own
            // doc) by construction: `Light`/`Dark` never read this event
            // at all.
            WindowEvent::ThemeChanged(theme) => {
                if self.theme_mode == ThemeMode::System {
                    self.apply_theme_preset(theme == Theme::Dark);
                    self.redraw_window();
                }
            }
            WindowEvent::Resized(size) => {
                self.surface_zero_sized = size.width == 0 || size.height == 0;
                if self.surface_zero_sized {
                    return;
                }
                let ui_scale = self.ui_scale;
                let new_viewport = {
                    let Some(state) = self.state.as_mut() else {
                        return;
                    };
                    state.renderer.resize(size.width, size.height);
                    logical_viewport_from_physical_size(
                        size,
                        state.window.scale_factor() * ui_scale as f64,
                    )
                };
                self.resize_scene_viewport(new_viewport);
                self.arm_resize_redraw_pump();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                // A window dragged between displays of different DPIs keeps
                // its physical size but changes scale_factor; recompute the
                // logical viewport so primitives stay correctly proportioned
                // (Codex Q3). We deliberately do not touch `inner_size_writer`
                // — forcing a window size is a UX decision out of scope here
                // (Codex Q9 anti-pattern).
                let ui_scale = self.ui_scale;
                let new_viewport = {
                    let Some(state) = self.state.as_mut() else {
                        return;
                    };
                    let size = state.window.inner_size();
                    state.renderer.resize(size.width, size.height);
                    logical_viewport_from_physical_size(size, scale_factor * ui_scale as f64)
                };
                self.resize_scene_viewport(new_viewport);
                self.arm_resize_redraw_pump();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer.update_cursor(position);
                // #335: continue an in-progress scrollbar-thumb drag on
                // every move — unlike the M2 redraw bridge just below,
                // this must redraw regardless of the active-resize window.
                if let Some(cursor) = self.pointer.cursor_logical(self.cursor_scale_factor()) {
                    if self.hover_context_row(cursor)
                        || self.hover_menubar(cursor)
                        || self.update_scroll_thumb_drag(cursor)
                    {
                        self.rebuild_scene_from_tree();
                        self.redraw_window();
                    }
                    // #580/#598: continue an in-progress `Slider` drag on
                    // every move, same "redraw regardless of the
                    // active-resize window" rationale as the scroll-thumb
                    // drag just above.
                    if self.update_slider_drag(cursor) {
                        self.rebuild_scene_from_tree();
                        self.redraw_window();
                    }
                    // #446: extend an in-progress `TextField` drag-selection
                    // on every move, same "redraw regardless of the
                    // active-resize window" rationale as the scroll-thumb
                    // drag just above.
                    if self.extend_text_field_drag_selection(cursor.x) {
                        self.rebuild_scene_from_tree();
                        self.redraw_window();
                    }
                    if self.drag_selectable_text(cursor) {
                        self.rebuild_scene_from_tree();
                        self.redraw_window();
                    }
                }
                // M2 (#101): during the active-resize window, cursor motion
                // directly schedules a redraw — INDEPENDENT of the resize
                // pump's counter (Codex 2026-06-09 #101 review P1#2 + P2#2).
                // This complements the pump's `Resized`-arm trigger by giving
                // the redraw cadence a cursor-driven trigger, smoothing the
                // residual fast-shrink vibration toward cursor cadence rather
                // than `Resized` cadence. It is NOT M1 (re-arming the pump):
                // cap-exhaustion was ruled out, so re-arming would not help and
                // the circular `resize_redraw_pending > 0` guard is avoided.
                // The bridge is **macOS-only** (see
                // `cursor_moved_should_request_redraw`): only macOS exhibits
                // the fast-shrink residual, so Windows/Linux cursor motion
                // stays quiescent. The active-resize-window timeout keeps even
                // macOS quiescent once the gesture stops.
                if self.cursor_moved_should_request_redraw() {
                    self.redraw_window();
                }
                // #294: a `hover:`-styled `Button` entered or left — see
                // `update_hovered_node`'s own doc for why this is cheap on
                // every other cursor motion. Independent of the M2 bridge
                // above: this must redraw on every platform, not just
                // macOS during an active resize.
                let previous = self.interaction.hovered_node;
                let hovered = self.update_hovered_node();
                if self.update_navigation_hover()
                    | hovered
                    | self.route_anchored_hover(previous)
                    | self.update_chart_hover()
                {
                    self.rebuild_scene_from_tree();
                    self.redraw_window();
                }
                // #445: an I-beam (or pointer/default) cursor over whatever
                // this move landed on — no rebuild/redraw needed, see
                // `update_cursor_icon`'s own doc for why.
                self.update_cursor_icon();
            }
            WindowEvent::CursorLeft { .. } => {
                if self.handle_cursor_left() {
                    self.rebuild_scene_from_tree();
                    self.redraw_window();
                }
            }
            WindowEvent::Focused(true) => {
                self.sync_native_text_field_ime();
                self.update_ime_cursor_area();
            }
            WindowEvent::Focused(false) => {
                let had_preedit = self.preedit.is_some();
                self.reset_native_text_field_ime(None);
                // #588 review: the window losing input focus mid-hold must
                // cancel any pending keyboard activation press — belt and
                // braces alongside `route_activation_key`'s own
                // `is_synthetic` rejection (X11 sends a synthetic `KeyUp`
                // *before* this event for keys still held at focus loss;
                // other platforms may never deliver a release at all while
                // unfocused). Without this, a button the user was mid-hold
                // on when they Alt-Tabbed away would otherwise stay
                // visibly pressed indefinitely.
                if self.cancel_window_input() || had_preedit {
                    self.rebuild_scene_from_tree();
                    self.redraw_window();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.apply_wheel_to_scroll_area(delta) {
                    self.rebuild_scene_from_tree();
                    self.redraw_window();
                }
            }
            WindowEvent::Ime(event) => {
                if self.apply_text_field_ime(event) {
                    self.rebuild_scene_from_tree();
                    self.redraw_window();
                }
                self.update_ime_cursor_area();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                // #312: tracked only so a focused `TextField`'s
                // Shift+Left/Right (extend selection) and Ctrl+A
                // (select-all) have modifier state to read — nothing on
                // this declarative-tree path needed it before. #329 adds
                // `cmd_held` (macOS's Command/Super key) so insertion
                // suppression also covers Cmd-modified keys.
                self.shift_held = modifiers.state().shift_key();
                self.ctrl_held = modifiers.state().control_key();
                self.alt_held = modifiers.state().alt_key();
                self.cmd_held = modifiers.state().super_key();
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if !is_synthetic && event.state == ElementState::Pressed {
                    self.note_focus_key(&event.logical_key);
                }
                if event.state == ElementState::Pressed
                    && self.apply_sidebar_shortcut(&event.logical_key, event.repeat, is_synthetic)
                {
                    self.rebuild_scene_from_tree();
                    self.redraw_window();
                    return;
                }
                if !is_synthetic
                    && event.state == ElementState::Pressed
                    && self.route_anchored_key(
                        event.physical_key,
                        event.text.as_deref(),
                        event.repeat,
                    )
                {
                    self.redraw_window();
                    return;
                }
                if matches!(event.physical_key, PhysicalKey::Code(KeyCode::Tab))
                    && event.state == ElementState::Pressed
                {
                    // #388: real keyboard Tab-focus traversal — checked
                    // before the focused-`TextField`/scroll-area key paths
                    // below so Tab always moves focus (never types a tab
                    // character into a field or pages a scroll area),
                    // matching ordinary browser Tab behavior. `shift_held`
                    // (tracked by `WindowEvent::ModifiersChanged` above)
                    // decides the direction, same convention
                    // `InputRouter::decide_tab_press`'s modal-trap cycle
                    // already uses for the embedding-host contract.
                    if self.apply_tab_press(self.shift_held) {
                        self.rebuild_scene_from_tree();
                        self.redraw_window();
                    }
                    return;
                }
                if self.theme_toggle_enabled
                    && matches!(event.physical_key, PhysicalKey::Code(KeyCode::F6))
                    && event.state == ElementState::Pressed
                    && !event.repeat
                {
                    // #552: opt-in light/dark toggle, checked before the
                    // focused-`TextField`/scroll-area key paths below —
                    // same "always wins" ordering as Escape/Tab above. F6
                    // is never a `TextField` character or a scroll-area
                    // navigation key, so this never needs to yield to
                    // either. `toggle_theme` already marks the tree dirty
                    // via `set_theme`; only a redraw request is needed
                    // here to actually repaint it. `!event.repeat` keeps a
                    // held key from strobing the theme back and forth on
                    // every OS auto-repeat tick — a press-only toggle.
                    self.toggle_theme();
                    self.redraw_window();
                    return;
                }
                if let Some(changed) = self.route_activation_key(
                    event.physical_key,
                    event.state == ElementState::Pressed,
                    event.repeat,
                    is_synthetic,
                ) {
                    if changed {
                        self.rebuild_scene_from_tree();
                        self.redraw_window();
                    }
                    return;
                }
                if event.state == ElementState::Pressed {
                    // #447: Ctrl/Cmd+C/X/V, checked before the focused-
                    // `TextField` path below for the same reason Escape/Tab
                    // are checked above it — see `try_clipboard_shortcut`'s
                    // own doc.
                    if let Some(mutated) = self.try_clipboard_shortcut(&event.logical_key) {
                        if mutated {
                            self.rebuild_scene_from_tree();
                            self.redraw_window();
                        }
                        return;
                    }
                    if let Some(changed) = self.try_select_all_text(&event.logical_key) {
                        if changed {
                            self.rebuild_scene_from_tree();
                            self.redraw_window();
                        }
                        return;
                    }
                    // #582: `apply_focused_input_otp_key` and
                    // `apply_focused_text_field_key` read two disjoint
                    // focus states (`self.focused_node` vs. `tree.
                    // focused_text_field()` — `apply_tab_press` always
                    // blurs the latter when focus lands anywhere else),
                    // so at most one of the two is ever anything but a
                    // no-op; the order between them doesn't matter, only
                    // that both run before scroll-area keys below.
                    //
                    // #335: only try scroll-area keys once the focused
                    // `TextField` path (if any) has already declined this
                    // key — Home/End stay the field's own caret-move keys
                    // while one is focused. #581: a focused `"textarea"`
                    // gets the same priority, via a sibling check — the
                    // two can never both be focused at once (one shared
                    // singleton, see `AppTree::focus_text_field`'s own
                    // doc), so at most one of the two calls below ever
                    // actually does anything. #581 review round 3:
                    // `apply_custom_control_key_down` gets the same
                    // priority for the other four new controls
                    // (`checkbox`/`radio_group`/`select`/`tabs`) — an
                    // arrow/Home/End key aimed at a Tab-focused one of
                    // those must reach it, not an enclosing/hovered
                    // `ScrollArea` instead.
                    let changed = self
                        .apply_focused_input_otp_key(event.physical_key, event.text.as_deref())
                        || self.apply_focused_command_logical_key(
                            event.physical_key,
                            Some(&event.logical_key),
                            event.text.as_deref(),
                            event.repeat,
                        )
                        || (!is_synthetic
                            && self
                                .apply_focused_context_menu_key(event.physical_key, event.repeat))
                        || self.apply_focused_alert_dialog_key(event.physical_key)
                        || self.combobox_key(event.physical_key, event.repeat, is_synthetic)
                        || (!is_synthetic && self.apply_navigation_key(event.physical_key))
                        || self.apply_focused_disclosure_key(event.physical_key, event.repeat)
                        || self.apply_focused_text_field_logical_key(
                            event.physical_key,
                            Some(&event.logical_key),
                            event.text.as_deref(),
                        )
                        || self.apply_focused_textarea_logical_key(
                            event.physical_key,
                            Some(&event.logical_key),
                            event.text.as_deref(),
                        )
                        || (!is_synthetic && self.apply_slider_key(event.physical_key))
                        || self.apply_focused_view_input_key(event.physical_key, event.repeat)
                        || self.apply_custom_control_key_down(event.physical_key, event.repeat)
                        || self.apply_key_to_scroll_area(event.physical_key);
                    if changed {
                        self.rebuild_scene_from_tree();
                        self.redraw_window();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(cursor) = self.pointer.cursor_logical(self.cursor_scale_factor()) else {
                    return;
                };
                // #582: a right-press opens a `ContextMenu` trigger under
                // the cursor (see `handle_secondary_press`'s own doc for
                // why it's a dedicated branch, not routed through the
                // left-button arm/release state machine below).
                // Right-release is deliberately a no-op: opening already
                // happened on press, matching a real OS context menu.
                if button == MouseButton::Right {
                    if state == ElementState::Pressed && self.context_available() {
                        let closed = self.dismiss_menubar_outside(cursor);
                        if closed {
                            self.rebuild_scene_from_tree();
                        }
                        if self.handle_secondary_press(cursor) || closed {
                            self.rebuild_scene_from_tree();
                            self.redraw_window();
                        }
                    }
                    return;
                }
                let Some(state) = left_button_state(button, state) else {
                    return;
                };
                match state {
                    ElementState::Pressed => {
                        if self.handle_mouse_press(cursor, self.clock.now()) {
                            self.rebuild_scene_from_tree();
                            self.redraw_window();
                        }
                    }
                    ElementState::Released => {
                        if self.handle_mouse_release(cursor) {
                            self.rebuild_scene_from_tree();
                            self.redraw_window();
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                if self.surface_suspended || self.surface_zero_sized {
                    return;
                }
                #[cfg(feature = "slug")]
                self.apply_font_preference();
                self.apply_contrast_preference();
                self.sync_renderer_to_current_window_size();
                self.refresh_toasts(self.clock.now());
                // If the tree dirtied between events, rebuild before
                // painting — or (#351) if the caret blink phase flipped
                // since the last rebuild: `AppTree::is_dirty` has no way
                // to see that host-side timer state, so without also
                // checking `caret_blink_redraw_pending` here the caret
                // would never actually repaint on a toggle.
                let needs_rebuild = self
                    .core
                    .as_ref()
                    .map(|c| c.borrow().tree().is_dirty())
                    .unwrap_or(false)
                    || self.tree_repaint
                    || self.caret_blink_redraw_pending
                    // #457: the focus-ring fade is a continuous function of
                    // elapsed time, not an edge-triggered flag — rebuild
                    // every tick it's still running so each repaint picks
                    // up a fresh interpolated color.
                    || self.focus_ring_fade_in_progress();
                if needs_rebuild {
                    self.rebuild_scene_from_tree();
                    self.caret_blink_redraw_pending = false;
                }
                self.update_ime_cursor_area();
                // Render inside a scoped borrow, reconfiguring in place on
                // `NeedsReconfigure`, then drop the borrow so the first-paint
                // retry bookkeeping can take `&mut self`.
                let outcome = {
                    let Some(state) = self.state.as_mut() else {
                        return;
                    };
                    match state.renderer.render(&self.scene, &*self.text_system) {
                        Ok(RenderOutcome::NeedsReconfigure) => {
                            let (w, h) = state.renderer.size();
                            state.renderer.resize(w, h);
                            RenderOutcome::NeedsReconfigure
                        }
                        Ok(outcome) => outcome,
                        Err(error) => {
                            *end = Some(ShellEnd::Render(format!("render error: {error}")));
                            return;
                        }
                    }
                };
                // On macOS Metal presents with the current Core Animation
                // transaction. A one-shot redraw can arrive after the run
                // loop's commit and sit pending until the next input event.
                // Keep resize presentation synchronized with AppKit.
                #[cfg(target_os = "macos")]
                if outcome == RenderOutcome::Drawn && !self.resize_redraw_pump_armed() {
                    objc2_quartz_core::CATransaction::flush();
                }
                // Schedule another redraw when the outcome warrants it — a
                // reconfigure, or a first-paint `Skipped` retry (#93).
                if self.handle_render_outcome_for_redraw(outcome) {
                    self.redraw_window();
                }
            }
            _ => {}
        }
    }
}

impl WgpuApp {
    #[cfg(not(target_arch = "wasm32"))]
    fn set_surface_suspended(&mut self, suspended: bool) {
        self.bind_interaction();
        if self.surface_suspended == suspended {
            return;
        }
        self.surface_suspended = suspended;
        if suspended {
            self.toasts.suspend();
            self.skipped_frames.reset();
            self.reset_resizable_input();
            if self
                .menubars
                .lose_window_focus(self.interaction.focused_node)
                | self.dismiss_context_popup()
            {
                self.rebuild_scene_from_tree();
            }
        } else {
            // Expiry can be overdue and a previously requested redraw can
            // have been lost while the surface was unavailable.
            self.request_redraw();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn take_scheduled_redraw(&mut self, now: std::time::Instant) -> bool {
        let requested = std::mem::take(&mut self.redraw_requested);
        if self.surface_occluded {
            return requested;
        }
        // A skipped frame never consumes the resize budget. The retries stand
        // for the pump until the surface can present again.
        if self.skipped_frames.waiting() {
            return self.skipped_frames.take_due(now) || requested;
        }
        match self.toasts.retry_at {
            Some(at) if at <= now => {
                self.toasts.retry_at = None;
                true
            }
            Some(_) => requested,
            None => requested || self.resize_redraw_pump_armed(),
        }
    }

    /// One idle turn for a host that owns the loop: advance the retained
    /// timers the winit waiting tick advances. Returns whether a frame is
    /// due now and the next deadline still to arm.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub(crate) fn owner_tick(&mut self) -> (bool, Option<std::time::Instant>) {
        self.bind_interaction();
        let now = self.clock.now();
        let (hover_changed, hover_deadline) = self.update_timed_surfaces(now);
        let mut due = hover_changed || std::mem::take(&mut self.redraw_requested);
        due |= !self.surface_occluded && self.skipped_frames.take_due(now);
        // An expired retry is consumed here, as in the winit tick, so a frame
        // that keeps skipping re-arms it with a fresh delay instead of
        // finding the same overdue deadline every turn.
        if self.toasts.retry_at.is_some_and(|at| at <= now) {
            self.toasts.retry_at = None;
            due = true;
        }
        let mut deadline = hover_deadline
            .into_iter()
            .chain(self.toasts.deadline())
            .chain(self.retry_deadline().filter(|_| !self.surface_occluded))
            .chain(
                self.animations
                    .deadline()
                    .filter(|_| !self.surface_occluded && self.retry_deadline().is_none()),
            )
            .min();
        // The caret blinks only while a text field is focused, and the tree
        // is not dirty on a phase flip, so mark it for the next rebuild.
        let focused = self
            .core
            .as_ref()
            .is_some_and(|core| core.borrow().tree().focused_text_field().is_some());
        if focused {
            let elapsed = self.caret_blink_elapsed();
            let visible = mikui_runtime::animation::caret_visible(elapsed);
            if self.caret_blink_last_visible != Some(visible) {
                self.caret_blink_last_visible = Some(visible);
                self.caret_blink_redraw_pending = true;
                if let Some(core) = self.core.as_ref() {
                    core.borrow_mut().tree_mut().mark_dirty();
                }
                due = true;
            }
            let next = next_caret_blink_deadline(self.caret_blink_anchor, elapsed);
            deadline = Some(deadline.map_or(next, |other| other.min(next)));
        } else {
            self.caret_blink_last_visible = None;
        }
        let due = due || deadline.is_some_and(|at| at <= now);
        (due, deadline.filter(|&at| at > now))
    }

    /// `about_to_wait`'s actual logic, factored out so it's callable from
    /// a unit test without a live `ActiveEventLoop` (which can't be
    /// constructed outside a running winit event loop) — `about_to_wait`
    /// itself never reads its `_event_loop` parameter beyond the
    /// `set_control_flow` call this method's return value feeds, so
    /// delegating costs nothing. See [`WgpuApp::redraw_requested`]'s doc
    /// for why this tick also doubles as that flag's sole consumer.
    ///
    /// Returns the earliest pending wake. Only a change of blink phase
    /// sets `caret_blink_redraw_pending`, even when other timers fire.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_about_to_wait_tick(&mut self) -> Option<std::time::Instant> {
        self.bind_interaction();
        if self.surface_suspended || self.surface_zero_sized {
            return None;
        }
        #[cfg(feature = "slug")]
        self.apply_font_preference();
        self.apply_contrast_preference();
        self.flush_native_text_field_ime();
        self.frame_counter = self.frame_counter.saturating_add(1);
        // #459 review follow-up: drains unconditionally (not folded into
        // the `||` chain below as a lazily-evaluated operand) so a
        // genuinely deferred clipboard callback's restart is never
        // delayed an extra tick purely because `resize_redraw_pump_armed`
        // or `redraw_requested` already short-circuited past it.
        let blink_restarted_from_clipboard = self.drain_pending_caret_blink_restart();
        let now = self.clock.now();
        let animation_changed = !self.surface_occluded
            && self.retry_deadline().is_none()
            && self.animations.tick(&mut self.scene, now);
        if animation_changed {
            self.skipped_frames.changed();
        }
        if self.take_scheduled_redraw(now)
            || animation_changed
            || (self.focus_ring_fade_in_progress() && !self.skipped_frames.waiting())
            || blink_restarted_from_clipboard
        {
            self.redraw_window();
        }
        // #582: ticked unconditionally, before the caret-blink early
        // return just below — a hover card's or preview's delay has
        // nothing to do with whether a text field happens to be focused,
        // so it must never be skipped by that return.
        let (hover_changed, hover_deadline) = self.update_timed_surfaces(now);
        if self.refresh_toasts(now) || hover_changed {
            self.rebuild_scene_from_tree();
            self.redraw_window();
        }

        let focused = self
            .core
            .as_ref()
            .is_some_and(|core| core.borrow().tree().focused_text_field().is_some());
        let next_deadline = hover_deadline
            .into_iter()
            .chain(self.toasts.deadline())
            .chain(self.retry_deadline().filter(|_| !self.surface_occluded))
            .chain(
                self.animations
                    .deadline()
                    .filter(|_| !self.surface_occluded && self.retry_deadline().is_none()),
            )
            .min();
        if !focused {
            self.caret_blink_last_visible = None;
            return next_deadline;
        }

        let elapsed = self.caret_blink_elapsed();
        let now_visible = mikui_runtime::animation::caret_visible(elapsed);
        if self.caret_blink_last_visible != Some(now_visible) {
            self.caret_blink_last_visible = Some(now_visible);
            self.caret_blink_redraw_pending = true;
            self.redraw_window();
        }
        let caret_deadline = next_caret_blink_deadline(self.caret_blink_anchor, elapsed);
        Some(next_deadline.map_or(caret_deadline, |deadline| caret_deadline.min(deadline)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Size;

    /// #506 review round 6: `root_backdrop_for_window_state` is the real
    /// wiring `WgpuApp::rebuild_scene_from_tree` actually uses to decide
    /// `WalkOptions::root_backdrop` — a regression here, not a
    /// hand-built `WalkOptions` in `walker.rs`'s own tests, is what would
    /// catch someone flipping this condition (there's no way to exercise
    /// the real winit-owned branch in a headless CI test, since that
    /// needs a live window). #549 review: the claimed color is now the
    /// real clear color, not the fixed `native_clear_color` — `WgpuApp`'s
    /// real `Renderer` clears to it too as of this PR (`Renderer::
    /// clear_color`'s own doc).
    #[test]
    fn root_backdrop_for_window_state_only_claims_the_real_clear_color_with_a_window() {
        let clear_color = crate::types::Color::rgba(0.2, 0.3, 0.4, 0.9);
        assert_eq!(
            root_backdrop_for_window_state(true, clear_color),
            Some(clear_color),
            "the winit-owned path always renders through this app's own Renderer, which \
             really does clear to this exact color every frame"
        );
        assert_eq!(
            root_backdrop_for_window_state(false, clear_color),
            None,
            "with no window, this app can't know what (if anything) actually clears the \
             frame a host-embedding caller or the headless smoke walk ends up with"
        );
    }

    /// #558 vibrancy review round 6 regression: the pre-fix
    /// `root_backdrop_for_window_state` forced its result's alpha to
    /// `1.0` unconditionally, which was correct only because every caller
    /// used to pass an always-opaque `theme.tokens.surface` directly. The
    /// real call site (`rebuild_scene_from_tree`) now passes
    /// `self.clear_color_for_theme()`'s result, which carries alpha `0.0`
    /// whenever vibrancy is armed — this must reach `WalkOptions::
    /// root_backdrop` untouched, not re-forced opaque, or every
    /// `disabled_dim`/`composite_over` call downstream flattens a
    /// disabled control fully opaque over a window that's really showing
    /// the live blur through.
    #[test]
    fn root_backdrop_for_window_state_preserves_a_genuinely_transparent_clear_color() {
        let transparent_clear = crate::types::Color::rgba(0.2, 0.3, 0.4, 0.0);
        assert_eq!(
            root_backdrop_for_window_state(true, transparent_clear),
            Some(transparent_clear),
            "a vibrancy window's real (fully transparent) clear color must reach \
             `WalkOptions::root_backdrop` with its own alpha intact, not re-forced opaque"
        );
    }

    /// Integration guard (#425): `WgpuApp` itself must agree with
    /// `mikui_runtime::animation::caret_visible` at the exact boundaries
    /// `on_about_to_wait_tick`/`rebuild_scene_from_tree` rely on — the
    /// primitive's own duty-cycle math is covered in
    /// `mikui_runtime::animation`'s unit tests; this just confirms nothing
    /// in this crate shadows or diverges from it.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn caret_on_toggles_every_half_period() {
        use mikui_runtime::animation::{caret_visible, CARET_BLINK_HALF_PERIOD_MS};
        use std::time::Duration;

        assert!(
            caret_visible(Duration::from_millis(0)),
            "phase starts visible"
        );
        assert!(
            caret_visible(Duration::from_millis(CARET_BLINK_HALF_PERIOD_MS - 1)),
            "still visible just before the first half-period boundary"
        );
        assert!(
            !caret_visible(Duration::from_millis(CARET_BLINK_HALF_PERIOD_MS)),
            "flips at the first half-period boundary"
        );
        assert!(
            !caret_visible(Duration::from_millis(2 * CARET_BLINK_HALF_PERIOD_MS - 1)),
            "still hidden just before the second boundary"
        );
        assert!(
            caret_visible(Duration::from_millis(2 * CARET_BLINK_HALF_PERIOD_MS)),
            "flips back to visible at the second boundary (one full period)"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn next_caret_blink_deadline_lands_exactly_on_the_next_boundary() {
        use mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS;
        use std::time::Duration;

        let anchor = std::time::Instant::now();
        let elapsed = Duration::from_millis(CARET_BLINK_HALF_PERIOD_MS + 10);
        let deadline = next_caret_blink_deadline(anchor, elapsed);
        assert_eq!(
            deadline,
            anchor + Duration::from_millis(2 * CARET_BLINK_HALF_PERIOD_MS),
            "must land on the next unreached half-period boundary, not the \
             one `elapsed` already passed"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn on_about_to_wait_tick_wakes_only_while_a_text_field_is_focused() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);

        assert!(
            app.on_about_to_wait_tick().is_none(),
            "no field focused: no periodic wakeup armed, preserving idle quiescence"
        );

        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        let deadline = app
            .on_about_to_wait_tick()
            .expect("a focused field must arm a blink wakeup");
        assert!(deadline > std::time::Instant::now());
        assert!(
            app.caret_blink_redraw_pending,
            "the first tick while focused must request a redraw — the \
             phase genuinely transitions from \"not yet observed\" to a \
             real value"
        );

        app.caret_blink_redraw_pending = false;
        assert!(
            app.on_about_to_wait_tick().is_some(),
            "still armed on the very next tick, same focus"
        );
        assert!(
            !app.caret_blink_redraw_pending,
            "a second tick within the same half-period must not \
             re-request a redraw — nothing about the phase changed"
        );
    }

    /// #457: the focus-ring fade's anchor lifecycle — set on gaining focus,
    /// still "in progress" partway through the fade's own duration,
    /// settled (not "in progress") once `FOCUS_RING_FADE_DURATION_MS` has
    /// actually elapsed, and cleared back out on blur with nothing left
    /// to animate.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn focus_ring_fade_in_progress_tracks_the_anchor_through_focus_and_blur() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);

        assert!(
            !app.focus_ring_fade_in_progress(),
            "nothing focused yet: no fade anchored"
        );

        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        assert!(
            app.focus_ring_fade_in_progress(),
            "a freshly-focused field must anchor a fade still in flight, \
             before anything has rebuilt the scene to settle it"
        );

        // `with_app_tree` has no live `state` (no winit window), so
        // `rebuild_scene_from_tree` takes the headless branch: it settles
        // (and clears) the anchor on this very first rebuild regardless of
        // how much wall-clock time has actually elapsed, since no
        // `about_to_wait` tick will ever come along later to finish the
        // fade for real — see that branch's own doc comment.
        app.rebuild_scene_from_tree();
        assert!(
            !app.focus_ring_fade_in_progress(),
            "a headless host settles the fade on its very first rebuild, \
             with no partial frame left to hold onto"
        );

        // Blur, then focus again fresh (a no-change re-focus-click on an
        // already-focused field sets no new anchor), to get a genuine
        // focus transition to blur straight out of again, with no rebuild
        // in between this time.
        app.handle_text_field_focus_click(None);
        app.handle_text_field_focus_click(Some(field));
        assert!(
            app.focus_ring_fade_in_progress(),
            "the fresh re-focus must anchor a new fade"
        );
        app.handle_text_field_focus_click(None);
        assert!(
            !app.focus_ring_fade_in_progress(),
            "blurring clears the anchor directly — no fade-out direction \
             to animate, and no rebuild even needed to see that"
        );
    }

    /// #351 regression: `update_frame` (the host-embedding entry point —
    /// no live winit window, so no `about_to_wait` tick ever drives the
    /// blink) must keep painting a steady caret regardless of the blink
    /// anchor's phase. Before `try_rebuild_scene_from_tree` special-cased
    /// `self.state.is_none()`, this host got whatever `caret_on` happened
    /// to compute from wall-clock time since construction — frozen
    /// wherever it landed, since nothing here ever ticks it again.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_frame_keeps_a_steady_caret_with_no_live_window() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        // Backdate the anchor well into the blink-off half-period.
        app.caret_blink_anchor = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(
                mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS + 250,
            ))
            .expect("backdating under a second never underflows");
        assert!(
            !mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "sanity: the backdated anchor must actually land in the off phase"
        );

        assert!(
            app.update_frame(),
            "a freshly focused, dirty tree must still rebuild"
        );
        let has_caret_quad = app
            .scene()
            .primitives
            .iter()
            .any(|p| matches!(p, crate::types::Primitive::Quad(q) if q.rect.size.width <= 1.5));
        assert!(
            has_caret_quad,
            "update_frame (no live winit window) must paint a steady \
             caret regardless of blink phase — there is no `about_to_wait` \
             driver to ever toggle it back on for this host"
        );
    }

    #[test]
    fn new_holds_initial_scene() {
        let scene = Scene::new(Size::new(640.0, 480.0));
        let app = WgpuApp::new(scene);
        assert_eq!(app.scene().viewport, Size::new(640.0, 480.0));
        assert!(app.core().is_none(), "scene-only constructor has no core");
    }

    #[test]
    fn texture_registration_is_unavailable_before_resumed_creates_a_renderer() {
        // #196: `renderer()`/`register_texture` are `None`/no-op until
        // winit's `resumed` event has actually created the live
        // `Renderer` — this test exercises the only part of that contract
        // reachable without a real window (a unit test cannot drive a
        // winit event loop); the registration logic itself is exercised
        // on real GPU hardware by `render::image_gpu`.
        let mut app = WgpuApp::new(Scene::new(Size::new(640.0, 480.0)));
        assert!(app.renderer().is_none());

        let device_descriptor = crate::render::device_descriptor();
        let instance = wgpu::Instance::default();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()));
        let Ok(adapter) = adapter else {
            eprintln!("skipping: no GPU adapter available in this test environment");
            return;
        };
        let Ok((device, _queue)) = pollster::block_on(adapter.request_device(&device_descriptor))
        else {
            return;
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        assert!(
            app.register_texture(&view).is_none(),
            "registering against a renderer-less app must return None, not panic"
        );
        app.unregister_texture(mikui_runtime::TextureHandle(1)); // must not panic either
    }

    #[test]
    fn set_scene_replaces_held_scene() {
        let mut app = WgpuApp::new(Scene::new(Size::new(100.0, 100.0)));
        app.set_scene(Scene::new(Size::new(200.0, 200.0)));
        assert_eq!(app.scene().viewport, Size::new(200.0, 200.0));
    }

    #[test]
    fn with_app_tree_attaches_core_and_registry() {
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let app = WgpuApp::with_app_tree(core, registry);
        assert!(app.core().is_some());
        assert!(app.registry().is_some());
    }

    #[test]
    fn with_app_tree_and_text_system_retains_supplied_system() {
        use mikui_text::CompositeTextSystem;
        // #66: a declarative app handed a custom/composite text system must keep
        // it — never silently swap in the bitmap default.
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let ts: Arc<dyn TextSystem> = Arc::new(CompositeTextSystem::new());
        let app = WgpuApp::with_app_tree_and_text_system(core, registry, Arc::clone(&ts));
        assert!(app.core().is_some(), "still a declarative-path app");
        assert!(
            Arc::ptr_eq(app.text_system(), &ts),
            "the supplied text system is retained, not replaced by the bitmap default"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn logical_viewport_handles_integer_scale_factor() {
        // Retina 2× display: 1600×1200 physical → 800×600 logical (#97).
        let viewport = logical_viewport_from_physical_size(
            crate::platform::PhysicalSize::new(1600, 1200),
            2.0,
        );
        assert_eq!(viewport.width, 800.0);
        assert_eq!(viewport.height, 600.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn logical_viewport_handles_fractional_scale_factor() {
        // Fractional scale (1.5×) is preserved, not rounded (Codex Q8):
        // 1200×900 physical → 800×600 logical.
        let viewport =
            logical_viewport_from_physical_size(crate::platform::PhysicalSize::new(1200, 900), 1.5);
        assert_eq!(viewport.width, 800.0);
        assert_eq!(viewport.height, 600.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn raw_scene_survives_resize() {
        use crate::types::{Color, CornerRadii, Point, Primitive, Quad, Rect};

        // with_scene mode (core is None): the user's primitives must
        // outlive a resize — only the viewport updates in place (#93).
        let mut scene = Scene::new(Size::new(800.0, 600.0));
        scene.push(Primitive::Quad(Quad {
            rect: Rect::new(Point::new(200.0, 150.0), Size::new(400.0, 300.0)),
            fill: Color::rgba(0.42, 0.66, 0.84, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        }));
        let mut app = WgpuApp::new(scene);
        app.resize_scene_viewport(Size::new(1024.0, 768.0));

        assert_eq!(
            app.scene().primitives.len(),
            1,
            "raw-scene primitives must survive resize"
        );
        assert_eq!(
            app.scene().viewport,
            Size::new(1024.0, 768.0),
            "viewport must update in place on resize"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn declarative_resize_rebuilds_from_tree() {
        use mikui_core::components::{Mikui as CoreMikui, Text};
        use mikui_runtime::TextVariant;

        // AppTree mode (core is Some): a resize wipes the projected scene
        // and eagerly rebuilds it from the tree against the new viewport.
        let core = CoreMikui::new().child(Text::new("hi").variant(TextVariant::Heading1));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.resize_scene_viewport(Size::new(1024.0, 768.0));

        let has_text = app
            .scene()
            .primitives
            .iter()
            .any(|p| matches!(p, crate::types::Primitive::Text(_)));
        assert!(has_text, "resize must rebuild the tree-projected scene");
        assert_eq!(
            app.scene().viewport,
            Size::new(1024.0, 768.0),
            "rebuilt scene must adopt the new viewport"
        );
    }

    // ---- #179: resolution, HiDPI, live resize, UI-scale setting ----

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn logical_viewport_round_trips_across_the_acceptance_size_matrix() {
        // The #179 acceptance criteria name a size list (handheld,
        // small-desktop, wide-desktop) and 1x/2x/3x HiDPI scale factors.
        // The ~390x844 phone-portrait size is deliberately excluded — the
        // issue itself ties it to the WASM/mobile gate tracked separately
        // as #180, out of scope here.
        let logical_sizes = [(1280.0_f32, 800.0_f32), (1280.0, 720.0), (3440.0, 1440.0)];
        let scale_factors = [1.0_f64, 2.0, 3.0];
        for (width, height) in logical_sizes {
            for scale in scale_factors {
                let physical = crate::platform::PhysicalSize::new(
                    (width as f64 * scale).round() as u32,
                    (height as f64 * scale).round() as u32,
                );
                let viewport = logical_viewport_from_physical_size(physical, scale);
                assert!(
                    (viewport.width - width).abs() < 0.01,
                    "width mismatch at {width}x{height} @ {scale}x: got {}",
                    viewport.width
                );
                assert!(
                    (viewport.height - height).abs() < 0.01,
                    "height mismatch at {width}x{height} @ {scale}x: got {}",
                    viewport.height
                );
            }
        }
    }

    #[test]
    fn ui_scale_defaults_to_one() {
        let app = WgpuApp::new(Scene::new(Size::new(100.0, 100.0)));
        assert_eq!(app.ui_scale(), 1.0);
    }

    #[test]
    fn set_ui_scale_clamps_and_rejects_non_finite_input() {
        let mut app = WgpuApp::new(Scene::new(Size::new(100.0, 100.0)));
        app.set_ui_scale(f32::NAN);
        assert_eq!(app.ui_scale(), 1.0, "a non-finite value must be ignored");
        app.set_ui_scale(100.0);
        assert_eq!(
            app.ui_scale(),
            MAX_UI_SCALE,
            "must clamp to the upper bound"
        );
        app.set_ui_scale(0.0);
        assert_eq!(
            app.ui_scale(),
            MIN_UI_SCALE,
            "must clamp to the lower bound"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_ui_scale_is_a_no_op_for_the_current_value() {
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.set_surface_size(1600, 1200, 1.0);
        assert!(app.update_frame(), "the surface-size push must be observed");
        assert!(
            !app.update_frame(),
            "the tree is clean immediately after a rebuild"
        );

        app.set_ui_scale(1.0);

        assert!(
            !app.update_frame(),
            "re-setting the already-active ui_scale must not force a redundant rebuild"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_surface_size_rebuilds_the_declarative_scene_with_no_stale_frame() {
        // #179 acceptance #2, for the host-embedding path specifically:
        // before this method existed, a host driving `WgpuApp` through
        // `update_frame()` (no winit window of its own) had no way at all
        // to tell it about a resize.
        //
        // Deliberately asserts through `update_frame()`'s return value, not
        // by peeking at `scene()` directly: that return value is the only
        // signal #177's contract tells a host to act on, and an earlier
        // revision of this method rebuilt eagerly inside `set_surface_size`
        // itself — which cleared the dirty bit before the host's next
        // `update_frame()` call could ever observe it.
        use mikui_core::components::{Mikui as CoreMikui, Text};
        use mikui_runtime::TextVariant;

        let core = CoreMikui::new().child(Text::new("hi").variant(TextVariant::Heading1));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);

        app.set_surface_size(1600, 1200, 2.0);
        assert!(
            app.update_frame(),
            "update_frame() must report the rebuild the host is supposed to react to"
        );

        assert_eq!(
            app.scene().viewport,
            Size::new(800.0, 600.0),
            "surface size / scale_factor must produce the logical viewport"
        );
        let has_text = app
            .scene()
            .primitives
            .iter()
            .any(|p| matches!(p, crate::types::Primitive::Text(_)));
        assert!(
            has_text,
            "the scene already reflects the tree at the new surface size — no stale frame"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_surface_size_ignores_a_zero_sized_update() {
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let before = app.scene().viewport;

        app.set_surface_size(0, 600, 1.0);

        assert_eq!(
            app.scene().viewport,
            before,
            "a zero-sized (minimized/occluded) surface report must be ignored"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_ui_scale_shrinks_the_logical_viewport_for_an_embedded_host() {
        // The core of #179's UI-scale feature: it folds into the same
        // logical viewport the OS HiDPI scale factor does, so every
        // primitive the walker (and any custom WgpuRenderable) emits
        // scales uniformly on screen — not just text, and with no
        // widget-level code change anywhere.
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.set_surface_size(1600, 1200, 1.0);
        assert!(app.update_frame());
        assert_eq!(app.scene().viewport, Size::new(1600.0, 1200.0));

        app.set_ui_scale(2.0);

        assert!(
            app.update_frame(),
            "a ui_scale change must be observable through update_frame(), \
             not just by peeking at scene() directly"
        );
        assert_eq!(
            app.scene().viewport,
            Size::new(800.0, 600.0),
            "doubling ui_scale must halve the logical viewport, magnifying \
             every primitive 2x on screen for a fixed physical surface size"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_ui_scale_without_a_known_surface_size_is_a_no_op_on_the_viewport() {
        // Neither a winit window nor a prior `set_surface_size` call exists
        // yet — there is nothing to re-sync against, so the
        // construction-time default viewport must stand untouched.
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let before = app.scene().viewport;

        app.set_ui_scale(2.0);

        assert_eq!(app.scene().viewport, before);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_ui_scale_marks_a_redraw_needed() {
        // Review follow-up (#179): `set_ui_scale` rebuilds `self.scene`
        // but, before this flag existed, nothing scheduled a repaint — on
        // an idle window the previous frame stayed on screen indefinitely
        // while hit-testing had already moved on to the new coordinates.
        // `about_to_wait` is the only consumer of this flag (it has no
        // `self` dependency other than plain data, so it's assertable
        // here without a live winit window — see `arm_resize_redraw_pump`'s
        // own tests for the same pattern on the sibling resize-jerk pump).
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(
            !app.redraw_requested,
            "must start false — nothing has changed yet"
        );

        app.set_ui_scale(2.0);

        assert!(
            app.redraw_requested,
            "a real ui_scale change must mark a redraw needed"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_ui_scale_no_op_does_not_mark_a_redraw_needed() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));

        app.set_ui_scale(1.0); // already the default — a no-op

        assert!(
            !app.redraw_requested,
            "re-setting the already-active ui_scale must not spuriously \
             request a redraw"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn about_to_wait_consumes_the_redraw_requested_flag() {
        // Calls `on_about_to_wait_tick` directly — the real `about_to_wait`
        // (the `ApplicationHandler` trait method) needs a live
        // `&ActiveEventLoop`, which can't be constructed outside a
        // running winit event loop, but it never reads that parameter;
        // `on_about_to_wait_tick` is the same logic with that
        // winit-specific plumbing factored out. `state` is `None` in this
        // construction, so the actual `request_redraw()` call is skipped,
        // same as every other test in this module — only the flag's
        // one-shot consumption and the frame counter are asserted.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.request_redraw();
        app.request_redraw();
        let before_frame_counter = app.frame_counter;

        let _ = app.on_about_to_wait_tick();

        assert!(
            !app.redraw_requested,
            "the flag must be a one-shot ask, cleared after being observed"
        );
        assert_eq!(
            app.frame_counter,
            before_frame_counter + 1,
            "about_to_wait must still advance the frame counter (#101)"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_ui_scale_keeps_hit_testing_aligned_with_the_scaled_layout() {
        // #179: the viewport divides by `scale_factor * ui_scale`, so
        // hit-testing must divide a latched cursor position by that same
        // combined factor (`WgpuApp::cursor_scale_factor`, the exact
        // method `WindowEvent::MouseInput` calls) or clicks silently drift
        // the moment `ui_scale != 1.0`.
        use crate::types::Point;
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Button::new("Go"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.set_surface_size(1600, 1200, 1.0);
        app.set_ui_scale(2.0);
        assert!(app.update_frame());

        let hit = app
            .hit_tests
            .first()
            .expect("the button must produce a hit-test entry")
            .clone();
        let logical_center = Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );

        // The physical cursor position a real `CursorMoved` would carry
        // for a click on the button's center, at the combined factor the
        // layout was produced against (`cursor_scale_factor()` — no
        // window here, so its OS component is the 1.0 fallback; `ui_scale`
        // is the only thing distinguishing it from a bare OS factor).
        let effective = app.cursor_scale_factor();
        let physical = (
            logical_center.x as f64 * effective,
            logical_center.y as f64 * effective,
        );

        app.pointer.update_cursor_raw(physical.0, physical.1);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .expect("cursor must be latched after update_cursor_raw");
        app.pointer.on_press(&app.hit_tests, cursor);
        assert_eq!(
            app.pointer.armed(),
            Some(hit.node),
            "a click computed via the same combined scale factor must hit the button"
        );

        // Negative control: dividing the identical physical position by
        // the bare OS factor (1.0) instead of the combined one — what the
        // `MouseInput` handler did before #179 introduced `ui_scale` —
        // must miss. Without this, the assertion above would pass even if
        // `cursor_scale_factor` were reverted to ignore `ui_scale`
        // entirely, since it would just be round-tripping one formula
        // through itself.
        app.pointer.update_cursor_raw(physical.0, physical.1);
        let bare_os_factor_cursor = app
            .pointer
            .cursor_logical(1.0)
            .expect("cursor must be latched after update_cursor_raw");
        app.pointer.on_press(&app.hit_tests, bare_os_factor_cursor);
        assert_ne!(
            app.pointer.armed(),
            Some(hit.node),
            "a click computed via the bare OS factor (ignoring ui_scale) must miss the button"
        );
    }

    /// #294: `update_hovered_node` tracks pointer enter/leave of a
    /// `hover:`-styled `Button` — the method `WindowEvent::CursorMoved`/
    /// `CursorLeft` call, exercised directly here since neither event
    /// variant is reachable without a live window (same constraint
    /// `wheel_scrolls_the_scroll_area_and_a_later_click_lands_on_the_scrolled_button`
    /// documents for `WindowEvent::MouseWheel`).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_hovered_node_tracks_pointer_enter_and_leave() {
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Button::new("Save").class("hover:bg-card"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let hit = app
            .hit_tests
            .first()
            .expect("the button must produce a hit-test entry")
            .clone();

        // Off the button: no hover, nothing changes.
        assert_eq!(app.hovered_node, None);
        assert!(!app.update_hovered_node());

        // Move onto the button.
        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * effective,
            (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * effective,
        );
        assert!(
            app.update_hovered_node(),
            "entering the hover-styled button must report a change"
        );
        assert_eq!(app.hovered_node, Some(hit.node));
        assert!(
            !app.update_hovered_node(),
            "a second check with no cursor motion must report no change"
        );

        // `CursorLeft`'s own handler calls `on_cursor_left`, not `cancel`
        // (#294) — `cancel` alone leaves `cursor_present` true, which
        // would make `update_hovered_node` keep reporting this button
        // hovered forever.
        app.pointer.on_cursor_left();
        assert!(
            app.update_hovered_node(),
            "leaving the window must report a change"
        );
        assert_eq!(app.hovered_node, None);
    }

    /// #382: `update_hovered_node`'s widened filter tracks pointer
    /// enter/leave of a `hover:`-styled `Card`, the same way
    /// `update_hovered_node_tracks_pointer_enter_and_leave` already proves
    /// for `Button` — `mikui-graphics`'s paint walker previously hit-tested
    /// only `Button`/`TextField`, so a `Card` could never even be
    /// `self.hit_tests`' topmost entry, let alone this method's result.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_hovered_node_tracks_a_hover_styled_card() {
        use mikui_core::components::{Card, Mikui as CoreMikui, Text};

        let core = CoreMikui::new().child(
            Card::new()
                .class("hover:bg-accent")
                .child(Text::new("inside")),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let hit = app
            .hit_tests
            .first()
            .expect("the card must produce a hit-test entry (#382)")
            .clone();

        assert_eq!(app.hovered_node, None);
        assert!(!app.update_hovered_node());

        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * effective,
            (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * effective,
        );
        assert!(
            app.update_hovered_node(),
            "entering the hover-styled card must report a change"
        );
        assert_eq!(app.hovered_node, Some(hit.node));

        app.pointer.on_cursor_left();
        assert!(
            app.update_hovered_node(),
            "leaving the window must report a change"
        );
        assert_eq!(app.hovered_node, None);
    }

    /// A shared hover presentation admits a node, a disabled one excepted,
    /// and the change repaints without dirtying the tree.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn hover_presentations_are_admitted_and_repaint_without_dirtying_the_tree() {
        use mikui_core::components::{
            view_input::ViewInput, Accordion, AccordionItem, Mikui as CoreMikui, RadioCards,
        };
        use mikui_style::element::{HoverFill, Paint, Surface};

        let core = CoreMikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("Open me"))
                .item(AccordionItem::new("Closed").disabled(true)),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let at = |app: &mut WgpuApp, hit: &HitTestEntry| {
            let scale = app.cursor_scale_factor();
            app.pointer.update_cursor_raw(
                (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * scale,
                (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * scale,
            );
        };
        let [open, closed] = [app.hit_tests[0].clone(), app.hit_tests[1].clone()];
        assert!(closed.disabled);
        at(&mut app, &closed);
        assert!(!app.update_hovered_node(), "a disabled trigger");

        let rest = app.scene().primitives.len();
        at(&mut app, &open);
        assert!(app.update_hovered_node(), "a trigger");
        assert!(!app.core().unwrap().borrow().tree().is_dirty());
        assert!(app.update_frame(), "the change still repaints");
        assert_eq!(app.scene().primitives.len(), rest + 1, "the underline");
        app.pointer.on_cursor_left();
        assert!(app.update_hovered_node());
        assert!(app.update_frame());
        assert_eq!(app.scene().primitives.len(), rest);

        // A View whose only hover chrome is a `HoverFill`, with its own hit
        // region: a radio card's control.
        let mut core = CoreMikui::new().child(RadioCards::new("plan").option("Pro", "All of it"));
        let control = core
            .tree()
            .nodes()
            .find_map(|node| {
                let input = core.tree().binding::<ViewInput>(node.id)?;
                input.interactive.first().copied()
            })
            .expect("a control");
        core.tree_mut().set_presentation(
            control,
            Surface {
                fill: Paint::Background,
                radius: 0.0,
                stroke: None,
            },
        );
        core.tree_mut()
            .set_presentation(control, HoverFill(Paint::Muted));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let hit = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == control)
            .expect("the View's own hit entry")
            .clone();
        {
            let owner = app.core().unwrap().borrow();
            let node = owner.tree().get(control).unwrap();
            assert!(matches!(node.kind, NodeKind::View(_)));
            assert!(node.resolved.hover.is_none());
        }
        let fills = |app: &WgpuApp| -> Vec<_> {
            use crate::types::Primitive;
            app.scene()
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .collect()
        };
        let rest = fills(&app);
        at(&mut app, &hit);
        assert!(app.update_hovered_node(), "a HoverFill View");
        assert!(app.update_frame());
        assert_ne!(fills(&app), rest, "the hover fill");
        app.pointer.on_cursor_left();
        assert!(app.update_hovered_node());
        assert!(app.update_frame());
        assert_eq!(fills(&app), rest);

        at(&mut app, &hit);
        assert!(app.update_hovered_node());
        {
            let mut owner = app.core().unwrap().borrow_mut();
            let tree = owner.tree_mut();
            let root = tree.root();
            tree.set_presentation(root, mikui_runtime::view_geometry::DisabledScope);
        }
        assert!(app.update_hovered_node(), "a disabled View lets go");
        assert_eq!(app.hovered_node, None);
    }

    /// #382: the other half of the widened filter — a `Card` with *no*
    /// `hover:` class declared must never become [`WgpuApp::hovered_node`],
    /// even while the cursor sits directly over its hit-test entry. A
    /// `Card` has no built-in `active_*` hover fallback the way `Button`
    /// does, so admitting one here would flip `hovered_node`'s *input* on
    /// every plain mouse move over otherwise-unstyled content without ever
    /// changing a painted pixel — exactly the wasted
    /// rebuild the filter exists to avoid.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_hovered_node_ignores_a_card_with_no_hover_class() {
        use mikui_core::components::{Card, Mikui as CoreMikui, Text};

        let core = CoreMikui::new().child(Card::new().child(Text::new("inside")));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let hit = app
            .hit_tests
            .first()
            .expect("the card must produce a hit-test entry (#382)")
            .clone();

        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * effective,
            (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * effective,
        );
        assert!(
            !app.update_hovered_node(),
            "a Card with no hover: class must never report a hover change"
        );
        assert_eq!(app.hovered_node, None);
    }

    /// #294: a hover-styled `Button`'s painted fill must actually flip
    /// when `update_hovered_node` reports a change and the scene rebuilds
    /// — the end-to-end path `WindowEvent::CursorMoved`'s new branch
    /// drives, proven here the same indirect way
    /// `update_hovered_node_tracks_pointer_enter_and_leave` is (no live
    /// window to dispatch a real `CursorMoved` through).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn hover_enter_rebuilds_the_scene_with_the_override_fill() {
        use crate::types::Primitive;
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Button::new("Save").class("hover:bg-card"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let hit = app.hit_tests.first().unwrap().clone();
        let idle_fill = app
            .scene()
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("button must paint a quad");

        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * effective,
            (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * effective,
        );
        assert!(app.update_hovered_node());
        // The change requested a repaint without dirtying the tree, so
        // `update_frame` must still rebuild.
        assert!(app.update_frame());
        let hovered_fill = app
            .scene()
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .unwrap();
        assert_ne!(
            idle_fill, hovered_fill,
            "the rebuilt scene must carry the hover: override, not the stale idle fill"
        );
    }

    /// #366: `update_armed_node` tracks `PointerState::armed` the same way
    /// `update_hovered_node_tracks_pointer_enter_and_leave` (#294) pins
    /// down hover — pressing arms the button, releasing (or leaving the
    /// window) disarms it.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_armed_node_tracks_press_and_release() {
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Button::new("Save"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let hit = app
            .hit_tests
            .first()
            .expect("the button must produce a hit-test entry")
            .clone();

        assert_eq!(app.armed_node, None);
        assert!(!app.update_armed_node());

        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * effective,
            (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * effective,
        );
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .expect("cursor latched");
        app.pointer.on_press(&app.hit_tests, cursor);
        assert!(
            app.update_armed_node(),
            "pressing the button must report a change"
        );
        assert_eq!(app.armed_node, Some(hit.node));
        assert!(
            !app.update_armed_node(),
            "a second check with no pointer-state change must report no change"
        );

        app.pointer.on_release(&app.hit_tests, cursor);
        assert!(
            app.update_armed_node(),
            "releasing must report a change back to unarmed"
        );
        assert_eq!(app.armed_node, None);

        // Re-arm then leave the window without releasing: `on_cursor_left`
        // clears the armed slot too (drag-cancel affordance), and
        // `update_armed_node` must reflect that.
        app.pointer.on_press(&app.hit_tests, cursor);
        assert!(app.update_armed_node());
        app.pointer.on_cursor_left();
        assert!(
            app.update_armed_node(),
            "leaving the window mid-press must report a change"
        );
        assert_eq!(app.armed_node, None);
    }

    /// #445: `update_cursor_icon` resolves `Text` over an enabled
    /// `TextField`, `Pointer` over an enabled, actionable `Button`, and
    /// `Default` over empty space, a disabled `Button`, and a disabled
    /// `TextField` — and resets to `Default` once the cursor leaves the
    /// window, same `cursor_present` guard [`PointerState::hovered`]
    /// itself relies on (#294).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_cursor_icon_reflects_text_field_button_and_disabled_controls() {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField};

        let core = CoreMikui::new()
            .child(Button::new("Save").on_press(|| {}))
            .child(Button::new("Disabled").on_press(|| {}).disabled(true))
            .child(TextField::new("hi"))
            .child(TextField::new("bye").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let hit_for = |app: &WgpuApp, pred: fn(&NodeKind) -> bool| -> HitTestEntry {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let node_id = core_ref
                .tree()
                .nodes()
                .find(|n| pred(&n.kind))
                .expect("fixture must contain this node")
                .id;
            app.hit_tests
                .iter()
                .find(|h| h.node == node_id)
                .expect("the node must produce a hit-test entry")
                .clone()
        };
        let button_hit = hit_for(
            &app,
            |k| matches!(k, NodeKind::Button(b) if b.label == "Save"),
        );
        let disabled_button_hit = hit_for(
            &app,
            |k| matches!(k, NodeKind::Button(b) if b.label == "Disabled"),
        );
        let field_hit = hit_for(&app, |k| matches!(k, NodeKind::TextField(f) if !f.disabled));
        let disabled_field_hit =
            hit_for(&app, |k| matches!(k, NodeKind::TextField(f) if f.disabled));

        let move_to = |app: &mut WgpuApp, hit: &HitTestEntry| {
            let effective = app.cursor_scale_factor();
            app.pointer.update_cursor_raw(
                (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * effective,
                (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * effective,
            );
            app.update_cursor_icon();
        };

        assert_eq!(
            app.current_cursor,
            PointerCursor::Default,
            "no cursor has latched yet"
        );

        move_to(&mut app, &button_hit);
        assert_eq!(app.current_cursor, PointerCursor::Pointer);

        move_to(&mut app, &field_hit);
        assert_eq!(app.current_cursor, PointerCursor::Text);

        move_to(&mut app, &disabled_button_hit);
        assert_eq!(
            app.current_cursor,
            PointerCursor::Default,
            "a disabled button's painted blocker must not read as clickable"
        );

        move_to(&mut app, &disabled_field_hit);
        assert_eq!(
            app.current_cursor,
            PointerCursor::Default,
            "a disabled text field must not show the I-beam"
        );

        // Empty space, far outside every fixture node.
        app.pointer.update_cursor_raw(-100.0, -100.0);
        app.update_cursor_icon();
        assert_eq!(app.current_cursor, PointerCursor::Default);

        move_to(&mut app, &button_hit);
        assert_eq!(app.current_cursor, PointerCursor::Pointer);
        app.pointer.on_cursor_left();
        app.update_cursor_icon();
        assert_eq!(
            app.current_cursor,
            PointerCursor::Default,
            "leaving the window must reset the cursor even mid-hover"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn empty_focus_visits_only_enabled_actions_in_reading_order() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Empty, Icon, IconLabel, Mikui as CoreMikui, Text};

        let plus = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 5v14M5 12h14"/></svg>"#;
        let calls = Rc::new(Cell::new(0));
        let pressed = Rc::clone(&calls);
        let core = CoreMikui::new().child(
            Empty::new("No files")
                .icon(Icon::from_document(
                    mikui_svg::parse_svg(plus).unwrap(),
                    IconLabel::Decorative,
                ))
                .description("Add a file")
                .content(Text::new("Local folder"))
                .action(Button::new("New").on_press(move || pressed.set(pressed.get() + 1)))
                .action(Button::new("Move").disabled(true).on_press(|| panic!()))
                .action(Button::new("Import").on_press(|| {})),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(order.len(), 2);
        {
            let core = app.core().unwrap().borrow();
            for (&id, label) in order.iter().zip(["New", "Import"]) {
                assert!(
                    matches!(&core.tree().get(id).unwrap().kind, NodeKind::Button(b) if b.label == label)
                );
            }
        }
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[0]));
        let enter = PhysicalKey::Code(KeyCode::Enter);
        assert!(app.handle_activation_key(enter, "Enter", true, false));
        assert!(app.handle_activation_key(enter, "Enter", false, false));
        assert_eq!(calls.get(), 1);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[1]));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(order[0]));
    }

    /// #388: [`WgpuApp::focus_order`] must include only enabled, actionable
    /// `Button`s and enabled `TextField`s, in document order — skipping a
    /// disabled button, a button with no `on_press` handler at all (nothing
    /// for Tab to meaningfully stop at), and a disabled `TextField`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn focus_order_lists_enabled_actionable_buttons_and_enabled_text_fields() {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField};

        let core = CoreMikui::new()
            .child(Button::new("Save").on_press(|| {}))
            .child(Button::new("Disabled").on_press(|| {}).disabled(true))
            .child(Button::new("Decorative"))
            .child(TextField::new("hi"))
            .child(TextField::new("bye").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let node_for_label = |label: &str| -> NodeId {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let id = core_ref
                .tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == label))
                .expect("fixture must contain this button")
                .id;
            id
        };
        let save_id = node_for_label("Save");
        let disabled_id = node_for_label("Disabled");
        let decorative_id = node_for_label("Decorative");

        let order = app.focus_order();
        assert_eq!(
            order.len(),
            2,
            "only the enabled, actionable button and the enabled text field \
             belong in the Tab order: {order:?}"
        );
        assert_eq!(order[0], save_id, "document order: the button comes first");
        assert!(
            !order.contains(&disabled_id),
            "a disabled button must never be a Tab stop"
        );
        assert!(
            !order.contains(&decorative_id),
            "a button with no action has nothing for Tab/Enter to fire, so it's not a Tab stop"
        );
    }

    /// #390: a non-empty `ScrollArea` is itself a Tab stop now, positioned
    /// *before* its own children in document order — the `<div
    /// tabindex="0">` convention, not the order `self.layouts` itself
    /// would give (containers push their own `NodeLayout` entry only
    /// after walking their children, see `render_scroll_area`'s doc) — an
    /// empty `ScrollArea` (no children at all) is skipped, same as a
    /// disabled `Button`/`TextField`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn focus_order_lists_a_non_empty_scroll_area_before_its_children_and_skips_an_empty_one() {
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, TextField};

        let core = CoreMikui::new()
            .child(
                ScrollArea::new()
                    .class("h-16")
                    .child(Button::new("Inside").on_press(|| {}))
                    .child(TextField::new("hi")),
            )
            .child(ScrollArea::new().class("h-16"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert_eq!(
            app.scroll_areas.len(),
            2,
            "fixture must produce two ScrollAreas"
        );
        let (non_empty_id, _) = app.scroll_areas[0];
        let (empty_id, _) = app.scroll_areas[1];

        let order = app.focus_order();
        assert_eq!(
            order.len(),
            3,
            "the non-empty ScrollArea plus its button and text field; the \
             empty ScrollArea contributes nothing: {order:?}"
        );
        assert_eq!(
            order[0], non_empty_id,
            "the non-empty ScrollArea must come before its own children"
        );
        assert!(
            !order.contains(&empty_id),
            "a ScrollArea with no children is not a Tab stop"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn failed_windowed_layout_cancels_pending_press_on_retired_button() {
        use crate::platform::KeyCode;
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea};
        use mikui_runtime::{ClassParseError, WindowedRows};
        use std::num::NonZeroU32;

        let row_height = NonZeroU32::new(40).unwrap();
        let mut core = CoreMikui::new().child(
            ScrollArea::windowed(1, row_height, |_| Button::new("Row").on_press(|| {}))
                .class("h-24"),
        );
        let tree = core.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[0];
        let later = tree.push_scroll_area(tree.root(), "h-24").unwrap();
        assert!(tree.install_windowed_rows(
            later,
            WindowedRows {
                count: 0,
                row_height,
            },
            |_, _, _| Err(ClassParseError::UnknownToken("broken row".into())),
        ));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let button = app.focus_order()[1];
        assert!(app.focus_node(button));
        let space = KeyCode::Space.into();
        assert!(app.handle_activation_key(space, " ", true, false));
        let core = app.core().unwrap().clone();
        {
            let mut core = core.borrow_mut();
            assert!(core.tree_mut().set_windowed_count(area, 0));
            assert!(core.tree_mut().set_windowed_count(later, 1));
        }
        assert!(!app.update_frame());
        assert!(core.borrow().tree().get(button).is_none());
        assert_eq!(app.focused_node(), None);
        assert!(app.key_pressed_button.is_none());
        assert!(!app.handle_activation_key(space, " ", false, false));
        assert!(core.borrow_mut().tree_mut().set_windowed_count(later, 0));
        assert!(app.update_frame());
        assert_eq!(app.focused_node(), None);
    }

    #[test]
    fn issue_275_tab_crosses_windowed_rows_in_both_directions() {
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, Text, View};
        use std::num::NonZeroU32;

        let core = CoreMikui::new()
            .child(
                ScrollArea::windowed(80, NonZeroU32::new(32).unwrap(), |index| {
                    let row = View::new();
                    match index {
                        0 | 79 => row.child(Button::new(format!("Row {index}")).on_press(|| {})),
                        15 => row.child(Button::new("Disabled").disabled(true).on_press(|| {})),
                        40 => row.child(Button::new("Hidden").class("hidden").on_press(|| {})),
                        _ => row.child(Text::new("Text only")),
                    }
                })
                .class("h-24"),
            )
            .child(Button::new("Sibling").on_press(|| {}));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let order = app.focus_order();
        let area = order[0];
        let sibling = order[2];
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(area));

        for (reverse, index) in [(false, 0), (false, 79), (true, 0), (false, 79)] {
            assert!(app.apply_tab_press(reverse));
            let core = app.core.as_ref().unwrap().borrow();
            let tree = core.tree();
            let rows = tree.mounted_windowed_rows(area);
            assert!(rows.len() <= 7);
            let row = rows.iter().find(|&&(key, _)| key == index).unwrap().1;
            let view = tree.get(row).unwrap().children[0];
            assert_eq!(app.focused_node, Some(tree.get(view).unwrap().children[0]));
        }

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(sibling));
        assert!(app.apply_tab_press(true));
        assert_ne!(app.focused_node, Some(sibling));
    }

    #[test]
    fn issue_275_tab_skips_renderer_handled_children_and_restores_an_exhausted_gap() {
        use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, Text};
        use mikui_runtime::{ButtonVariant, Node};
        use std::{cell::RefCell, num::NonZeroU32, rc::Rc};

        struct HideChildren(Rc<RefCell<Vec<u64>>>);
        impl WgpuRenderable for HideChildren {
            fn type_name(&self) -> &'static str {
                "hide_children"
            }

            fn render(
                &self,
                _: &Node,
                props: &serde_json::Value,
                _: &mut WgpuRenderCtx<'_>,
            ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
                self.0.borrow_mut().push(props.as_u64().unwrap());
                Ok(WgpuRenderOutcome::ChildrenHandled)
            }
        }

        let mut core = CoreMikui::new()
            .child(ScrollArea::new().class("h-24"))
            .child(Button::new("Sibling").on_press(|| {}));
        let tree = core.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[0];
        let sibling = tree.get(tree.root()).unwrap().children[1];
        let registry = mikui_core::components::LoweringRegistry::with_defaults();
        assert!(tree.install_windowed_rows(
            area,
            mikui_runtime::WindowedRows {
                count: 120,
                row_height: NonZeroU32::new(32).unwrap(),
            },
            move |tree, row, index| {
                let parent = match index {
                    0 | 76 => row,
                    20 | 50 | 108 => tree.push_custom(row, "hide_children", index.into(), "")?,
                    _ => {
                        return registry
                            .lower_boxed(Box::new(Text::new("Text")), tree, row)
                            .map(|_| ())
                    }
                };
                let action = tree.actions_mut().register_local(|_| {});
                tree.push_button(
                    parent,
                    format!("Row {index}"),
                    ButtonVariant::Primary,
                    "",
                    Some(action),
                )?;
                Ok(())
            },
        ));
        assert!(tree.set_windowed_focusable_rows(area, [0, 20, 50, 76, 108]));
        let suppressed = Rc::new(RefCell::new(Vec::new()));
        let mut registry = WgpuRendererRegistry::with_defaults();
        registry.register(HideChildren(Rc::clone(&suppressed)));
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(area));

        let row_button = |app: &WgpuApp, index| {
            let core = app.core.as_ref().unwrap().borrow();
            let tree = core.tree();
            let rows = tree.mounted_windowed_rows(area);
            assert!(rows.len() <= 7);
            let row = rows.iter().find(|&&(key, _)| key == index).unwrap().1;
            tree.get(row).unwrap().children[0]
        };
        for (reverse, index) in [(false, 0), (false, 76), (true, 0), (false, 76)] {
            assert!(app.apply_tab_press(reverse));
            assert_eq!(app.focused_node, Some(row_button(&app, index)));
        }
        let row_76 = row_button(&app, 76);
        let offset = app.scroll_offsets[&area];
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(sibling));
        assert_eq!(app.scroll_offsets[&area], offset);
        assert_eq!(row_button(&app, 76), row_76);
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(row_76));
        assert_eq!(*suppressed.borrow(), [20, 50, 50, 20, 20, 50, 108, 108]);
    }

    /// #388: Tab moves [`WgpuApp::focused_node`] forward through
    /// [`WgpuApp::focus_order`] one entry at a time, wrapping from the
    /// last entry back to the first; Shift+Tab reverses, wrapping from
    /// `None` to the last entry and from the first back to the last —
    /// ordinary browser Tab behavior.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_tab_press_cycles_forward_shift_reverses_and_wraps_at_both_ends() {
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new()
            .child(Button::new("A").on_press(|| {}))
            .child(Button::new("B").on_press(|| {}))
            .child(Button::new("C").on_press(|| {}));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(order.len(), 3, "fixture must produce three Tab stops");

        assert_eq!(app.focused_node, None);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[0]));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[1]));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[2]));
        assert!(
            app.apply_tab_press(false),
            "Tab from the last entry must wrap back to the first"
        );
        assert_eq!(app.focused_node, Some(order[0]));

        assert!(
            app.apply_tab_press(true),
            "Shift+Tab from the first entry must wrap back to the last"
        );
        assert_eq!(app.focused_node, Some(order[2]));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(order[1]));
    }

    /// #388/#312: tabbing onto a `TextField` must focus it for typing —
    /// exactly the same tree-level focus `handle_text_field_focus_click`
    /// grants a click — and tabbing away from it must blur it, so a
    /// field left mid-edit doesn't keep swallowing keys once Tab has
    /// moved on.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_tab_press_focuses_and_blurs_text_fields_like_a_click_would() {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField};

        let core = CoreMikui::new()
            .child(Button::new("A").on_press(|| {}))
            .child(TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(order.len(), 2);
        let text_field_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[0]));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            None,
            "the button must not be treated as a text field focus"
        );

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(text_field_id));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(text_field_id),
            "tabbing onto a TextField must focus it for typing, same as a click"
        );

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[0]));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            None,
            "tabbing away from a focused TextField must blur it"
        );
    }

    /// #581 review round 3 (literal review finding): "Native textareas
    /// cannot receive keyboard focus through Tab." Tab must be able to
    /// land on a `"textarea"` `Custom` node at all (it's a `NodeKind::
    /// Custom`, not `NodeKind::TextField`, so this exercises
    /// `focus_order`'s hit-test-based walked check specifically), must
    /// focus it for typing the same way `handle_text_field_focus_click`'s
    /// own mouse path already does, and clicking it directly — not just
    /// Tab-ing onto it — must track it as the current Tab position so a
    /// *later* Tab press advances from it instead of restarting the
    /// cycle (the review's own second complaint: "Tab after clicking it
    /// restarts traversal instead of advancing from it").
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tab_focuses_a_textarea_for_typing_and_a_click_tracks_it_for_the_next_tab() {
        use mikui_core::components::{Button, Mikui as CoreMikui, Textarea};

        let core = CoreMikui::new()
            .child(Button::new("A").on_press(|| {}))
            .child(Textarea::new("hi"))
            .child(Button::new("B").on_press(|| {}));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(
            order.len(),
            3,
            "the textarea must be a real Tab stop alongside both buttons: {order:?}"
        );
        let (button_a, textarea_id, button_b) = (order[0], order[1], order[2]);

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(button_a));

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(textarea_id));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(textarea_id),
            "tabbing onto a textarea must focus it for typing, same as a click"
        );

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(button_b));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            None,
            "tabbing away from a focused textarea must blur it"
        );

        // Now the click-tracking half: clicking the textarea directly
        // (bypassing Tab) must still set `focused_node`, so the *next*
        // Tab press advances to button B, not back to button A.
        assert!(app.sync_focused_node_on_click(Some(textarea_id)));
        assert_eq!(app.focused_node, Some(textarea_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(
            app.focused_node,
            Some(button_b),
            "Tab after clicking the textarea must advance from it, not \
             restart the cycle from the beginning"
        );
    }

    /// #388: with nothing focusable in the current frame, Tab must be a
    /// pure no-op — no panic on an empty `focus_order`, no spurious
    /// `focused_node` change, no rebuild signal.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_tab_press_is_a_no_op_with_nothing_focusable() {
        use mikui_core::components::{Mikui as CoreMikui, Progress, Text as CoreText};

        let core = CoreMikui::new()
            .child(CoreText::new("hi"))
            .child(Progress::new("Working"))
            .child(Progress::new("Paused").value(25.0).disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert!(!app.apply_tab_press(false));
        assert_eq!(app.focused_node, None);
        assert!(!app.apply_tab_press(true));
        assert_eq!(app.focused_node, None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn filtered_field_relations_project_only_surviving_nodes() {
        use mikui_a11y::{
            native::{HostActions, NativeProjection},
            ReadOnlyRange,
        };
        use mikui_core::components::{
            Checkbox, Field, FieldControl, FieldGroup, FieldSet, Mikui, Progress, RadioGroup,
            Select, TextField, Textarea,
        };
        use mikui_runtime::{AccessRole, FieldSlot, NodeKind};

        for control in [
            FieldControl::from(TextField::new("")),
            Checkbox::new().into(),
            Textarea::default().into(),
            Select::new().option("One").into(),
            RadioGroup::new().option("One").into(),
        ] {
            let field = Field::new("Choice", control)
                .description("Help")
                .errors(["Required"]);
            let core = Mikui::new()
                .child(Progress::new("Upload").value(3.0).max(8.0))
                .child(FieldSet::new("Profile", FieldGroup::new().child(field)).disabled(true));
            let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
                core,
                WgpuRendererRegistry::with_defaults(),
            )));
            let (_, frame) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || app.borrow_mut().set_surface_size(640, 480, 1.0),
            );
            let frame = frame.unwrap();
            let mut app = app.borrow_mut();
            let core = app.core().unwrap().clone();
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let id = tree
                .nodes()
                .find(|n| tree.field_slot(n.id) == Some(FieldSlot::Control))
                .unwrap()
                .id;
            if matches!(tree.get(id).unwrap().kind, NodeKind::TextField(_)) {
                assert!(tree.set_text_field_state(id, "changed", 0, None, "", false));
            }
            let mut access = super::native_accessibility_tree(tree, &frame, tree.root());
            let mut projection = NativeProjection::default();
            let refs = access.field_relations(id).unwrap().clone();
            assert_eq!(refs.described_by.len(), 2);
            let mut subset = super::native_accessibility_tree(tree, &frame, tree.root());
            subset.retain(|n| Some(n.id) != refs.labelled_by && n.id != refs.described_by[0]);
            let native = projection
                .update(&subset, "Profile", None, |_| HostActions::default())
                .unwrap();
            let owner = native.iter().find(|n| n.source == Some(id)).unwrap();
            let upload = native
                .iter()
                .find(|n| n.role == AccessRole::ProgressBar)
                .unwrap();
            assert!(!upload.focusable && upload.actions.is_empty());
            let progress_id = upload.id;
            assert_eq!(
                native.range(progress_id),
                Some(ReadOnlyRange {
                    min: 0.0,
                    max: 8.0,
                    value: Some(3.0)
                })
            );
            assert!(native.range(owner.id).is_none());
            let remaining = native.field_relations(owner.id).unwrap();
            assert!(remaining.invalid && remaining.labelled_by.is_none());
            assert_eq!(remaining.described_by.len(), 1);
            assert_eq!(
                native.get(remaining.described_by[0]).unwrap().source,
                Some(refs.described_by[1])
            );

            // Drop both the control and the progress bar, retaining the group.
            access.retain(|n| {
                frame.frames.get(n.id).is_ok()
                    && tree.get(n.id).is_some_and(|node| {
                        matches!(
                            node.kind,
                            NodeKind::View(_)
                                | NodeKind::Card(_)
                                | NodeKind::ScrollArea(_)
                                | NodeKind::Text(_)
                                | NodeKind::Button(_)
                        )
                    })
            });
            assert!(access.field_relations(id).is_none());
            let native = projection
                .update(&access, "Profile", None, |_| HostActions::default())
                .unwrap();
            assert!(native.range(progress_id).is_none());
            let group = native
                .iter()
                .find(|n| n.source.is_some() && n.name.as_deref() == Some("Profile"))
                .unwrap();
            let legend = native
                .field_relations(group.id)
                .unwrap()
                .labelled_by
                .unwrap();
            assert_eq!(native.get(legend).unwrap().name, group.name);
            drop(core);
            app.update_frame();
            assert!(!app.focus_node(id));
            assert_eq!(app.focused_node(), None);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn retained_fields_reflow_without_changing_names_or_tab_order() {
        use mikui_core::components::{
            Checkbox, Field, FieldGroup, FieldOrientation, FieldSet, Mikui, TextField,
        };
        let fields = FieldGroup::new()
            .child(
                Field::new("Name", TextField::new("").placeholder("Ada"))
                    .orientation(FieldOrientation::Responsive)
                    .description("For display")
                    .errors(["Required", "Try again"]),
            )
            .child(Field::new("Plan", TextField::new("Basic")).disabled(true))
            .child(
                Field::new("Subscribe", Checkbox::new())
                    .orientation(FieldOrientation::Horizontal)
                    .description("Monthly"),
            );
        let core = Mikui::new().child(FieldSet::new("Profile", fields));
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        for width in [720, 260, 720] {
            let (_, snapshot) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    app.borrow_mut().set_surface_size(width, 720, 1.0);
                },
            );
            let app = app.borrow();
            let core = app.core().unwrap().borrow();
            let access =
                mikui_a11y::compute_accessibility_tree(core.tree(), &snapshot.unwrap().layout);
            assert_eq!(
                access.iter().next().unwrap().name.as_deref(),
                Some("Profile")
            );
            let controls = access.iter().filter(|n| n.focusable).collect::<Vec<_>>();
            assert_eq!(controls.len(), 2);
            assert_eq!(app.focus_order(), [controls[0].id, controls[1].id]);
            assert_eq!(controls[0].name.as_deref(), Some("Name"));
            assert_eq!(
                controls[0].description.as_deref(),
                Some("For display Required Try again")
            );
            assert_eq!(controls[1].name.as_deref(), Some("Subscribe"));
            assert_eq!(controls[1].description.as_deref(), Some("Monthly"));
            let label = access
                .iter()
                .find(|n| {
                    n.name.as_deref() == Some("Name")
                        && n.role == mikui_runtime::AccessRole::StaticText
                })
                .unwrap();
            let input = controls[0].bounds;
            if width < 448 {
                assert!(input.origin.y >= label.bounds.origin.y + label.bounds.size.height);
            } else {
                assert!(input.origin.x >= label.bounds.origin.x + label.bounds.size.width);
            }
            for n in access.iter() {
                assert!(
                    n.bounds.origin.x + n.bounds.size.width <= width as f32 + 0.1,
                    "{n:?}"
                );
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn field_controls_keep_keyboard_behavior_and_native_relationships() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_a11y::native::{HostActions, NativeProjection};
        use mikui_core::components::{
            Field, FieldGroup, FieldSet, Mikui, RadioGroup, Select, Textarea,
        };
        use mikui_runtime::AccessRole;

        for width in [180, 640] {
            let group = FieldGroup::new()
                .child(Field::new("Bio", Textarea::new("").placeholder("About")))
                .child(Field::new(
                    "Locked",
                    Select::new().option("EN").disabled(true),
                ))
                .child(
                    Field::new("Language", Select::new().option("EN").option("FR"))
                        .description("For mail")
                        .errors(["Required"]),
                )
                .child(
                    Field::new(
                        "Visibility",
                        RadioGroup::new().option("All").option("Me").selected(0),
                    )
                    .description("Audience")
                    .invalid(true),
                );
            let core = Mikui::new().child(FieldSet::new("Profile", group));
            let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
                core,
                WgpuRendererRegistry::with_defaults(),
            )));
            let (_, frame) = WgpuApp::update_owner_frame(
                &app,
                || {},
                || {
                    app.borrow_mut().set_surface_size(width, 720, 1.0);
                },
            );
            let mut app = app.borrow_mut();
            let core = Rc::clone(app.core().unwrap());
            let access = mikui_a11y::compute_accessibility_tree(
                core.borrow().tree(),
                &frame.unwrap().layout,
            );
            let mut projection = NativeProjection::default();
            let native = projection
                .update(&access, "Profile", None, |_| HostActions {
                    focus: true,
                    press: false,
                })
                .unwrap();
            let mut stops = native.iter().filter(|n| n.focusable);
            for (name, role, description, invalid) in [
                ("Bio", AccessRole::Textarea, None, false),
                (
                    "Language",
                    AccessRole::ComboBox,
                    Some("For mail Required"),
                    true,
                ),
                ("Visibility", AccessRole::RadioGroup, Some("Audience"), true),
            ] {
                let node = stops.next().unwrap();
                assert_eq!(node.role, role);
                assert_eq!(node.name.as_deref(), Some(name));
                assert_eq!(node.description.as_deref(), description);
                let refs = native.field_relations(node.id).unwrap();
                assert_eq!(refs.invalid, invalid);
                assert_eq!(
                    native.get(refs.labelled_by.unwrap()).unwrap().name,
                    node.name
                );
                assert_eq!(
                    refs.described_by.len(),
                    match role {
                        AccessRole::ComboBox => 2,
                        AccessRole::RadioGroup => 1,
                        _ => 0,
                    }
                );
                assert!(refs.described_by.iter().all(|&id| native.get(id).is_some()));
                let rect = node.bounds.unwrap();
                assert!(rect.origin.x + rect.size.width <= width as f32);
                assert!(app.apply_tab_press(false));
                assert_eq!(app.focused_node(), node.source);
                let id = node.source.unwrap();
                if role == AccessRole::Textarea {
                    assert!(
                        app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::KeyX), Some("x"))
                    );
                    assert_eq!(textarea_value(&app, id), "x");
                } else {
                    if role == AccessRole::ComboBox {
                        assert!(app.apply_custom_control_key_down(
                            PhysicalKey::Code(KeyCode::Enter),
                            false
                        ));
                    }
                    assert!(app.apply_custom_control_key_down(
                        PhysicalKey::Code(KeyCode::ArrowDown),
                        false
                    ));
                    if role == AccessRole::ComboBox {
                        assert!(app.apply_custom_control_key_down(
                            PhysicalKey::Code(KeyCode::Enter),
                            false
                        ));
                    }
                    let core = core.borrow();
                    let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
                        panic!()
                    };
                    assert_eq!(props["selected"], 1);
                }
            }
            assert!(stops.next().is_none());
            assert!(native.iter().any(|n| n.role == AccessRole::ComboBox
                && n.disabled
                && !n.focusable
                && n.name.as_deref() == Some("Locked")));
        }
    }

    /// #581 review round 3: `focus_order` must include an enabled
    /// `checkbox`/`radio_group`/`select`/`tabs`/`textarea`, in document
    /// order alongside a `Button`, and must exclude a disabled one of
    /// each — the same `!disabled` bar every existing Tab stop already
    /// clears, via [`is_keyboard_focusable_custom`].
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn focus_order_includes_enabled_new_controls_and_excludes_disabled_ones() {
        use mikui_core::components::{
            Button, Checkbox, Mikui as CoreMikui, RadioGroup, Select, Tabs, Textarea,
        };

        let core = CoreMikui::new()
            .child(Button::new("A").on_press(|| {}))
            .child(Checkbox::new())
            .child(Checkbox::new().disabled(true))
            .child(RadioGroup::new().option("x").option("y"))
            .child(RadioGroup::new().option("x").disabled(true))
            .child(Select::new().option("x").option("y"))
            .child(Select::new().option("x").disabled(true))
            .child(Tabs::new().tab("A", mikui_core::components::View::new()))
            .child(
                Tabs::new()
                    .tab("A", mikui_core::components::View::new())
                    .disabled(true),
            )
            .child(Textarea::new("hi"))
            .child(Textarea::new("hi").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let node_kinds = |app: &WgpuApp, ids: &[NodeId]| -> Vec<String> {
            let core_ref = app.core.as_ref().unwrap().borrow();
            ids.iter()
                .map(|&id| match &core_ref.tree().get(id).unwrap().kind {
                    NodeKind::Button(_) => "button".to_string(),
                    NodeKind::Custom { type_name, .. } => type_name.clone(),
                    other => format!("{other:?}"),
                })
                .collect()
        };
        let order = app.focus_order();
        assert_eq!(
            node_kinds(&app, &order),
            vec![
                "button",
                "checkbox",
                "radio_group",
                "select",
                "tabs",
                "textarea"
            ],
            "every enabled new control must be a Tab stop, in document \
             order, and every disabled one must be skipped: {order:?}"
        );
    }

    /// #581 review round 3: Tab must actually cycle onto each of the
    /// four non-textarea new controls (`checkbox`/`radio_group`/
    /// `select`/`tabs`), setting [`WgpuApp::focused_node`] the same way
    /// it already does for a `Button` — none of these are `NodeKind::
    /// TextField`, so this exercises the `focus_order`/`apply_tab_press`
    /// path specifically for the new `NodeKind::Custom` arm, independent
    /// of the tree-level `focused_text_field` singleton `TextField`/
    /// `textarea` also use.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_tab_press_cycles_onto_each_new_custom_control() {
        use mikui_core::components::{Checkbox, Mikui as CoreMikui, RadioGroup, Select, Tabs};

        let core = CoreMikui::new()
            .child(Checkbox::new())
            .child(RadioGroup::new().option("x").option("y"))
            .child(Select::new().option("x").option("y"))
            .child(Tabs::new().tab("A", mikui_core::components::View::new()));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(order.len(), 4);

        for &expected in &order {
            assert!(app.apply_tab_press(false));
            assert_eq!(app.focused_node, Some(expected));
        }
    }

    /// #581 review round 3 (the literal review finding, generalized):
    /// clicking a new custom control must track it as the current Tab
    /// position — `WgpuApp::sync_focused_node_on_click` — exactly the
    /// bug the review's own textarea repro hit ("Tab after clicking it
    /// restarts traversal instead of advancing from it"), proven here
    /// for `radio_group` specifically (any of the five reaches the same
    /// code path via [`is_keyboard_focusable_custom`]).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_new_custom_control_tracks_it_so_tab_advances_from_it() {
        use mikui_core::components::{Mikui as CoreMikui, RadioGroup};

        let core = CoreMikui::new()
            .child(RadioGroup::new().option("x").option("y"))
            .child(RadioGroup::new().option("x").option("y"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(order.len(), 2);
        let (first, second) = (order[0], order[1]);

        assert!(app.sync_focused_node_on_click(Some(first)));
        assert_eq!(app.focused_node, Some(first));

        assert!(app.apply_tab_press(false));
        assert_eq!(
            app.focused_node,
            Some(second),
            "Tab must advance from the clicked control to the next Tab \
             stop, not restart the cycle from the beginning"
        );
    }

    /// #581 review round 3: a real keyboard Space `KeyDown` on a
    /// Tab-focused `checkbox` must toggle it through
    /// [`WgpuApp::apply_custom_control_key_down`] — the same tree-level
    /// write-back (`mikui_core::components::checkbox::activate`) a mouse
    /// click already dispatches through. A repeat `KeyDown` (held key)
    /// must not toggle it a second time.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn space_key_toggles_a_focused_checkbox_and_ignores_repeats() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Checkbox, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Checkbox::new());
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let checkbox_id = app.focus_order()[0];
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(checkbox_id));

        let is_checked = |app: &WgpuApp| -> bool {
            let core_ref = app.core.as_ref().unwrap().borrow();
            match &core_ref.tree().get(checkbox_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props
                    .get("checked")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                _ => panic!("expected a Custom checkbox node"),
            }
        };
        assert!(!is_checked(&app));

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Space), false));
        assert!(is_checked(&app), "Space must toggle the focused checkbox");

        assert!(
            !app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Space), true),
            "a repeat KeyDown must be ignored outright, not dispatched"
        );
        assert!(
            is_checked(&app),
            "a repeat KeyDown (held Space) must not toggle it again"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn chart_pointer_keyboard_and_signed_geometry_share_the_retained_plot() {
        use crate::platform::{KeyCode, PhysicalKey};
        use crate::types::{Color, Point, Primitive};
        use mikui_core::components::{Chart, Mikui as CoreMikui};
        use mikui_core::headless::{ChartData, ChartKind, ChartSeries};

        let data = ChartData::new(
            ["A", "B", "C"],
            vec![ChartSeries::new("x", "Volume", [255, 0, 0], [1., 0., -3.])],
        )
        .unwrap();
        let core = CoreMikui::new().child(Chart::new("Sales", ChartKind::Bar, data).class("w-64"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(400, 300, 1.);
        assert!(app.update_frame());
        let hit = app.hit_tests[0].clone();
        let plot = hit.rect;
        let bars: Vec<_> = app
            .scene()
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q)
                    if q.fill == Color::rgb(1., 0., 0.) && q.rect.origin.y >= plot.origin.y =>
                {
                    Some(q.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(bars.len(), 2, "zero must stay empty");
        assert_eq!(bars[0].height_end(), bars[1].origin.y);
        assert!((bars[0].size.height * 3. - bars[1].size.height).abs() < 0.001);
        let selected = |app: &WgpuApp| {
            let core = app.core().unwrap().borrow();
            let NodeKind::Custom { props, .. } = &core.tree().get(hit.node).unwrap().kind else {
                panic!()
            };
            props["selected"].as_u64().unwrap()
        };
        app.pointer
            .update_cursor_raw(plot.center().x as f64, plot.center().y as f64);
        assert!(app.update_chart_hover());
        assert!(!app.update_chart_hover());
        assert_eq!(selected(&app), 1);
        assert_eq!(app.focused_node(), None);
        let last = Point::new(plot.width_end() - 1., plot.center().y);
        app.handle_mouse_press(last, std::time::Instant::now());
        app.handle_mouse_release(last);
        assert_eq!(selected(&app), 2);
        assert_eq!(app.focused_node(), Some(hit.node));
        for (key, row) in [
            (KeyCode::Home, 0),
            (KeyCode::ArrowRight, 1),
            (KeyCode::End, 2),
            (KeyCode::ArrowLeft, 1),
        ] {
            assert!(app.apply_custom_control_key_down(PhysicalKey::Code(key), false));
            assert_eq!(selected(&app), row);
        }
        app.set_surface_size(180, 240, 1.);
        app.update_frame();
        assert!(app.hit_tests[0].rect.size.width < plot.size.width);
        assert_eq!(selected(&app), 1);
        assert_eq!(app.focused_node(), Some(hit.node));
    }

    /// #581 review round 3: ArrowRight/ArrowLeft on a Tab-focused
    /// `radio_group` must cycle its selection via
    /// [`WgpuApp::apply_custom_control_key_down`], wrapping at both ends
    /// — mirrors `mikui_core::headless::RadioGroup::handle_key_down`'s
    /// own contract.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arrow_keys_cycle_a_focused_radio_group_wrapping_at_both_ends() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, RadioGroup};

        let core = CoreMikui::new().child(RadioGroup::new().option("x").option("y").option("z"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let radio_id = app.focus_order()[0];
        assert!(app.apply_tab_press(false));

        let selected = |app: &WgpuApp| -> Option<u64> {
            let core_ref = app.core.as_ref().unwrap().borrow();
            match &core_ref.tree().get(radio_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.get("selected").and_then(|v| v.as_u64()),
                _ => panic!("expected a Custom radio_group node"),
            }
        };
        assert_eq!(selected(&app), None);

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowRight), false));
        assert_eq!(selected(&app), Some(0));
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowLeft), false));
        assert_eq!(
            selected(&app),
            Some(2),
            "ArrowLeft from the first option must wrap to the last"
        );
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowRight), false));
        assert_eq!(selected(&app), Some(0));
    }

    /// #581 review round 3: Home/End on a Tab-focused `tabs` bar must
    /// jump to the first/last tab via
    /// [`WgpuApp::apply_custom_control_key_down`] —
    /// `mikui_core::components::tabs` is the one of these four controls
    /// that exposes `select_first`/`select_last` at the tree level (see
    /// that module's own doc), unlike `radio_group`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn home_and_end_keys_jump_a_focused_tabs_bar_to_first_and_last() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, Tabs, View};

        let core = CoreMikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .tab("C", View::new()),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let tabs_id = app.focus_order()[0];
        assert!(app.apply_tab_press(false));

        let selected = |app: &WgpuApp| -> u64 {
            let core_ref = app.core.as_ref().unwrap().borrow();
            match &core_ref.tree().get(tabs_id).unwrap().kind {
                NodeKind::Custom { props, .. } => {
                    props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0)
                }
                _ => panic!("expected a Custom tabs node"),
            }
        };
        assert_eq!(selected(&app), 0);

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::End), false));
        assert_eq!(selected(&app), 2);
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Home), false));
        assert_eq!(selected(&app), 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_select_popup_windows_long_lists_without_moving_siblings() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, Select, SelectOption};

        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let record = seen.clone();
        let core = CoreMikui::new()
            .child(
                Select::native("Number")
                    .group(
                        "Numbers",
                        (0..20).map(|i| SelectOption::new(i.to_string(), i.to_string())),
                    )
                    .on_change(move |i| record.borrow_mut().push(i)),
            )
            .child(Select::native("Sibling").item(SelectOption::new("a", "A")));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(crate::types::Size::new(320., 120.));
        let id = app.focus_order()[0];
        let sibling = app.focus_order()[1];
        let pos = |app: &WgpuApp| app.layouts.iter().find(|l| l.node == sibling).unwrap().rect;
        let before = pos(&app);
        assert!(app.apply_tab_press(false));
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Enter), false));
        let list = |app: &WgpuApp| {
            app.hit_tests
                .iter()
                .filter(|h| h.node == id)
                .find_map(|h| h.value_rect)
                .unwrap()
        };
        let popup = list(&app);
        assert!(app.apply_wheel_at(popup.center(), crate::WheelDelta::Lines(24.)));
        app.rebuild_scene_from_tree();
        assert!(seen.borrow().is_empty());
        assert_eq!(pos(&app), before);
        let popup = list(&app);
        assert!(popup.height_end() <= 120.);
        assert_eq!(popup.size.height, 3. * 28.);
        let last = crate::types::Point::new(popup.center().x, popup.height_end() - 14.);
        app.handle_mouse_press(last, std::time::Instant::now());
        app.handle_mouse_release(last);
        assert_eq!(*seen.borrow(), [19]);
        assert_eq!(pos(&app), before);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_trigger_exposed_under_a_rounded_list_closes_without_selecting() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, Select, SelectOption};

        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = seen.clone();
        let core = CoreMikui::new().child(
            Select::native("Fruit")
                .small(true)
                .placeholder("Choose")
                .item(SelectOption::new("a", "Apple"))
                .on_change(move |i| record.borrow_mut().push(i)),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(crate::types::Size::new(320., 40.));
        let id = app.focus_order()[0];
        assert!(app.apply_tab_press(false));
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Enter), false));
        let popup = app
            .hit_tests
            .iter()
            .filter(|hit| hit.node == id)
            .find_map(|hit| hit.value_rect)
            .unwrap();
        let point = |x, y| crate::types::Point::new(popup.origin.x + x, popup.origin.y + y);
        let edge = point(1.5, 1.5);
        let trigger = crate::pointer::hit_test(&app.hit_tests, edge).unwrap();
        assert_eq!(trigger.node, id);
        assert!(trigger.value_rect.is_none());
        let option = point(5., 5.);
        assert_eq!(
            crate::pointer::hit_test(&app.hit_tests, option)
                .unwrap()
                .value_rect,
            Some(popup)
        );
        app.handle_mouse_press(edge, std::time::Instant::now());
        app.handle_mouse_release(option);
        assert!(app.select_is_open(id));
        app.handle_mouse_press(edge, std::time::Instant::now());
        app.handle_mouse_release(edge);
        assert!(!app.select_is_open(id));
        assert!(seen.borrow().is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_select_requires_matching_enabled_pointer_targets() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, Select, SelectOption};

        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);
        let core = CoreMikui::new().child(
            Select::native("Fruit")
                .small(true)
                .placeholder("Choose")
                .group(
                    "Orchard",
                    [
                        SelectOption::new("a", "Apple"),
                        SelectOption::new("p", "Pear").disabled(true),
                    ],
                )
                .group("Stone fruit", [SelectOption::new("plum", "Plum")])
                .on_change(move |i| record.borrow_mut().push(i)),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let id = app.focus_order()[0];
        assert!(app.apply_tab_press(false));
        let key = |app: &mut WgpuApp, code| {
            assert!(app.apply_custom_control_key_down(PhysicalKey::Code(code), false))
        };
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::End);
        assert!(app.apply_escape_press());
        assert_eq!(app.focused_node, Some(id));
        assert!(seen.borrow().is_empty());
        key(&mut app, KeyCode::ArrowDown);
        let mut hits = app.hit_tests.iter().filter(|hit| hit.node == id);
        let trigger_hit = hits.next().unwrap();
        let popup = hits.next().unwrap();
        let rect = trigger_hit.rect;
        assert_eq!(rect.size.height, 28.);
        assert_eq!(popup.rect.size.height, 5. * 28.);
        assert_eq!(popup.rect.origin.y, rect.height_end());
        assert_eq!(trigger_hit.value_rect, None);
        assert_eq!(popup.value_rect, Some(popup.rect));
        assert_eq!(
            popup.corner_radii,
            crate::types::CornerRadii::all(app.theme.select_list().corner_radius)
        );
        let at_corner =
            |x, y| crate::types::Point::new(popup.rect.origin.x + x, popup.rect.origin.y + y);
        assert!(crate::pointer::hit_test(&app.hit_tests, at_corner(2., 3.)).is_some());
        assert!(crate::pointer::hit_test(&app.hit_tests, at_corner(0.5, 0.5)).is_none());
        let band = |i: i32| {
            crate::types::Point::new(rect.center().x, rect.origin.y + 14.0 + i as f32 * 28.0)
        };
        let trigger = band(0);
        let apple = band(2);
        let pear = band(3);
        let heading = band(4);
        let plum = band(5);
        for (start, end, armed) in [
            (pear, plum, false),
            (heading, plum, false),
            (apple, plum, true),
            (trigger, plum, true),
            (plum, trigger, true),
            (plum, pear, true),
            (pear, pear, false),
            (heading, heading, false),
        ] {
            app.handle_mouse_press(start, std::time::Instant::now());
            assert_eq!(app.pointer.armed(), armed.then_some(id));
            app.handle_mouse_release(end);
            assert!(app.pointer.armed().is_none());
            assert!(app.select_is_open(id));
            assert_eq!(app.focused_node, Some(id));
            assert!(seen.borrow().is_empty());
        }
        app.handle_mouse_press(plum, std::time::Instant::now());
        app.handle_mouse_release(band(6));
        assert!(app.pointer.armed().is_none());
        assert!(!app.select_is_open(id));
        assert!(seen.borrow().is_empty());

        for open in [true, false, true] {
            app.handle_mouse_press(trigger, std::time::Instant::now());
            assert_eq!(app.pointer.armed(), Some(id));
            app.handle_mouse_release(trigger);
            assert_eq!(app.select_is_open(id), open);
            assert!(seen.borrow().is_empty());
        }
        app.handle_mouse_press(plum, std::time::Instant::now());
        assert!(seen.borrow().is_empty());
        app.handle_mouse_release(plum);
        assert!(!app.select_is_open(id));
        assert_eq!(*seen.borrow(), [2]);
        assert_eq!(app.focused_node, Some(id));
    }

    /// #581 review round 3: a focused, closed `select` opens on
    /// ArrowDown (highlighting, not confirming); a focused, open one
    /// commits the live highlight on Enter; Escape closes an open one
    /// via [`WgpuApp::apply_escape_press`]'s own
    /// [`WgpuApp::close_focused_open_select`] — mirrors
    /// `mikui_core::headless::Select::handle_key_down`'s own contract.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn select_keyboard_dispatch_opens_highlights_confirms_and_escape_closes() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let core = CoreMikui::new().child(Select::new().option("x").option("y").option("z"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let select_id = app.focus_order()[0];
        assert!(app.apply_tab_press(false));

        let props_of = |app: &WgpuApp| -> serde_json::Value {
            let core_ref = app.core.as_ref().unwrap().borrow();
            match &core_ref.tree().get(select_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.clone(),
                _ => panic!("expected a Custom select node"),
            }
        };
        let is_open =
            |p: &serde_json::Value| p.get("open").and_then(|v| v.as_bool()).unwrap_or(false);

        assert!(!is_open(&props_of(&app)));
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        assert!(
            is_open(&props_of(&app)),
            "ArrowDown on a closed, focused select must open it"
        );
        let highlighted = props_of(&app).get("highlighted").and_then(|v| v.as_u64());

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        assert_eq!(
            props_of(&app).get("highlighted").and_then(|v| v.as_u64()),
            highlighted.map(|h| h + 1),
            "ArrowDown on an already-open select must move the highlight, not reopen it"
        );

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Enter), false));
        let committed_selected = props_of(&app).get("selected").and_then(|v| v.as_u64());
        assert_eq!(
            committed_selected,
            props_of(&app).get("highlighted").and_then(|v| v.as_u64()),
            "Enter while open must commit the live highlight"
        );
        assert!(
            !is_open(&props_of(&app)),
            "Enter must close the list once it confirms"
        );

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        assert!(is_open(&props_of(&app)));
        assert!(app.apply_escape_press());
        assert!(
            !is_open(&props_of(&app)),
            "Escape must close an open select without changing its selection"
        );
        assert_eq!(
            props_of(&app).get("selected").and_then(|v| v.as_u64()),
            committed_selected,
            "Escape must not commit the highlight — selection stays whatever Enter last committed"
        );
    }

    /// #581 review round 7: "WebGPU Select stays expanded when focus
    /// moves away. Open the first of two Selects, press Tab, then open
    /// the second. Both lists remain expanded, and Escape closes only
    /// the second because dismissal uses the current focus." Opens the
    /// first of two `Select`s, Tabs to the second without ever pressing
    /// Escape, and opens the second too — [`WgpuApp::set_focused_node`]
    /// (which [`WgpuApp::apply_tab_press`] now goes through) must have
    /// closed the first one the moment focus left it, without
    /// committing its live highlight, exactly as Escape itself would
    /// have.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tabbing_away_from_an_open_select_closes_it_without_committing_its_highlight() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let core = CoreMikui::new()
            .child(Select::new().option("x").option("y").option("z"))
            .child(Select::new().option("p").option("q").option("r"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        let first_id = order[0];
        let second_id = order[1];

        let props_of = |app: &WgpuApp, id: NodeId| -> serde_json::Value {
            let core_ref = app.core.as_ref().unwrap().borrow();
            match &core_ref.tree().get(id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.clone(),
                _ => panic!("expected a Custom select node"),
            }
        };
        let is_open =
            |p: &serde_json::Value| p.get("open").and_then(|v| v.as_bool()).unwrap_or(false);

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(first_id));
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        assert!(
            is_open(&props_of(&app, first_id)),
            "fixture precondition: the first select is open"
        );
        // A second ArrowDown actually moves the highlight away from the
        // selection -- same reason the round 6 canvas test needs one too
        // (opening only sets `highlighted == selected`).
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        let first_selected_before = props_of(&app, first_id)
            .get("selected")
            .and_then(|v| v.as_u64());
        let first_highlighted_before = props_of(&app, first_id)
            .get("highlighted")
            .and_then(|v| v.as_u64());
        assert_ne!(
            first_highlighted_before, first_selected_before,
            "sanity: the second ArrowDown must have moved the highlight"
        );

        assert!(app.apply_tab_press(false));
        assert_eq!(
            app.focused_node,
            Some(second_id),
            "fixture precondition: Tab moved focus to the second select"
        );
        assert!(
            !is_open(&props_of(&app, first_id)),
            "leaving the first select via Tab must close it, the same way Escape would"
        );
        assert_eq!(
            props_of(&app, first_id)
                .get("selected")
                .and_then(|v| v.as_u64()),
            first_selected_before,
            "closing it on focus-away must not commit its live highlight"
        );

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        assert!(
            is_open(&props_of(&app, second_id)),
            "the second select must still open normally once focused"
        );
        assert!(
            !is_open(&props_of(&app, first_id)),
            "opening the second select must not reopen the first"
        );
    }

    /// #588: Tab-focusing a `Button`, then a real Enter `KeyDown` +
    /// `KeyUp`, must fire its `on_press` exactly once — on the `KeyUp`,
    /// not the `KeyDown` (mirrors the mouse's press-to-arm contract: the
    /// visual arms on press, the action fires on release) — and arm the
    /// pressed visual (`armed_node`) in between.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn handle_activation_key_fires_on_key_up_not_key_down() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new().child(Button::new("Save").on_press(move || {
            clicks_in.set(clicks_in.get() + 1);
        }));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let button_id = app.focused_node.expect("the button must be focused");
        let enter = PhysicalKey::Code(KeyCode::Enter);

        assert!(
            app.handle_activation_key(enter, "Enter", true, false),
            "KeyDown must arm the pressed visual"
        );
        assert_eq!(app.armed_node, Some(button_id));
        assert_eq!(clicks.get(), 0, "KeyDown alone must not fire yet");

        assert!(
            app.handle_activation_key(enter, "Enter", false, false),
            "KeyUp must report a change (both the fire and the unarm)"
        );
        assert_eq!(clicks.get(), 1, "KeyUp must fire the action exactly once");
        assert_eq!(app.armed_node, None, "KeyUp must clear the pressed visual");
    }

    /// #588: a disabled `Button`, or one with no `on_press` at all, never
    /// activates. Neither is ever a real Tab stop — `WgpuApp::focus_order`'s
    /// own actionable-button bar (`#388`) excludes both — so this directly
    /// sets `focused_node` to each one in turn (defense in depth:
    /// `handle_activation_key` must not assume only `focus_order` can ever
    /// land a `NodeId` there).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn handle_activation_key_never_fires_a_disabled_or_handlerless_button() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new()
            .child(Button::new("Disabled").on_press(|| {}).disabled(true))
            .child(Button::new("No handler"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert_eq!(
            app.focus_order(),
            Vec::new(),
            "neither fixture button should be a real Tab stop"
        );

        let (disabled_id, no_handler_id) = {
            let core = Rc::clone(app.core.as_ref().unwrap());
            let core_ref = core.borrow();
            let tree = core_ref.tree();
            let children = &tree.get(tree.root()).unwrap().children;
            (children[0], children[1])
        };
        let enter = PhysicalKey::Code(KeyCode::Enter);

        app.focused_node = Some(disabled_id);
        assert!(!app.handle_activation_key(enter, "Enter", true, false));
        assert!(app.key_pressed_button.is_none());

        app.focused_node = Some(no_handler_id);
        assert!(!app.handle_activation_key(enter, "Enter", true, false));
        assert!(app.key_pressed_button.is_none());
    }

    /// #588: `Tab` moving focus away from a keyboard-armed `Button` must
    /// cancel the pending press — the eventual `KeyUp` for the key that's
    /// still physically held must not fire the button focus has since
    /// left, exactly like a mouse release landing on a different node than
    /// the one its press armed ([`crate::pointer::PointerState::on_release`]).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tab_away_mid_hold_cancels_the_pending_activation() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new()
            .child(Button::new("A").on_press(move || clicks_in.set(clicks_in.get() + 1)))
            .child(Button::new("B").on_press(|| {}));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let button_a = app.focused_node.expect("button A must be focused");
        let space = PhysicalKey::Code(KeyCode::Space);

        assert!(app.handle_activation_key(space, " ", true, false));
        assert_eq!(
            app.key_pressed_button.as_ref().map(|&(id, _, _)| id),
            Some(button_a)
        );

        assert!(
            app.apply_tab_press(false),
            "Tab must move focus to button B"
        );
        assert!(
            app.key_pressed_button.is_none(),
            "Tab must cancel the pending keyboard press"
        );

        // The physical Space key is still held down in this scenario;
        // its `KeyUp` arrives after focus has already moved on.
        app.handle_activation_key(space, " ", false, false);
        assert_eq!(
            clicks.get(),
            0,
            "button A must not fire once Tab moved focus away"
        );
    }

    /// #588: Escape cancels a held keyboard activation press the same way
    /// it already cancels a mouse press — the `KeyUp` that eventually
    /// arrives for the still-physically-held key must not fire.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn escape_cancels_a_pending_keyboard_activation() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new()
            .child(Button::new("Save").on_press(move || clicks_in.set(clicks_in.get() + 1)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let enter = PhysicalKey::Code(KeyCode::Enter);

        assert!(app.handle_activation_key(enter, "Enter", true, false));
        assert!(app.key_pressed_button.is_some());

        assert!(
            app.apply_escape_press(),
            "Escape must report a change — the pressed visual unarms"
        );
        assert!(app.key_pressed_button.is_none());

        app.handle_activation_key(enter, "Enter", false, false);
        assert_eq!(clicks.get(), 0, "Escape must cancel the pending press");
    }

    /// #588: `route_activation_key` must fall through (`None`) for a
    /// focused `TextField` — Space must still type into it as an ordinary
    /// character, never get swallowed as a Button-activation gesture.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn route_activation_key_falls_through_for_a_focused_text_field() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, TextField};

        let core = CoreMikui::new().child(TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        assert!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field()
                .is_some(),
            "fixture must actually focus the TextField"
        );

        assert_eq!(
            app.route_activation_key(PhysicalKey::Code(KeyCode::Space), true, false, false),
            None,
            "Space over a focused TextField must fall through, not be swallowed"
        );
    }

    /// #588: a focused, actionable `Button` is the one case
    /// `route_activation_key` intercepts on `KeyDown`, for each of the
    /// three physical keys that count as this gesture — `Enter` and
    /// `NumpadEnter` both map to the same `"Enter"` string
    /// [`mikui_core::headless::KeyboardInteractable::handle_key_down`] matches on, same as a
    /// real keyboard's main and numpad Enter keys are interchangeable.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn route_activation_key_intercepts_enter_numpad_enter_and_space_for_a_focused_button() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        for code in [KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space] {
            let core = CoreMikui::new().child(Button::new("Save").on_press(|| {}));
            let registry = WgpuRendererRegistry::with_defaults();
            let mut app = WgpuApp::with_app_tree(core, registry);
            assert!(app.update_frame());
            assert!(app.apply_tab_press(false));

            assert_eq!(
                app.route_activation_key(PhysicalKey::Code(code), true, false, false),
                Some(true),
                "{code:?} must arm the focused Button and report a change"
            );
        }
    }

    /// #388: a Tab-focused `Button`'s ring must not linger once the
    /// mouse clicks something else — `focused_node` is keyboard-focus
    /// bookkeeping, and a mouse-driven focus change must clear it the
    /// same way a real `:focus-visible` ring disappears on a mouse
    /// interaction. A click on an enabled `TextField` still tracks it as
    /// the current Tab position (so the next Tab press continues from
    /// there, not from scratch); a click that misses everything clears
    /// it outright.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_elsewhere_clears_a_stale_tab_focus_ring() {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField};

        let core = CoreMikui::new()
            .child(Button::new("A").on_press(|| {}))
            .child(TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        let button_id = order[0];
        let text_field_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(button_id));

        assert!(app.sync_focused_node_on_click(Some(text_field_id)));
        assert_eq!(
            app.focused_node,
            Some(text_field_id),
            "clicking a TextField tracks it as the current Tab position"
        );

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(button_id));
        assert!(app.sync_focused_node_on_click(None));
        assert_eq!(
            app.focused_node, None,
            "clicking empty space clears a stale ring"
        );
    }

    /// #388 review follow-up: `focus_order` must find a real, focusable
    /// button even while it has no hit-test entry at all (`render_scroll_area`
    /// #349 scissors its hit entry out of `self.hit_tests` once it's
    /// scrolled entirely past its `ScrollArea`'s own box — the exact
    /// fixture `wheel_scrolls_the_scroll_area_and_a_later_click_lands_on_the_scrolled_button`
    /// builds) — and Tab landing on it must scroll that `ScrollArea`
    /// toward it, the same way a browser scrolls a newly Tab-focused
    /// control into a scrolled container's view, so the painted ring
    /// `render_button` now emits is never left somewhere nobody can see.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tab_reaches_and_scrolls_into_view_a_button_scrolled_out_of_its_scroll_area() {
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(Button::new("Scrolled").on_press(|| {})),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        assert!(
            app.hit_tests.is_empty(),
            "fixture precondition: the button must start entirely scrolled out of view"
        );

        let order = app.focus_order();
        assert_eq!(
            order.len(),
            2,
            "the ScrollArea itself (#390) is now a Tab stop too, ahead of its \
             scrolled-out-of-view button in document order: {order:?}"
        );
        assert_eq!(
            order[0], scroll_id,
            "document order: ScrollArea before its child"
        );
        let button_id = order[1];

        // First Tab lands on the ScrollArea itself — already fully on
        // screen, nothing to scroll toward.
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(button_id));
        assert!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0,
            "Tab landing on an off-screen control must scroll its ScrollArea toward it"
        );

        // Mirrors the wheel-scroll test's own rebuild step immediately
        // after a successful scroll.
        app.rebuild_scene_from_tree();
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == button_id)
            .expect("the button must be hit-testable once Tab has scrolled it into view")
            .clone();
        assert!(
            hit.rect.origin.y >= scroll_rect.origin.y - 0.01
                && hit.rect.height_end() <= scroll_rect.height_end() + 0.01,
            "the Tab-focused button must land fully inside the ScrollArea's own box: \
             {:?} vs box {:?}",
            hit.rect,
            scroll_rect
        );
    }

    /// #581 review round 5 (literal review finding): "New controls lose
    /// keyboard reachability inside ScrollArea." A `NodeKind::Custom`
    /// control (`Textarea` here; the fix is kind-agnostic — see
    /// `walker.rs`'s `NodeLayout` doc) fully scrolled out of its
    /// `ScrollArea`'s own viewport must still be a real Tab stop (the
    /// review's own repro: "A reproduction with an offscreen Textarea
    /// produced only the ScrollArea's Tab stop"), and once Tab reaches
    /// it, it must actually scroll into view (the review's other half:
    /// "A partially clipped Textarea received focus but did not scroll
    /// into view because `scroll_into_view` requires its missing layout
    /// entry"). Exact mirror of
    /// `tab_reaches_and_scrolls_into_view_a_button_scrolled_out_of_its_scroll_area`
    /// above, but for a `Custom` node, which (pre-fix) got no
    /// `NodeLayout` entry at all — `self.layouts` is what both
    /// `focus_order`'s `walked` filter and `scroll_into_view`'s rect
    /// lookup read, and only `walker.rs`'s own `walk_node_dispatch` can
    /// populate it; nothing in this test (or `app.rs` generally) can
    /// paper over a missing entry there.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn tab_reaches_and_scrolls_into_view_a_textarea_scrolled_out_of_its_scroll_area() {
        use mikui_core::components::{
            Mikui as CoreMikui, ScrollArea, Text as CoreText, Textarea, View,
        };

        // `h-32` (128px), not the button test's own `h-16` (64px): a
        // 3-row `Textarea` (this component's own default) is itself
        // taller than 64px, so it could never land "fully inside" a
        // viewport that short regardless of how far this test scrolls —
        // tall enough to actually contain the textarea once scrolled all
        // the way to it, while still starting fully off-screen below
        // four lines of text.
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(CoreText::new("line five"))
                    .child(CoreText::new("line six"))
                    .child(CoreText::new("line seven"))
                    .child(CoreText::new("line eight"))
                    .child(Textarea::new("hi")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        assert!(
            app.hit_tests.is_empty(),
            "fixture precondition: the textarea must start entirely scrolled out of view"
        );

        let order = app.focus_order();
        assert_eq!(
            order.len(),
            2,
            "the ScrollArea itself is now a Tab stop too, ahead of its \
             scrolled-out-of-view textarea in document order: {order:?}"
        );
        assert_eq!(
            order[0], scroll_id,
            "document order: ScrollArea before its child"
        );
        let textarea_id = order[1];

        // First Tab lands on the ScrollArea itself — already fully on
        // screen, nothing to scroll toward.
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(textarea_id));
        assert!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0,
            "Tab landing on an off-screen textarea must scroll its ScrollArea toward it"
        );

        app.rebuild_scene_from_tree();
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == textarea_id)
            .expect("the textarea must be hit-testable once Tab has scrolled it into view")
            .clone();
        assert!(
            hit.rect.origin.y >= scroll_rect.origin.y - 0.01
                && hit.rect.height_end() <= scroll_rect.height_end() + 0.01,
            "the Tab-focused textarea must land fully inside the ScrollArea's own box: \
             {:?} vs box {:?}",
            hit.rect,
            scroll_rect
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn tab_rescrolls_the_nested_control_back_into_view_across_wrap_around_cycles() {
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        // #388 review follow-up, recast for #390: this originally used a
        // fixture with exactly one focusable control, so every Tab press
        // computed the very same `new_focus` as the one already in
        // `self.focused_node` — the "wrap around to the same node" early
        // return `apply_tab_press` must not let skip `scroll_into_view`.
        // Now that a non-empty `ScrollArea` is itself a Tab stop (#390), a
        // button nested inside one is never the *sole* stop any more — the
        // ScrollArea always joins it as a second, document-order-first
        // stop, so that exact single-entry branch is no longer reachable
        // from this fixture shape. This recasts the same regression in the
        // two-stop shape instead: Tab must still re-scroll the nested
        // button into view every time focus lands back on it, including
        // after a full wrap-around cycle back around through the
        // ScrollArea's own stop — not just the first time.
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(Button::new("Scrolled").on_press(|| {})),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        assert!(
            app.hit_tests.is_empty(),
            "fixture precondition: the button must start entirely scrolled out of view"
        );

        let order = app.focus_order();
        assert_eq!(
            order.len(),
            2,
            "the ScrollArea itself is now a Tab stop too: {order:?}"
        );
        let button_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(button_id));
        assert!(app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0);

        // Scroll the (still-focused) button back out of view without
        // touching focus at all, mirroring an intervening wheel/key scroll.
        app.scroll_offsets.insert(scroll_id, 0.0);
        app.rebuild_scene_from_tree();
        assert!(
            app.hit_tests.is_empty(),
            "fixture precondition: the focused button must be scrolled back out of view"
        );
        assert_eq!(
            app.focused_node,
            Some(button_id),
            "scrolling must not itself change focus"
        );

        // Wrap all the way back around (forward from the last entry lands
        // on the first, the ScrollArea itself) and back onto the button —
        // landing on it a second time must re-scroll it into view just
        // like the first time.
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(
            app.apply_tab_press(false),
            "landing on the nested button again, after a full wrap-around cycle, \
             must still report a change when it re-scrolls the control back into view"
        );
        assert_eq!(app.focused_node, Some(button_id));
        assert!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0,
            "the second visit must re-scroll the ScrollArea just like the first"
        );

        app.rebuild_scene_from_tree();
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == button_id)
            .expect("the button must be hit-testable again once re-scrolled into view")
            .clone();
        assert!(
            hit.rect.origin.y >= scroll_rect.origin.y - 0.01
                && hit.rect.height_end() <= scroll_rect.height_end() + 0.01,
            "the re-focused button must land fully inside the ScrollArea's own box: \
             {:?} vs box {:?}",
            hit.rect,
            scroll_rect
        );
    }

    /// #581 review round 8: "Tabbing away from an open Select can leave
    /// the next focused control offscreen. I reproduced this in native
    /// WGPU with two Selects inside a 128 px ScrollArea. Closing the
    /// first Select moves the second upward, but `scroll_into_view`
    /// uses the layout from before the list collapsed." `apply_tab_press`
    /// (round 7) closes the select focus is leaving via
    /// [`WgpuApp::set_focused_node`] *before* calling
    /// [`WgpuApp::scroll_into_view`] on the newly focused node — but
    /// closing the select changes the open select's own measured
    /// height ([`crate::components::SELECT_OPTION_ROW_HEIGHT_PX`]
    /// per option), which shifts every later sibling's layout position.
    /// Without recomputing layout first, `scroll_into_view` read
    /// `self.layouts` as it stood *while the list was still open* —
    /// computing a scroll target for where the next control used to be,
    /// not where it actually ends up once the list collapses.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tabbing_away_from_an_open_select_rescrolls_against_the_post_close_layout() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Select};

        // `h-32` (128px) matches the review's own repro exactly. Two
        // closed selects (36px trigger each, 72px total) comfortably fit
        // inside it with no scrolling needed at all; the first select
        // open with 3 options grows to 36 + 3*32 = 132px, pushing the
        // second select's trigger down to 132..168 -- past the 128px
        // viewport, needing a scroll. Once the first select closes again
        // (back to 36px), the second select's *real* position is back at
        // 36..72, which needs no scroll at all.
        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("h-32")
                .child(Select::new().option("a").option("b").option("c"))
                .child(Select::new().option("x").option("y").option("z")),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let order = app.focus_order();
        assert_eq!(
            order.len(),
            3,
            "the ScrollArea itself, plus both selects, are all Tab stops: {order:?}"
        );
        let (select1_id, select2_id) = (order[1], order[2]);

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select1_id));
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "fixture precondition: both closed selects fit without scrolling"
        );

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        app.rebuild_scene_from_tree();
        let props_of = |app: &WgpuApp, id: NodeId| -> serde_json::Value {
            let core_ref = app.core.as_ref().unwrap().borrow();
            match &core_ref.tree().get(id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.clone(),
                _ => panic!("expected a Custom select node"),
            }
        };
        assert_eq!(
            props_of(&app, select1_id)
                .get("open")
                .and_then(|v| v.as_bool()),
            Some(true),
            "fixture precondition: the first select is open"
        );

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select2_id));
        assert_eq!(
            props_of(&app, select1_id)
                .get("open")
                .and_then(|v| v.as_bool()),
            Some(false),
            "fixture precondition: leaving the first select via Tab closed it"
        );
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "the second select's *real*, post-close position (36..72) already fits the \
             128px viewport -- scrolling against the stale, still-open layout (where it \
             sat at 132..168) would wrongly scroll down by 40px"
        );

        app.rebuild_scene_from_tree();
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == select2_id)
            .expect("the second select must be hit-testable -- not scrolled out of view")
            .clone();
        assert!(
            hit.rect.origin.y >= scroll_rect.origin.y - 0.01
                && hit.rect.height_end() <= scroll_rect.height_end() + 0.01,
            "the newly focused second select must land fully inside the ScrollArea's own \
             box: {:?} vs box {:?}",
            hit.rect,
            scroll_rect
        );
    }

    /// #581 review round 9: "In a 128 px ScrollArea, opening a three-
    /// option Select and pressing Down twice moves the highlight to a
    /// row spanning 100–132 px even when the trigger starts at the
    /// top... The key handlers update the highlight and redraw without
    /// scrolling it into view, so Enter can commit an option the user
    /// cannot see." Matches the review's own exact numbers: a 36px
    /// trigger plus three 32px option rows means row 0 is 36..68, row 1
    /// is 68..100, row 2 is 100..132 — opening the select (highlight
    /// defaults to the selected option, 0) then pressing `ArrowDown`
    /// twice lands the highlight on row 2, which overruns the 128px
    /// viewport by exactly 4px.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arrow_down_scrolls_the_newly_highlighted_select_option_row_into_view() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Select};

        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("h-32")
                .child(Select::new().option("a").option("b").option("c")),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, _scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let order = app.focus_order();
        assert_eq!(
            order.len(),
            2,
            "the ScrollArea itself, plus the one select, are the only Tab stops: {order:?}"
        );
        let select_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select_id));

        // Open the select -- `Enter` on a closed select opens it,
        // defaulting the highlight to the selected option (0, "a").
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Enter), false));
        app.rebuild_scene_from_tree();
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "fixture precondition: opening the select (highlight on row 0, 36..68) \
             needs no scroll at all"
        );

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        app.rebuild_scene_from_tree();
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "fixture precondition: moving the highlight to row 1 (68..100) still needs \
             no scroll"
        );

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowDown), false));
        app.rebuild_scene_from_tree();
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            6.0,
            "row 2 (100..132 in the ScrollArea's own outer box) overruns its real, \
             border-inset content viewport by 6px (4px of raw overrun plus the \
             ScrollArea's own border inset on each edge, same discrepancy the sibling \
             tabbing_away_from_an_open_select_rescrolls_against_the_post_close_layout \
             test above already documents) -- the second ArrowDown must scroll the \
             ScrollArea down by that much so the newly highlighted row is fully \
             visible, not just the rest of the open list"
        );
    }

    /// #581 review round 10: "Select can open with its highlighted
    /// option clipped in both native wgpu and WebGPU canvas. Put a
    /// three-option Select with the last option selected inside a
    /// ScrollArea with class h-32. Enter and Space open the list
    /// without attempting to scroll. Arrow Up and Arrow Down attempt to
    /// scroll before the layout rebuild, so the closed list's content
    /// height still caps the scroll offset." Unlike the round 9 test
    /// above, this one does *not* call `rebuild_scene_from_tree` itself
    /// between key presses -- the real caller
    /// (`WgpuApp::window_event`'s keyboard handler) only ever rebuilds
    /// *after* `apply_custom_control_key_down` returns, so a fix that
    /// only works when the test's own extra rebuild papers over the
    /// stale geometry would still regress in the field. With "c" (index
    /// 2) selected, opening the select alone -- with no ArrowDown/
    /// ArrowUp at all -- must land the highlighted row 2 (100..132) on
    /// screen inside the 128px viewport, matching the round 9 test's
    /// own geometry.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn opening_a_select_with_its_last_option_selected_scrolls_the_highlight_into_view() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Select};

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                Select::new()
                    .option("a")
                    .option("b")
                    .option("c")
                    .selected(2),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, _scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let order = app.focus_order();
        let select_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select_id));
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "fixture precondition: Tabbing onto the still-closed select needs no scroll"
        );

        // Space on a closed select opens it, defaulting the highlight to
        // the already-selected option (2, "c") -- no ArrowDown/ArrowUp
        // at all, and deliberately no manual `rebuild_scene_from_tree`
        // call here, matching what the real keyboard handler does.
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Space), false));
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            6.0,
            "opening the select must scroll row 2 (100..132) into the 128px viewport \
             by the same 6px the round 9 ArrowDown test needs for the identical row -- \
             even though nothing here ever pressed ArrowDown/ArrowUp, and even though \
             the list's content height only grows to its real, open size as part of \
             this very same key press"
        );
    }

    /// #581 review round 11: "Closing a keyboard-opened Select can leave
    /// its focused trigger entirely offscreen... an eight-option Select
    /// at the top of an h-32 ScrollArea and tall content below it.
    /// Opening the last option scrolls the list into view, but Enter...
    /// leave[s] the trigger above the viewport while it still owns
    /// keyboard focus." Matches the review's own repro shape: the
    /// select sits at the very top of the `ScrollArea`'s content, with
    /// eight lines of text below it giving the area real room to
    /// scroll. Opening the select with its last option pre-selected
    /// scrolls deep into the list (round 10's own fix, still correct);
    /// confirming (`Enter`) then closes it without moving focus away —
    /// nothing scrolled the now-collapsed trigger, sitting at the very
    /// top of content the `ScrollArea` is still scrolled far past, back
    /// into view.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn confirming_a_select_scrolled_deep_into_a_long_list_scrolls_its_trigger_back_into_view() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{
            Mikui as CoreMikui, ScrollArea, Select, Text as CoreText, View,
        };

        let mut select = Select::new();
        for label in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            select = select.option(label);
        }
        select = select.selected(7);

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                View::new()
                    .child(select)
                    .child(CoreText::new("line 1"))
                    .child(CoreText::new("line 2"))
                    .child(CoreText::new("line 3"))
                    .child(CoreText::new("line 4"))
                    .child(CoreText::new("line 5"))
                    .child(CoreText::new("line 6"))
                    .child(CoreText::new("line 7"))
                    .child(CoreText::new("line 8")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, _scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let order = app.focus_order();
        let select_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select_id));

        // Opening seeds the highlight at the pre-selected last option and
        // scrolls deep into the list (round 10's own fix) -- fixture
        // precondition.
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Space), false));
        let opened_offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            opened_offset > 100.0,
            "fixture precondition: opening on the last of 8 options must scroll deep \
             into the list: {opened_offset}"
        );

        // Enter on the open select confirms the highlight and closes it
        // -- focus stays on the very same, now-closed select. The
        // trigger sits at content y 0..36, so the only way it's fully
        // back inside the viewport (`scroll_into_view` only adjusts
        // `self.scroll_offsets`, not `self.layouts` -- that needs
        // another rebuild to reflect the new offset, which is why this
        // checks the offset directly rather than re-deriving a rect
        // from the now-stale `self.layouts`) is a scroll offset back
        // down to exactly 0.
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Enter), false));
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "confirming must scroll the now-collapsed trigger (content y 0..36) back \
             to the very top of the ScrollArea's viewport"
        );
    }

    /// #581 review round 11 (see the sibling `confirming_a_select_...`
    /// test above for the full repro and rationale) — the Escape half:
    /// `WgpuApp::apply_escape_press` closes a focused, open select
    /// through an entirely separate code path
    /// (`close_focused_open_select`) from Enter/Space's own
    /// `apply_custom_control_key_down`, so it needed its own,
    /// independent fix and its own, independent regression test.
    #[cfg(winit_shell)]
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn escaping_a_select_scrolled_deep_into_a_long_list_scrolls_its_trigger_back_into_view() {
        use crate::platform::PhysicalKey;
        use mikui_core::components::{
            Mikui as CoreMikui, ScrollArea, Select, Text as CoreText, View,
        };

        let mut select = Select::new();
        for label in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            select = select.option(label);
        }
        select = select.selected(7);

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                View::new()
                    .child(select)
                    .child(CoreText::new("line 1"))
                    .child(CoreText::new("line 2"))
                    .child(CoreText::new("line 3"))
                    .child(CoreText::new("line 4"))
                    .child(CoreText::new("line 5"))
                    .child(CoreText::new("line 6"))
                    .child(CoreText::new("line 7"))
                    .child(CoreText::new("line 8")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, _scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let order = app.focus_order();
        let select_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select_id));

        assert!(app.apply_custom_control_key_down(
            PhysicalKey::Code(winit::keyboard::KeyCode::Space),
            false
        ));
        let opened_offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            opened_offset > 100.0,
            "fixture precondition: opening on the last of 8 options must scroll deep \
             into the list: {opened_offset}"
        );

        // Escape closes the select without committing the highlight --
        // focus also stays on the very same, now-closed select. Same
        // "check the offset directly" reasoning as the sibling Enter
        // test above.
        assert!(app.apply_escape_press());
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "Escape must scroll the now-collapsed trigger (content y 0..36) back to \
             the very top of the ScrollArea's viewport"
        );
    }

    /// #581 review round 11 follow-up (adversarial self-review of the
    /// same finding): a *pointer* click closes an open Select exactly
    /// the same two ways a key does — clicking an option row
    /// (`mikui_core::components::select::select`, via
    /// `crate::pointer::dispatch_custom_click`'s own `"select"` arm) or
    /// re-clicking its own trigger while open (`select::toggle`) — and
    /// `WgpuApp::sync_focused_node_on_click` leaves focus on it
    /// afterward exactly like a keyboard close does, so it needed the
    /// identical fix in `WgpuApp::fire_action`, independent of the
    /// Enter/Escape fixes above (an entirely different call path).
    /// Drives a real click through `WgpuApp::handle_mouse_press`/
    /// `handle_mouse_release` — not `fire_action` directly — so this
    /// also proves the press-to-arm/`sync_focused_node_on_click`
    /// wiring actually reaches the fix, the same way the native Enter/
    /// Escape tests above drive their own public entry points rather
    /// than a bare helper call.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_select_option_scrolled_deep_into_a_long_list_scrolls_its_trigger_back_into_view()
    {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{
            Mikui as CoreMikui, ScrollArea, Select, Text as CoreText, View,
        };

        let mut select = Select::new();
        for label in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            select = select.option(label);
        }
        select = select.selected(7);

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                View::new()
                    .child(select)
                    .child(CoreText::new("line 1"))
                    .child(CoreText::new("line 2"))
                    .child(CoreText::new("line 3"))
                    .child(CoreText::new("line 4"))
                    .child(CoreText::new("line 5"))
                    .child(CoreText::new("line 6"))
                    .child(CoreText::new("line 7"))
                    .child(CoreText::new("line 8")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, _scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let order = app.focus_order();
        let select_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select_id));

        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Space), false));
        let opened_offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            opened_offset > 100.0,
            "fixture precondition: opening on the last of 8 options must scroll deep \
             into the list: {opened_offset}"
        );

        // Click somewhere inside the ScrollArea's own visible window --
        // the trigger itself is scrolled far out of view at this point
        // (that's the whole bug), so any point inside the clip rect
        // lands on an option row, not the trigger band
        // `dispatch_custom_click`'s own "select" arm checks first.
        let entry = app
            .hit_tests
            .iter()
            .find(|e| e.node == select_id)
            .expect("the open select must have a hit-test entry");
        let clip = entry
            .clip_rect
            .expect("a select inside a scrolled ScrollArea must carry a clip rect");
        let cursor = crate::types::Point::new(
            entry.rect.origin.x + entry.rect.size.width / 2.0,
            clip.origin.y + clip.size.height / 2.0,
        );
        let now = std::time::Instant::now();
        app.handle_mouse_press(cursor, now);
        app.handle_mouse_release(cursor);

        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "clicking an option row must scroll the now-collapsed trigger (content y \
             0..36) back to the very top of the ScrollArea's viewport, exactly like \
             Enter/Escape already do"
        );
    }

    /// #581 review round 11 adversarial self-review (behavior-change
    /// note, not a finding): `WgpuApp::fire_action`'s own round 11 fix
    /// branches on the select's *post-click* open state, same as the
    /// keyboard path — which means clicking a *closed* trigger to open
    /// it (`select::toggle`, the opposite half of the same `fire_action`
    /// branch the sibling `clicking_a_select_option_...` test above
    /// exercises) now also scrolls the newly-open highlight into view,
    /// exactly like opening via Space/Enter already does. This was
    /// never reachable before this round at all — the "select" branch
    /// in `fire_action` is new this round — so it is a new capability,
    /// not a regression fix, but still worth pinning down with its own
    /// test.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_closed_selects_trigger_to_open_it_scrolls_its_highlight_into_view() {
        use mikui_core::components::{
            Mikui as CoreMikui, ScrollArea, Select, Text as CoreText, View,
        };

        let mut select = Select::new();
        for label in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            select = select.option(label);
        }
        select = select.selected(7);

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                View::new()
                    .child(select)
                    .child(CoreText::new("line 1"))
                    .child(CoreText::new("line 2"))
                    .child(CoreText::new("line 3"))
                    .child(CoreText::new("line 4"))
                    .child(CoreText::new("line 5"))
                    .child(CoreText::new("line 6"))
                    .child(CoreText::new("line 7"))
                    .child(CoreText::new("line 8")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, _scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let order = app.focus_order();
        let select_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(scroll_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(select_id));
        assert_eq!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            0.0,
            "fixture precondition: Tabbing onto the still-closed select needs no scroll"
        );

        // Click the trigger band itself -- the select is still closed,
        // so its hit-test rect is just the ~36px trigger, already
        // fully on screen at the top of the (not-yet-scrolled)
        // ScrollArea.
        let entry = app
            .hit_tests
            .iter()
            .find(|e| e.node == select_id)
            .expect("the closed select must have a hit-test entry");
        let cursor = crate::types::Point::new(
            entry.rect.origin.x + entry.rect.size.width / 2.0,
            entry.rect.origin.y + entry.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();
        app.handle_mouse_press(cursor, now);
        app.handle_mouse_release(cursor);

        assert!(
            app.select_is_open(select_id),
            "clicking the closed trigger must open it"
        );
        let offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            offset > 100.0,
            "opening via a trigger click, same as opening via Space, must scroll deep \
             toward the pre-selected last option's highlight: {offset}"
        );
    }

    /// #388 review follow-up: a control nested two `ScrollArea`s deep must
    /// have *both* ancestors scrolled toward it, not just the innermost
    /// one — otherwise the inner `ScrollArea`'s own box (itself still
    /// scrolled out of the outer one's viewport) would never come on
    /// screen for the newly revealed button inside it to be visible.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tab_scrolls_every_ancestor_scroll_area_for_a_doubly_nested_button() {
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        let inner = ScrollArea::new().class("h-16").child(
            View::new()
                .child(CoreText::new("inner line one"))
                .child(CoreText::new("inner line two"))
                .child(CoreText::new("inner line three"))
                .child(CoreText::new("inner line four"))
                .child(Button::new("Nested").on_press(|| {})),
        );
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("outer line one"))
                    .child(CoreText::new("outer line two"))
                    .child(CoreText::new("outer line three"))
                    .child(CoreText::new("outer line four"))
                    .child(inner),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert_eq!(
            app.scroll_areas.len(),
            2,
            "fixture must produce two nested ScrollAreas"
        );
        assert!(
            app.hit_tests.is_empty(),
            "fixture precondition: the button must start entirely scrolled \
             out of view"
        );

        let order = app.focus_order();
        assert_eq!(
            order.len(),
            3,
            "both ScrollAreas (#390) are now Tab stops too, each ahead of its own \
             subtree in document order, ahead of the doubly-nested button: {order:?}"
        );
        let button_id = order[2];

        let areas = app.ancestor_scroll_areas(button_id);
        assert_eq!(areas.len(), 2, "button must have two ScrollArea ancestors");
        let (inner_id, _) = areas[0];
        let (outer_id, outer_rect) = areas[1];
        assert_eq!(
            order[..2],
            [outer_id, inner_id],
            "document order: outer ScrollArea, then inner, then the button"
        );

        // The first two Tab presses land on the ScrollAreas themselves —
        // each may already need to scroll its own ancestor into view (the
        // inner ScrollArea's own box starts scrolled out of the outer
        // one's viewport), but the button stays untouched until the third.
        // Rebuilds in between each press mirror the real event loop
        // (`on_window_event` rebuilds after every Tab press that reports a
        // change, see `WindowEvent::KeyboardInput`'s `Tab` arm) — without
        // one, `scroll_into_view`'s next call would read `self.layouts`'
        // now-stale pre-scroll rects and mis-adjust.
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(outer_id));
        app.rebuild_scene_from_tree();
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(inner_id));
        app.rebuild_scene_from_tree();
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(button_id));
        assert!(
            app.scroll_offsets.get(&inner_id).copied().unwrap_or(0.0) > 0.0,
            "the inner ScrollArea must scroll toward the button"
        );
        assert!(
            app.scroll_offsets.get(&outer_id).copied().unwrap_or(0.0) > 0.0,
            "the outer ScrollArea must also scroll, to bring the inner \
             ScrollArea's own box on screen in the first place"
        );

        app.rebuild_scene_from_tree();
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == button_id)
            .expect(
                "the doubly-nested button must be hit-testable once Tab \
                 has scrolled both ancestors into view",
            )
            .clone();
        assert!(
            hit.rect.origin.y >= outer_rect.origin.y - 0.01
                && hit.rect.height_end() <= outer_rect.height_end() + 0.01,
            "the Tab-focused button must land fully inside the outer \
             ScrollArea's own box: {:?} vs box {:?}",
            hit.rect,
            outer_rect
        );
    }

    /// #388 review follow-up: `Escape` blurring a lone focused `TextField`
    /// must also clear [`WgpuApp::focused_node`] — otherwise a later Tab
    /// press computes the same single Tab stop as `new_focus`, sees it
    /// equal the stale `focused_node`, and early-returns as a same-node
    /// no-op without ever re-calling `AppTree::focus_text_field`, leaving
    /// the field permanently blurred and unreachable by Tab again.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tab_then_escape_then_tab_refocuses_a_lone_text_field() {
        use mikui_core::components::{Mikui as CoreMikui, TextField};

        let core = CoreMikui::new().child(TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(order.len(), 1, "fixture must have exactly one Tab stop");
        let text_field_id = order[0];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(text_field_id));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(text_field_id)
        );

        assert!(
            app.blur_focused_text_field(),
            "Escape must blur the focused field"
        );
        assert_eq!(
            app.focused_node, None,
            "Escape must also clear the stale Tab position so a later Tab can refocus"
        );
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            None
        );

        assert!(
            app.apply_tab_press(false),
            "Tab must be able to refocus the lone field after Escape blurred it"
        );
        assert_eq!(app.focused_node, Some(text_field_id));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(text_field_id),
            "the field must actually regain tree-level text-editing focus, not just focused_node"
        );
    }

    /// #366: a pressed button's painted fill must actually flip to
    /// `active_fill` when `update_armed_node` reports a change and the
    /// scene rebuilds — mirrors
    /// `hover_enter_rebuilds_the_scene_with_the_override_fill` (#294) for
    /// the press path, on a button with no `hover:` class at all (the
    /// showcase-common case the issue calls out).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn press_rebuilds_the_scene_with_the_active_fill() {
        use crate::types::Primitive;
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Button::new("Save"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let hit = app.hit_tests.first().unwrap().clone();
        let idle_fill = app
            .scene()
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("button must paint a quad");

        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            (hit.rect.origin.x + hit.rect.size.width / 2.0) as f64 * effective,
            (hit.rect.origin.y + hit.rect.size.height / 2.0) as f64 * effective,
        );
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .expect("cursor latched");
        app.pointer.on_press(&app.hit_tests, cursor);
        assert!(app.update_armed_node());
        assert!(app.update_frame());
        let pressed_fill = app
            .scene()
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .unwrap();
        assert_ne!(
            idle_fill, pressed_fill,
            "the rebuilt scene must carry the pressed active_fill, not the stale idle fill"
        );
        assert_eq!(
            pressed_fill,
            app.theme
                .button_style(
                    crate::theme::ButtonVariant::Default,
                    crate::theme::ButtonSize::Default,
                )
                .active_fill,
            "a plain button with no hover:/active: class must still get built-in press feedback"
        );
    }

    /// Review round 2 on #294 (PR #360): `try_rebuild_scene_from_tree`'s
    /// hover-reconciliation loop must terminate, not recurse/loop forever,
    /// when a `Custom` renderer's own hit region depends on
    /// `ctx.hovered_node` itself — an explicitly supported extension
    /// point (`WgpuRenderCtx::hovered_node`'s own doc), not a hypothetical.
    /// `OscillatingOverlay` below is the reviewer's exact repro shape: it
    /// paints no hit region at all unless the anchor `Button` right
    /// before it is the current `hovered_node`, and once it does, that
    /// region exactly covers the anchor's own rect and is pushed *after*
    /// it (so it wins the cursor in reverse-paint-order hit-testing). That
    /// makes the filtered hover result toggle forever: anchor hovered ->
    /// the overlay's non-`Button` hit displaces it to `None` -> the
    /// overlay's region disappears once nothing is hovered -> the anchor
    /// is hovered again -> ... This test only asserts the call returns
    /// (no stack overflow) — an oscillating case has no single correct
    /// stable `hovered_node`, so asserting a specific final value would
    /// be asserting an arbitrary implementation detail, not a contract.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn hover_reconciliation_terminates_when_a_custom_renderer_oscillates_hover() {
        use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
        use mikui_core::components::Mikui as CoreMikui;
        use mikui_core::error::MikuiError;
        use mikui_runtime::{ButtonVariant, Node};

        struct OscillatingOverlay;
        impl WgpuRenderable for OscillatingOverlay {
            fn type_name(&self) -> &str {
                "oscillating_overlay"
            }
            fn render(
                &self,
                node: &Node,
                _props: &serde_json::Value,
                ctx: &mut WgpuRenderCtx<'_>,
            ) -> Result<WgpuRenderOutcome, MikuiError> {
                if let Some(anchor) = ctx.hits.last().cloned() {
                    if ctx.hovered_node == Some(anchor.node) {
                        ctx.hits.push(HitTestEntry {
                            node: node.id,
                            rect: anchor.rect,
                            action: None,
                            disabled: false,
                            corner_radii: anchor.corner_radii,
                            clip_rect: anchor.clip_rect,
                            rounded_clip: anchor.rounded_clip.clone(),
                            value_rect: anchor.value_rect,
                            transform: None,
                        });
                    }
                }
                Ok(WgpuRenderOutcome::ChildrenHandled)
            }
        }

        let core = CoreMikui::new();
        let mut registry = WgpuRendererRegistry::with_defaults();
        registry.register(OscillatingOverlay);
        let mut app = WgpuApp::with_app_tree(core, registry);
        let anchor = {
            let core = app.core().unwrap();
            let mut core = core.borrow_mut();
            let root = core.tree().root();
            let anchor = core
                .tree_mut()
                .push_button(
                    root,
                    "Anchor",
                    ButtonVariant::Primary,
                    "hover:bg-card",
                    None,
                )
                .unwrap();
            core.tree_mut()
                .push_custom(root, "oscillating_overlay", serde_json::Value::Null, "")
                .unwrap();
            anchor
        };
        assert!(app.update_frame());
        let anchor_hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == anchor)
            .expect("the anchor button must be hit-testable")
            .clone();

        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            (anchor_hit.rect.origin.x + anchor_hit.rect.size.width / 2.0) as f64 * effective,
            (anchor_hit.rect.origin.y + anchor_hit.rect.size.height / 2.0) as f64 * effective,
        );
        // Would stack-overflow before this fix (unbounded recursion); now
        // bounded by `MAX_HOVER_RECONCILE_PASSES` and must simply return.
        app.rebuild_scene_from_tree();
        // Callable again without issue — the cap doesn't leave the app in
        // some broken one-shot state.
        app.rebuild_scene_from_tree();
        assert!(
            !app.hit_tests.is_empty(),
            "the rebuild must still produce real hit-tests, cap or no cap"
        );
    }

    /// #328: a wheel event over a `ScrollArea` must move its content far
    /// enough that a later click resolves against the *scrolled* position,
    /// not the pre-scroll one — the same "position and hit-testing must
    /// agree" contract `set_ui_scale_keeps_hit_testing_aligned_with_the_scaled_layout`
    /// proves for `ui_scale`, exercised here through the real event-handler
    /// sequence (`apply_wheel_to_scroll_area` then a rebuild, mirroring
    /// `WindowEvent::MouseWheel`'s own arm) rather than `window_event`
    /// itself, which needs a live window this test has none of.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn wheel_scrolls_the_scroll_area_and_a_later_click_lands_on_the_scrolled_button() {
        use crate::types::Point;
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(Button::new("Scrolled")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        // #349: four lines of text already exceed the 64px box before the
        // button, so unscrolled it sits entirely past the box's bottom —
        // clipped out of view, it must register no hit-test entry at all,
        // the same way it paints nothing there.
        assert!(
            app.hit_tests.is_empty(),
            "a button entirely scrolled past the ScrollArea's own box must not be hit-testable"
        );

        let cursor_over_scroll_area = Point::new(
            scroll_rect.origin.x + scroll_rect.size.width / 2.0,
            scroll_rect.origin.y + scroll_rect.size.height / 2.0,
        );
        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            cursor_over_scroll_area.x as f64 * effective,
            cursor_over_scroll_area.y as f64 * effective,
        );

        assert!(
            app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0.0, -4.0)),
            "a wheel event over the ScrollArea must change its stored offset"
        );
        assert!(
            app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0,
            "scrolling down (negative LineDelta.y, this method's own sign convention) \
             must increase the stored offset"
        );

        // The same rebuild the real `WindowEvent::MouseWheel` arm does
        // after a successful scroll (`rebuild_scene_from_tree`, not the
        // dirty-gated `update_frame` — scrolling never touches the tree
        // itself, so a dirty check alone would skip this rebuild), so
        // `hit_tests` reflects the new offset.
        app.rebuild_scene_from_tree();
        let hit_after = app
            .hit_tests
            .first()
            .expect("the button must produce a hit-test entry once scrolled into view")
            .clone();
        assert!(
            hit_after.rect.origin.y >= scroll_rect.origin.y - 0.01
                && hit_after.rect.height_end() <= scroll_rect.height_end() + 0.01,
            "the scrolled-into-view button's hit-test rect must stay within the \
             ScrollArea's own box: {:?} vs box {:?}",
            hit_after.rect,
            scroll_rect
        );

        // A click at the button's *new* (scrolled) center must arm it.
        let scrolled_center = Point::new(
            hit_after.rect.origin.x + hit_after.rect.size.width / 2.0,
            hit_after.rect.origin.y + hit_after.rect.size.height / 2.0,
        );
        app.pointer.update_cursor_raw(
            scrolled_center.x as f64 * effective,
            scrolled_center.y as f64 * effective,
        );
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .expect("cursor must be latched after update_cursor_raw");
        app.pointer.on_press(&app.hit_tests, cursor);
        assert_eq!(
            app.pointer.armed(),
            Some(hit_after.node),
            "a click at the scrolled button's new position must hit it"
        );
    }

    /// Review follow-up on #294 (PR #360): scrolling content so a
    /// *different* control ends up under a stationary cursor must move
    /// `hovered_node` to it — and off whatever control the cursor used to
    /// sit over — even though the mouse itself never moves.
    /// `apply_wheel_to_scroll_area` then `rebuild_scene_from_tree` is
    /// exactly the sequence `WindowEvent::MouseWheel`'s own arm runs; the
    /// fix lives inside `try_rebuild_scene_from_tree` itself (it reruns
    /// `update_hovered_node` against the fresh post-walk `hit_tests` and
    /// walks once more if that changed something), so this test
    /// deliberately never calls `update_hovered_node` or
    /// `update_cursor_raw` after the initial cursor placement — proving
    /// the plain rebuild path alone is enough, with no caller-side
    /// reconciliation required.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scrolling_under_a_stationary_cursor_moves_hover_to_the_newly_positioned_button() {
        use crate::types::Point;
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, View};

        // The box is exactly one button tall (`h-9` = 9 * 4px = 36px,
        // matching `BUTTON_HEIGHT_PX`'s theme default), so only one of
        // the two stacked buttons is ever in view at a time, and a full
        // scroll moves the second one into exactly the screen region the
        // first one occupied — the cursor never has to move for a
        // different node to end up under it.
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-9").child(
                View::new()
                    .child(Button::new("Alpha").class("hover:bg-card"))
                    .child(Button::new("Beta").class("hover:bg-card")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");

        // A point squarely inside the button's own body (it's narrower
        // than the full-width box, and this must land clear of its
        // touch-target padding slivers too — not just anywhere in the
        // box) — and never moved again for the rest of this test.
        let stationary = Point::new(scroll_rect.origin.x + 32.0, scroll_rect.origin.y + 18.0);
        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            stationary.x as f64 * effective,
            stationary.y as f64 * effective,
        );
        app.rebuild_scene_from_tree();
        let alpha_node = crate::pointer::hit_test(&app.hit_tests, stationary)
            .expect("the stationary point must be hit-testable before any scroll")
            .node;
        assert_eq!(
            app.hovered_node,
            Some(alpha_node),
            "sanity: the stationary cursor must start out hovering Alpha"
        );

        // Scroll far enough to fully replace Alpha with Beta in the box.
        assert!(
            app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0.0, -3.0)),
            "a wheel event over the ScrollArea must change its stored offset"
        );
        assert!(app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0);

        // The real `WindowEvent::MouseWheel` arm's own call. No cursor
        // motion, no explicit `update_hovered_node` call here.
        app.rebuild_scene_from_tree();

        let beta_node = crate::pointer::hit_test(&app.hit_tests, stationary)
            .expect("the stationary point must be hit-testable after scrolling")
            .node;
        assert_ne!(
            beta_node, alpha_node,
            "sanity: a different node now occupies the stationary point"
        );
        assert_eq!(
            app.hovered_node,
            Some(beta_node),
            "hover must move to the newly-positioned button even though the mouse never moved"
        );
    }

    /// Host-driven scrolling (`scroll_area_ids` + `scroll_area_by`) writes
    /// the same offset a wheel event would, without needing a cursor — the
    /// seam `examples/gamepad-scroll` drives a `ScrollArea` through.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scroll_area_by_scrolls_a_scroll_area_without_a_cursor() {
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, View};

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-9").child(
                View::new()
                    .child(Button::new("Alpha"))
                    .child(Button::new("Beta"))
                    .child(Button::new("Gamma")),
            ),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());

        let ids = app.scroll_area_ids();
        assert_eq!(ids.len(), 1, "one ScrollArea in the tree");
        let id = ids[0];
        assert_eq!(app.scroll_offsets.get(&id).copied().unwrap_or(0.0), 0.0);

        assert!(!app.scroll_area_by(id, 0.0), "zero delta is a no-op");
        assert!(
            !app.scroll_area_by(id, f32::NAN),
            "non-finite delta ignored"
        );
        assert!(!app.scroll_area_by(id, -10.0), "already pinned at the top");

        assert!(app.scroll_area_by(id, 12.0));
        let after = app.scroll_offsets.get(&id).copied().unwrap_or(0.0);
        assert!(after > 0.0, "positive delta must scroll down, got {after}");
        assert!(app.redraw_requested, "a scroll must schedule a redraw");

        // Over-scroll is re-clamped by the rebuild, never left past the end.
        assert!(app.scroll_area_by(id, 1.0e6));
        let end = app.scroll_offsets.get(&id).copied().unwrap_or(0.0);
        assert!(
            end < 1.0e6,
            "rebuild must clamp to the content length, got {end}"
        );

        // Bottom boundary: already pinned at the end -> no move, no redraw.
        app.redraw_requested = false;
        assert!(!app.scroll_area_by(id, 40.0), "pinned at the bottom");
        assert!(!app.redraw_requested, "a no-op must not schedule a redraw");
        assert_eq!(app.scroll_offsets.get(&id).copied().unwrap_or(0.0), end);

        assert!(app.scroll_area_by(id, -1.0e6));
        assert_eq!(app.scroll_offsets.get(&id).copied().unwrap_or(0.0), 0.0);
    }

    /// `scroll_area_ids` promises document order, outermost-first for
    /// nested areas, siblings in tree order (the walker's own list is in
    /// completion order, inner before outer).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scroll_area_ids_are_in_document_order_outermost_first() {
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, View};

        let long = || {
            View::new()
                .child(Button::new("a"))
                .child(Button::new("b"))
                .child(Button::new("c"))
                .child(Button::new("d"))
        };
        let core = CoreMikui::new()
            .child(
                ScrollArea::new().class("h-40").child(
                    View::new()
                        .child(Button::new("top"))
                        .child(ScrollArea::new().class("h-9").child(long()))
                        .child(Button::new("bottom")),
                ),
            )
            .child(ScrollArea::new().class("h-9").child(long()));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());

        let ids = app.scroll_area_ids();
        assert_eq!(ids.len(), 3, "outer, inner, and a sibling area");
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let root_children = &tree.get(tree.root()).unwrap().children;
        let outer = root_children[0];
        assert_eq!(
            ids[0], outer,
            "outer area comes before the one nested in it"
        );
        assert_eq!(ids[2], root_children[1], "later sibling comes last");
        assert_ne!(ids[1], outer);
    }

    /// Content that fits its viewport has nothing to scroll: every
    /// `scroll_area_by` is a no-op (`false`, no redraw), in both directions.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scroll_area_by_is_a_no_op_when_content_fits_the_viewport() {
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, View};

        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("h-96")
                .child(View::new().child(Button::new("Only"))),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let id = app.scroll_area_ids()[0];
        app.redraw_requested = false;
        assert!(!app.scroll_area_by(id, 40.0));
        assert!(!app.scroll_area_by(id, -40.0));
        assert!(!app.redraw_requested);
        assert_eq!(app.scroll_offsets.get(&id).copied().unwrap_or(0.0), 0.0);
    }

    /// #445 follow-up (codex review): same stationary-pointer shape as
    /// [`scrolling_under_a_stationary_cursor_moves_hover_to_the_newly_positioned_button`]
    /// (#294/PR #360) above, but for `current_cursor` — a `Button` that
    /// scrolls under a motionless pointer must flip the resolved cursor
    /// icon to `Pointer` too, even though no `WindowEvent::CursorMoved`
    /// ever fires. Before this fix, `update_cursor_icon` was wired only
    /// into `CursorMoved`/`CursorLeft`, so `try_rebuild_scene_from_tree`'s
    /// own wheel-driven rebuild never touched it — exactly the reviewer's
    /// own confirmed repro (scrolling a button under a fixed pointer left
    /// a stale icon showing). `update_cursor_icon` is called exactly once
    /// up front, mirroring where a real `CursorMoved` would have landed
    /// before the scroll — never again after that, so the only thing
    /// left to move the cursor to `Pointer` is the plain
    /// `apply_wheel_to_scroll_area` + `rebuild_scene_from_tree` sequence
    /// `WindowEvent::MouseWheel`'s own arm runs.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scrolling_a_button_under_a_stationary_pointer_updates_the_cursor_icon() {
        use crate::types::Point;
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, View};

        // Same one-button-tall box as the hover regression test above: a
        // full scroll swaps which button occupies the stationary point.
        // Only `Beta` carries an action — `Alpha` hit-tests but resolves
        // to `Default` (no action), so the transition to `Pointer` can
        // only come from `Beta` actually landing under the cursor.
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-9").child(
                View::new()
                    .child(Button::new("Alpha"))
                    .child(Button::new("Beta").on_press(|| {})),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");

        let stationary = Point::new(scroll_rect.origin.x + 32.0, scroll_rect.origin.y + 18.0);
        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            stationary.x as f64 * effective,
            stationary.y as f64 * effective,
        );
        // The one and only cursor-icon recompute in this whole test —
        // standing in for the real `CursorMoved` handler's own call,
        // which would have run once, before the scroll below.
        app.update_cursor_icon();
        let alpha_node = crate::pointer::hit_test(&app.hit_tests, stationary)
            .expect("the stationary point must be hit-testable before any scroll")
            .node;
        assert_eq!(
            app.current_cursor,
            PointerCursor::Default,
            "sanity: Alpha has no action, so the stationary cursor starts out Default"
        );

        assert!(
            app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0.0, -3.0)),
            "a wheel event over the ScrollArea must change its stored offset"
        );
        assert!(app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0);

        // The real `WindowEvent::MouseWheel` arm's own call. No cursor
        // motion, no explicit `update_cursor_icon` call here — this is
        // exactly the call the fix adds inside `try_rebuild_scene_from_tree`.
        app.rebuild_scene_from_tree();

        let beta_node = crate::pointer::hit_test(&app.hit_tests, stationary)
            .expect("the stationary point must be hit-testable after scrolling")
            .node;
        assert_ne!(
            beta_node, alpha_node,
            "sanity: a different node now occupies the stationary point"
        );
        assert_eq!(
            app.current_cursor,
            PointerCursor::Pointer,
            "the actionable button that scrolled under the stationary pointer \
             must flip the cursor icon even though the mouse never moved"
        );
    }

    /// #328 regression: `try_rebuild_scene_from_tree` must write back the
    /// *clamped* offset each walk actually used (`output.scroll_offsets`),
    /// not leave `self.scroll_offsets` holding whatever raw, possibly
    /// over-scrolled value a fast wheel flick produced. Without this,
    /// scrolling far past the content's end stores a value the real max
    /// is nowhere near, and scrolling back the other way has no visible
    /// effect until the stored value works its way back under the real
    /// max — exactly what every other test in this module (all well
    /// within the clamp range) would miss.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn wheel_overscroll_past_the_end_clamps_so_scrolling_back_moves_content_immediately() {
        use crate::types::Point;
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(Button::new("Scrolled")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (_, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let cursor_over_scroll_area = Point::new(
            scroll_rect.origin.x + scroll_rect.size.width / 2.0,
            scroll_rect.origin.y + scroll_rect.size.height / 2.0,
        );
        let effective = app.cursor_scale_factor();
        app.pointer.update_cursor_raw(
            cursor_over_scroll_area.x as f64 * effective,
            cursor_over_scroll_area.y as f64 * effective,
        );

        // Flick far past the end — the content here is nowhere near 1000px
        // of overflow, so the real max_offset is far smaller than this.
        assert!(app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0.0, -1000.0)));
        app.rebuild_scene_from_tree();
        let hit_at_max = app
            .hit_tests
            .first()
            .expect("the button must still produce a hit-test entry")
            .clone();

        // Scroll back up by one small notch.
        assert!(app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0.0, 1.0)));
        app.rebuild_scene_from_tree();
        let hit_after_scrolling_back = app
            .hit_tests
            .first()
            .expect("the button must still produce a hit-test entry")
            .clone();

        assert!(
            hit_after_scrolling_back.rect.origin.y > hit_at_max.rect.origin.y,
            "scrolling back up even one notch must move the content down \
             immediately — if the stored offset were left unclamped at \
             ~1000px instead of the real max, one notch back wouldn't \
             move anything visible yet: at max {} after one notch back {}",
            hit_at_max.rect.origin.y,
            hit_after_scrolling_back.rect.origin.y
        );
    }

    /// #341 regression: `winit` reports `MouseScrollDelta::PixelDelta`
    /// (precision trackpad input) in *physical* pixels, but everything
    /// else here — the latched cursor, layout rects, `ScrollState`'s own
    /// offset — is logical. At `ui_scale` 2.0, a 20-physical-pixel delta
    /// must move content by 10 logical pixels, not 20.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pixel_delta_wheel_input_converts_physical_pixels_to_logical_before_scrolling() {
        use crate::types::Point;
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(Button::new("Scrolled")),
            ),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.set_surface_size(1600, 1200, 1.0);
        app.set_ui_scale(2.0);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let effective = app.cursor_scale_factor();
        assert!(
            (effective - 2.0).abs() < 0.001,
            "this test only means anything at a non-1.0 effective scale \
             factor, got {effective}"
        );
        let cursor_over_scroll_area = Point::new(
            scroll_rect.origin.x + scroll_rect.size.width / 2.0,
            scroll_rect.origin.y + scroll_rect.size.height / 2.0,
        );
        app.pointer.update_cursor_raw(
            cursor_over_scroll_area.x as f64 * effective,
            cursor_over_scroll_area.y as f64 * effective,
        );

        // 20 *physical* pixels "down" in this method's own sign
        // convention — negative `y`, matching the `LineDelta` arm's `-y`
        // (see the other wheel tests, which use e.g. `LineDelta(0.0,
        // -3.0)` to increase the stored offset).
        assert!(app.apply_wheel_to_scroll_area(MouseScrollDelta::PixelDelta(
            crate::platform::PhysicalPosition::new(0.0, -20.0)
        )));
        let stored = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            (stored - 10.0).abs() < 0.01,
            "a 20-physical-pixel PixelDelta at a 2.0 effective scale factor \
             must store a 10-logical-pixel offset, not 20: got {stored}"
        );
    }

    // ---- #335: thumb-drag + keyboard input on the promoted ScrollArea ----

    /// Builds the same tall-`ScrollArea` fixture the wheel tests use, plus
    /// enough extra lines that `max_offset` comfortably exceeds one
    /// viewport-height — the keyboard Page Up/Down tests need that
    /// headroom so a single Page Down isn't already clamped to the end.
    #[cfg(not(target_arch = "wasm32"))]
    fn tall_scroll_area_app(line_count: usize) -> WgpuApp {
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Text as CoreText, View};

        let mut content = View::new();
        for i in 0..line_count {
            content = content.child(CoreText::new(format!("line {i}")));
        }
        let core = CoreMikui::new().child(ScrollArea::new().class("h-16").child(content));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        app
    }

    /// #513 review round 8: every test below that builds an "expected"
    /// `ScrollState`/`scroll_area_regions` geometry to simulate a click or
    /// drag against the real `begin_scroll_thumb_drag`/
    /// `update_scroll_thumb_drag` must derive it the exact same way those
    /// methods do — through `ScrollAreaViewport`, not the outer
    /// `scroll_rect`/theme radius directly — or a one-border-width drift
    /// between "what the test expects" and "what production actually
    /// painted" could silently mask a real regression (it happened to
    /// stay within a synthetic click's tolerance here, but that's luck,
    /// not a guarantee).
    #[cfg(not(target_arch = "wasm32"))]
    fn test_viewport(
        app: &WgpuApp,
        outer_rect: crate::types::Rect,
    ) -> crate::components::ScrollAreaViewport {
        crate::components::ScrollAreaViewport::new(
            outer_rect,
            app.theme.scroll_area_container().corner_radius,
            app.theme.tokens.spacing.stroke_width_hairline,
        )
    }

    /// Finds the first `TextField` anywhere in the tree (depth-irrelevant —
    /// used by tests that nest one inside a `ScrollArea`).
    #[cfg(not(target_arch = "wasm32"))]
    fn find_text_field(app: &WgpuApp) -> NodeId {
        let core = app.core.as_ref().expect("app built with_app_tree");
        let core_ref = core.borrow();
        let id = core_ref
            .tree()
            .nodes()
            .find(|n| matches!(n.kind, NodeKind::TextField(_)))
            .expect("fixture must contain a TextField")
            .id;
        id
    }

    /// #513 review round 4: `begin_scroll_thumb_drag`/
    /// `update_scroll_thumb_drag` and `render_scroll_area`'s own paint
    /// call must read the corner-margined track geometry from the exact
    /// same `scroll_area_regions` call (same `corner_radius` argument) —
    /// an earlier version margined only the paint call's viewport
    /// locally, leaving hit-testing against the un-margined track, so a
    /// press on the thumb's own visually-drawn center (not just its
    /// edges) could land outside the un-margined hit rect and fail to
    /// start a drag at all. Reproduced with the reviewer's own 12-row
    /// fixture.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn thumb_click_near_its_drawn_trailing_edge_starts_a_drag_even_when_the_track_is_corner_margined(
    ) {
        use crate::types::Point;

        let mut app = tall_scroll_area_app(12);
        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let content_len = app
            .scroll_content_lens
            .get(&scroll_id)
            .copied()
            .expect("a live ScrollArea must report its content length");
        let viewport = test_viewport(&app, scroll_rect);
        let state = crate::scroll::ScrollState::new(content_len, viewport.rect.size.height);
        assert!(
            state.is_scrollable(),
            "fixture must overflow its 16-unit box for this test to mean anything"
        );

        let regions = crate::components::scroll_area_regions(
            viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            &state,
            app.theme.scrollbar().min_thumb_len,
        );
        // Near the *bottom* of the visually-drawn thumb, not its exact
        // center — a wrongly un-margined hit rect (review round 4's bug)
        // starts flush at the track's own top, so its lower bound can
        // still coincidentally cover a margined thumb's *center*; only a
        // point near the margined thumb's own trailing edge reliably
        // falls outside it, matching the reviewer's own y=29 (not the
        // midpoint) repro on this exact fixture.
        let near_bottom = Point::new(
            regions.thumb_rect.origin.x + regions.thumb_rect.size.width * 0.5,
            regions.thumb_rect.height_end() - 1.0,
        );
        app.pointer
            .update_cursor_raw(near_bottom.x as f64, near_bottom.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();
        assert!(
            app.begin_scroll_thumb_drag(cursor),
            "a press near the thumb's own visually-drawn trailing edge \
             must begin a drag: thumb {:?}",
            regions.thumb_rect
        );
    }

    /// #513 review round 5: a compact `ScrollArea` (so short its drawn
    /// track, margined for the #505 container's rounded corners, had
    /// little room to begin with) combined with significantly overflowing
    /// content used to clamp the thumb to literally the *entire* margined
    /// track — leaving zero drag travel despite there being real content
    /// to scroll to. Reproduced with the reviewer's own numbers: a 32px
    /// `ScrollArea`, content overflowing it by well over 10x.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn thumb_drag_still_has_travel_in_a_compact_corner_margined_scroll_area() {
        use crate::types::Point;
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Text as CoreText, View};

        let mut content = View::new();
        for i in 0..20 {
            content = content.child(CoreText::new(format!("line {i}")));
        }
        let core = CoreMikui::new().child(ScrollArea::new().class("h-8").child(content));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let content_len = app
            .scroll_content_lens
            .get(&scroll_id)
            .copied()
            .expect("a live ScrollArea must report its content length");
        assert!(
            content_len > scroll_rect.size.height * 5.0,
            "precondition: content must significantly overflow this compact \
             box, or this test isn't exercising the #513 bug at all: \
             content_len={content_len}, box={scroll_rect:?}"
        );

        let viewport = test_viewport(&app, scroll_rect);
        let state = crate::scroll::ScrollState::new(content_len, viewport.rect.size.height);
        assert!(state.is_scrollable());
        let regions = crate::components::scroll_area_regions(
            viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            &state,
            app.theme.scrollbar().min_thumb_len,
        );
        assert!(
            regions.thumb_rect.size.height < regions.track_rect.size.height - 0.5,
            "the thumb must leave genuine drag travel even in a compact, \
             corner-margined ScrollArea: thumb {:?}, track {:?}",
            regions.thumb_rect,
            regions.track_rect
        );

        // Drag from the thumb's own top toward the track's end and
        // confirm the scroll offset actually moves off zero — not just
        // that the geometry *could* allow it.
        let grab = Point::new(
            regions.thumb_rect.origin.x + 1.0,
            regions.thumb_rect.origin.y + 1.0,
        );
        app.pointer.update_cursor_raw(grab.x as f64, grab.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();
        assert!(app.begin_scroll_thumb_drag(cursor));

        let moved = Point::new(grab.x, grab.y + regions.track_rect.size.height);
        app.pointer
            .update_cursor_raw(moved.x as f64, moved.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();
        assert!(app.update_scroll_thumb_drag(cursor));

        let offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            offset > 0.0,
            "dragging the thumb toward the track's end must move the \
             scroll offset off zero, not leave it stuck: got {offset}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn thumb_drag_moves_the_offset_and_preserves_the_grab_point() {
        use crate::types::Point;

        let mut app = tall_scroll_area_app(12);
        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let content_len = app
            .scroll_content_lens
            .get(&scroll_id)
            .copied()
            .expect("a live ScrollArea must report its content length");
        let min_thumb_len = app.theme.scrollbar().min_thumb_len;
        let viewport = test_viewport(&app, scroll_rect);

        let state_at_top = crate::scroll::ScrollState::new(content_len, viewport.rect.size.height);
        assert!(
            state_at_top.is_scrollable(),
            "fixture must overflow its 16-unit box for this test to mean anything"
        );
        let regions = crate::components::scroll_area_regions(
            viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            &state_at_top,
            min_thumb_len,
        );

        // Grab the thumb 5px into its length, not at its center.
        let grab_point = Point::new(
            regions.thumb_rect.origin.x + 1.0,
            regions.thumb_rect.origin.y + 5.0,
        );
        app.pointer
            .update_cursor_raw(grab_point.x as f64, grab_point.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();
        assert!(
            app.begin_scroll_thumb_drag(cursor),
            "a press on the painted thumb must begin a drag"
        );

        // Move the cursor 1px further down.
        let moved = Point::new(grab_point.x, grab_point.y + 1.0);
        app.pointer
            .update_cursor_raw(moved.x as f64, moved.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();
        assert!(app.update_scroll_thumb_drag(cursor));

        let new_offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        let mut state_after =
            crate::scroll::ScrollState::new(content_len, viewport.rect.size.height);
        state_after.scroll_to(new_offset);
        let regions_after = crate::components::scroll_area_regions(
            viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            &state_after,
            min_thumb_len,
        );
        let thumb_pos_before = regions.thumb_rect.origin.y - regions.track_rect.origin.y;
        let thumb_pos_after = regions_after.thumb_rect.origin.y - regions_after.track_rect.origin.y;
        assert!(
            (thumb_pos_after - (thumb_pos_before + 1.0)).abs() < 0.5,
            "the thumb should advance ~1px from the grabbed point, not jump \
             to re-center under the cursor: before {thumb_pos_before} after {thumb_pos_after}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn thumb_drag_press_and_release_do_not_arm_a_click_or_blur_a_focused_text_field() {
        use crate::types::Point;
        use mikui_core::components::{
            Mikui as CoreMikui, ScrollArea, Text as CoreText, TextField, View,
        };

        let core = CoreMikui::new().child(TextField::new("hi")).child(
            ScrollArea::new().class("h-16").child({
                let mut content = View::new();
                for i in 0..12 {
                    content = content.child(CoreText::new(format!("line {i}")));
                }
                content
            }),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let field = text_field_node(&app);
        assert!(app.handle_text_field_focus_click(Some(field)));

        let (_, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let min_thumb_len = app.theme.scrollbar().min_thumb_len;
        let content_len = *app
            .scroll_content_lens
            .values()
            .next()
            .expect("the ScrollArea must report a content length");
        let viewport = test_viewport(&app, scroll_rect);
        let state = crate::scroll::ScrollState::new(content_len, viewport.rect.size.height);
        let regions = crate::components::scroll_area_regions(
            viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            &state,
            min_thumb_len,
        );
        let on_thumb = Point::new(
            regions.thumb_rect.origin.x + 1.0,
            regions.thumb_rect.origin.y + 1.0,
        );
        app.pointer
            .update_cursor_raw(on_thumb.x as f64, on_thumb.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();

        assert!(app.begin_scroll_thumb_drag(cursor));
        assert!(
            app.pointer.armed().is_none(),
            "a thumb press must not arm the pointer's own press-to-arm state"
        );

        assert!(app.end_scroll_thumb_drag());
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(field),
            "ending a thumb drag must not blur the focused text field — the \
             MouseInput::Released arm returns early on a drag, never \
             reaching handle_text_field_focus_click"
        );
    }

    /// Regression: an outer `ScrollArea` with an inner `ScrollArea` flush
    /// against its top-left edge as the very first child — both
    /// scrollbars sit in the same screen column, both thumbs start at the
    /// very top of their own track, so a cursor there lands inside both
    /// `thumb_rect`s at once. `render_scroll_area` paints a `ScrollArea`'s
    /// own scrollbar *after* recursing into its children, so the outer
    /// one's chrome is the one actually visible at that point — a press
    /// there must drag the outer `ScrollArea`, not the inner one that
    /// happens to finish (and so get pushed into `scroll_areas`) first.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn thumb_drag_prefers_the_visually_topmost_overlapping_scrollbar() {
        use crate::types::Point;
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Text as CoreText, View};

        let mut inner_content = View::new();
        for i in 0..12 {
            inner_content = inner_content.child(CoreText::new(format!("inner {i}")));
        }
        let mut outer_content =
            View::new().child(ScrollArea::new().class("h-8").child(inner_content));
        for i in 0..12 {
            outer_content = outer_content.child(CoreText::new(format!("outer {i}")));
        }
        let core = CoreMikui::new().child(ScrollArea::new().class("h-16").child(outer_content));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert_eq!(
            app.scroll_areas.len(),
            2,
            "fixture must produce two nested ScrollAreas"
        );
        // The inner (h-8 = 32px) ScrollArea's own box is shorter than the
        // outer (h-16 = 64px) one's — use that to tell them apart rather
        // than assuming a fixed Vec position.
        let (outer_id, outer_rect) = *app
            .scroll_areas
            .iter()
            .max_by(|(_, a), (_, b)| a.size.height.total_cmp(&b.size.height))
            .expect("two entries were just asserted above");
        let (inner_id, inner_rect) = *app
            .scroll_areas
            .iter()
            .find(|&&(id, _)| id != outer_id)
            .expect("two entries were just asserted above");
        assert_ne!(outer_id, inner_id);
        assert!(
            inner_rect.size.height < outer_rect.size.height,
            "fixture precondition: inner (h-8) must be shorter than outer (h-16): \
             inner {} outer {}",
            inner_rect.size.height,
            outer_rect.size.height
        );

        let outer_content_len = app
            .scroll_content_lens
            .get(&outer_id)
            .copied()
            .expect("the outer ScrollArea must report a content length");
        let inner_content_len = app
            .scroll_content_lens
            .get(&inner_id)
            .copied()
            .expect("the inner ScrollArea must report a content length");
        assert!(
            outer_content_len > outer_rect.size.height,
            "fixture precondition: outer must overflow its own box"
        );
        assert!(
            inner_content_len > inner_rect.size.height,
            "fixture precondition: inner must overflow its own box"
        );

        let min_thumb_len = app.theme.scrollbar().min_thumb_len;
        let outer_viewport = test_viewport(&app, outer_rect);
        let inner_viewport = test_viewport(&app, inner_rect);
        let outer_state =
            crate::scroll::ScrollState::new(outer_content_len, outer_viewport.rect.size.height);
        let outer_regions = crate::components::scroll_area_regions(
            outer_viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            outer_viewport.corner_radius,
            &outer_state,
            min_thumb_len,
        );
        let inner_state =
            crate::scroll::ScrollState::new(inner_content_len, inner_viewport.rect.size.height);
        let inner_regions = crate::components::scroll_area_regions(
            inner_viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            inner_viewport.corner_radius,
            &inner_state,
            min_thumb_len,
        );

        // A point 1px inside both thumbs' top-left corner — valid only if
        // the fixture actually produced the overlapping-chrome scenario
        // this test exists to exercise.
        let probe = Point::new(
            outer_regions.thumb_rect.origin.x + 1.0,
            outer_regions.thumb_rect.origin.y + 1.0,
        );
        assert!(
            crate::types::rect_contains(outer_regions.thumb_rect, probe)
                && crate::types::rect_contains(inner_regions.thumb_rect, probe),
            "fixture precondition: the probe point must land inside BOTH \
             thumb rects for this to be a meaningful regression test — \
             outer thumb {:?} inner thumb {:?}",
            outer_regions.thumb_rect,
            inner_regions.thumb_rect
        );

        app.pointer
            .update_cursor_raw(probe.x as f64, probe.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();
        assert!(app.begin_scroll_thumb_drag(cursor));
        let (dragged_id, _) = app.scroll_drag.expect("a drag must have begun");
        assert_eq!(
            dragged_id, outer_id,
            "the outer ScrollArea's scrollbar paints last (on top) at this \
             overlapping screen position — a press there must drag it, \
             not the inner one that happens to finish first and so sit \
             earlier in scroll_areas' Vec order"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn press_away_from_the_thumb_does_not_begin_a_drag() {
        use crate::types::Point;

        let mut app = tall_scroll_area_app(12);
        let (_, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        // Well inside the viewport, but nowhere near the thumb strip at
        // the right edge.
        let cursor_point = Point::new(scroll_rect.origin.x + 2.0, scroll_rect.origin.y + 2.0);
        app.pointer
            .update_cursor_raw(cursor_point.x as f64, cursor_point.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();

        assert!(!app.begin_scroll_thumb_drag(cursor));
        assert!(app.scroll_drag.is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn unscrollable_scroll_area_never_begins_a_thumb_drag() {
        use crate::types::Point;
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Text as CoreText};

        // Content fits entirely inside the box — no scrollbar is ever
        // painted for this ScrollArea.
        let core = CoreMikui::new().child(
            ScrollArea::new()
                .class("h-64")
                .child(CoreText::new("short")),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        let (_, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        // Anywhere along the track strip at the viewport's right edge —
        // where a thumb would be, if one were painted.
        let cursor_point = Point::new(scroll_rect.width_end() - 2.0, scroll_rect.origin.y + 2.0);
        app.pointer
            .update_cursor_raw(cursor_point.x as f64, cursor_point.y as f64);
        let cursor = app
            .pointer
            .cursor_logical(app.cursor_scale_factor())
            .unwrap();

        assert!(!app.begin_scroll_thumb_drag(cursor));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arrow_keys_scroll_the_hovered_scroll_area_by_one_line() {
        use crate::types::Point;

        let mut app = tall_scroll_area_app(12);
        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        let cursor_point = Point::new(
            scroll_rect.origin.x + scroll_rect.size.width / 2.0,
            scroll_rect.origin.y + scroll_rect.size.height / 2.0,
        );
        app.pointer
            .update_cursor_raw(cursor_point.x as f64, cursor_point.y as f64);

        assert!(app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::ArrowDown)));
        let offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            (offset - WHEEL_LINE_HEIGHT_PX).abs() < 0.01,
            "ArrowDown must scroll by exactly one line: got {offset}"
        );

        assert!(app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::ArrowUp)));
        let offset_back = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert_eq!(offset_back, 0.0, "ArrowUp must scroll back up by one line");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn page_down_pages_by_a_viewport_height_and_end_reaches_the_max() {
        use crate::types::Point;

        let mut app = tall_scroll_area_app(12);
        let (scroll_id, scroll_rect) = *app
            .scroll_areas
            .first()
            .expect("the ScrollArea must produce a scroll_areas entry");
        // #513 review round 8: the real paging/scroll-limit viewport is
        // the border-inset content space, not the outer box — see
        // `apply_scroll_offsets`'s own doc comment.
        let viewport_len = crate::components::ScrollAreaViewport::new(
            scroll_rect,
            0.0,
            app.theme.tokens.spacing.stroke_width_hairline,
        )
        .rect
        .size
        .height;
        let content_len = app
            .scroll_content_lens
            .get(&scroll_id)
            .copied()
            .expect("the ScrollArea must report a content length");
        let max_offset = content_len - viewport_len;
        assert!(
            max_offset > viewport_len,
            "fixture needs more than one page of headroom for this test \
             to mean anything: max_offset {max_offset} viewport_len {viewport_len}"
        );

        let cursor_point = Point::new(
            scroll_rect.origin.x + scroll_rect.size.width / 2.0,
            scroll_rect.origin.y + scroll_rect.size.height / 2.0,
        );
        app.pointer
            .update_cursor_raw(cursor_point.x as f64, cursor_point.y as f64);

        assert!(app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::PageDown)));
        let offset = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            (offset - viewport_len).abs() < 0.01,
            "PageDown must scroll by exactly one viewport height: got {offset}"
        );

        assert!(app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::End)));
        let offset_end = app.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            (offset_end - max_offset).abs() < 0.01,
            "End must scroll all the way to max_offset: got {offset_end}, max {max_offset}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn key_scroll_routes_to_the_scroll_area_containing_the_focused_text_field_over_the_hovered_one()
    {
        use crate::types::Point;
        use mikui_core::components::{
            Mikui as CoreMikui, ScrollArea, Text as CoreText, TextField, View,
        };

        // Area A: hovered by the cursor, no TextField, not scrollable.
        // Area B: contains the focused TextField, tall enough to scroll,
        // and is NOT hovered.
        let mut area_b_content = View::new().child(TextField::new("hi"));
        for i in 0..12 {
            area_b_content = area_b_content.child(CoreText::new(format!("line {i}")));
        }
        let core = CoreMikui::new()
            .child(
                ScrollArea::new()
                    .class("h-16")
                    .child(CoreText::new("short")),
            )
            .child(ScrollArea::new().class("h-16").child(area_b_content));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert_eq!(
            app.scroll_areas.len(),
            2,
            "fixture must produce two ScrollAreas"
        );
        let (area_a_id, area_a_rect) = app.scroll_areas[0];
        let (area_b_id, _) = app.scroll_areas[1];
        assert_ne!(area_a_id, area_b_id);

        let field = find_text_field(&app);
        assert!(app.handle_text_field_focus_click(Some(field)));

        // Hover over area A, nowhere near area B.
        let cursor_point = Point::new(
            area_a_rect.origin.x + area_a_rect.size.width / 2.0,
            area_a_rect.origin.y + area_a_rect.size.height / 2.0,
        );
        app.pointer
            .update_cursor_raw(cursor_point.x as f64, cursor_point.y as f64);

        assert!(app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::PageDown)));
        assert!(
            app.scroll_offsets.get(&area_a_id).copied().unwrap_or(0.0) == 0.0,
            "the hovered-but-unfocused area must not move"
        );
        assert!(
            app.scroll_offsets.get(&area_b_id).copied().unwrap_or(0.0) > 0.0,
            "the ScrollArea containing the focused TextField must scroll, \
             even though the cursor hovers a different one"
        );
    }

    /// #390: a directly Tab-focused `ScrollArea` is
    /// [`WgpuApp::scroll_area_for_key`]'s highest-priority match — it must
    /// win over a *different*, merely-hovered `ScrollArea`, and paging
    /// keys must reach it with no cursor latched at all (unlike the
    /// hover-fallback path, which needs one).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn key_scroll_routes_to_the_tab_focused_scroll_area_over_a_hovered_one() {
        use crate::types::Point;
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Text as CoreText, View};

        let mut tall_content_a = View::new();
        let mut tall_content_b = View::new();
        for i in 0..12 {
            tall_content_a = tall_content_a.child(CoreText::new(format!("a line {i}")));
            tall_content_b = tall_content_b.child(CoreText::new(format!("b line {i}")));
        }
        let core = CoreMikui::new()
            .child(ScrollArea::new().class("h-16").child(tall_content_a))
            .child(ScrollArea::new().class("h-16").child(tall_content_b));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert_eq!(
            app.scroll_areas.len(),
            2,
            "fixture must produce two ScrollAreas"
        );
        let (area_a_id, _) = app.scroll_areas[0];
        let (area_b_id, area_b_rect) = app.scroll_areas[1];

        // Tab onto area A directly — both ScrollAreas are non-empty, so
        // each is its own Tab stop (#390), document order first.
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(area_a_id));

        // No cursor latched at all: the hover fallback has nothing to go
        // on, but the Tab-focused ScrollArea still resolves.
        assert!(app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::PageDown)));
        assert!(app.scroll_offsets.get(&area_a_id).copied().unwrap_or(0.0) > 0.0);

        // Now hover area B without moving Tab focus away from A — the
        // Tab-focused ScrollArea must still win.
        let hover_b_point = Point::new(
            area_b_rect.origin.x + area_b_rect.size.width / 2.0,
            area_b_rect.origin.y + area_b_rect.size.height / 2.0,
        );
        app.pointer
            .update_cursor_raw(hover_b_point.x as f64, hover_b_point.y as f64);

        let offset_a_before = app.scroll_offsets.get(&area_a_id).copied().unwrap_or(0.0);
        assert!(app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::PageDown)));
        assert!(
            app.scroll_offsets.get(&area_a_id).copied().unwrap_or(0.0) > offset_a_before,
            "the Tab-focused ScrollArea must keep paging even while a different one is hovered"
        );
        assert_eq!(
            app.scroll_offsets.get(&area_b_id).copied().unwrap_or(0.0),
            0.0,
            "the merely-hovered ScrollArea must not move while another is Tab-focused"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn key_scroll_with_nothing_focused_or_hovered_is_a_noop() {
        let mut app = tall_scroll_area_app(12);
        // No cursor latched yet, nothing focused.
        assert!(!app.apply_key_to_scroll_area(PhysicalKey::Code(KeyCode::PageDown)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn first_paint_skipped_requests_retry() {
        // #93 round-N+1: a Skipped first frame (surface not ready) must
        // reschedule a redraw, otherwise the window stays blank-gray until
        // the user resizes.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(app.first_paint_pending);
        assert!(
            app.handle_render_outcome_for_redraw(RenderOutcome::Skipped),
            "first-paint Skipped must request a retry redraw"
        );
        assert!(app.first_paint_pending, "still pending until a Drawn frame");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn first_paint_drawn_clears_pending() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(
            !app.handle_render_outcome_for_redraw(RenderOutcome::Drawn),
            "a Drawn frame does not force another redraw"
        );
        assert!(!app.first_paint_pending, "first paint succeeded");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn only_drawn_outcomes_count_as_presented_frames() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert_eq!(app.presented_frame_count(), 0);
        for (outcome, frames) in [
            (RenderOutcome::Skipped, 0),
            (RenderOutcome::NeedsReconfigure, 0),
            (RenderOutcome::Drawn, 1),
            (RenderOutcome::Skipped, 1),
            (RenderOutcome::NeedsReconfigure, 1),
            (RenderOutcome::Drawn, 2),
        ] {
            app.handle_render_outcome_for_redraw(outcome);
            assert_eq!(app.presented_frame_count(), frames, "{outcome:?}");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn skipped_after_first_paint_is_a_noop() {
        // Once first paint succeeds, Skipped must idle so a quiescent UI
        // doesn't spin redraws.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.handle_render_outcome_for_redraw(RenderOutcome::Drawn);
        assert!(
            !app.handle_render_outcome_for_redraw(RenderOutcome::Skipped),
            "Skipped after a successful first paint must not request a retry"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn first_paint_retry_is_capped() {
        // A surface that never becomes ready must not spin redraws forever.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        let mut retries = 0usize;
        while app.handle_render_outcome_for_redraw(RenderOutcome::Skipped) {
            retries += 1;
            assert!(
                retries <= FIRST_PAINT_MAX_SKIP_RETRIES as usize,
                "retry loop must be bounded by the cap"
            );
        }
        assert_eq!(retries, FIRST_PAINT_MAX_SKIP_RETRIES as usize);
        assert!(
            app.first_paint_pending,
            "cap exhausted without a Drawn frame leaves first paint pending"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn needs_reconfigure_always_requests_redraw() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.handle_render_outcome_for_redraw(RenderOutcome::Drawn);
        assert!(
            app.handle_render_outcome_for_redraw(RenderOutcome::NeedsReconfigure),
            "a reconfigured surface must drive another frame even post-first-paint"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn responsive_views_receive_initial_and_updated_viewport_widths() {
        use mikui_core::components::{carousel::parts, Button, Carousel, Mikui, Text};
        let carousel = Carousel::new(Button::new("Prev"), Button::new("Next"))
            .visible(1, 3)
            .slide(Text::new("A"))
            .slide(Text::new("B"))
            .slide(Text::new("C"));
        let core = Mikui::new().child(carousel);
        let tree = core.tree();
        let root = tree.get(tree.root()).unwrap().children[0];
        let slides = tree
            .get(parts(tree, root).unwrap().track)
            .unwrap()
            .children
            .clone();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let visible = |app: &WgpuApp| {
            app.layouts
                .iter()
                .filter(|l| slides.contains(&l.node))
                .count()
        };
        app.rebuild_scene_from_tree();
        assert_eq!(visible(&app), 3);
        app.resize_scene_viewport(Size::new(320., 600.));
        assert_eq!(visible(&app), 1);
        app.queue_viewport_resize(Size::new(1200., 600.));
        app.rebuild_scene_from_tree();
        assert_eq!(visible(&app), 3);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn responsive_views_mounted_after_resize_use_current_width() {
        use mikui_core::components::{
            carousel::parts, Button, Carousel, LoweringRegistry, Mikui, Text,
        };
        let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(1200., 600.));
        let (slides, next) = {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            let parent = tree.root();
            let carousel = Carousel::new(Button::new("Prev"), Button::new("Next"))
                .visible(1, 3)
                .slide(Text::new("A"))
                .slide(Text::new("B"))
                .slide(Text::new("C"))
                .slide(Text::new("D"));
            let root = LoweringRegistry::with_defaults()
                .lower_boxed(Box::new(carousel), tree, parent)
                .unwrap();
            let controls = parts(tree, root).unwrap();
            (
                tree.get(controls.track).unwrap().children.clone(),
                controls.next,
            )
        };
        assert!(app.update_frame());
        assert_eq!(
            app.layouts
                .iter()
                .filter(|l| slides.contains(&l.node))
                .count(),
            3
        );
        assert!(!app.update_frame(), "viewport projection must settle");
        let core = app.core().unwrap().clone();
        assert!(core
            .borrow_mut()
            .tree_mut()
            .set_button_state(next, "Next", true));
        assert!(app.update_frame());
        assert!(
            matches!(&core.borrow().tree().get(next).unwrap().kind,
                mikui_runtime::NodeKind::Button(button) if button.disabled
            ),
            "an unrelated rebuild must not replay the resize handler"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn responsive_views_reproject_when_a_visible_child_is_removed() {
        use mikui_core::components::{carousel::parts, Button, Carousel, Mikui, Text};
        let carousel = Carousel::new(Button::new("Prev"), Button::new("Next"))
            .slide(Text::new("A"))
            .slide(Text::new("B"));
        let core = Mikui::new().child(carousel);
        let tree = core.tree();
        let root = tree.get(tree.root()).unwrap().children[0];
        let slides = tree
            .get(parts(tree, root).unwrap().track)
            .unwrap()
            .children
            .clone();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        assert!(app.layouts.iter().any(|l| l.node == slides[0]));
        assert!(!app.layouts.iter().any(|l| l.node == slides[1]));
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .remove_node(slides[0]);
        assert!(app.update_frame());
        assert!(app.layouts.iter().any(|l| l.node == slides[1]));
        assert!(!app.update_frame());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn long_code_title_leaves_room_for_actions_on_narrow_viewports() {
        use mikui_core::components::{code_block::CodeAction, Button, CodeBlock, Mikui};
        let block = CodeBlock::new("hello")
            .title("x".repeat(90))
            .action(CodeAction::Copy, Button::new("Copy"));
        let core = Mikui::new().child(block);
        let action = core
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, mikui_runtime::NodeKind::Button(_)))
            .unwrap()
            .id;
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(320., 600.));
        let rect = app.layouts.iter().find(|l| l.node == action).unwrap().rect;
        assert!(
            rect.origin.x >= 0. && rect.size.width > 0. && rect.origin.x + rect.size.width <= 320.,
            "{rect:?}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn rebuild_scene_from_tree_runs_the_walker() {
        use mikui_core::components::{Mikui as CoreMikui, Text};
        use mikui_runtime::TextVariant;

        let core = CoreMikui::new().child(Text::new("hi").variant(TextVariant::Heading1));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let has_text = app
            .scene()
            .primitives
            .iter()
            .any(|p| matches!(p, crate::types::Primitive::Text(_)));
        assert!(has_text, "walker should emit at least one text primitive");
    }

    /// #311 regression guard. Before this fix, `Mikui::with_slug_font`'s
    /// `(text_system, font_id)` pair reached `WgpuApp` (the `slug` Cargo
    /// feature flipped through the whole bridge), but nothing in the render
    /// path ever called `Renderer::set_slug_font`/`expand_slug_text` against
    /// it — component text stayed on the bitmap lane regardless. GPU pixel
    /// verification of the actual renderer (#171 Part B.2) already lives in
    /// `render::sfnt_slug_gpu`/`render::embedded`'s offscreen tests; this is
    /// the CPU-only proof that the bridge's `(text_system, font_id)` pair,
    /// built exactly as `Mikui::with_slug_font`/`WgpuApp::with_app_tree_and_
    /// text_system` build it, actually expands real Button + Card component
    /// text into Slug glyph primitives when fed through `expand_slug_text` —
    /// the same seam `Renderer::render` drives once `resumed` threads
    /// `slug_font_id` into it (covered at the `resumed`-call level by a real
    /// windowed run; see the #311 PR body).
    ///
    /// Also guards against a *different* silent-bitmap failure: the walker
    /// measures every `Text` primitive's wrap rect against
    /// `FontId::BITMAP`'s metrics (`walker.rs`'s hardcoded layout font),
    /// while `expand_text_primitive` re-lays out that same rect under
    /// Abel's (different) metrics. If Abel's wider/narrower glyphs don't fit
    /// the bitmap-sized rect, `expand_slug_text` degrades the overflowing
    /// text back to a bitmap `Primitive::Text` (or an ellipsized partial
    /// run) rather than failing loudly — asserting zero leftover
    /// `Primitive::Text` and a full per-character glyph count catches that
    /// silently-truncated-or-ellipsized case too.
    #[cfg(not(target_arch = "wasm32"))]
    #[cfg(feature = "slug")]
    #[test]
    fn declarative_bridge_slug_font_expands_component_text_into_slug_glyphs() {
        use mikui_core::components::{Button, Card, Mikui as CoreMikui, Text};
        use mikui_runtime::{ButtonVariant, TextVariant};
        use mikui_text::CompositeTextSystem;
        use mikui_vector::{SlugBlobCache, SlugConfig};

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only fixture,
        // never bundled into this crate's shipped (non-test) code; mirrors
        // the same fixture `crate::slug_text`'s own tests already embed.
        const ABEL: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");

        let button_label = "Get Started";
        let card_title = "Card Title";
        let card_description = "A short description of this card.";

        let core = CoreMikui::new()
            .child(Button::new(button_label).variant(ButtonVariant::Primary))
            .child(
                Card::new()
                    .child(Text::new(card_title).variant(TextVariant::Heading2))
                    .child(Text::new(card_description).variant(TextVariant::Body)),
            );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree_and_text_system(core, registry, Arc::new(text_system));
        app.set_slug_font_id(Some(font_id));
        app.rebuild_scene_from_tree();

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = crate::slug_text::expand_slug_text(
            &app.scene().primitives,
            Some(app.slug_font_id().expect("font id set above")),
            None,
            None,
            mikui_text::HintingMode::None,
            1.0,
            app.text_system().as_ref(),
            &mut cache,
        );

        let slug_glyph_count = expanded
            .iter()
            .filter(|p| matches!(p, crate::types::Primitive::SlugGlyph(_)))
            .count();
        // A leftover `Primitive::Text` whose content is pure whitespace is
        // expected and harmless: a space has no visible outline in Abel (or
        // any font), so `place_slug_run`'s per-glyph bitmap fallback
        // degrades each inter-word space to its own invisible one-space
        // `Primitive::Text` — there is nothing to render either way. Only a
        // leftover primitive with *visible* content would mean real text
        // silently stayed on the bitmap lane.
        let leftover_visible_text: Vec<&str> = expanded
            .iter()
            .filter_map(|p| match p {
                crate::types::Primitive::Text(t) if !t.content.trim().is_empty() => {
                    Some(t.content.as_str())
                }
                _ => None,
            })
            .collect();
        let expected_glyphs: usize = [button_label, card_title, card_description]
            .iter()
            .map(|s| s.chars().filter(|c| !c.is_whitespace()).count())
            .sum();

        assert!(
            leftover_visible_text.is_empty(),
            "every Button/Card `Primitive::Text` with visible (non-whitespace) \
             content must be fully expanded into Slug glyphs once a Slug font \
             is selected — a surviving non-whitespace `Primitive::Text` \
             ({leftover_visible_text:?}) means some component text silently \
             stayed on the bitmap lane (feature flag flipped, runtime \
             behavior didn't)"
        );
        assert_eq!(
            slug_glyph_count, expected_glyphs,
            "expected exactly one Slug glyph per non-whitespace character \
             across the Button label + Card title + description \
             ({expected_glyphs}), got {slug_glyph_count} — fewer means \
             Abel's layout was truncated or ellipsized against the walker's \
             bitmap-sized rects"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_frame_rebuilds_on_a_dirty_tree_then_goes_quiet() {
        use mikui_core::components::{Mikui as CoreMikui, Text};
        use mikui_runtime::TextVariant;

        let core = CoreMikui::new().child(Text::new("hp: 100").variant(TextVariant::Body));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);

        // First call: the tree is dirty from construction, so it rebuilds.
        assert!(app.update_frame());
        // Nothing changed since: no-op, every subsequent frame.
        assert!(!app.update_frame());
        assert!(!app.update_frame());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_frame_rebuilds_again_after_a_tree_mutation() {
        use mikui_core::components::{Mikui as CoreMikui, Text};
        use mikui_runtime::TextVariant;

        let core = CoreMikui::new().child(Text::new("hp: 100").variant(TextVariant::Body));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.update_frame();

        let text_id = {
            let core = app.core().unwrap().borrow();
            let root = core.tree().get(core.tree().root()).unwrap();
            root.children[0]
        };
        {
            let core = app.core().unwrap();
            let mut core = core.borrow_mut();
            assert!(core.tree_mut().set_text(text_id, "hp: 90"));
        }
        assert!(app.update_frame(), "a real content change must rebuild");
    }

    /// #533 review round 5: a host-embedding caller never calls
    /// `resumed()` (there is no winit window at all — the host owns its
    /// own surface and drives `update_frame()`/`scene()` directly, feeding
    /// the result to `EmbeddedRenderer`), so `self.state` stays `None` for
    /// this `WgpuApp`'s entire lifetime. `supports_disabled_layers` must
    /// track that: before this fix it was hardcoded `true` regardless,
    /// baking `PushLayer`/`PopLayer`-wrapped *enabled* colors into
    /// `self.scene()` that `EmbeddedRenderer` silently ignores (see that
    /// struct's own "What it does not (yet) support" doc) — painting a
    /// disabled button at full strength in every host-embedded app.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_frame_omits_layer_markers_with_no_live_window() {
        use crate::types::Primitive;
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Button::new("Disabled").on_press(|| {}).disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);

        assert!(app.update_frame());
        assert!(
            app.state.is_none(),
            "sanity: this test exercises the no-window (host-embedding) \
             path specifically — `resumed()` was never called"
        );

        let has_layer_marker = app
            .scene()
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::PushLayer(_) | Primitive::PopLayer));
        assert!(
            !has_layer_marker,
            "a scene built with no live window (as a host-embedding \
             caller's `update_frame`/`scene()` always sees) must never \
             contain `PushLayer`/`PopLayer` — `EmbeddedRenderer` ignores \
             them, so a disabled button must instead carry its pre-dimmed \
             colors directly, got primitives={:?}",
            app.scene().primitives
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_frame_reports_false_and_stays_dirty_on_a_walker_error() {
        // #177 review P2: a custom renderer erroring out of `walk_app_tree`
        // must not make `update_frame` report "rebuilt" — the old scene
        // and hit-tests are left in place, and the tree must stay dirty
        // so a future frame retries instead of going silently quiet.
        use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Spinner, TextField};
        use mikui_core::error::MikuiError;
        use mikui_runtime::Node;

        struct FailingWidget;
        impl WgpuRenderable for FailingWidget {
            fn type_name(&self) -> &str {
                "failing_widget"
            }
            fn render(
                &self,
                _node: &Node,
                _props: &serde_json::Value,
                _ctx: &mut WgpuRenderCtx<'_>,
            ) -> Result<WgpuRenderOutcome, MikuiError> {
                Err(MikuiError::rendering("boom"))
            }
        }

        let core = CoreMikui::new().child(Spinner::new()).child(
            ScrollArea::windowed(80, std::num::NonZeroU32::new(40).unwrap(), |_| {
                TextField::new("Jo")
            })
            .class("w-80 h-24"),
        );
        let area = core.tree().get(core.tree().root()).unwrap().children[1];
        let mut registry = WgpuRendererRegistry::with_defaults();
        registry.register(FailingWidget);
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.animations.deadline().is_some());
        let field = {
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            let row = tree.mounted_windowed_rows(area)[0].1;
            tree.get(row).unwrap().children[0]
        };
        assert!(app.focus_node(field));
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("仮".into(), None)));

        // Layout retires the editor before the last renderer fails. Neither
        // its composition nor the previous scene's deadline can survive.
        app.scroll_offsets.insert(area, 800.0);
        {
            let core = app.core().unwrap();
            let mut core = core.borrow_mut();
            let root = core.tree().root();
            core.tree_mut()
                .push_custom(root, "failing_widget", serde_json::Value::Null, "")
                .unwrap();
        }

        assert!(
            !app.update_frame(),
            "a walker error must not be reported as a successful rebuild"
        );
        assert!(app.core().unwrap().borrow().tree().get(field).is_none());
        assert_eq!(app.focused_node, None);
        assert!(app.preedit.is_none());
        assert_eq!(app.pending_ime_target, Some(None));
        assert!(!app.apply_text_field_ime(Ime::Commit("late".into())));
        assert!(app.animations.deadline().is_none());
        assert!(app
            .registry
            .as_ref()
            .unwrap()
            .animation_slots
            .borrow()
            .is_none());
        assert!(
            app.core().unwrap().borrow().tree().is_dirty(),
            "the tree must stay dirty so a future frame retries"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_frame_is_a_no_op_in_scene_only_mode() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(!app.update_frame());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_theme_is_a_no_op_for_an_identical_theme() {
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.update_frame();

        let theme = *app.theme();
        app.set_theme(theme);
        assert!(
            !app.core().unwrap().borrow().tree().is_dirty(),
            "re-setting the same theme must not dirty the tree"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_theme_with_a_new_theme_dirties_the_tree() {
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.update_frame();

        let mut theme = *app.theme();
        theme.tokens.spacing.radius_panel += 1.0;
        app.set_theme(theme);
        assert!(
            app.core().unwrap().borrow().tree().is_dirty(),
            "a changed theme must dirty the tree so update_frame rebuilds"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn theme_toggle_enabled_defaults_to_false() {
        // #552: the library ships no default keybinding — a host must
        // opt in via `set_theme_toggle_enabled`, same "host decides"
        // shape as `platform_host`.
        let app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(!app.theme_toggle_enabled());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_theme_toggle_enabled_round_trips() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.set_theme_toggle_enabled(true);
        assert!(app.theme_toggle_enabled());
        app.set_theme_toggle_enabled(false);
        assert!(!app.theme_toggle_enabled());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn embedded_titlebar_defaults_to_false() {
        // #557: the library ships no default window chrome — a host must
        // opt in via `set_embedded_titlebar`, same "host decides" shape as
        // `platform_host`/`theme_toggle_enabled`.
        let app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(!app.embedded_titlebar());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_embedded_titlebar_round_trips() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.set_embedded_titlebar(true);
        assert!(app.embedded_titlebar());
        app.set_embedded_titlebar(false);
        assert!(!app.embedded_titlebar());
    }

    // #557: `WindowAttributes`'s macOS `platform_specific` fields winit's
    // `WindowAttributesExtMacOS::with_*` calls write into are private to
    // winit — there is no public getter to assert the flags landed here,
    // so this unit test only guards against the builder chain itself
    // panicking or failing to compile under the real macOS target. The
    // real structural check (does the real `NSWindow` actually end up
    // with the right `styleMask`/`titlebarAppearsTransparent`/
    // `titleVisibility`, and do the traffic-light buttons survive) lives
    // in `crates/graphics/tests/macos_embedded_titlebar.rs` instead, which
    // can inspect the live AppKit object this unit test cannot reach.
    #[cfg(winit_shell)]
    #[cfg(target_os = "macos")]
    #[test]
    fn window_attributes_builds_with_embedded_titlebar_on_macos() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        let _ = app.window_attributes();
        app.set_embedded_titlebar(true);
        let _ = app.window_attributes();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn vibrancy_round_trips() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(!app.vibrancy());
        app.set_vibrancy(true);
        assert!(app.vibrancy());
        app.set_vibrancy(false);
        assert!(!app.vibrancy());
    }

    // #558 vibrancy review Finding 2: `with_vibrancy(true)` must actually
    // flip winit's own `WindowAttributes::transparent` on macOS — the
    // field is public on every platform (confirmed against winit
    // 0.30.13's `src/window.rs`), so this is checkable here without a
    // real window, unlike the AppKit-side structural checks that live in
    // `crates/graphics/tests/macos_vibrancy.rs` instead.
    #[cfg(winit_shell)]
    #[cfg(target_os = "macos")]
    #[test]
    fn window_attributes_requests_transparent_window_when_vibrancy_armed() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert!(!app.window_attributes().transparent);
        app.set_vibrancy(true);
        assert!(app.window_attributes().transparent);
    }

    // Off macOS, vibrancy is a documented no-op (`mikui_native::
    // install_vibrancy`'s own stub) — the window must stay ordinarily
    // opaque even with `vibrancy` armed, so a caller building for every
    // target never gets an unexpectedly see-through window with no blur
    // behind it.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn window_attributes_stays_opaque_when_vibrancy_armed_off_macos() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.set_vibrancy(true);
        assert!(!app.window_attributes().transparent);
    }

    // #558 vibrancy review Finding 2: a theme's `surface` token is
    // authored opaque — `clear_color_for_theme` must override its alpha
    // to fully transparent when vibrancy wants a transparent surface, on
    // every call (not just the first one, which is why this asserts
    // after `set_vibrancy` is flipped on an already-constructed `app`,
    // the same order a live theme change after `with_vibrancy(true)`
    // would hit).
    #[cfg(target_os = "macos")]
    #[test]
    fn clear_color_for_theme_is_transparent_when_vibrancy_armed() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert_eq!(
            app.clear_color_for_theme(app.wants_transparent_surface()).a,
            app.theme.tokens.surface.a
        );
        app.set_vibrancy(true);
        assert_eq!(
            app.clear_color_for_theme(app.wants_transparent_surface()).a,
            0.0
        );
    }

    // #558 vibrancy review round 10, Finding 1: `clear_color_for_theme`'s
    // own `transparent` parameter — never `wants_transparent_surface`'s
    // raw intent — must be what decides the clear's alpha. Vibrancy being
    // armed (`wants_transparent_surface() == true`) does not by itself
    // mean the real surface ended up transparent: it may have fallen back
    // to `wgpu::CompositeAlphaMode::Opaque` (`Renderer::is_transparent`
    // would then report `false`), in which case this must still clear
    // fully opaque — anything else zeroes the RGB too and paints the
    // window solid black (`effective_transparent`'s own doc covers why).
    #[cfg(target_os = "macos")]
    #[test]
    fn clear_color_for_theme_honors_the_passed_effective_transparency_not_vibrancy_armed() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.set_vibrancy(true);
        assert!(app.wants_transparent_surface());
        assert_eq!(
            app.clear_color_for_theme(false).a,
            app.theme.tokens.surface.a
        );
        assert_eq!(app.clear_color_for_theme(true).a, 0.0);
    }

    // #558 vibrancy review round 11, Finding 2: an opaque window could
    // report a translucent backdrop to the scene walker. A custom theme's
    // `surface` token isn't contractually opaque the way the library
    // default's is — `clear_color_for_theme(false)` used to return that
    // token's own alpha verbatim (`0.5` here), while `Renderer::
    // set_clear_color`'s own `premultiply_clear` already forces the real
    // clear to `1.0` whenever `transparent` is `false`. That mismatch
    // sent disabled controls through the translucent layer-compositing
    // path (and kept `DisabledLayerCompositor`'s scratch textures
    // allocated) for a window that never actually showed anything
    // through its backdrop.
    #[test]
    fn clear_color_for_theme_forces_alpha_to_one_when_not_transparent_even_with_a_custom_translucent_surface_token(
    ) {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        let mut theme = app.theme;
        theme.tokens.surface = theme.tokens.surface.with_alpha(0.5);
        app.apply_theme(theme);
        assert_eq!(
            app.clear_color_for_theme(false).a,
            1.0,
            "a non-transparent clear must always be fully opaque, matching \
             Renderer::set_clear_color's own forced alpha, regardless of \
             whatever alpha the theme's own surface token happens to carry"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fire_action_drains_the_theme_toggle_flag_and_toggles_the_theme() {
        // #569: the showcase's visible theme-toggle button has no
        // `RuntimeCtx` access from its plain `Fn()` `on_press` handler, so
        // it signals through `theme_toggle_requested` instead of a
        // dedicated `RuntimeSignal` — `fire_action` must drain it on the
        // very same click and call `toggle_theme`, mirroring what the F6
        // keybinding does directly.
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use mikui_runtime::NodeKind;

        let flag = Rc::new(Cell::new(false));
        let flag_in = Rc::clone(&flag);
        let core =
            CoreMikui::new().child(Button::new("Toggle theme").on_press(move || flag_in.set(true)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.set_theme_toggle_enabled(true);
        app.set_theme_toggle_flag(Rc::clone(&flag));
        assert_eq!(*app.theme(), WgpuTheme::default());

        let (button_node, action_id) = {
            let core = Rc::clone(app.core.as_ref().unwrap());
            let core = core.borrow();
            let tree = core.tree();
            let root = tree.root();
            let button_node = tree.get(root).unwrap().children[0];
            let NodeKind::Button(props) = &tree.get(button_node).unwrap().kind else {
                panic!("expected Button")
            };
            (
                button_node,
                props.on_press.expect("action must be registered"),
            )
        };

        app.fire_action(
            crate::pointer::ClickHit {
                node: button_node,
                action: Some(action_id),
                rect: crate::types::Rect::new(
                    crate::types::Point::new(0.0, 0.0),
                    crate::types::Size::new(0.0, 0.0),
                ),
                value_rect: None,
                local_cursor: None,
            },
            crate::types::Point::new(0.0, 0.0),
        );

        assert!(
            !flag.get(),
            "fire_action must drain (clear) the flag, not leave it set"
        );
        assert_eq!(
            *app.theme(),
            WgpuTheme::dark(),
            "fire_action must toggle the theme once it observes the flag"
        );
    }

    /// #588: a real keyboard activation of a focused #569 theme-toggle
    /// button must flip the theme exactly the same way a mouse click
    /// does — `handle_activation_key`'s `KeyUp` path fires through
    /// [`WgpuApp::fire_action_id`], the same drain-the-flag-then-
    /// `toggle_theme` code [`WgpuApp::fire_action`] itself calls, not a
    /// second copy of it. This is the manual smoke the PR body defers to
    /// a real `native-showcase` Tab+Space press — this is its automated
    /// stand-in.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn handle_activation_key_drains_the_theme_toggle_flag_and_toggles_the_theme() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let flag = Rc::new(Cell::new(false));
        let flag_in = Rc::clone(&flag);
        let core =
            CoreMikui::new().child(Button::new("Toggle theme").on_press(move || flag_in.set(true)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.set_theme_toggle_enabled(true);
        app.set_theme_toggle_flag(Rc::clone(&flag));
        assert_eq!(*app.theme(), WgpuTheme::default());
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));

        let space = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(space, " ", true, false));
        assert!(app.handle_activation_key(space, " ", false, false));

        assert!(
            !flag.get(),
            "handle_activation_key must drain (clear) the flag, not leave it set"
        );
        assert_eq!(
            *app.theme(),
            WgpuTheme::dark(),
            "a real keyboard activation must toggle the theme exactly like a click"
        );
    }

    /// #588 review bug: the pending-press state didn't record which
    /// physical key armed it, so a `KeyUp` for an *unrelated* activation
    /// key could resolve a press a *different* key armed — holding Space
    /// on a focused Button, Tab-focusing a different Button, pressing
    /// Enter there, then releasing the still-held Space key, used to fire
    /// the second button on Space's release even though only Enter had
    /// ever actually been released. `" "` and `"Enter"` both map to the
    /// same `KeyboardInteractable` match arms, so nothing but tracking
    /// the physical key itself can tell them apart.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn release_of_a_different_physical_key_does_not_fire_the_pending_press() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks_a = Rc::new(Cell::new(0u32));
        let clicks_a_in = Rc::clone(&clicks_a);
        let clicks_b = Rc::new(Cell::new(0u32));
        let clicks_b_in = Rc::clone(&clicks_b);
        let core = CoreMikui::new()
            .child(Button::new("A").on_press(move || clicks_a_in.set(clicks_a_in.get() + 1)))
            .child(Button::new("B").on_press(move || clicks_b_in.set(clicks_b_in.get() + 1)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let space = PhysicalKey::Code(KeyCode::Space);
        let enter = PhysicalKey::Code(KeyCode::Enter);

        // Hold Space on button A.
        assert!(app.handle_activation_key(space, " ", true, false));

        // Tab to button B. The physical Space key is still held down in
        // this scenario, exactly as the review's repro describes.
        assert!(app.apply_tab_press(false));
        assert!(app.key_pressed_button.is_none());

        // Press Enter on the now-focused button B.
        assert!(app.handle_activation_key(enter, "Enter", true, false));
        assert_eq!(
            app.key_pressed_button.as_ref().map(|&(_, key, _)| key),
            Some(enter)
        );

        // Release the still-held Space key — must not resolve B's
        // Enter-armed press.
        assert!(!app.handle_activation_key(space, " ", false, false));
        assert_eq!(clicks_b.get(), 0, "Space's release must not fire B");
        assert_eq!(
            clicks_a.get(),
            0,
            "A was never re-armed, so it can't fire either"
        );
        assert!(
            app.key_pressed_button.is_some(),
            "B's Enter-armed press must remain pending"
        );

        // Enter's own release must still resolve it normally.
        assert!(app.handle_activation_key(enter, "Enter", false, false));
        assert_eq!(clicks_b.get(), 1, "Enter's own release must still fire B");
    }

    /// #588 review bug: winit synthesizes a `KeyDown` for keys already
    /// held when a window *gains* focus, and (on X11) a synthetic `KeyUp`
    /// for keys still held when it *loses* focus — neither is a real
    /// physical press/release the user just made over this window.
    /// `route_activation_key` must reject both outright: a synthetic
    /// press must not arm anything, and a synthetic release must not
    /// resolve (fire *or* silently clear) a real pending press — see
    /// [`window_focus_loss_cancels_a_pending_keyboard_activation`] for the
    /// actual focus-loss cancellation this is paired with.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn route_activation_key_rejects_synthetic_events() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new()
            .child(Button::new("Save").on_press(move || clicks_in.set(clicks_in.get() + 1)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let space = PhysicalKey::Code(KeyCode::Space);

        assert_eq!(
            app.route_activation_key(space, true, false, true),
            None,
            "a synthetic KeyDown must never arm a press"
        );
        assert!(app.key_pressed_button.is_none());

        // Arm a real, non-synthetic press, then simulate a synthetic
        // KeyUp arriving for it (as winit does on X11 just before a
        // `Focused(false)`) — it must not be read as the real release.
        assert_eq!(
            app.route_activation_key(space, true, false, false),
            Some(true)
        );
        assert!(app.key_pressed_button.is_some());

        assert_eq!(
            app.route_activation_key(space, false, false, true),
            None,
            "a synthetic KeyUp must never resolve a pending press"
        );
        assert!(
            app.key_pressed_button.is_some(),
            "the pending press must still be there, untouched by the synthetic event"
        );
        assert_eq!(clicks.get(), 0);
    }

    /// #588 review bug: the window losing input focus mid-hold must
    /// cancel a pending keyboard activation press and refresh the stale
    /// pressed visual — belt and braces alongside the synthetic-event
    /// rejection above, for the case where a real release never arrives
    /// while the window is unfocused. Wired to `WindowEvent::Focused(false)`
    /// in `window_event`; this exercises the extracted cancellation
    /// directly, since constructing a real `WindowEvent` isn't practical
    /// in a unit test.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn window_focus_loss_cancels_a_pending_keyboard_activation() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new()
            .child(Button::new("Save").on_press(move || clicks_in.set(clicks_in.get() + 1)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let button_id = app.focused_node.expect("the button must be focused");

        assert!(app.handle_activation_key(PhysicalKey::Code(KeyCode::Space), " ", true, false));
        assert_eq!(app.armed_node, Some(button_id));

        assert!(
            app.cancel_pending_gestures(),
            "losing focus mid-hold must report a change — the pressed visual unarms"
        );
        assert!(app.key_pressed_button.is_none());
        assert_eq!(app.armed_node, None);

        // The physical key is still held; whatever release eventually
        // arrives must not fire — there's nothing pending anymore.
        assert!(!app.handle_activation_key(PhysicalKey::Code(KeyCode::Space), " ", false, false));
        assert_eq!(clicks.get(), 0);
    }

    /// #588 review bug: a mouse click moving focus away from a
    /// keyboard-armed `Button` left `key_pressed_button`/`armed_node` set
    /// even though `focused_node` had already moved on — the
    /// now-unfocused button stayed visibly pressed until the held key was
    /// eventually released. A mouse-driven focus change must cancel the
    /// pending activation and refresh the stale pressed visual
    /// immediately.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn mouse_click_moving_focus_away_cancels_a_pending_keyboard_activation() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new()
            .child(Button::new("Save").on_press(move || clicks_in.set(clicks_in.get() + 1)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let button_id = app.focused_node.expect("the button must be focused");

        assert!(app.handle_activation_key(PhysicalKey::Code(KeyCode::Space), " ", true, false));
        assert_eq!(app.armed_node, Some(button_id));

        // A mouse click landing on nothing (e.g. empty space) moves focus
        // away from the held button.
        assert!(app.sync_focused_node_on_click(None));
        assert_eq!(app.focused_node, None);
        assert!(
            app.key_pressed_button.is_none(),
            "the mouse click must cancel the pending keyboard press"
        );
        assert_eq!(
            app.armed_node, None,
            "the stale pressed visual must clear immediately, not wait for the key's release"
        );

        // The physical Space key is still held; its eventual release must
        // not fire the now-unfocused button.
        assert!(!app.handle_activation_key(PhysicalKey::Code(KeyCode::Space), " ", false, false));
        assert_eq!(clicks.get(), 0);
    }

    /// #588 review follow-up: the keyboard-focus analogue of
    /// `resizing_below_an_sm_breakpoint_blurs_a_focused_field_that_becomes_hidden`
    /// (#473), reproducing the reviewer's exact scenario for `Button`
    /// activation. Tab-focus a `hidden sm:block` button, arm a keyboard
    /// press on it (`KeyDown`), then resize below `sm:` (640px) so it
    /// hides *while held* — the resize-time rebuild must cancel the
    /// pending press and refresh the stale pressed visual immediately;
    /// the eventual `KeyUp` for the still-held key must not fire it.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn resizing_below_an_sm_breakpoint_cancels_a_keyboard_press_on_a_button_that_becomes_hidden() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new().child(
            Button::new("Save")
                .on_press(move || clicks_in.set(clicks_in.get() + 1))
                .class("hidden sm:block"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        // `with_app_tree`'s default viewport is 1280x720 — at/above `sm:`,
        // so the button starts out visible and a real Tab stop.
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let button_id = app.focused_node.expect("the button must be focused");

        assert!(app.handle_activation_key(PhysicalKey::Code(KeyCode::Space), " ", true, false));
        assert_eq!(app.armed_node, Some(button_id));

        // Resize below `sm:` while Space is still held — the button's
        // `hidden` base utility now wins again.
        app.resize_scene_viewport(Size::new(600.0, 720.0));
        assert_eq!(
            app.focused_node, None,
            "a button hidden by crossing the sm: breakpoint must lose focus"
        );
        assert!(
            app.key_pressed_button.is_none(),
            "the resize must cancel the pending keyboard press"
        );
        assert_eq!(
            app.armed_node, None,
            "the stale pressed visual must clear immediately"
        );

        // The physical Space key is still held; its eventual release must
        // not fire the now-hidden button.
        assert!(!app.handle_activation_key(PhysicalKey::Code(KeyCode::Space), " ", false, false));
        assert_eq!(clicks.get(), 0, "a hidden button must never fire");
    }

    /// #588 review follow-up: defense in depth for the same bug — even if
    /// `focused_node` somehow still points at a now-hidden button
    /// (bypassing the proactive clear `try_rebuild_scene_from_tree`
    /// normally performs on the very same resize), a hidden node must
    /// never be treated as a real activation target.
    /// `focused_activation_target`'s own visibility check is what this
    /// exercises directly, by restoring the stale focus by hand after a
    /// hiding resize has already cleared it once.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn hidden_focused_button_is_rejected_as_an_activation_target_even_with_stale_focus() {
        use crate::platform::{KeyCode, PhysicalKey};
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let clicks = Rc::new(Cell::new(0u32));
        let clicks_in = Rc::clone(&clicks);
        let core = CoreMikui::new().child(
            Button::new("Save")
                .on_press(move || clicks_in.set(clicks_in.get() + 1))
                .class("hidden sm:block"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let button_id = app.focused_node.expect("the button must be focused");

        // Resize below `sm:`, hiding the button — the proactive clear
        // runs and resets `focused_node`.
        app.resize_scene_viewport(Size::new(600.0, 720.0));
        assert_eq!(app.focused_node, None);

        // Restore the stale focus by hand, simulating a path that
        // bypasses the proactive clear — `focused_activation_target`'s
        // own visibility check must still refuse it.
        app.focused_node = Some(button_id);
        assert!(
            !app.handle_activation_key(PhysicalKey::Code(KeyCode::Space), " ", true, false),
            "a hidden button must never arm a keyboard press, even with stale focus"
        );
        assert!(app.key_pressed_button.is_none());
        assert_eq!(clicks.get(), 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fire_action_ignores_the_theme_toggle_flag_when_the_feature_is_not_armed() {
        // The flag drain is gated by `theme_toggle_enabled` (#569) — a
        // button wired up without the feature armed must stay inert
        // rather than toggling the theme anyway.
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use mikui_runtime::NodeKind;

        let flag = Rc::new(Cell::new(false));
        let flag_in = Rc::clone(&flag);
        let core =
            CoreMikui::new().child(Button::new("Toggle theme").on_press(move || flag_in.set(true)));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.set_theme_toggle_flag(Rc::clone(&flag));
        // `theme_toggle_enabled` left at its default `false`.

        let (button_node, action_id) = {
            let core = Rc::clone(app.core.as_ref().unwrap());
            let core = core.borrow();
            let tree = core.tree();
            let root = tree.root();
            let button_node = tree.get(root).unwrap().children[0];
            let NodeKind::Button(props) = &tree.get(button_node).unwrap().kind else {
                panic!("expected Button")
            };
            (
                button_node,
                props.on_press.expect("action must be registered"),
            )
        };

        app.fire_action(
            crate::pointer::ClickHit {
                node: button_node,
                action: Some(action_id),
                rect: crate::types::Rect::new(
                    crate::types::Point::new(0.0, 0.0),
                    crate::types::Size::new(0.0, 0.0),
                ),
                value_rect: None,
                local_cursor: None,
            },
            crate::types::Point::new(0.0, 0.0),
        );

        assert_eq!(
            *app.theme(),
            WgpuTheme::default(),
            "an unarmed toggle must not swap the theme even if the flag was set"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn toggle_group_roves_without_selection_and_commits_on_release() {
        use mikui_core::components::{Mikui as CoreMikui, Toggle, ToggleGroup, ToggleGroupItem};
        let seen = Rc::new(Cell::new(None));
        let log = Rc::clone(&seen);
        let core = CoreMikui::new()
            .child(
                ToggleGroup::single("Text")
                    .item(ToggleGroupItem::new("A").pressed(true))
                    .item(ToggleGroupItem::new("B").disabled(true))
                    .item(ToggleGroupItem::new("C"))
                    .on_change(move |i, v| log.set(Some((i, v)))),
            )
            .child(Toggle::new().label("Other").pressed(false));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let [a, c, other] = app.focus_order()[..] else {
            panic!()
        };
        assert_eq!(app.tab_order(), [a, other]);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(a));
        let space = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(space, " ", true, false));
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::ArrowRight), false));
        app.handle_activation_key(space, " ", false, false);
        assert_eq!(app.focused_node, Some(c));
        assert_eq!(seen.get(), None);
        assert!(app.handle_activation_key(space, " ", true, false));
        app.handle_activation_key(space, " ", true, true);
        assert_eq!(seen.get(), None);
        assert!(app.handle_activation_key(space, " ", false, false));
        assert_eq!(seen.take(), Some((2, true)));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(other));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(c));
        let point = app
            .hit_tests
            .iter()
            .find(|h| h.node == a)
            .unwrap()
            .rect
            .center();
        app.handle_mouse_press(point, std::time::Instant::now());
        app.handle_mouse_release(point);
        assert_eq!(seen.take(), Some((0, true)));
        assert_eq!(app.focused_node, Some(a));
        assert_eq!(app.tab_order(), [a, other]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_inside_a_toggles_hit_rect_flips_it_and_fires_on_change() {
        // #580: goes through the *real* press/release path
        // (`handle_mouse_press` -> `handle_mouse_release` ->
        // `fire_action`), not a hand-built `ClickHit` — proving a
        // toggle's `HitTestEntry` (always `action: None`, see
        // `bridge::builtins::ToggleRenderer`) still arms and fires end to
        // end, through `mikui_core::components::toggle::activate` rather
        // than `click_hit.action`.
        use mikui_core::components::{Mikui as CoreMikui, Toggle};

        let seen = Rc::new(Cell::new(None));
        let seen_in = Rc::clone(&seen);
        let core = CoreMikui::new().child(
            Toggle::new()
                .checked(false)
                .on_change(move |checked| seen_in.set(Some(checked))),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the toggle must produce a hit-test entry")
            .clone();
        let press = crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();

        // `update_armed_node`'s own "pressed" visual-feedback tracking
        // (#366) is Button-only, so a toggle's press legitimately reports
        // no change here — what matters is that `PointerState::on_press`
        // (a separate, unconditional arm, independent of node kind)
        // still arms it for release to find.
        app.handle_mouse_press(press, now);
        assert!(
            app.handle_mouse_release(press),
            "releasing on the armed toggle must request a redraw"
        );

        assert_eq!(
            seen.get(),
            Some(true),
            "on_change must fire with the toggle's new value"
        );
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(hit.node).unwrap().kind else {
            panic!("expected a Custom toggle node")
        };
        assert_eq!(
            props["checked"],
            serde_json::json!(true),
            "the click must write the flipped value back to the tree"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_and_dragging_a_slider_writes_its_value_through_the_real_pointer_path() {
        // #580/#598: goes through the real press/move/release path
        // (`handle_mouse_press` -> `handle_mouse_release`, with a
        // `CursorMoved`-equivalent `update_slider_drag` in between), not
        // a hand-built `dispatch_custom_click` call — mirroring
        // `clicking_inside_a_toggles_hit_rect_flips_it_and_fires_on_change`'s
        // own "prove it end to end" reasoning. The press alone (no move)
        // must already jump the value to that position, matching a
        // native `<input type="range">`'s own click-to-position.
        use mikui_core::components::{Mikui as CoreMikui, Slider};

        let core = CoreMikui::new().child(Slider::new().min(0.0).max(10.0).step(1.0).value(0.0));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the slider must produce a hit-test entry")
            .clone();
        let left_edge = crate::types::Point::new(
            hit.rect.origin.x + 1.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();

        assert!(
            app.handle_mouse_press(left_edge, now),
            "a press on the slider must request a redraw from the \
             immediate click-to-position jump"
        );
        assert!(app.slider_drag.is_some(), "the press must begin a drag");
        let value_at = |app: &WgpuApp, node: mikui_runtime::NodeId| {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let NodeKind::Custom { props, .. } = &core_ref.tree().get(node).unwrap().kind else {
                panic!("expected a Custom slider node")
            };
            props["value"].as_f64().unwrap()
        };
        assert!(
            value_at(&app, hit.node) < 1.0,
            "a press near the track's left edge must jump the value near \
             its minimum"
        );

        let middle =
            crate::types::Point::new(hit.rect.origin.x + hit.rect.size.width / 2.0, left_edge.y);
        assert!(
            app.update_slider_drag(middle),
            "moving while the drag is in progress must request a redraw"
        );
        assert!(
            (value_at(&app, hit.node) - 5.0).abs() < 0.01,
            "dragging to the track's midpoint must set the value to its \
             own midpoint (5.0 of 0..=10)"
        );

        assert!(
            !app.handle_mouse_release(middle),
            "ending a slider drag has nothing further to fire/rebuild — \
             the value was already written by the drag itself, mirroring \
             end_scroll_thumb_drag's own contract"
        );
        assert!(app.slider_drag.is_none(), "release must end the drag");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dragging_a_slider_past_the_tracks_end_clamps_to_max() {
        use mikui_core::components::{Mikui as CoreMikui, Slider};

        let core = CoreMikui::new().child(Slider::new().min(0.0).max(10.0).step(1.0).value(0.0));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the slider must produce a hit-test entry")
            .clone();
        let press = crate::types::Point::new(
            hit.rect.origin.x,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();
        app.handle_mouse_press(press, now);

        let past_the_end = crate::types::Point::new(hit.rect.origin.x + 10_000.0, press.y);
        app.update_slider_drag(past_the_end);

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(hit.node).unwrap().kind else {
            panic!("expected a Custom slider node")
        };
        assert_eq!(
            props["value"],
            serde_json::json!(10.0),
            "a drag released far past the track's right edge must clamp \
             to max, not overshoot it"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_a_disabled_slider_does_not_begin_a_drag() {
        use mikui_core::components::{Mikui as CoreMikui, Slider};

        let core =
            CoreMikui::new().child(Slider::new().min(0.0).max(10.0).value(3.0).disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the slider must still produce a (disabled) hit-test entry")
            .clone();
        let press = crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();
        app.handle_mouse_press(press, now);

        assert!(
            app.slider_drag.is_none(),
            "a disabled slider's HitTestEntry is filtered by hit_test, so \
             a press on it must never begin a drag"
        );
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(hit.node).unwrap().kind else {
            panic!("expected a Custom slider node")
        };
        assert_eq!(
            props["value"],
            serde_json::json!(3.0),
            "a disabled slider's value must not move on press"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_width_class_on_a_slider_is_honored_by_both_render_and_hit_testing() {
        // #580/#598 review follow-up: `WgpuLeafMeasure::measure_custom`'s
        // `"slider"` arm used to ignore `node.resolved`'s `w-*`/`h-*`
        // class entirely, reserving only `props`/the hardcoded
        // `SLIDER_WIDTH_PX` default in the real layout — `class("w-80")`
        // never touches `props`, so the real post-layout rect stayed
        // 200px wide even though the class asked for 320px. Both
        // `SliderRenderer::render`'s painted geometry and its
        // `HitTestEntry` derive from that same (now-fixed) rect via
        // `ctx.resolved_size`, so this checks both consequences: the
        // painted track width, and a press far enough into the real
        // 320px track that it would have missed the old 200px one.
        use mikui_core::components::{Mikui as CoreMikui, Slider};

        let core =
            CoreMikui::new().child(Slider::new().min(0.0).max(10.0).value(5.0).class("w-80"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the slider must produce a hit-test entry")
            .clone();
        let track_rect = hit.rect;
        assert_eq!(
            track_rect.size.width, 320.0,
            "a `w-80` class must resolve to the real 320px-wide allocated \
             track, not the hardcoded 200px SLIDER_WIDTH_PX default"
        );

        // 310px into the track is well past where the old 200px-wide
        // (plus a small thumb-overhang widening) hit box could ever
        // reach, so a hit here only succeeds against the real 320px box.
        let near_right_edge = crate::types::Point::new(
            track_rect.origin.x + 310.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();
        assert!(
            app.handle_mouse_press(near_right_edge, now),
            "a press 310px into the real 320px-wide track must register a \
             hit and jump the value, not miss the hit test entirely"
        );
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(hit.node).unwrap().kind else {
            panic!("expected a Custom slider node")
        };
        assert!(
            props["value"].as_f64().unwrap() > 9.0,
            "a press 310/320 of the way across the track must jump the \
             value near its max (10.0), not leave it at the initial 5.0 \
             a missed hit would"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn escape_cancels_an_in_progress_slider_drag() {
        // #580/#598 review: `apply_escape_press` already cancelled an
        // in-progress scroll-thumb drag; a slider drag needs the exact
        // same cancellation so a later stray release can't resolve
        // against a drag Escape was supposed to have ended.
        use mikui_core::components::{Mikui as CoreMikui, Slider};

        let core = CoreMikui::new().child(Slider::new().min(0.0).max(10.0).value(0.0));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the slider must produce a hit-test entry")
            .clone();
        let press = crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();
        app.handle_mouse_press(press, now);
        assert!(app.slider_drag.is_some(), "the press must begin a drag");

        assert!(
            app.apply_escape_press(),
            "Escape must report a change when it cancels an in-progress slider drag"
        );
        assert!(
            app.slider_drag.is_none(),
            "Escape must clear the in-progress slider drag"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_slider_blurs_a_previously_focused_text_field() {
        // #580/#598 review follow-up: `begin_slider_drag`/`end_slider_drag`
        // sit *before* `handle_mouse_press`/`handle_mouse_release`'s own
        // text-field blur/focus-sync logic — mirroring
        // `begin_scroll_thumb_drag`/`end_scroll_thumb_drag`'s identical
        // early return is correct for a scrollbar thumb (not a focusable
        // form control, same as a real native scrollbar) but was wrong
        // for a `Slider`: unlike a scrollbar, a real `<input
        // type="range">` *is* an interactive form control, and clicking
        // one blurs whatever else was focused the same way clicking any
        // other control does. Before this fix, a focused `TextField`
        // silently stayed focused through a slider click elsewhere, so
        // subsequent typing kept editing it.
        use mikui_core::components::{Mikui as CoreMikui, Slider, TextField};

        let core = CoreMikui::new()
            .child(TextField::new("hi"))
            .child(Slider::new().min(0.0).max(10.0).value(0.0));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .focus_text_field(field);
        app.focused_node = Some(field);
        app.rebuild_scene_from_tree();

        let slider_hit = app
            .hit_tests
            .iter()
            .find(|h| h.node != field)
            .expect("the slider must also produce a hit-test entry")
            .clone();
        let press = crate::types::Point::new(
            slider_hit.rect.origin.x + slider_hit.rect.size.width / 2.0,
            slider_hit.rect.origin.y + slider_hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();
        assert!(app.handle_mouse_press(press, now));
        assert_eq!(app.focused_node, Some(slider_hit.node));
        assert!(!app.handle_mouse_release(press));

        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(
            core_ref.tree().focused_text_field(),
            None,
            "pressing and releasing on a slider must blur an unrelated \
             previously-focused text field, the same as clicking any \
             other non-text-field control does"
        );
        assert_eq!(app.focused_node, Some(slider_hit.node));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_toggle_with_no_on_change_still_flips_visually_on_click() {
        // #580 (advisor round): `activate` returns `None` both when
        // nothing flipped (disabled/wrong node) and when it flipped but
        // has no registered handler — the two must not collapse into the
        // same "no redraw" behavior. `fire_action`'s `is_toggle` branch
        // now marks the tree dirty and returns `true` unconditionally
        // once `activate` has run, specifically so a toggle with no
        // `on_change` still redraws — it does *not* rely on
        // `update_armed_node`'s own "pressed" visual-feedback tracking
        // (#366), which is Button-only and stays `false` for a toggle's
        // press/release either way.
        use mikui_core::components::{Mikui as CoreMikui, Toggle};

        let core = CoreMikui::new().child(Toggle::new().checked(false));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the toggle must produce a hit-test entry")
            .clone();
        let press = crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();

        app.handle_mouse_press(press, now);
        assert!(
            app.handle_mouse_release(press),
            "fire_action's is_toggle branch must report a redraw \
             unconditionally once activate has run, even with no \
             on_change registered to fire"
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(hit.node).unwrap().kind else {
            panic!("expected a Custom toggle node")
        };
        assert_eq!(
            props["checked"],
            serde_json::json!(true),
            "a toggle with no on_change must still flip on click"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn toggle_theme_switches_between_the_light_default_and_dark() {
        // #552/#549: `WgpuTheme::default()` is the light palette; a
        // freshly constructed app starts there, so the first toggle must
        // land on `WgpuTheme::dark()`.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert_eq!(*app.theme(), WgpuTheme::default());

        app.toggle_theme();
        assert_eq!(
            *app.theme(),
            WgpuTheme::dark(),
            "toggling away from the light default must select the dark preset"
        );

        app.toggle_theme();
        assert_eq!(
            *app.theme(),
            WgpuTheme::default(),
            "toggling away from dark must return to the light default"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn toggle_theme_dirties_a_runtime_tree() {
        let core = mikui_core::components::Mikui::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.update_frame();

        app.toggle_theme();
        assert!(
            app.core().unwrap().borrow().tree().is_dirty(),
            "toggle_theme goes through set_theme, which must dirty the tree \
             so the next frame rebuilds with the new palette"
        );
    }

    /// #552 review: `toggle_theme_dirties_a_runtime_tree` above only
    /// proves the dirty bit flips — not that the *next frame actually
    /// paints the new palette*, which is what #552 asks for ("triggers a
    /// redraw with the new palette"). The real risk is #229's
    /// `WalkCache`: `set_theme` does not reset it the way
    /// `set_text_system`/`set_slug_font_id` do, so a cached, unchanged
    /// subtree could in principle be spliced back in with its *old*
    /// theme's colors baked in. Exercise the real `update_frame` path
    /// end to end against a live `Button` and assert its painted `Quad`
    /// fill actually changes.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn toggle_theme_repaints_a_button_fill_on_the_next_frame() {
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use mikui_runtime::ButtonVariant;

        let core = CoreMikui::new().child(Button::new("Press").variant(ButtonVariant::Primary));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.update_frame();

        let button_fill = |app: &WgpuApp| {
            app.scene()
                .primitives
                .iter()
                .find_map(|p| match p {
                    crate::types::Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("the Button must paint at least one Quad")
        };

        let light_fill = button_fill(&app);
        assert_eq!(
            light_fill,
            WgpuTheme::default().tokens.button_default_idle_fill,
            "sanity check: the first frame must already reflect the light default"
        );

        app.toggle_theme();
        assert!(
            app.update_frame(),
            "a dirtied tree after toggle_theme must actually rebuild on the \
             next update_frame call"
        );
        let dark_fill = button_fill(&app);
        assert_eq!(
            dark_fill,
            WgpuTheme::dark().tokens.button_default_idle_fill,
            "the repainted frame must carry the dark preset's button fill, \
             not a stale WalkCache subtree still painted with the light one"
        );
        assert_ne!(
            light_fill, dark_fill,
            "the two presets' button fills must actually differ for this \
             test to prove anything"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fresh_app_defaults_to_light_theme_mode_not_system() {
        // #555/#549/#550: a brand-new app must not silently flip to the
        // OS's dark preference the moment `System` becomes available —
        // `System` is an explicit opt-in via `set_theme_mode`.
        let app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert_eq!(app.theme_mode(), ThemeMode::Light);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_theme_mode_system_resolves_to_light_with_no_window() {
        // No real window exists on this path (no `resumed` call), so
        // `current_system_dark` has no OS signal to read —
        // `ThemeMode::resolve_dark`'s own documented no-signal fallback
        // (light) must apply, not a panic or a stale theme.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.set_theme_mode(ThemeMode::System);
        assert_eq!(app.theme_mode(), ThemeMode::System);
        assert_eq!(*app.theme(), WgpuTheme::default());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn set_theme_mode_light_and_dark_pin_the_matching_preset() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));

        app.set_theme_mode(ThemeMode::Dark);
        assert_eq!(app.theme_mode(), ThemeMode::Dark);
        assert_eq!(*app.theme(), WgpuTheme::dark());

        app.set_theme_mode(ThemeMode::Light);
        assert_eq!(app.theme_mode(), ThemeMode::Light);
        assert_eq!(*app.theme(), WgpuTheme::default());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn explicit_set_theme_and_toggle_theme_leave_system_mode() {
        // #555: once `System` is active, a direct preset pick (or the F6
        // toggle, which goes through `set_theme`) must stick — the next
        // OS appearance change can't silently clobber it.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.set_theme_mode(ThemeMode::System);

        app.set_theme(WgpuTheme::dark());
        assert_eq!(
            app.theme_mode(),
            ThemeMode::Dark,
            "an explicit set_theme call must leave System"
        );

        app.set_theme_mode(ThemeMode::System);
        app.toggle_theme();
        assert_ne!(
            app.theme_mode(),
            ThemeMode::System,
            "toggle_theme goes through set_theme, so it must leave System too"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn resize_redraw_pump_starts_idle() {
        // A freshly-constructed app has a quiescent pump — no redraw is
        // requested until a resize event arms it.
        let app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert_eq!(app.resize_redraw_pending, 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arm_resize_redraw_pump_sets_to_max() {
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        assert_eq!(app.resize_redraw_pending, RESIZE_REDRAW_PUMP_TICKS);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arm_resize_redraw_pump_resets_not_stacks() {
        // Codex Q2: subsequent arms reset to max, no stacking.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        app.arm_resize_redraw_pump();
        app.arm_resize_redraw_pump();
        assert_eq!(app.resize_redraw_pending, RESIZE_REDRAW_PUMP_TICKS);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn consume_resize_redraw_frame_decrements() {
        // The pump is armed by being asked (read-only) but drained only by
        // consuming a presented frame.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        assert!(app.resize_redraw_pump_armed());
        app.consume_resize_redraw_frame();
        assert_eq!(app.resize_redraw_pending, RESIZE_REDRAW_PUMP_TICKS - 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn consume_resize_redraw_frame_caps_at_zero() {
        // Cap prevents unbounded redraw spinning — consume N+1 frames, pump
        // must decay to 0, report disarmed, and not underflow.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        for _ in 0..RESIZE_REDRAW_PUMP_TICKS {
            app.consume_resize_redraw_frame();
        }
        assert_eq!(app.resize_redraw_pending, 0);
        assert!(!app.resize_redraw_pump_armed());
        app.consume_resize_redraw_frame(); // safe; no underflow
        assert_eq!(app.resize_redraw_pending, 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn drawn_decrements_resize_redraw_pending() {
        // Budgeted resize-redraw pump (operator's 2026-06-09 deep-read): the pump
        // decays on presented frames, so a `Drawn` outcome consumes exactly
        // one frame of the budget. Note this DECREMENTS by one — it does not
        // CLEAR the pump (the earlier Codex Q3 "Drawn does not clear" still
        // holds; "decrement by 1" is the corrected mechanism).
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        let pre = app.resize_redraw_pending;
        let _ = app.handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
        assert_eq!(
            app.resize_redraw_pending,
            pre - 1,
            "Drawn must decrement the resize pump by exactly one frame"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn skipped_does_not_consume_resize_redraw_budget() {
        // Budgeted resize-redraw pump: skipped frames don't burn the pump budget.
        // Critical for fast-drag scenarios where GPU pressure may cause
        // some frames to skip — the pump must keep retrying without
        // counting skipped frames against the active-redraw window.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        let pre = app.resize_redraw_pending;
        let _ = app.handle_render_outcome_for_redraw(crate::render::RenderOutcome::Skipped);
        assert_eq!(
            app.resize_redraw_pending, pre,
            "Skipped must not decrement resize pump"
        );
    }

    // ---- #101: active-resize-window guard for the CursorMoved M2 bridge ----

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn active_resize_window_closed_until_first_arm() {
        // A freshly-constructed app has never resized: idle cursor moves must
        // NOT schedule redraws (idle-quiescence invariant).
        let app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        assert_eq!(app.last_resize_frame, None);
        assert!(
            !app.in_active_resize_window(),
            "cursor moves before any resize must stay quiescent"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arm_opens_active_resize_window() {
        // M2: a cursor move within the active-resize window schedules a redraw.
        // Arming on `Resized` opens the window, so the guard reads true
        // immediately afterward.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        assert_eq!(app.last_resize_frame, Some(0));
        assert!(
            app.in_active_resize_window(),
            "cursor-during-active-resize-window must schedule a redraw"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn active_resize_window_open_until_timeout() {
        // The window stays open for the full RESIZE_ACTIVE_WINDOW_FRAMES span
        // (so the cursor bridge spans the gap between successive `Resized`
        // events during a fast drag).
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        // The last frame still inside the window.
        app.frame_counter = RESIZE_ACTIVE_WINDOW_FRAMES - 1;
        assert!(
            app.in_active_resize_window(),
            "window must remain open up to the frame before the timeout"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn active_resize_window_expires_after_timeout() {
        // Once the timeout elapses, idle cursor moves must NOT schedule
        // redraws — independent of pump state. This is the load-bearing
        // idle-quiescence guard: the gesture ended, so the M2 bridge closes.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        app.frame_counter = RESIZE_ACTIVE_WINDOW_FRAMES;
        assert!(
            !app.in_active_resize_window(),
            "cursor-outside-window must NOT schedule a redraw once the timeout elapses"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn active_resize_window_guard_independent_of_drained_pump() {
        // Codex 2026-06-09 #101 review P1#2: the guard must NOT be the circular
        // `resize_redraw_pending > 0` predicate. Drain the pump completely but
        // stay within the frame timeout — the window must remain open so the
        // cursor bridge can still fire when the pump has no budget left.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        for _ in 0..RESIZE_REDRAW_PUMP_TICKS {
            app.consume_resize_redraw_frame();
        }
        assert!(!app.resize_redraw_pump_armed(), "pump fully drained");
        assert!(
            app.in_active_resize_window(),
            "active-resize window must outlive a drained pump (not circular)"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn re_arm_reopens_active_resize_window_after_partial_decay() {
        // A fresh `Resized` mid-gesture renews the window from the current
        // frame — mirroring the pump's reset-not-stack arm semantics.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        app.frame_counter = RESIZE_ACTIVE_WINDOW_FRAMES - 1;
        assert!(app.in_active_resize_window());
        // Another Resized arrives just before expiry: re-stamp to "now".
        app.arm_resize_redraw_pump();
        assert_eq!(app.last_resize_frame, Some(RESIZE_ACTIVE_WINDOW_FRAMES - 1));
        // Advance to what would have been expiry under the first arm.
        app.frame_counter = RESIZE_ACTIVE_WINDOW_FRAMES;
        assert!(
            app.in_active_resize_window(),
            "a fresh Resized must renew the active-resize window"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn active_resize_window_saturates_no_underflow() {
        // `frame_counter` saturates rather than wrapping; the guard's
        // `saturating_sub` must never panic or read true for a stale arm even
        // at the counter ceiling.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.frame_counter = u32::MAX;
        app.arm_resize_redraw_pump();
        assert!(
            app.in_active_resize_window(),
            "armed at the ceiling is fresh"
        );
        // about_to_wait would saturate here, not wrap; the window then closes
        // because the arm frame can never advance past the saturated counter.
        assert_eq!(app.frame_counter.saturating_add(1), u32::MAX);
    }

    // ---- #101: M2 bridge is macOS-only (Codex round-N P1) ----

    #[cfg(target_os = "macos")]
    #[test]
    fn cursor_moved_bridge_fires_inside_window_on_macos() {
        // On macOS — the sole platform with the #101 fast-shrink residual —
        // a CursorMoved inside the active-resize window DOES drive the bridge.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        assert!(app.in_active_resize_window(), "precondition: window open");
        assert!(
            app.cursor_moved_should_request_redraw(),
            "macOS: cursor-during-active-resize-window must drive the M2 bridge"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn cursor_moved_bridge_quiescent_outside_window_on_macos() {
        // Even on macOS, the bridge stays quiescent once the window expires —
        // the idle-quiescence invariant holds regardless of platform.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        app.frame_counter = RESIZE_ACTIVE_WINDOW_FRAMES;
        assert!(
            !app.in_active_resize_window(),
            "precondition: window expired"
        );
        assert!(
            !app.cursor_moved_should_request_redraw(),
            "macOS: cursor outside the active-resize window must not redraw"
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn cursor_moved_bridge_disabled_on_non_macos() {
        // Codex round-N P1: the M2 bridge is scoped to macOS. On Windows/Linux,
        // even with the active-resize window wide open, a CursorMoved must NOT
        // drive a redraw — those platforms have no fast-shrink residual and the
        // brief requires them unchanged. The shared state machine itself still
        // works (`in_active_resize_window` reads true); only the bridge gates.
        let mut app = WgpuApp::new(Scene::new(Size::new(800.0, 600.0)));
        app.arm_resize_redraw_pump();
        assert!(
            app.in_active_resize_window(),
            "shared state machine still tracks the window on non-macOS"
        );
        assert!(
            !app.cursor_moved_should_request_redraw(),
            "non-macOS: the M2 cursor bridge must be compiled out / disabled"
        );
    }

    // ---- #312: TextField click-to-focus / keyboard editing ----

    #[cfg(not(target_arch = "wasm32"))]
    fn text_field_node(app: &WgpuApp) -> NodeId {
        let core = app.core.as_ref().expect("app built with_app_tree");
        let core_ref = core.borrow();
        let root = core_ref.tree().get(core_ref.tree().root()).unwrap();
        root.children[0]
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_an_enabled_text_field_focuses_it() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);

        assert!(app.handle_text_field_focus_click(Some(field)));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(field)
        );
        // Focusing the already-focused field again is a no-op.
        assert!(!app.handle_text_field_focus_click(Some(field)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_disabled_text_field_does_not_focus_it() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);

        assert!(!app.handle_text_field_focus_click(Some(field)));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            None
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_elsewhere_blurs_the_focused_text_field() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.handle_text_field_focus_click(None));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            None
        );
    }

    // ---- #446: native `TextField` click-to-caret / drag-select ----

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_a_text_field_positions_the_caret_under_the_click() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);

        // The regression this issue exists for: before #446, a press on a
        // `TextField` only ever focused it (`handle_text_field_focus_click`)
        // and never touched its caret at all.
        let drag = app.begin_text_field_drag(Some(field), text_rect.origin.x);
        assert_eq!(drag, Some((field, 0)));
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.caret, 0);
        assert_eq!(f.anchor, None, "a plain click collapses any selection");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_a_disabled_text_field_does_not_begin_a_drag() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);

        assert_eq!(app.begin_text_field_drag(Some(field), 0.0), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dragging_after_a_press_extends_the_selection_from_the_press_anchor() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);

        let drag = app.begin_text_field_drag(Some(field), text_rect.origin.x);
        app.text_field_drag = drag;
        let (_, anchor) = drag.expect("press landed on the field");
        assert_eq!(anchor, 0);

        // Drag out to the end of the text: the same anchor/caret mechanics
        // keyboard Shift+End already drives through `TextEditState`, just
        // driven by mouse position instead of a key press.
        assert!(
            app.extend_text_field_drag_selection(text_rect.origin.x + text_rect.size.width + 100.0)
        );
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.caret, "hello world".len());
        assert_eq!(f.anchor, Some(0));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn extending_a_drag_with_nothing_in_progress_is_a_no_op() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        assert!(app.text_field_drag.is_none());
        assert!(!app.extend_text_field_drag_selection(50.0));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn releasing_a_drag_outside_the_field_keeps_it_focused_instead_of_blurring() {
        use crate::types::Point;

        // #446 follow-up regression (post-merge codex review): the
        // release handler used to clear `text_field_drag` before
        // computing the click/focus decision, so a release that lands
        // past the field's own edge — `on_release` sees no hit-test
        // entry there — fell through to the ordinary "clicked
        // elsewhere" blur path even though the user never actually left
        // this field's drag gesture.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let press = Point::new(field_rect.origin.x + 5.0, field_rect.origin.y + 5.0);

        let armed = app.pointer.on_press(&app.hit_tests, press);
        app.text_field_drag = app.begin_text_field_drag(armed, press.x);
        assert!(
            app.text_field_drag.is_some(),
            "the press landed on the field"
        );

        let release = Point::new(field_rect.origin.x + field_rect.size.width + 500.0, press.y);
        assert!(
            app.handle_mouse_release(release),
            "completing a drag still needs a repaint"
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(
            core_ref.tree().focused_text_field(),
            Some(field),
            "a release that completes a text-field drag must not blur it"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_drag_survives_the_cursor_leaving_and_returning_to_the_window() {
        use crate::types::Point;

        // #446 follow-up regression (codex review): `CursorLeft` used to
        // discard `text_field_drag` outright, so moving back in and
        // releasing over the dragged field failed to extend or complete
        // the selection — a real text-selection drag should survive
        // moving briefly outside the window while the button is held.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let press = Point::new(text_rect.origin.x, text_rect.origin.y);

        let armed = app.pointer.on_press(&app.hit_tests, press);
        app.text_field_drag = app.begin_text_field_drag(armed, press.x);
        assert!(
            app.text_field_drag.is_some(),
            "the press landed on the field"
        );

        // Cursor leaves the window mid-drag.
        app.handle_cursor_left();
        assert_eq!(
            app.text_field_drag,
            Some((field, 0)),
            "a drag in progress must survive the cursor leaving the window"
        );

        // Cursor returns and keeps extending the same selection.
        assert!(
            app.extend_text_field_drag_selection(text_rect.origin.x + text_rect.size.width + 100.0)
        );
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.caret, "hello world".len());
        assert_eq!(f.anchor, Some(0));
    }

    // ---- #581: native `Textarea` click-to-focus / click-to-caret /
    // keyboard editing ----

    #[cfg(not(target_arch = "wasm32"))]
    fn textarea_node(app: &WgpuApp) -> NodeId {
        let core = app.core.as_ref().expect("app built with_app_tree");
        let core_ref = core.borrow();
        let root = core_ref.tree().get(core_ref.tree().root()).unwrap();
        root.children[0]
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn textarea_value(app: &WgpuApp, id: NodeId) -> String {
        let core = app.core.as_ref().unwrap();
        let core_ref = core.borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(id).unwrap().kind else {
            panic!("expected a Custom textarea node")
        };
        props
            .get("value")
            .and_then(|v| v.as_str())
            .unwrap()
            .to_string()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn textarea_caret(app: &WgpuApp, id: NodeId) -> usize {
        let core = app.core.as_ref().unwrap();
        let core_ref = core.borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(id).unwrap().kind else {
            panic!("expected a Custom textarea node")
        };
        props.get("caret").and_then(|v| v.as_u64()).unwrap() as usize
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_an_enabled_textarea_focuses_it_like_a_text_field() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the textarea is hit-testable once rebuilt")
            .rect;
        let press = crate::types::Point::new(field_rect.origin.x + 5.0, field_rect.origin.y + 5.0);

        let armed = app.pointer.on_press(&app.hit_tests, press);
        assert!(app.handle_text_field_focus_click(armed));
        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(core_ref.tree().focused_text_field(), Some(field));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_width_class_on_a_textarea_is_honored_by_both_render_and_hit_testing() {
        // Review follow-up, same bug class `a_width_class_on_a_slider_
        // is_honored_by_both_render_and_hit_testing` fixed: `TextareaRenderer::
        // render` read `width`/`height` from `props`/the hardcoded
        // `TEXTAREA_WIDTH_PX` default, ignoring `ctx.resolved_size` (the
        // real `mikui_layout`-allocated size, which already honors a
        // `w-*` class) entirely — `class("w-96")` never touches `props`,
        // so the real post-layout rect stayed 240px wide even though the
        // class asked for 384px.
        //
        // `TextareaRenderer::render` computes `rect` once and reuses it
        // for both the `components::textarea` paint call and this same
        // `HitTestEntry.rect` below — so asserting the hit-test rect's
        // width here *is* asserting the painted box width too, not an
        // independently-derived value that could happen to agree.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("hi").class("w-96"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit_rect = app
            .hit_tests
            .first()
            .expect("the textarea must produce a hit-test entry")
            .rect;
        assert_eq!(
            hit_rect.size.width, 384.0,
            "a `w-96` class must resolve to the real 384px-wide allocated \
             box, not the hardcoded 240px TEXTAREA_WIDTH_PX default"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_width_class_on_a_select_is_honored_by_both_render_and_hit_testing() {
        // Review follow-up, same bug class the `Textarea`/`Slider`
        // versions of this test fixed: `SelectRenderer::render` read
        // `width` from `props`/the hardcoded `SELECT_WIDTH_PX` default,
        // ignoring `ctx.resolved_size` entirely — `class("w-96")` never
        // touches `props`, so the real post-layout rect stayed 200px
        // wide even though the class asked for 384px.
        //
        // `SelectRenderer::render` computes `width` once and reuses it
        // for both the `components::select` paint call (via
        // `trigger_rect`/`whole_rect`) and this same `HitTestEntry.rect`
        // below — so asserting the hit-test rect's width here *is*
        // asserting the painted box width too.
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Select::new()
                .option("A")
                .class("w-96"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit_rect = app
            .hit_tests
            .first()
            .expect("the select must produce a hit-test entry")
            .rect;
        assert_eq!(
            hit_rect.size.width, 384.0,
            "a `w-96` class must resolve to the real 384px-wide allocated \
             box, not the hardcoded 200px SELECT_WIDTH_PX default"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_height_class_on_a_radio_group_keeps_painting_and_hit_testing_consistent() {
        // Review follow-up, same bug class the `Textarea`/`Slider`/
        // `Select` versions of this test fixed, extended to RadioGroup's
        // own *vertical* row geometry (the review's own finding):
        // `RadioGroupRenderer::render` read `height` only from `props`/
        // the hardcoded default, ignoring `ctx.resolved_size` — a
        // `class("h-36")` (144px) never touched `props`, so the real
        // post-layout rect stayed at the ~72px default even though the
        // class asked for 144px, and a click on a row's own painted
        // label resolved to the wrong option — the review's own
        // `height: 144` repro, reproduced here through a class instead
        // of a literal prop.
        use mikui_core::components::RadioGroup;
        let core = mikui_core::components::Mikui::new().child(
            RadioGroup::new()
                .option("A")
                .option("B")
                .option("C")
                .class("h-36"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let hit = app
            .hit_tests
            .first()
            .expect("the radio group must produce a hit-test entry")
            .clone();
        assert_eq!(
            hit.rect.size.height, 144.0,
            "a `h-36` class must resolve to the real 144px-tall allocated \
             box, not the ~72px default"
        );

        // Row height is `144.0 / 3 == 48.0` — click row 1's own
        // midpoint (y = 48.0 + 24.0 = 72.0), the review's own repro.
        let click_point =
            crate::types::Point::new(hit.rect.origin.x + 10.0, hit.rect.origin.y + 72.0);
        let now = std::time::Instant::now();
        app.handle_mouse_press(click_point, now);
        assert!(app.handle_mouse_release(click_point));

        {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let NodeKind::Custom { props, .. } = &core_ref.tree().get(hit.node).unwrap().kind
            else {
                panic!("expected a Custom radio_group node")
            };
            assert_eq!(
                props["selected"],
                serde_json::json!(1),
                "a click on row 1's own painted label must select option 1, \
                 not option 0"
            );
        }

        // Re-render and confirm the now-selected dot actually *paints*
        // inside row 1's own real (144/3 = 48px) band — not row 0's
        // band, which `components::radio_group`'s own fixed-24px-row
        // regression would have painted it in regardless of what
        // `selected` reports, leaving the dot's own screen position
        // disagreeing with the just-resolved click.
        app.rebuild_scene_from_tree();
        let dot_quad = app
            .scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                crate::types::Primitive::Quad(q)
                    if q.fill == WgpuTheme::default().radio_group().indicator_fill =>
                {
                    Some(q)
                }
                _ => None,
            })
            .next()
            .expect("the selected option must paint its inner dot");
        let row_1_band = (hit.rect.origin.y + 48.0)..(hit.rect.origin.y + 96.0);
        assert!(
            row_1_band.contains(&dot_quad.rect.origin.y),
            "the selected dot must paint inside row 1's own 48px-tall \
             band ({row_1_band:?}), not row 0's, at y={}",
            dot_quad.rect.origin.y
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_size_class_on_a_checkbox_is_honored_by_both_render_and_hit_testing() {
        // Review follow-up (round 3): `CheckboxRenderer::render` read
        // `width`/`height` only from `props`/the hardcoded 18×18 default,
        // ignoring `ctx.resolved_size` — `class("w-12 h-12")` never
        // touches `props`, so the real post-layout box stayed 18×18 even
        // though the class asked for 48×48. `CheckboxRenderer::render`
        // computes `rect` once and reuses it for both the
        // `components::checkbox` paint call and this same
        // `HitTestEntry.rect` below — so asserting the hit-test rect's
        // size here *is* asserting the painted box size too.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Checkbox::new().class("w-12 h-12"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        // The hit rect is the *painted box* expanded by
        // `CheckboxStyle::hit_padding` on every side (a bigger invisible
        // click target around a visually small box) — not equal to the
        // resolved box size itself.
        let hit_padding = WgpuTheme::default().checkbox().hit_padding;
        let hit_rect = app
            .hit_tests
            .first()
            .expect("the checkbox must produce a hit-test entry")
            .rect;
        assert_eq!(
            hit_rect.size,
            crate::types::Size::new(48.0 + 2.0 * hit_padding, 48.0 + 2.0 * hit_padding),
            "a `w-12 h-12` class must resolve to the real 48×48 allocated \
             box (plus hit_padding), not the hardcoded 18×18 default"
        );

        let box_quad = app
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                crate::types::Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .expect("the checkbox must paint its box quad first");
        assert_eq!(
            box_quad.rect.size,
            crate::types::Size::new(48.0, 48.0),
            "the painted box itself must also be 48×48, agreeing with the \
             hit-test rect's own (padded) size"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_size_class_on_tabs_sizes_the_wrapper_without_stretching_the_bar() {
        // Review follow-up (round 3): `Tabs::class` targets the wrapper
        // `View` `lower_to_tree` builds, not the `"tabs"` bar Custom node
        // itself (see `components::tabs::lower_to_tree`'s own doc) —
        // mirroring `mikui-web`'s own `.tabs-list { display: inline-flex }`
        // (shadcn's default: the bar hugs its label content, it never
        // stretches to fill a wider wrapper). So a `class("w-96 h-16")`
        // must size the *wrapper* to 384×64 while the bar keeps its own
        // intrinsic (label-count-derived) size — asserting the opposite
        // (the bar itself stretching) would be a *regression* against
        // web, not a fix. `measure_custom`/`TabsRenderer`'s own
        // `ctx.resolved_size` fix (exercised directly, at the node-style
        // level, by `measure_custom_honors_an_explicit_width_and_height_
        // on_a_tabs_node` in `walker.rs`) only ever matters for a node
        // whose *own* style actually carries a class, which a raw/future
        // `"tabs"` Custom node could, even though the public `Tabs`
        // builder itself never produces one.
        use mikui_core::components::Tabs;
        use mikui_core::prelude::View;

        let core = mikui_core::components::Mikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .class("w-96 h-16"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        let core_ref = app.core.as_ref().unwrap().borrow();
        let wrapper = core_ref
            .tree()
            .get(core_ref.tree().root())
            .unwrap()
            .children[0];
        let bar = core_ref.tree().get(wrapper).unwrap().children[0];
        assert!(matches!(
            core_ref.tree().get(bar).map(|n| &n.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "tabs"
        ));

        let wrapper_rect = app
            .layouts
            .iter()
            .find(|l| l.node == wrapper)
            .expect("the wrapper must be laid out")
            .rect;
        assert_eq!(
            wrapper_rect.size,
            crate::types::Size::new(384.0, 64.0),
            "a `w-96 h-16` class must size the wrapper to 384×64"
        );

        let bar_rect = app
            .hit_tests
            .iter()
            .find(|entry| entry.node == bar)
            .expect("the tabs bar must produce a hit-test entry")
            .rect;
        assert_eq!(
            bar_rect.size,
            crate::types::Size::new(
                2.0 * crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX,
                crate::components::SEGMENTED_SELECT_HEIGHT_PX,
            ),
            "the bar itself must keep hugging its own label-count-derived \
             size, matching mikui-web's `.tabs-list` inline-flex display \
             — the wrapper's own class must not stretch it"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_disabled_textarea_does_not_focus_it() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("hi").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);

        assert!(!app.handle_text_field_focus_click(Some(field)));
        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(core_ref.tree().focused_text_field(), None);
    }

    /// #581 review: `clicking_an_enabled_textarea_focuses_it_like_a_
    /// text_field` above calls `handle_text_field_focus_click` directly —
    /// this exercises the real release path instead
    /// (`handle_mouse_press` -> `handle_mouse_release`, same shape
    /// `a_toggle_with_no_on_change_still_flips_visually_on_click` above
    /// uses), confirming a `"textarea"` `Custom` node (`action: None`)
    /// actually reaches `handle_text_field_focus_click` through that
    /// real pointer-gesture path rather than being filtered out earlier
    /// by whatever decides a hit is "just" an inert `action: None`
    /// control.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_and_releasing_on_an_enabled_textarea_focuses_it_via_the_real_release_path() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the textarea is hit-testable once rebuilt")
            .rect;
        let press = crate::types::Point::new(field_rect.origin.x + 5.0, field_rect.origin.y + 5.0);
        let now = std::time::Instant::now();

        app.handle_mouse_press(press, now);
        assert!(
            app.handle_mouse_release(press),
            "a release that focuses a textarea must report a change, so \
             the caller rebuilds + redraws to reflect it"
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(core_ref.tree().focused_text_field(), Some(field));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_a_textarea_positions_the_caret_under_the_click() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("abcd\nxy\nefgh"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the textarea is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let line_height = app
            .theme
            .input(true)
            .text_style
            .line_height_px
            .max(app.theme.input(true).text_style.font_size_px);

        // A click on line 2 ("xy"), at its own text origin, resolves to
        // byte offset 5 ("abcd\n".len()) — line 0's own 5 bytes
        // (including its newline) plus column 0 of line 1.
        let cursor =
            crate::types::Point::new(text_rect.origin.x, text_rect.origin.y + line_height + 1.0);
        let hit = app.place_textarea_caret(Some(field), cursor);
        assert_eq!(hit, Some(field));
        assert_eq!(textarea_caret(&app, field), 5);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_a_disabled_textarea_does_not_place_a_caret() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("hi").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);

        assert_eq!(
            app.place_textarea_caret(Some(field), crate::types::Point::new(0.0, 0.0)),
            None
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn typing_into_a_focused_textarea_inserts_at_the_caret() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new(""));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .focus_text_field(field);

        assert!(app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::KeyA), Some("a")));
        assert_eq!(textarea_value(&app, field), "a");
        assert_eq!(textarea_caret(&app, field), 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn enter_inserts_a_newline_in_a_focused_textarea_instead_of_being_swallowed() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);
        {
            let core = app.core.as_ref().unwrap();
            let mut core_mut = core.borrow_mut();
            core_mut.tree_mut().focus_text_field(field);
            mikui_core::components::textarea::edit(core_mut.tree_mut(), field, |state| {
                *state = mikui_core::headless::TextareaEditState::from_parts("ab", 2, None);
            });
        }

        assert!(app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::Enter), None));
        assert_eq!(textarea_value(&app, field), "ab\n");
        assert_eq!(textarea_caret(&app, field), 3);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arrow_up_down_move_between_lines_in_a_focused_textarea() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("abcd\nxy\nefgh"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = textarea_node(&app);
        {
            let core = app.core.as_ref().unwrap();
            let mut core_mut = core.borrow_mut();
            core_mut.tree_mut().focus_text_field(field);
            mikui_core::components::textarea::edit(core_mut.tree_mut(), field, |state| {
                *state =
                    mikui_core::headless::TextareaEditState::from_parts("abcd\nxy\nefgh", 3, None);
            });
        }

        assert!(app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::ArrowDown), None));
        // Line 1 ("xy") is shorter than column 3, so the caret clamps to
        // its own end (byte 7) while remembering the original column.
        assert_eq!(textarea_caret(&app, field), 7);

        assert!(app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::ArrowDown), None));
        // Back on a long-enough line, the remembered column (3) wins.
        assert_eq!(textarea_caret(&app, field), 11);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_key_with_nothing_focused_is_a_no_op() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();

        assert!(!app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::KeyA), Some("a")));
    }

    // ---- #571: double-click to select word ----

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn double_clicking_a_word_selects_it_instead_of_dragging() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        // Comfortably inside "email" (bytes 7..12 of "not-an-email") —
        // char index 9 ('a' of "email").
        let advance = mikui_text::GLYPH_ADVANCE_PX
            * mikui_text::bitmap_scale(app.theme.input(true).text_style.font_size_px);
        let press =
            crate::types::Point::new(text_rect.origin.x + 9.5 * advance, text_rect.origin.y);
        let first_time = std::time::Instant::now();

        // First press+release: a plain click through the real
        // event-handler path, same as any other single click — it
        // seeds `last_press` for the next press to compare
        // against.
        assert!(app.handle_mouse_press(press, first_time));
        assert!(
            app.text_field_drag.is_some(),
            "the press landed on the field"
        );
        app.handle_mouse_release(press);

        // Second press, same spot, well inside the double-click
        // interval/radius: selects the whole word instead of extending
        // a drag from a bare caret.
        let second_time = first_time + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, second_time));
        assert!(
            app.text_field_drag.is_none(),
            "a word-select must not begin a drag"
        );
        app.handle_mouse_release(press);

        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(
            core_ref.tree().focused_text_field(),
            Some(field),
            "the field stays focused across both clicks"
        );
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.anchor, Some("not-an-".len()));
        assert_eq!(f.caret, "not-an-email".len());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn double_clicking_past_a_glyphs_midpoint_still_selects_that_glyphs_word() {
        // Regression for the nearest-boundary bug (#571 review): a click
        // on the right half of a character used to resolve, via
        // `caret_for_x`'s nearest-distance search, to the boundary AFTER
        // it — so the word-range scan classified the wrong neighboring
        // char. A click on the right 75% of the "t" in "not-an-email"
        // must still select "not", not the hyphen run after it.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let advance = mikui_text::GLYPH_ADVANCE_PX
            * mikui_text::bitmap_scale(app.theme.input(true).text_style.font_size_px);
        let press =
            crate::types::Point::new(text_rect.origin.x + 2.75 * advance, text_rect.origin.y);
        let first_time = std::time::Instant::now();

        assert!(app.handle_mouse_press(press, first_time));
        app.handle_mouse_release(press);
        let second_time = first_time + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, second_time));
        app.handle_mouse_release(press);

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.anchor, Some(0));
        assert_eq!(f.caret, "not".len());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_second_click_outside_the_double_click_interval_resets_the_click_count() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        let press = crate::types::Point::new(0.0, 0.0);
        let first_time = std::time::Instant::now();

        let mut app = app;
        app.last_press = Some((field, press, first_time, 1));
        let too_late =
            first_time + WgpuApp::DOUBLE_CLICK_INTERVAL + std::time::Duration::from_millis(1);
        assert_eq!(app.press_click_count(Some(field), press, too_late), 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_second_click_too_far_away_resets_the_click_count() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        let first_press = crate::types::Point::new(0.0, 0.0);
        let now = std::time::Instant::now();
        app.last_press = Some((field, first_press, now, 1));

        let far_press =
            crate::types::Point::new(first_press.x + WgpuApp::DOUBLE_CLICK_RADIUS + 1.0, 0.0);
        assert_eq!(app.press_click_count(Some(field), far_press, now), 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_second_click_on_a_different_field_resets_the_click_count() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello"))
            .child(mikui_core::components::TextField::new("world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let core_ref = app.core.as_ref().unwrap().clone();
        let other_field = {
            let core_ref = core_ref.borrow();
            let root = core_ref.tree().get(core_ref.tree().root()).unwrap();
            root.children[1]
        };
        let field = text_field_node(&app);
        let press = crate::types::Point::new(0.0, 0.0);
        let now = std::time::Instant::now();
        app.last_press = Some((field, press, now, 1));

        assert_eq!(app.press_click_count(Some(other_field), press, now), 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn triple_clicking_a_text_field_selects_its_entire_value() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let press = crate::types::Point::new(text_rect.origin.x, text_rect.origin.y);
        let t0 = std::time::Instant::now();

        assert!(app.handle_mouse_press(press, t0));
        app.handle_mouse_release(press);
        let t1 = t0 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t1));
        app.handle_mouse_release(press);
        let t2 = t1 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t2));
        assert!(
            app.text_field_drag.is_none(),
            "a triple-click select-all must not begin a drag"
        );
        app.handle_mouse_release(press);

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.anchor, Some(0));
        assert_eq!(f.caret, "not-an-email".len());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_fourth_click_stays_at_select_all_rather_than_cycling_back() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        let press = crate::types::Point::new(0.0, 0.0);
        let now = std::time::Instant::now();

        let mut app = app;
        app.last_press = Some((field, press, now, 3));
        assert_eq!(app.press_click_count(Some(field), press, now), 3);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn releasing_a_double_click_outside_the_field_keeps_it_focused_and_the_selection() {
        // #571 follow-up regression: a word-select never sets
        // `text_field_drag` (it deliberately never begins a drag), so
        // `handle_mouse_release` used to have no way to tell this
        // release belongs to the field a double-click just selected a
        // word in — it fell through to the ordinary click-miss path and
        // blurred the field, dropping the selection the double-click had
        // just made.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        // Comfortably inside "email" (bytes 7..12 of "not-an-email") —
        // char index 9 ('a' of "email"), same spot the double-click
        // tests above already use.
        let advance = mikui_text::GLYPH_ADVANCE_PX
            * mikui_text::bitmap_scale(app.theme.input(true).text_style.font_size_px);
        let press =
            crate::types::Point::new(text_rect.origin.x + 9.5 * advance, text_rect.origin.y);
        let t0 = std::time::Instant::now();

        // First click, released normally.
        assert!(app.handle_mouse_press(press, t0));
        app.handle_mouse_release(press);

        // Second click, same spot: selects "email" instead of dragging.
        let t1 = t0 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t1));
        assert!(
            app.text_field_drag.is_none(),
            "a word-select must not begin a drag"
        );

        // The second click's release lands well outside the field
        // entirely — the regression case.
        let release =
            crate::types::Point::new(field_rect.origin.x + field_rect.size.width + 500.0, press.y);
        assert!(
            app.handle_mouse_release(release),
            "ending a word-select gesture still needs a repaint"
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(
            core_ref.tree().focused_text_field(),
            Some(field),
            "a double-click word-select must survive a release outside the field"
        );
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.anchor, Some("not-an-".len()));
        assert_eq!(
            f.caret,
            "not-an-email".len(),
            "the word selection itself must also survive the release"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn releasing_a_triple_click_outside_the_field_keeps_it_focused_and_the_selection() {
        // Same regression as the double-click case above, for the
        // triple-click (select-all) gesture.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let press = crate::types::Point::new(text_rect.origin.x, text_rect.origin.y);
        let t0 = std::time::Instant::now();

        assert!(app.handle_mouse_press(press, t0));
        app.handle_mouse_release(press);
        let t1 = t0 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t1));
        app.handle_mouse_release(press);
        let t2 = t1 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t2));
        assert!(
            app.text_field_drag.is_none(),
            "a select-all must not begin a drag"
        );

        let release =
            crate::types::Point::new(field_rect.origin.x + field_rect.size.width + 500.0, press.y);
        assert!(
            app.handle_mouse_release(release),
            "ending a select-all gesture still needs a repaint"
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(
            core_ref.tree().focused_text_field(),
            Some(field),
            "a triple-click select-all must survive a release outside the field"
        );
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.anchor, Some(0));
        assert_eq!(f.caret, "not-an-email".len());
    }

    // ---- #459: caret blink restarts on a click-driven caret reposition
    // within an already-focused field, even though focus itself doesn't
    // change ----

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_to_a_new_caret_position_in_an_already_focused_field_restarts_the_blink() {
        // The regression this issue exists for: `handle_text_field_focus_click`'s
        // own blink restart only fires on a genuine focus transition
        // (`changed && newly_focused`) — a second click elsewhere *within*
        // a field that's already focused moves the caret via
        // `begin_text_field_drag` but never touches that gate, so before
        // this fix the blink anchor never restarted here.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let first = crate::types::Point::new(text_rect.origin.x, text_rect.origin.y);
        let t0 = std::time::Instant::now();
        assert!(app.handle_mouse_press(first, t0));
        app.handle_mouse_release(first);
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(field),
            "precondition: the field is now focused"
        );

        // Backdate the anchor well into the blink-off half-period, then
        // click again — past the double-click interval, so this is a
        // fresh plain click, not a word-select — at a DIFFERENT x within
        // the same, already-focused field.
        app.caret_blink_anchor = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(
                mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS + 250,
            ))
            .expect("backdating under a second never underflows");
        assert!(
            !mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "sanity: the backdated anchor must actually land in the off phase"
        );

        let second = crate::types::Point::new(
            text_rect.origin.x + text_rect.size.width,
            text_rect.origin.y,
        );
        let t1 = t0 + WgpuApp::DOUBLE_CLICK_INTERVAL + std::time::Duration::from_millis(1);
        assert!(app.handle_mouse_press(second, t1));

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_ne!(f.caret, 0, "sanity: the caret actually moved");
        drop(core_ref);
        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "a click-driven caret move within an already-focused field \
             must restart the blink exactly like a focus transition does"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_at_the_current_caret_position_does_not_restart_the_blink() {
        // #459 review follow-up: the fix is keyed on `set_text_field_value`'s
        // own "did anything actually change" signal, not a blanket reset on
        // every click — a click that lands exactly where the caret already
        // is must leave a still-running blink phase alone.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let press = crate::types::Point::new(text_rect.origin.x, text_rect.origin.y);
        let t0 = std::time::Instant::now();
        assert!(app.handle_mouse_press(press, t0));
        app.handle_mouse_release(press);

        app.caret_blink_anchor = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(
                mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS + 250,
            ))
            .expect("backdating under a second never underflows");
        let anchor_before = app.caret_blink_anchor;

        // Same spot, past the double-click interval — a second plain
        // click that resolves to the exact same caret offset as before.
        let t1 = t0 + WgpuApp::DOUBLE_CLICK_INTERVAL + std::time::Duration::from_millis(1);
        app.handle_mouse_press(press, t1);

        assert_eq!(
            app.caret_blink_anchor, anchor_before,
            "a click that doesn't move the caret must not restart the blink"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn double_clicking_in_an_already_focused_field_restarts_the_blink() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let advance = mikui_text::GLYPH_ADVANCE_PX
            * mikui_text::bitmap_scale(app.theme.input(true).text_style.font_size_px);
        let press =
            crate::types::Point::new(text_rect.origin.x + 9.5 * advance, text_rect.origin.y);
        let t0 = std::time::Instant::now();
        assert!(app.handle_mouse_press(press, t0));
        app.handle_mouse_release(press);

        app.caret_blink_anchor = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(
                mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS + 250,
            ))
            .expect("backdating under a second never underflows");
        assert!(!mikui_runtime::animation::caret_visible(
            app.caret_blink_anchor.elapsed()
        ));

        let t1 = t0 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t1));

        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "a double-click word-select within an already-focused field \
             must restart the blink"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn triple_clicking_in_an_already_focused_field_restarts_the_blink() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        let press = crate::types::Point::new(text_rect.origin.x, text_rect.origin.y);
        let t0 = std::time::Instant::now();
        assert!(app.handle_mouse_press(press, t0));
        app.handle_mouse_release(press);
        let t1 = t0 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t1));
        app.handle_mouse_release(press);

        app.caret_blink_anchor = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(
                mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS + 250,
            ))
            .expect("backdating under a second never underflows");
        assert!(!mikui_runtime::animation::caret_visible(
            app.caret_blink_anchor.elapsed()
        ));

        let t2 = t1 + std::time::Duration::from_millis(50);
        assert!(app.handle_mouse_press(press, t2));

        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "a triple-click select-all within an already-focused field \
             must restart the blink"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dragging_a_selection_restarts_the_blink_as_the_caret_moves() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let field = text_field_node(&app);
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);

        let drag = app.begin_text_field_drag(Some(field), text_rect.origin.x);
        app.text_field_drag = drag;

        app.caret_blink_anchor = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(
                mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS + 250,
            ))
            .expect("backdating under a second never underflows");
        assert!(!mikui_runtime::animation::caret_visible(
            app.caret_blink_anchor.elapsed()
        ));

        assert!(
            app.extend_text_field_drag_selection(text_rect.origin.x + text_rect.size.width + 100.0)
        );

        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "extending a drag selection must restart the blink as the \
             caret's own end of the selection moves"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn input_group_retains_editor_ime_tab_order_and_separate_pointer_actions() {
        use mikui_core::components::{
            Button, InputGroup, InputGroupAlign::*, Mikui, TextField, Textarea, View,
        };
        use std::{cell::Cell, rc::Rc, time::Instant};

        let presses = Rc::new(Cell::new(0));
        let count = presses.clone();
        let core = Mikui::new().child(
            View::new()
                .class("flex flex-col gap-4")
                .child(
                    InputGroup::new(TextField::new("one").placeholder("Name"))
                        .addon(InlineStart, "@")
                        .addon(InlineEnd, ".dev")
                        .action(
                            InlineEnd,
                            Button::new("Check").on_press(move || count.set(count.get() + 1)),
                        )
                        .action(
                            InlineEnd,
                            Button::new("Skip").disabled(true).on_press(|| panic!()),
                        ),
                )
                .child(
                    InputGroup::textarea(Textarea::new("").placeholder("Message"))
                        .addon(BlockStart, "Draft")
                        .addon(BlockEnd, "Plain text")
                        .action(BlockEnd, Button::new("Send").on_press(|| {})),
                )
                .child(
                    InputGroup::new(TextField::new("locked"))
                        .addon(InlineStart, "Locked")
                        .action(InlineEnd, Button::new("Edit").on_press(|| panic!()))
                        .disabled(true),
                ),
        );
        let text = |name| {
            core.tree()
                .nodes()
                .find(|node| matches!(&node.kind, NodeKind::Text(t) if t.content == name))
                .unwrap()
                .id
        };
        let (prefix, suffix, top, bottom, locked) = (
            text("@"),
            text(".dev"),
            text("Draft"),
            text("Plain text"),
            text("Locked"),
        );
        #[cfg(feature = "slug")]
        let mut app = {
            let mut fonts = mikui_text::CompositeTextSystem::new();
            let font = fonts
                .register_sfnt_face(
                    Arc::from(
                        include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf")
                            .as_slice(),
                    ),
                    0,
                )
                .unwrap();
            let mut app = WgpuApp::with_app_tree_and_text_system(
                core,
                WgpuRendererRegistry::with_defaults(),
                Arc::new(fonts),
            );
            app.set_slug_font_id(Some(font));
            app
        };
        #[cfg(not(feature = "slug"))]
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let [field, check, area, send] = app.focus_order().try_into().unwrap();
        let click = |app: &mut WgpuApp, id| {
            let point = center_of(app, id);
            app.handle_mouse_press(point, Instant::now());
            app.handle_mouse_release(point);
            app.update_frame();
        };
        let core = app.core.as_ref().unwrap().clone();
        assert!(center_of(&app, prefix).x < center_of(&app, field).x);
        assert!(center_of(&app, field).x < center_of(&app, suffix).x);
        assert!(center_of(&app, suffix).x < center_of(&app, check).x);
        assert!(center_of(&app, top).y < center_of(&app, area).y);
        assert!(center_of(&app, area).y < center_of(&app, bottom).y);
        click(&mut app, prefix);
        assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("に".into(), None)));
        click(&mut app, suffix);
        assert!(app.preedit.is_some());
        assert!(app.apply_text_field_ime(Ime::Commit("に".into())));
        assert!(
            matches!(focused_editable_snapshot(&core), Some(FocusedEditableSnapshot::TextField {value, ..}) if value == "oneに")
        );
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(check));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node, Some(field));
        app.flush_native_text_field_ime();
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("再".into(), None)));
        app.handle_mouse_press(center_of(&app, check), Instant::now());
        assert!(app.preedit.is_none());
        app.handle_mouse_release(center_of(&app, prefix));
        assert_eq!(presses.get(), 0);
        click(&mut app, check);
        assert_eq!(presses.get(), 1);
        assert_eq!(core.borrow().tree().focused_text_field(), None);
        click(&mut app, top);
        assert_eq!(app.focused_node, Some(area));
        assert!(app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::Enter), None));
        click(&mut app, bottom);
        assert_eq!(core.borrow().tree().focused_text_field(), Some(area));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(send));
        click(&mut app, locked);
        assert_eq!(core.borrow().tree().focused_text_field(), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn text_field_ime_app() -> (WgpuApp, NodeId) {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("aéz"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(field, "aéz", 3, Some(1));
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        (app, field)
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_field_ime_paints_transient_preedit_and_commits_after_the_clear() {
        let (mut app, field) = text_field_ime_app();
        assert!(app.apply_text_field_ime(Ime::Preedit("ni".into(), None)));
        assert!(!app.preedit.as_ref().unwrap().show_caret);
        assert!(app.apply_text_field_ime(Ime::Preedit("に".into(), Some((3, 3)))));
        let preview = app.preedit.as_ref().unwrap();
        assert_eq!(preview.state.text(), "aにz");
        assert_eq!(preview.state.composing(), Some((1, 4)));
        assert_eq!(preview.state.caret(), 4);
        app.rebuild_scene_from_tree();
        let painted = |app: &WgpuApp, expected: &str| {
            app.scene.primitives.iter().any(|primitive| {
            matches!(primitive, crate::types::Primitive::Text(text) if text.content == expected)
        })
        };
        assert!(painted(&app, "aにz"));
        let core = app.core.as_ref().unwrap().clone();
        assert_eq!(
            focused_editable_snapshot(&core),
            Some(FocusedEditableSnapshot::TextField {
                field,
                value: "aéz".into(),
                caret: 3,
                anchor: Some(1),
            })
        );
        assert!(app.apply_text_field_ime(Ime::Preedit(String::new(), None)));
        app.rebuild_scene_from_tree();
        assert!(painted(&app, "aéz"));
        assert!(app.apply_text_field_ime(Ime::Commit("你".into())));
        assert!(app.preedit.is_none());
        assert_eq!(
            focused_editable_snapshot(&core),
            Some(FocusedEditableSnapshot::TextField {
                field,
                value: "a你z".into(),
                caret: 4,
                anchor: None,
            })
        );
        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyX), Some("x")));
        assert!(
            matches!(focused_editable_snapshot(&core), Some(FocusedEditableSnapshot::TextField { value, .. }) if value == "a你xz")
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_field_ime_paints_the_selected_clause_inside_the_full_underline() {
        use crate::types::{Primitive, SelectionPass};

        let (mut app, _) = text_field_ime_app();
        assert!(app.apply_text_field_ime(Ime::Preedit("n\r\n日本g".into(), Some((3, 9)))));
        let preview = &app.preedit.as_ref().unwrap().state;
        assert_eq!(preview.text(), "an日本gz");
        assert_eq!(preview.composing(), Some((1, 9)));
        assert_eq!(preview.composing_selection(), Some((2, 8)));
        assert_eq!(preview.caret(), 8);
        assert_eq!(preview.selection(), None);

        app.rebuild_scene_from_tree();
        let primitives = &app.scene.primitives;
        let highlight = primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::PushSelectionPass(rect, SelectionPass::Selected) => Some(*rect),
                _ => None,
            })
            .expect("the selected IME clause has a highlight");
        assert!(highlight.size.width > 0.0);
        assert!(primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Quad(quad)
                if quad.rect.size.height == 1.0
                    && quad.rect.origin.y == highlight.height_end() - 1.0
                    && quad.rect.origin.x < highlight.origin.x
                    && quad.rect.width_end() > highlight.width_end())
        }));
        assert!(primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Quad(quad)
                if quad.rect.origin.y == highlight.origin.y
                    && quad.rect.size.height == highlight.size.height
                    && quad.rect.size.width == 1.0
                    && (quad.rect.origin.x - highlight.width_end()).abs() < 0.001)
        }));
    }

    /// A focused field with a change handler that borrows the app mutably,
    /// records the text and changes another node.
    #[cfg(not(target_arch = "wasm32"))]
    fn text_field_change_app() -> (WgpuApp, NodeId, Rc<RefCell<Vec<String>>>) {
        use mikui_core::components::{Mikui, Text, TextField};

        let holder: Rc<RefCell<std::rc::Weak<RefCell<Mikui>>>> = Default::default();
        let seen: Rc<RefCell<Vec<String>>> = Default::default();
        let (app_handle, log) = (holder.clone(), seen.clone());
        let core = Mikui::new()
            .child(TextField::new("").on_change(move |text| {
                let core = app_handle.borrow().upgrade().unwrap();
                let mut core = core.borrow_mut();
                let tree = core.tree_mut();
                let echo = tree.get(tree.root()).unwrap().children[1];
                tree.set_text(echo, &text);
                log.borrow_mut().push(text);
            }))
            .child(Text::new("echo"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        *holder.borrow_mut() = Rc::downgrade(app.core.as_ref().unwrap());
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        (app, field, seen)
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_field_key_edits_paste_and_cut_report_the_new_text() {
        let (mut app, _, seen) = text_field_change_app();
        for (key, text) in [
            (KeyCode::KeyA, Some("a")),
            (KeyCode::KeyB, Some("b")),
            (KeyCode::ArrowLeft, None),
            (KeyCode::End, None),
            (KeyCode::Backspace, None),
        ] {
            app.apply_focused_text_field_key(PhysicalKey::Code(key), text);
        }
        assert_eq!(*seen.borrow(), ["a", "ab", "a"]);

        let host = Rc::new(RecordingPlatformHost::default());
        *host.paste_result.borrow_mut() = Some(Ok("bc".to_string()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        app.try_clipboard_shortcut(&Key::Character("v".into()));
        assert_eq!(seen.borrow().last().unwrap(), "abc");
        app.ctrl_held = false;
        select_all_via_ctrl_a(&mut app);
        app.ctrl_held = true;
        app.try_clipboard_shortcut(&Key::Character("x".into()));
        assert_eq!(*seen.borrow(), ["a", "ab", "a", "abc", ""]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_field_ime_reports_its_commit_once_and_the_next_one_still_works() {
        let (mut app, field, seen) = text_field_change_app();
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("に".into(), None)));
        assert!(seen.borrow().is_empty());
        assert!(app.apply_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(app.apply_text_field_ime(Ime::Commit("に".into())));
        assert_eq!(*seen.borrow(), ["に"]);
        // The handler changed another node; the session goes on.
        assert!(app.apply_text_field_ime(Ime::Preedit("ほ".into(), None)));
        assert!(app.preedit.is_some());
        assert!(app.apply_text_field_ime(Ime::Commit("ほ".into())));
        assert_eq!(*seen.borrow(), ["に", "にほ"]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_field_ime_defers_reset_during_stale_synthetic_clear_and_accepts_next_composition() {
        let (mut app, field) = text_field_ime_app();
        let core = app.core.as_ref().unwrap().clone();
        let original = focused_editable_snapshot(&core);
        assert!(app.apply_text_field_ime(Ime::Preedit("x".into(), None)));
        assert!(app.apply_text_field_ime(Ime::Disabled));
        assert_eq!(focused_editable_snapshot(&core), original);

        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("x".into(), None)));
        core.borrow_mut()
            .tree_mut()
            .set_text_field_value(field, "host", 4, None);
        // The write waits: the composition and its marked text go on.
        assert!(app.apply_text_field_ime(Ime::Preedit("xy".into(), None)));
        assert_eq!(app.pending_ime_target, None);
        assert_eq!(focused_editable_snapshot(&core), original);
        assert!(core.borrow_mut().tree_mut().cancel_text_composition(field));
        // AppKit is still inside insertText: when Winit reports this clear.
        assert!(app.apply_text_field_ime(Ime::Preedit(String::new(), None)));
        assert_eq!(app.pending_ime_target, Some(Some(field)));
        assert!(app.preedit.is_none());
        app.apply_text_field_ime(Ime::Enabled);
        assert!(!app.apply_text_field_ime(Ime::Commit("stale".into())));
        assert!(
            matches!(focused_editable_snapshot(&core), Some(FocusedEditableSnapshot::TextField { value, .. }) if value == "host")
        );
        app.on_about_to_wait_tick();
        assert_eq!(app.pending_ime_target, None);
        assert_eq!(app.ime_target, Some(field));
        // Disabling Winit's view during the flush sends this notification.
        app.apply_text_field_ime(Ime::Disabled);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("new".into(), Some((3, 3)))));
        assert!(app.apply_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(app.apply_text_field_ime(Ime::Commit("✓".into())));
        assert!(
            matches!(focused_editable_snapshot(&core), Some(FocusedEditableSnapshot::TextField { value, .. }) if value == "host✓")
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_field_escape_and_focus_handoff_cancel_the_old_composition() {
        let (mut app, field) = text_field_ime_app();
        let core = app.core.as_ref().unwrap().clone();
        let original = focused_editable_snapshot(&core);
        assert!(app.apply_text_field_ime(Ime::Preedit("x".into(), None)));
        assert!(app.apply_escape_press());
        assert_eq!(focused_editable_snapshot(&core), original);
        assert_eq!(app.pending_ime_target, Some(Some(field)));
        app.on_about_to_wait_tick();
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("y".into(), None)));

        assert!(app.handle_text_field_focus_click(None));
        app.sync_native_text_field_ime();
        assert_eq!(app.pending_ime_target, Some(None));
        assert!(!app.apply_text_field_ime(Ime::Commit("old".into())));
        app.on_about_to_wait_tick();
        assert_eq!(app.ime_target, None);
        assert!(app.handle_text_field_focus_click(Some(field)));
        assert_eq!(focused_editable_snapshot(&core), original);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn typing_into_a_focused_text_field_updates_its_value_and_caret() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyC), Some("c")));

        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "abc");
        assert_eq!(f.caret, 3);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn typing_into_a_focused_input_otp_fills_its_value_and_fires_on_complete() {
        use std::cell::Cell;
        use std::rc::Rc;

        let fired = Rc::new(Cell::new(0u32));
        let fired_in = Rc::clone(&fired);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::InputOtp::new(2).on_complete(move || {
                fired_in.set(fired_in.get() + 1);
            }),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let otp = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let id = core_ref
                .tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "input_otp"))
                .expect("fixture must contain the input_otp node")
                .id;
            id
        };
        app.focused_node = Some(otp);

        assert!(app.apply_focused_input_otp_key(PhysicalKey::Code(KeyCode::Digit1), Some("1")));
        assert_eq!(fired.get(), 0, "not complete after one digit");

        assert!(app.apply_focused_input_otp_key(PhysicalKey::Code(KeyCode::Digit2), Some("2")));
        assert_eq!(fired.get(), 1, "on_complete fires once the value fills");

        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(otp).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["value"], serde_json::json!("12"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn backspace_on_a_focused_input_otp_drops_the_last_character() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::InputOtp::new(4).value("12"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let otp = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let id = core_ref
                .tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "input_otp"))
                .expect("fixture must contain the input_otp node")
                .id;
            id
        };
        app.focused_node = Some(otp);

        assert!(app.apply_focused_input_otp_key(PhysicalKey::Code(KeyCode::Backspace), None));

        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(otp).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["value"], serde_json::json!("1"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_focused_input_otp_key_is_a_no_op_when_nothing_is_focused() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::InputOtp::new(4));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);

        assert!(!app.apply_focused_input_otp_key(PhysicalKey::Code(KeyCode::Digit1), Some("1")));
    }

    /// #329, #582 review: a Ctrl/Cmd-held key with no shortcut of its own
    /// for `"input_otp"` must be a no-op, the same guard
    /// `apply_focused_text_field_key` already has — without it, a
    /// platform reporting composed `text = Some("1")` for an app-level
    /// Cmd+1/Ctrl+1 shortcut would silently type a digit into a focused
    /// OTP.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_focused_input_otp_key_ignores_a_ctrl_held_digit() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::InputOtp::new(4));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let otp = app.focus_order()[0];
        app.focused_node = Some(otp);
        app.ctrl_held = true;

        assert!(!app.apply_focused_input_otp_key(PhysicalKey::Code(KeyCode::Digit1), Some("1")));

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(otp).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["value"], serde_json::json!(""));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn input_otp_joins_tab_order_when_enabled() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::InputOtp::new(4));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert_eq!(
            app.focus_order().len(),
            1,
            "an enabled input_otp is focusable"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disabled_input_otp_is_excluded_from_tab_order() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::InputOtp::new(4).disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert!(app.focus_order().is_empty());
    }

    /// #582 review: `WgpuApp::focused_node` and `tree.focused_text_field()`
    /// are two separate focus states, and only
    /// `sync_focused_node_on_click` keeps the former in sync with a
    /// click's outcome — this reproduces the exact scenario review raised
    /// (Tab to the OTP, then click a `TextField`) to confirm clicking the
    /// field really does move `focused_node` off the OTP, so a keystroke
    /// afterward lands on the field, not the OTP that used to hold
    /// keyboard focus.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_text_field_after_tabbing_to_an_input_otp_moves_keyboard_focus_to_the_field() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::InputOtp::new(4))
            .child(mikui_core::components::TextField::new(""));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let order = app.focus_order();
        let otp_id = order[0];
        let field_id = order[1];

        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(otp_id));

        assert!(app.sync_focused_node_on_click(Some(field_id)));
        assert!(app.handle_text_field_focus_click(Some(field_id)));
        assert_eq!(app.focused_node, Some(field_id));

        assert!(
            !app.apply_focused_input_otp_key(PhysicalKey::Code(KeyCode::Digit1), Some("1")),
            "the OTP must no longer be the one taking keystrokes"
        );
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(otp_id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["value"], serde_json::json!(""));
        drop(core_ref);

        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::Digit1), Some("1")));
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field_id).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "1", "the keystroke must land on the clicked field");
    }

    /// #582 review: before `InputOtpRenderer` pushed its own
    /// `HitTestEntry`, nothing in the scene could ever resolve a click
    /// to an `"input_otp"` node at all — Tab was the only way in. This
    /// drives the exact same click path a mouse press/release would
    /// (`sync_focused_node_on_click` against a real hit-tested rect),
    /// rather than asserting on `focus_order()`/Tab, which this isn't
    /// testing.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_an_input_otp_focuses_it_for_keyboard_input() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::InputOtp::new(4));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let otp_id = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let id = core_ref
                .tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "input_otp"))
                .expect("fixture must contain the input_otp node")
                .id;
            id
        };
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == otp_id)
            .expect("InputOtpRenderer must push its own hit-test entry");
        let press = crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();

        // The real press/release path (not a direct
        // `sync_focused_node_on_click` call) — proves an action-less
        // Custom hit entry actually arms under `PointerState::on_press`,
        // and that `dispatch_custom_click`'s own `None` (`"input_otp"`
        // isn't dynamically click-activated, see that function's doc)
        // doesn't swallow the release before it ever reaches
        // `sync_focused_node_on_click`.
        app.handle_mouse_press(press, now);
        app.handle_mouse_release(press);

        assert_eq!(app.focused_node, Some(otp_id));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn resizing_below_an_sm_breakpoint_blurs_a_focused_field_that_becomes_hidden() {
        // #473 review follow-up: reproduces the reviewer's exact scenario.
        // Focus a `hidden sm:block` field while the viewport is wide
        // enough for `sm:block` to win (field visible), then resize below
        // `sm:` (640px) so the base `hidden` wins instead. Before the fix,
        // `apply_focused_text_field_key` kept applying keystrokes to a
        // field the walker/layout no longer paints or lays out at all.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab").class("hidden sm:block"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);

        // `with_app_tree`'s default viewport is 1280x720 — at/above `sm:`,
        // so the field starts out visible and focusable.
        assert!(app.handle_text_field_focus_click(Some(field)));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(field)
        );
        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyC), Some("c")));
        {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
                panic!("expected TextField")
            };
            assert_eq!(f.value, "abc");
        }

        // Resize below `sm:` — the field's `hidden` base utility now wins
        // again, so this same rebuild must clear its focus.
        app.resize_scene_viewport(Size::new(600.0, 720.0));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            None,
            "a field hidden by crossing the sm: breakpoint must lose focus"
        );

        // With focus cleared, further keystrokes must not reach the
        // now-invisible field — this is the reviewer's exact repro
        // ('ab' -> 'abc' on an untyped-to field).
        assert!(!app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyD), Some("d")));
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(
            f.value, "abc",
            "a keystroke after the hiding resize must not reach the field"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn backspace_deletes_the_char_before_the_caret() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::Backspace), None));

        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "a");
        assert_eq!(f.caret, 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn shift_arrow_left_extends_a_selection_from_the_end() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("abc"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        app.shift_held = true;

        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::ArrowLeft), None));

        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.caret, 2);
        assert_eq!(f.anchor, Some(3));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_a_then_ctrl_c_selects_all_then_leaves_the_value_untouched() {
        // #329 regression: Ctrl+A (select-all) followed by Ctrl+C
        // (intended as copy, not yet wired to the OS clipboard) must not
        // fall through to inserting "c" and overwriting the selection —
        // Ctrl+C has no assigned shortcut today, so it must be a no-op.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        hold_select_all_modifier(&mut app, true);

        assert!(app.apply_focused_text_field_logical_key(
            PhysicalKey::Code(KeyCode::KeyA),
            Some(&Key::Character("a".into())),
            Some("a")
        ));
        assert!(!app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyC), Some("c")));

        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "ab");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_unassigned_cmd_held_key_does_not_insert_either() {
        // Same guard, Cmd side (#329's "including Command on macOS"):
        // `cmd_held` has no shortcut of its own yet, but it must still
        // suppress insertion rather than let the composed text through.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        app.cmd_held = true;

        assert!(!app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyC), Some("c")));

        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "ab");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn key_press_with_nothing_focused_is_a_no_op() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);

        assert!(!app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyC), Some("c")));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn key_press_on_a_disabled_focused_like_field_is_a_no_op() {
        // A disabled field can never actually become focused (the click
        // handler refuses it), but `apply_focused_text_field_key` defends
        // in depth against a stale/forged focus anyway.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab").disabled(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .focus_text_field(field);

        assert!(!app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyC), Some("c")));
    }

    // ---- #447: real OS clipboard via `PlatformHost` ----

    /// Test-only [`mikui_core::platform::PlatformHost`] that records every
    /// `copy_to_clipboard`/`copy_to_clipboard_then` call instead of
    /// touching a real clipboard, optionally fails the dispatch itself
    /// (`copy_should_fail`) or, independently, fails only
    /// `copy_to_clipboard_then`'s completion while still recording the
    /// text as dispatched (`copy_then_completion_should_fail` — #447
    /// review regression: simulates a write that goes through but a
    /// host later reports couldn't actually be confirmed, which
    /// `copy_to_clipboard`'s plain `Ok` can't distinguish from genuine
    /// success), and answers `paste_from_clipboard` with whatever
    /// `paste_result` was set to — same role `mikui_core::platform`'s
    /// own `RecordingPlatformHost` test double plays there, duplicated
    /// here rather than shared since it's test-only code in two
    /// different crates.
    #[cfg(not(target_arch = "wasm32"))]
    #[derive(Default)]
    struct RecordingPlatformHost {
        copied: RefCell<Vec<String>>,
        copy_should_fail: Cell<bool>,
        copy_then_completion_should_fail: Cell<bool>,
        paste_result: RefCell<Option<Result<String, String>>>,
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl mikui_core::platform::PlatformHost for RecordingPlatformHost {
        fn copy_to_clipboard(&self, text: &str) -> Result<(), mikui_core::error::MikuiError> {
            if self.copy_should_fail.get() {
                return Err(mikui_core::error::MikuiError::generic(
                    "RecordingPlatformHost: copy_to_clipboard configured to fail",
                ));
            }
            self.copied.borrow_mut().push(text.to_string());
            Ok(())
        }

        fn copy_to_clipboard_then(
            &self,
            text: &str,
            callback: Box<dyn FnOnce(Result<(), mikui_core::error::MikuiError>)>,
        ) {
            if self.copy_should_fail.get() {
                callback(Err(mikui_core::error::MikuiError::generic(
                    "RecordingPlatformHost: copy_to_clipboard_then configured to fail",
                )));
                return;
            }
            self.copied.borrow_mut().push(text.to_string());
            if self.copy_then_completion_should_fail.get() {
                callback(Err(mikui_core::error::MikuiError::generic(
                    "RecordingPlatformHost: copy_to_clipboard_then completion configured to fail",
                )));
            } else {
                callback(Ok(()));
            }
        }

        fn share(
            &self,
            _request: mikui_core::platform::ShareRequest,
        ) -> Result<(), mikui_core::error::MikuiError> {
            Ok(())
        }

        fn paste_from_clipboard(
            &self,
            callback: Box<dyn FnOnce(Result<String, mikui_core::error::MikuiError>)>,
        ) {
            callback(match self.paste_result.borrow_mut().take() {
                Some(Ok(text)) => Ok(text),
                Some(Err(msg)) => Err(mikui_core::error::MikuiError::generic(msg)),
                None => Err(mikui_core::error::MikuiError::generic(
                    "RecordingPlatformHost: no paste_result configured",
                )),
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn select_all_via_ctrl_a(app: &mut WgpuApp) {
        hold_select_all_modifier(app, true);
        assert!(app.apply_focused_text_field_logical_key(
            PhysicalKey::Code(KeyCode::KeyA),
            Some(&Key::Character("a".into())),
            Some("a")
        ));
        hold_select_all_modifier(app, false);
    }

    /// Hold (or release) the host's select-all modifier: Command on macOS,
    /// Control elsewhere (#1206).
    #[cfg(not(target_arch = "wasm32"))]
    fn hold_select_all_modifier(app: &mut WgpuApp, held: bool) {
        #[cfg(target_os = "macos")]
        {
            app.cmd_held = held;
        }
        #[cfg(not(target_os = "macos"))]
        {
            app.ctrl_held = held;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_c_copies_the_selection_through_the_platform_host_without_mutating() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("c".into())),
            Some(false)
        );
        assert_eq!(*host.copied.borrow(), vec!["hi".to_string()]);

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "hi");
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn command_chords_select_copy_cut_and_paste_on_the_owned_appkit_host() {
        fn value(app: &WgpuApp, field: NodeId) -> String {
            let core = app.core.as_ref().unwrap().borrow();
            let NodeKind::TextField(f) = &core.tree().get(field).unwrap().kind else {
                panic!("expected TextField")
            };
            f.value.clone()
        }
        // Mac virtual key codes: A, X, C, V.
        const A: u16 = 0;
        const X: u16 = 7;
        const C: u16 = 8;
        const V: u16 = 9;
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);

        app.appkit_command_key(A);
        app.appkit_command_key(C);
        assert_eq!(*host.copied.borrow(), vec!["hi".to_string()]);
        assert_eq!(value(&app, field), "hi");
        assert!(
            !app.cmd_held && !app.ctrl_held,
            "chords leave modifiers clear"
        );

        app.appkit_command_key(X);
        assert_eq!(value(&app, field), "");

        *host.paste_result.borrow_mut() = Some(Ok("yo".into()));
        app.appkit_command_key(V);
        assert_eq!(value(&app, field), "yo");

        // A live composition owns the keyboard.
        *host.paste_result.borrow_mut() = Some(Ok("zz".into()));
        app.preedit = Some(TextFieldPreedit {
            node: field,
            tree: Default::default(),
            composing: false,
            area: None,
            base: None,
            state: crate::text_edit::TextEditState::new(""),
            show_caret: true,
            visible: true,
        });
        app.appkit_command_key(V);
        assert_eq!(value(&app, field), "yo");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_x_deletes_only_once_the_host_accepts_the_copy() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            Some(true)
        );
        assert_eq!(*host.copied.borrow(), vec!["hi".to_string()]);

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_x_with_a_rejected_copy_leaves_the_field_untouched() {
        // #447 review regression: deleting the selection unconditionally
        // and only *then* attempting the clipboard write would lose "hi"
        // outright the moment the host can't actually receive the copy
        // (no real clipboard, denied permission, …) — Ctrl+X must leave
        // the field untouched instead, same as this crate's pre-#447
        // Ctrl+X no-op.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        host.copy_should_fail.set(true);
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            Some(false)
        );
        assert!(host.copied.borrow().is_empty());

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "hi");
    }

    /// #447 review regression: `copy_to_clipboard`'s plain `Ok` only
    /// means the write was *dispatched* — a host whose
    /// `copy_to_clipboard_then` dispatches the write (the text is
    /// recorded, as a real `writeText()` having been sent) but then
    /// reports the completion itself failed (denied permission after
    /// the fact, a dropped connection, …) must leave the field
    /// untouched, same as an outright-rejected dispatch. Confirms Ctrl+X
    /// no longer deletes on the strength of dispatch alone.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_x_with_a_dispatched_but_unconfirmed_copy_leaves_the_field_untouched() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        host.copy_then_completion_should_fail.set(true);
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            Some(false)
        );
        // The write was dispatched (recorded) — only its completion
        // failed — but the field must still be untouched.
        assert_eq!(*host.copied.borrow(), vec!["hi".to_string()]);

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "hi");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_pastes_the_hosts_clipboard_text_at_the_caret() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        *host.paste_result.borrow_mut() = Some(Ok("bye".to_string()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(true)
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "bye");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_pastes_the_hosts_clipboard_text_into_a_focused_input_otp() {
        let fired = Rc::new(Cell::new(0u32));
        let fired_in = Rc::clone(&fired);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::InputOtp::new(4).on_complete(move || {
                fired_in.set(fired_in.get() + 1);
            }),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let otp = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let id = core_ref
                .tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "input_otp"))
                .expect("fixture must contain the input_otp node")
                .id;
            id
        };
        app.focused_node = Some(otp);
        let host = Rc::new(RecordingPlatformHost::default());
        // Includes a dash — the real-world "1234-5678" SMS-autofill
        // shape `HeadlessInputOtp::paste`'s own doc names — to confirm
        // `replace_value`'s filter pass (not just its truncate pass) is
        // what actually runs here, not a naive `push_str`.
        *host.paste_result.borrow_mut() = Some(Ok("12-34".to_string()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(true)
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(otp).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["value"], serde_json::json!("1234"));
        drop(core_ref);
        assert_eq!(
            fired.get(),
            1,
            "on_complete must fire once the paste fills it"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn command_query_node(app: &WgpuApp) -> NodeId {
        let core_ref = app.core.as_ref().unwrap().borrow();
        let id = core_ref
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "command_query"))
            .expect("fixture must contain the command_query node")
            .id;
        id
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn command_joins_tab_order_when_enabled() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Command::new().item("Apple"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert_eq!(
            app.focus_order().len(),
            1,
            "an enabled command's query box is focusable"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disabled_command_is_excluded_from_tab_order() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Apple")
                .disabled(true),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert!(app.focus_order().is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn typing_into_a_focused_command_filters_its_items() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = command_query_node(&app);
        app.focused_node = Some(id);

        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::KeyB), Some("b"), false));

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["query"], serde_json::json!("b"));
    }

    /// #582 review: the above test proves the *tree* prop changes; it
    /// never calls `update_frame()`, so it can't catch a `WalkCache`
    /// reuse bug the way `moving_the_command_highlight_repaints_the_
    /// newly_highlighted_item` above did for the highlight — filtering
    /// repaints through the exact same `AppTree::set_class` +
    /// `WalkCache` path, on a *different* `NodeId` (the filtered Button)
    /// than the one that changed (the query leaf), so it is exactly the
    /// kind of change a per-node cache key could miss. Confirms the real
    /// `hit_tests` a click/Tab would see actually drop/restore Apple's
    /// entry, not just that the tree's own `hidden` class flipped.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn filtering_a_command_removes_and_restores_the_hidden_items_hit_test_entry() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = command_query_node(&app);
        app.focused_node = Some(id);
        assert!(app.update_frame());

        let (apple_id, banana_id) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let wrapper = core_ref
                .tree()
                .get(core_ref.tree().root())
                .unwrap()
                .children[0];
            let children = &core_ref.tree().get(wrapper).unwrap().children;
            (children[1], children[2])
        };
        assert!(app.hit_tests.iter().any(|h| h.node == apple_id));
        assert!(app.hit_tests.iter().any(|h| h.node == banana_id));

        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::KeyB), Some("b"), false));
        assert!(app.update_frame());
        assert!(
            !app.hit_tests.iter().any(|h| h.node == apple_id),
            "Apple must have no hit-test entry once filtered out"
        );
        assert!(app.hit_tests.iter().any(|h| h.node == banana_id));

        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::Backspace), None, false));
        assert!(app.update_frame());
        assert!(
            app.hit_tests.iter().any(|h| h.node == apple_id),
            "Apple's hit-test entry must come back once the filter clears"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arrow_down_then_enter_activates_the_second_item() {
        let picked = Rc::new(Cell::new(None));
        let picked_in = Rc::clone(&picked);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana")
                .on_select(move |index| picked_in.set(Some(index))),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = command_query_node(&app);
        app.focused_node = Some(id);

        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::ArrowDown), None, false));
        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::Enter), None, false));

        assert_eq!(picked.get(), Some(1));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn enter_on_the_default_highlight_activates_the_first_item() {
        let picked = Rc::new(Cell::new(None));
        let picked_in = Rc::clone(&picked);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana")
                .on_select(move |index| picked_in.set(Some(index))),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = command_query_node(&app);
        app.focused_node = Some(id);

        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::Enter), None, false));

        assert_eq!(picked.get(), Some(0));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn context_menu_trigger_node(app: &WgpuApp) -> NodeId {
        let core_ref = app.core.as_ref().unwrap().borrow();
        let id = core_ref
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "context_menu_trigger"))
            .expect("fixture must contain the context_menu_trigger node")
            .id;
        id
    }

    /// #582: a right-click on the trigger opens the menu and fires no
    /// action of its own — unlike a `Button`, which `handle_mouse_press`/
    /// `handle_mouse_release`'s own left-button state machine would fire
    /// on release; `handle_secondary_press` never arms anything, so
    /// there's nothing for a (nonexistent) right-release to fire either.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn right_click_on_the_trigger_opens_the_menu_and_blurs_the_textarea() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("hi"))
            .child(mikui_core::components::ContextMenu::new("Open menu").item("Copy"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = textarea_node(&app);
        assert!(app.handle_text_field_focus_click(Some(field)));
        assert!(app.sync_focused_node_on_click(Some(field)));
        assert!(app.update_frame());
        let id = context_menu_trigger_node(&app);
        let rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == id)
            .expect("trigger must have a hit entry")
            .rect;

        assert!(app.handle_secondary_press(rect.center()));
        assert!(mikui_core::components::is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
        assert_eq!(app.focused_node, Some(id));
        assert!(!app.apply_focused_textarea_key(PhysicalKey::Code(KeyCode::Backspace), None));
        assert_eq!(textarea_value(&app, field), "hi");
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn appkit_secondary_click_opens_the_menu_and_escape_dismisses_it() {
        use mikui_native::appkit::{AppKitInput, AppKitPointerPosition};

        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::ContextMenu::new("Open menu").item("Copy"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let id = context_menu_trigger_node(&app);
        let center = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == id)
            .unwrap()
            .rect
            .center();
        let position = AppKitPointerPosition {
            logical: [f64::from(center.x), f64::from(center.y)],
            scale_factor: 1.0,
        };
        let open = |app: &WgpuApp| {
            mikui_core::components::is_context_menu_open(
                app.core.as_ref().unwrap().borrow().tree(),
                id,
            )
        };

        // The primary button does not open a context menu; the secondary does.
        for pressed in [true, false] {
            app.dispatch_appkit_pointer(AppKitInput::PointerButton {
                position,
                button: 0,
                pressed,
            });
        }
        assert!(!open(&app));
        for pressed in [true, false] {
            app.dispatch_appkit_pointer(AppKitInput::PointerButton {
                position,
                button: 1,
                pressed,
            });
        }
        assert!(open(&app), "secondary press opens on press");
        assert_eq!(app.focused_node, Some(id));

        // Escape dismisses it through the shared overlay router.
        app.appkit_key(KeyCode::Escape.into(), true, false, false);
        app.appkit_key(KeyCode::Escape.into(), false, false, false);
        assert!(!open(&app), "Escape closes the open menu");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn right_clicking_a_context_menu_discards_text_field_composition() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("original"))
            .child(mikui_core::components::ContextMenu::new("Open menu").item("Copy"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let field = text_field_node(&app);
        assert_eq!(app.focused_node, Some(field));
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("日本".into(), Some((0, 6)))));
        app.rebuild_scene_from_tree();

        let trigger = context_menu_trigger_node(&app);
        let rect = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == trigger)
            .unwrap()
            .rect;
        assert!(app.handle_secondary_press(rect.center()));
        app.rebuild_scene_from_tree();

        assert_eq!(app.focused_node, Some(trigger));
        assert_eq!(app.pending_ime_target, Some(None));
        assert!(app.preedit.is_none());
        assert!(!app.apply_text_field_ime(Ime::Commit("stale".into())));
        app.on_about_to_wait_tick();
        assert_eq!(app.ime_target, None);
        let core = app.core.as_ref().unwrap().borrow();
        assert!(mikui_core::components::is_context_menu_open(
            core.tree(),
            trigger
        ));
        assert_eq!(core.tree().focused_text_field(), None);
        let NodeKind::TextField(field) = &core.tree().get(field).unwrap().kind else {
            panic!("expected TextField");
        };
        assert_eq!(field.value, "original");
    }

    /// #582: a right-click on a plain `Button` elsewhere does nothing —
    /// additive over the pre-#582 "right-clicks are dropped" behavior
    /// (see [`left_button_state`]'s own doc), not a new way to activate
    /// an ordinary button.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn right_click_on_an_ordinary_button_fires_nothing() {
        let picked = Rc::new(Cell::new(false));
        let picked_in = Rc::clone(&picked);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Button::new("Click me").on_press(move || picked_in.set(true)),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let rect = app.hit_tests[0].rect;

        assert!(!app.handle_secondary_press(rect.center()));
        assert!(!picked.get());
    }

    /// #582: selecting an item fires `on_select` and closes the menu —
    /// the "select, then close" shape [`close_open_context_menus_elsewhere`]'s
    /// own doc describes, exercised end to end through a real
    /// `handle_mouse_release` rather than calling the core functions
    /// directly.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_an_item_fires_on_select_and_closes_the_menu() {
        let picked = Rc::new(Cell::new(None));
        let picked_in = Rc::clone(&picked);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::ContextMenu::new("Open menu")
                .item("Copy")
                .item("Paste")
                .on_select(move |index| picked_in.set(Some(index))),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let trigger_id = context_menu_trigger_node(&app);
        mikui_core::components::open_context_menu(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        assert!(app.update_frame());

        let paste_id = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let wrapper = core_ref.tree().get(trigger_id).unwrap().parent.unwrap();
            let content = core_ref.tree().get(wrapper).unwrap().children[1];
            core_ref.tree().get(content).unwrap().children[1]
        };
        let rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == paste_id)
            .expect("Paste must have a hit entry while the menu is open")
            .rect;

        app.pointer.on_press(&app.hit_tests, rect.center());
        assert!(app.handle_mouse_release(rect.center()));

        assert_eq!(picked.get(), Some(1));
        assert!(!mikui_core::components::is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn enter_on_a_tab_focused_context_menu_item_selects_once_and_closes() {
        use mikui_core::components::{is_context_menu_open, ContextMenu, Mikui};

        let selections = Rc::new(Cell::new(0));
        let selections_in = Rc::clone(&selections);
        let core = Mikui::new().child(
            ContextMenu::new("Open menu")
                .item("Copy")
                .on_select(move |_| selections_in.set(selections_in.get() + 1)),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let trigger_id = context_menu_trigger_node(&app);
        let enter = PhysicalKey::Code(KeyCode::Enter);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(trigger_id));
        assert!(app.apply_focused_context_menu_key(enter, false));
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        assert_ne!(app.focused_node, Some(trigger_id));

        assert_eq!(
            app.route_activation_key(enter, true, false, false),
            Some(true)
        );
        assert_eq!(selections.get(), 0);
        assert_eq!(
            app.route_activation_key(enter, false, false, false),
            Some(true)
        );
        assert_eq!(selections.get(), 1);
        assert!(!is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
        assert_eq!(app.focused_node, Some(trigger_id));
        assert!(app.update_frame());

        // A fresh Enter now opens the menu from its trigger.
        assert_eq!(app.route_activation_key(enter, true, false, false), None);
        assert!(app.apply_focused_context_menu_key(enter, false));
        assert_eq!(app.route_activation_key(enter, false, false, false), None);
        assert_eq!(selections.get(), 1);
        assert!(is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    /// #582: a release outside the trigger and the content closes an
    /// open menu without firing anything.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_outside_an_open_menu_closes_it() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::ContextMenu::new("Open menu").item("Copy"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let trigger_id = context_menu_trigger_node(&app);
        mikui_core::components::open_context_menu(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        assert!(app.update_frame());

        let far_away = crate::types::Point::new(100_000.0, 100_000.0);
        app.pointer.on_press(&app.hit_tests, far_away);
        assert!(app.handle_mouse_release(far_away));

        assert!(!mikui_core::components::is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    /// #582: Escape closes an open menu, alongside everything else it
    /// already cancels.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn escape_closes_an_open_context_menu() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::ContextMenu::new("Open menu").item("Copy"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let trigger_id = context_menu_trigger_node(&app);
        mikui_core::components::open_context_menu(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );

        assert!(app.apply_escape_press());

        assert!(!mikui_core::components::is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    /// #582: focused keyboard dispatch — `ArrowDown` opens, `ArrowDown`
    /// again moves to the second item, `Enter` confirms it and closes.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn arrow_down_twice_then_enter_activates_the_second_item_and_closes() {
        let picked = Rc::new(Cell::new(None));
        let picked_in = Rc::clone(&picked);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::ContextMenu::new("Open menu")
                .item("Copy")
                .item("Paste")
                .on_select(move |index| picked_in.set(Some(index))),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = context_menu_trigger_node(&app);
        app.focused_node = Some(id);

        assert!(app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::ArrowDown), false));
        assert!(app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::ArrowDown), false));
        assert!(app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::Enter), false));

        assert_eq!(picked.get(), Some(1));
        assert!(!mikui_core::components::is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
    }

    /// Review (request-changes): holding Enter down on a closed trigger
    /// opened the menu on the real keydown, then the first OS
    /// auto-repeat keydown (`event.repeat == true`, same physical hold,
    /// no release in between) immediately confirmed the highlighted
    /// first item too — same defect `crates/web/src/render.rs`'s own
    /// document-level navigation listener had.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn holding_enter_does_not_also_confirm_the_first_item_without_a_fresh_press() {
        let picked = Rc::new(Cell::new(None));
        let picked_in = Rc::clone(&picked);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::ContextMenu::new("Open menu")
                .item("Delete")
                .on_select(move |index| picked_in.set(Some(index))),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = context_menu_trigger_node(&app);
        app.focused_node = Some(id);

        // The real, non-repeat keydown that opens the menu.
        assert!(app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::Enter), false));
        assert!(mikui_core::components::is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));

        // The OS's own auto-repeat keydown, fired while Enter is still
        // physically held — not a second press.
        assert!(!app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::Enter), true));

        assert_eq!(
            picked.get(),
            None,
            "an auto-repeat Enter must not confirm the first item"
        );
        assert!(
            mikui_core::components::is_context_menu_open(
                app.core.as_ref().unwrap().borrow().tree(),
                id
            ),
            "the menu must still be open — an auto-repeat Enter must not \
             close it either"
        );

        // A genuine fresh press, after releasing, must still confirm.
        assert!(app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::Enter), false));
        assert_eq!(picked.get(), Some(0));
        assert!(!mikui_core::components::is_context_menu_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
    }

    /// A Down key on the focused Command query moves the painted highlight
    /// between cached frames.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn moving_the_command_highlight_repaints_the_newly_highlighted_item() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana"),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = command_query_node(&app);
        app.focused_node = Some(id);
        assert!(app.update_frame());

        let banana_id = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let wrapper = core_ref
                .tree()
                .get(core_ref.tree().root())
                .unwrap()
                .children[0];
            core_ref.tree().get(wrapper).unwrap().children[2]
        };
        let fill_of = |app: &WgpuApp, node: NodeId| -> crate::Color {
            let rect = app
                .hit_tests
                .iter()
                .find(|h| h.node == node)
                .expect("banana must have a hit-test entry")
                .rect;
            app.scene()
                .primitives
                .iter()
                .find_map(|p| match p {
                    crate::Primitive::Quad(q) if q.rect == rect => Some(q.fill),
                    _ => None,
                })
                .expect("banana must paint a quad at its own hit-test rect")
        };
        let idle_fill = fill_of(&app, banana_id);

        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::ArrowDown), None, false));
        assert!(app.update_frame());

        let highlighted_fill = fill_of(&app, banana_id);
        assert_ne!(
            idle_fill, highlighted_fill,
            "moving Down onto Banana must repaint it with the highlight look"
        );
    }

    /// #329 regression, same guard `apply_focused_text_field_key` already
    /// has: a Ctrl/Cmd-held key with no shortcut of its own for
    /// `"command_query"` must be a no-op, not insert a stray character
    /// from a platform's composed `text` for an app-level shortcut.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_focused_command_key_ignores_a_ctrl_held_letter() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Command::new().item("Apple"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let id = command_query_node(&app);
        app.focused_node = Some(id);
        app.ctrl_held = true;

        assert!(!app.apply_focused_command_key(PhysicalKey::Code(KeyCode::KeyB), Some("b"), false));

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["query"], serde_json::json!(""));
    }

    /// #582 review: a click must be able to focus the query box, the
    /// same regression `clicking_an_input_otp_focuses_it_for_keyboard_
    /// input` proves for `"input_otp"` — real press/release, not a
    /// direct `sync_focused_node_on_click` call, so this also proves the
    /// query box's own `HitTestEntry` really arms under `PointerState::
    /// on_press`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_a_command_query_box_focuses_it_for_keyboard_input() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Command::new().item("Apple"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let id = command_query_node(&app);
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == id)
            .expect("CommandQueryRenderer must push its own hit-test entry");
        let press = crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        );
        let now = std::time::Instant::now();

        app.handle_mouse_press(press, now);
        app.handle_mouse_release(press);

        assert_eq!(app.focused_node, Some(id));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_with_an_empty_clipboard_leaves_a_selection_untouched() {
        // #447 review regression: an empty successful paste read (a
        // clipboard holding only an image/file) must not delete an
        // existing selection — same guard `mikui-web`'s
        // `paste_into_focused_text_field` already applies.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        *host.paste_result.borrow_mut() = Some(Ok(String::new()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(false)
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "hi");
    }

    // ---- #581: the same Ctrl/Cmd+C/X/V interception, for a focused
    // `Textarea` instead of a `TextField` — `try_clipboard_shortcut`'s
    // own #329 Ctrl-held guard otherwise swallows these as an
    // unassigned Ctrl-held key, per `apply_focused_textarea_key`'s own
    // early-return on that case. ----

    #[cfg(not(target_arch = "wasm32"))]
    fn select_all_textarea_via_ctrl_a(app: &mut WgpuApp) {
        hold_select_all_modifier(app, true);
        assert!(app.apply_focused_textarea_logical_key(
            PhysicalKey::Code(KeyCode::KeyA),
            Some(&Key::Character("a".into())),
            Some("a")
        ));
        hold_select_all_modifier(app, false);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_c_copies_a_focused_textareas_selection_without_mutating() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = textarea_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_textarea_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("c".into())),
            Some(false)
        );
        assert_eq!(*host.copied.borrow(), vec!["hi".to_string()]);
        assert_eq!(textarea_value(&app, field), "hi");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_x_cuts_a_focused_textareas_selection_once_the_host_accepts_the_copy() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = textarea_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_textarea_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            Some(true)
        );
        assert_eq!(*host.copied.borrow(), vec!["hi".to_string()]);
        assert_eq!(textarea_value(&app, field), "");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_pastes_the_hosts_clipboard_text_into_a_focused_textarea() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = textarea_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_textarea_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        *host.paste_result.borrow_mut() = Some(Ok("bye".to_string()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(true)
        );
        assert_eq!(textarea_value(&app, field), "bye");
    }

    // ---- #459: caret blink restarts once a clipboard cut/paste mutation
    // actually succeeds ----

    #[cfg(not(target_arch = "wasm32"))]
    fn backdate_caret_blink_into_the_off_phase(app: &mut WgpuApp) {
        app.caret_blink_anchor = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(
                mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS + 250,
            ))
            .expect("backdating under a second never underflows");
        assert!(
            !mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "sanity: the backdated anchor must actually land in the off phase"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_x_restarts_the_caret_blink_once_the_delete_actually_applies() {
        // The regression this issue exists for: neither
        // `apply_clipboard_paste_to_core` nor
        // `delete_focused_editable_selection_if_unchanged` ever touched
        // the blink anchor — they're free functions closing only over a
        // cloned `Rc<RefCell<Mikui>>`, never `&mut WgpuApp` — so a
        // successful cut used to leave a stale blink phase behind even
        // though it just changed what the caret is sitting next to.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        backdate_caret_blink_into_the_off_phase(&mut app);

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            Some(true)
        );

        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "a successful cut must restart the blink"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_x_with_a_rejected_copy_does_not_restart_the_caret_blink() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        host.copy_should_fail.set(true);
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        backdate_caret_blink_into_the_off_phase(&mut app);
        let anchor_before = app.caret_blink_anchor;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            Some(false)
        );

        assert_eq!(
            app.caret_blink_anchor, anchor_before,
            "a cut that never actually deleted anything must not restart the blink"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_restarts_the_caret_blink_once_the_paste_actually_applies() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        *host.paste_result.borrow_mut() = Some(Ok("bye".to_string()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        backdate_caret_blink_into_the_off_phase(&mut app);

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(true)
        );

        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "a successful paste must restart the blink"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_with_an_empty_clipboard_does_not_restart_the_caret_blink() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        *host.paste_result.borrow_mut() = Some(Ok(String::new()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        backdate_caret_blink_into_the_off_phase(&mut app);
        let anchor_before = app.caret_blink_anchor;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(false)
        );

        assert_eq!(
            app.caret_blink_anchor, anchor_before,
            "an empty-clipboard paste that applied nothing must not restart the blink"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_c_never_restarts_the_caret_blink() {
        // Ctrl+C never mutates the field — nothing for the caret to have
        // visibly moved alongside, so unlike Ctrl+X/Ctrl+V it must not
        // restart the blink.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        backdate_caret_blink_into_the_off_phase(&mut app);
        let anchor_before = app.caret_blink_anchor;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("c".into())),
            Some(false)
        );

        assert_eq!(app.caret_blink_anchor, anchor_before);
    }

    /// Test-only [`mikui_core::platform::PlatformHost`] that never calls
    /// back synchronously (#459 review follow-up) — unlike
    /// `RecordingPlatformHost`, which always resolves its callback before
    /// `copy_to_clipboard_then`/`paste_from_clipboard` returns, this one
    /// *captures* the callback and does nothing else, so the test itself
    /// controls exactly when (if ever) it fires via
    /// `resolve_pending_copy`/`resolve_pending_paste`. Exists because
    /// `PlatformHost`'s own doc explicitly permits a host to defer
    /// completion arbitrarily — a host that always happens to call back
    /// synchronously (every real host this crate ships today) can never
    /// exercise that case, and `try_clipboard_shortcut`'s own immediate
    /// drain-on-dispatch alone would silently miss it.
    #[cfg(not(target_arch = "wasm32"))]
    type PendingCopyCallback = Box<dyn FnOnce(Result<(), mikui_core::error::MikuiError>)>;
    #[cfg(not(target_arch = "wasm32"))]
    type PendingPasteCallback = Box<dyn FnOnce(Result<String, mikui_core::error::MikuiError>)>;

    #[cfg(not(target_arch = "wasm32"))]
    #[derive(Default)]
    struct DeferredPlatformHost {
        pending_copy: RefCell<Option<PendingCopyCallback>>,
        pending_paste: RefCell<Option<PendingPasteCallback>>,
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl DeferredPlatformHost {
        /// Fires whatever `copy_to_clipboard_then` callback is currently
        /// captured, simulating the real OS write settling an arbitrary
        /// amount of time (at least one event-loop tick, in these tests)
        /// after it was dispatched. Panics if nothing is pending — every
        /// test using this double dispatches first.
        fn resolve_pending_copy(&self, result: Result<(), mikui_core::error::MikuiError>) {
            let callback = self
                .pending_copy
                .borrow_mut()
                .take()
                .expect("a copy_to_clipboard_then callback must be pending to resolve");
            callback(result);
        }

        /// Same as [`Self::resolve_pending_copy`], for the
        /// `paste_from_clipboard` callback.
        fn resolve_pending_paste(&self, result: Result<String, mikui_core::error::MikuiError>) {
            let callback = self
                .pending_paste
                .borrow_mut()
                .take()
                .expect("a paste_from_clipboard callback must be pending to resolve");
            callback(result);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl mikui_core::platform::PlatformHost for DeferredPlatformHost {
        fn copy_to_clipboard(&self, _text: &str) -> Result<(), mikui_core::error::MikuiError> {
            Ok(())
        }

        fn copy_to_clipboard_then(
            &self,
            _text: &str,
            callback: Box<dyn FnOnce(Result<(), mikui_core::error::MikuiError>)>,
        ) {
            *self.pending_copy.borrow_mut() = Some(callback);
        }

        fn share(
            &self,
            _request: mikui_core::platform::ShareRequest,
        ) -> Result<(), mikui_core::error::MikuiError> {
            Ok(())
        }

        fn paste_from_clipboard(
            &self,
            callback: Box<dyn FnOnce(Result<String, mikui_core::error::MikuiError>)>,
        ) {
            *self.pending_paste.borrow_mut() = Some(callback);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_x_restarts_the_caret_blink_even_when_the_delete_callback_is_genuinely_deferred() {
        // The regression this review follow-up exists for: the original
        // #459 fix only drained the pending-restart flag once, right
        // after dispatch — correct for every native `PlatformHost` this
        // crate ships (all synchronous today) but silently wrong for a
        // host that defers completion, which `PlatformHost`'s own doc
        // explicitly allows. `DeferredPlatformHost` never calls back on
        // its own, so dispatch alone must NOT restart the blink; only
        // once the test resolves the callback (simulating a tick later)
        // and a subsequent `on_about_to_wait_tick` runs must the restart
        // actually happen.
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(DeferredPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        backdate_caret_blink_into_the_off_phase(&mut app);
        let anchor_after_dispatch_only = app.caret_blink_anchor;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            Some(false),
            "nothing has actually deleted yet — the callback hasn't run"
        );
        assert_eq!(
            app.caret_blink_anchor, anchor_after_dispatch_only,
            "dispatch alone, with no callback having fired, must not \
             restart the blink"
        );
        {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
                panic!("expected TextField")
            };
            assert_eq!(f.value, "hi", "sanity: nothing deleted yet");
        }

        // Simulate the real OS clipboard write settling a tick later.
        host.resolve_pending_copy(Ok(()));
        {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
                panic!("expected TextField")
            };
            assert_eq!(f.value, "", "the deferred callback must still delete");
        }
        // The callback itself can't touch `self` — only the next tick
        // drains the pending flag it set.
        assert_eq!(
            app.caret_blink_anchor, anchor_after_dispatch_only,
            "resolving the callback alone, before any tick, must not \
             restart the blink yet either"
        );

        app.on_about_to_wait_tick();
        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "a deferred cut's restart must land on the very next tick \
             once its callback finally resolves"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_restarts_the_caret_blink_even_when_the_paste_callback_is_genuinely_deferred() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(DeferredPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;
        backdate_caret_blink_into_the_off_phase(&mut app);
        let anchor_after_dispatch_only = app.caret_blink_anchor;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(false),
            "nothing has actually pasted yet — the callback hasn't run"
        );
        assert_eq!(
            app.caret_blink_anchor, anchor_after_dispatch_only,
            "dispatch alone, with no callback having fired, must not \
             restart the blink"
        );

        // Simulate the real OS clipboard read settling a tick later.
        host.resolve_pending_paste(Ok("bye".to_string()));
        {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
                panic!("expected TextField")
            };
            assert_eq!(f.value, "bye", "the deferred callback must still paste");
        }
        assert_eq!(
            app.caret_blink_anchor, anchor_after_dispatch_only,
            "resolving the callback alone, before any tick, must not \
             restart the blink yet either"
        );

        app.on_about_to_wait_tick();
        assert!(
            mikui_runtime::animation::caret_visible(app.caret_blink_anchor.elapsed()),
            "a deferred paste's restart must land on the very next tick \
             once its callback finally resolves"
        );
    }

    /// #447 review regression: `try_clipboard_shortcut` used to match on
    /// `PhysicalKey`, the QWERTY-labeled physical key position — which is
    /// wrong on a non-QWERTY layout (Dvorak, AZERTY, …), where the
    /// physical key occupying that position doesn't necessarily type
    /// 'c'/'x'/'v' at all. It now matches on `logical_key`
    /// (`winit::keyboard::Key`) instead, which already carries the
    /// actual composed character with the layout applied. This
    /// constructs a `Key::Character` holding a letter that would *not*
    /// be 'c'/'x'/'v' if (hypothetically) produced by whichever physical
    /// key sits in the QWERTY C/X/V position on some other layout, and
    /// confirms it's never treated as a clipboard shortcut — i.e. the
    /// match is purely by logical character, with nothing physical-key
    /// shaped involved at all.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_logical_character_other_than_c_x_or_v_is_never_a_clipboard_shortcut() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("q".into())),
            None
        );
        assert!(host.copied.borrow().is_empty());
    }

    /// #447 review regression: some layouts only produce a given letter
    /// via Shift (AZERTY's digit row is the canonical example, but the
    /// same applies to a Shift-held Ctrl+C on any layout) — the logical
    /// character's case must not matter, only matching 'c'/'x'/'v'
    /// case-insensitively does.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_uppercase_logical_character_still_triggers_its_clipboard_shortcut() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        let host = Rc::new(RecordingPlatformHost::default());
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("C".into())),
            Some(false)
        );
        assert_eq!(*host.copied.borrow(), vec!["hi".to_string()]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_clipboard_paste_to_core_is_a_no_op_once_the_snapshot_is_stale() {
        // #447 review regression: a snapshot taken when Ctrl+V first
        // fired in field A must not authorize pasting into whichever
        // field happens to be focused once
        // `platform_host.paste_from_clipboard`'s callback later fires —
        // only field A, and only if it's still exactly as it was.
        // Simulates a host whose callback fires after the user has
        // already clicked into a second field B — every native
        // `PlatformHost` this crate ships fires synchronously today, so
        // this exercises `apply_clipboard_paste_to_core` directly rather
        // than through `try_clipboard_shortcut`.
        let core_app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core_app, registry);
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        let core = Rc::clone(app.core.as_ref().unwrap());
        let snapshot_a = focused_editable_snapshot(&core).expect("field A is focused");

        // The user clicks into field B before the callback fires.
        app.handle_text_field_focus_click(Some(field_b));

        assert!(!apply_clipboard_paste_to_core(&core, &snapshot_a, "stolen"));

        let core_ref = core.borrow();
        let NodeKind::TextField(props_a) = &core_ref.tree().get(field_a).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props_a.value, "hi");
        let NodeKind::TextField(props_b) = &core_ref.tree().get(field_b).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props_b.value, "yo");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clipboard_shortcuts_without_ctrl_or_cmd_are_not_intercepted() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("c".into())),
            None
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clipboard_shortcut_with_nothing_focused_is_not_intercepted() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("c".into())),
            None
        );
    }

    /// #447 review regression: before `platform_host` defaulted to
    /// `None` instead of `NoopPlatformHost`, every `WgpuApp` that never
    /// called `set_platform_host` still reached a real, always-`Ok`
    /// clipboard host — so Ctrl+X deleted the selection into a void and
    /// Ctrl+V pasted an empty string over it, both worse than this
    /// crate's pre-#447 Ctrl/Cmd+C/X/V no-op. With no host configured,
    /// both must stay a true no-op (`try_clipboard_shortcut` returns
    /// `None`, falling through to `apply_focused_text_field_key`'s own
    /// #329 guard), same as every other unassigned Ctrl-held key.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clipboard_shortcuts_with_no_platform_host_configured_stay_a_no_op() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        select_all_via_ctrl_a(&mut app);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("x".into())),
            None
        );
        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            None
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(f.value, "hi");
    }

    fn hover_card_trigger_node(app: &WgpuApp) -> NodeId {
        let core_ref = app.core.as_ref().unwrap().borrow();
        let id = core_ref
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "hover_card_trigger"))
            .expect("fixture must contain the hover_card_trigger node")
            .id;
        id
    }

    fn hover_card_open(app: &WgpuApp, id: NodeId) -> bool {
        mikui_core::components::is_hover_card_open(app.core.as_ref().unwrap().borrow().tree(), id)
    }

    fn move_cursor_onto(app: &mut WgpuApp, rect: crate::types::Rect) {
        let effective = app.cursor_scale_factor();
        let center = rect.center();
        app.pointer
            .update_cursor_raw(center.x as f64 * effective, center.y as f64 * effective);
    }

    /// #582: hovering the trigger doesn't open the card immediately —
    /// only once `open_delay` has elapsed while still hovering.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn hovering_the_trigger_opens_the_card_only_once_the_open_delay_elapses() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::HoverCard::new("Hover me")
                .content("Details")
                .open_delay(std::time::Duration::from_millis(50))
                .close_delay(std::time::Duration::from_millis(20)),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let id = hover_card_trigger_node(&app);
        let rect = app.hit_tests.iter().find(|h| h.node == id).unwrap().rect;
        move_cursor_onto(&mut app, rect);

        let t0 = std::time::Instant::now();
        let (changed, deadline) = app.update_hover_cards(t0);
        assert!(!changed, "must not open before the delay elapses");
        assert!(!hover_card_open(&app, id));
        assert!(deadline.is_some(), "a wakeup must be scheduled");

        let (changed, _) = app.update_hover_cards(t0 + std::time::Duration::from_millis(50));
        assert!(changed, "must open once the open_delay has elapsed");
        assert!(hover_card_open(&app, id));
    }

    /// #582: once open, moving off the trigger (and its content) starts
    /// the close delay; the card stays open until that delay elapses.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn leaving_the_trigger_closes_the_card_only_once_the_close_delay_elapses() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::HoverCard::new("Hover me")
                .open_delay(std::time::Duration::from_millis(0))
                .close_delay(std::time::Duration::from_millis(30)),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let id = hover_card_trigger_node(&app);
        let rect = app.hit_tests.iter().find(|h| h.node == id).unwrap().rect;
        move_cursor_onto(&mut app, rect);

        let t0 = std::time::Instant::now();
        let (changed, _) = app.update_hover_cards(t0);
        assert!(changed);
        assert!(hover_card_open(&app, id));

        // Move off-trigger: far outside the fixture's own content.
        app.pointer.update_cursor_raw(-1000.0, -1000.0);
        let (changed, deadline) = app.update_hover_cards(t0 + std::time::Duration::from_millis(1));
        assert!(!changed, "must stay open before close_delay elapses");
        assert!(hover_card_open(&app, id));
        assert!(deadline.is_some());

        let (changed, _) = app.update_hover_cards(t0 + std::time::Duration::from_millis(1 + 30));
        assert!(changed, "must close once close_delay has elapsed");
        assert!(!hover_card_open(&app, id));
    }

    /// #582: keyboard focus on the trigger counts as hovering too — same
    /// accessibility convention Radix's own `HoverCard` follows.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn focusing_the_trigger_opens_the_card_the_same_way_hovering_does() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::HoverCard::new("Hover me")
                .open_delay(std::time::Duration::from_millis(0)),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let id = hover_card_trigger_node(&app);
        app.focused_node = Some(id);

        let (changed, _) = app.update_hover_cards(std::time::Instant::now());
        assert!(changed);
        assert!(hover_card_open(&app, id));
    }

    /// #582: Escape force-closes an open card even while still hovering,
    /// and resets its hover anchor so the very next tick doesn't
    /// immediately reopen it (see `close_all_open_hover_cards`'s own
    /// doc for why that reset is necessary).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn escape_closes_an_open_hover_card_and_it_does_not_reopen_on_the_next_tick() {
        // Real sleeps, not synthetic `Instant` offsets: `apply_escape_
        // press`'s own reset (inside `close_all_open_hover_cards`) reads
        // the real wall clock internally, so this test's own `now`
        // values must live on that same clock to stay comparable —
        // unlike the other hover-card tests above, which never call a
        // function with its own internal clock read in between their
        // explicit, fully-synthetic timestamps.
        let open_delay = std::time::Duration::from_millis(30);
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::HoverCard::new("Hover me").open_delay(open_delay));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let id = hover_card_trigger_node(&app);
        let rect = app.hit_tests.iter().find(|h| h.node == id).unwrap().rect;
        move_cursor_onto(&mut app, rect);

        app.update_hover_cards(std::time::Instant::now());
        std::thread::sleep(open_delay + std::time::Duration::from_millis(5));
        app.update_hover_cards(std::time::Instant::now());
        assert!(hover_card_open(&app, id));

        assert!(app.apply_escape_press());
        assert!(!hover_card_open(&app, id));

        // Still hovering, but the anchor was just reset by Escape —
        // must not reopen on the very next tick.
        let (changed, _) = app.update_hover_cards(std::time::Instant::now());
        assert!(!changed);
        assert!(!hover_card_open(&app, id));

        // Review (#672): the bug this whole test exists for only shows
        // up *after* a full `open_delay` elapses again — an earlier fix
        // merely reset the anchor's timestamp on Escape, which restarted
        // the open-delay clock instead of truly suppressing a reopen,
        // so the card reopened on its own once this much time passed,
        // with the pointer never having moved at all. `suppressed` must
        // hold for as long as the pointer never actually leaves.
        std::thread::sleep(open_delay + std::time::Duration::from_millis(5));
        let (changed, deadline) = app.update_hover_cards(std::time::Instant::now());
        assert!(!changed);
        assert!(!hover_card_open(&app, id));
        // Suppressed: no timer-driven deadline is pending either — only
        // the pointer actually leaving can ever change this, and that's
        // event-driven, not polled.
        assert!(deadline.is_none());
    }

    // Review (#672) companion to the test above: once the pointer
    // actually leaves after Escape, suppression must lift — a later
    // hover is a fresh interaction, not a continuation of the dismissed
    // one, so it opens again on its own schedule.
    #[test]
    fn escape_suppression_lifts_once_the_pointer_actually_leaves() {
        let open_delay = std::time::Duration::from_millis(30);
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::HoverCard::new("Hover me").open_delay(open_delay));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let id = hover_card_trigger_node(&app);
        let rect = app.hit_tests.iter().find(|h| h.node == id).unwrap().rect;
        move_cursor_onto(&mut app, rect);

        app.update_hover_cards(std::time::Instant::now());
        std::thread::sleep(open_delay + std::time::Duration::from_millis(5));
        app.update_hover_cards(std::time::Instant::now());
        assert!(hover_card_open(&app, id));

        assert!(app.apply_escape_press());
        assert!(!hover_card_open(&app, id));

        // Pointer actually leaves the trigger.
        app.pointer.update_cursor_raw(-1000.0, -1000.0);
        app.update_hover_cards(std::time::Instant::now());
        assert!(!hover_card_open(&app, id));

        // A fresh hover, well past the original `open_delay`, opens it
        // again — suppression doesn't linger once the pointer left.
        move_cursor_onto(&mut app, rect);
        app.update_hover_cards(std::time::Instant::now());
        std::thread::sleep(open_delay + std::time::Duration::from_millis(5));
        let (changed, _) = app.update_hover_cards(std::time::Instant::now());
        assert!(changed);
        assert!(hover_card_open(&app, id));
    }

    /// Review round 4 (adversarial self-review, same class as the DOM
    /// finding this round named): pressing Escape *during* the opening
    /// delay — hovering, armed, but not yet open — used to do nothing
    /// at all. `close_all_open_hover_cards` only wrote `suppressed:
    /// true` inside its `if close_hover_card(...) { ... }` branch, and
    /// `close_hover_card` correctly reports `false` here (there's
    /// nothing open yet to close), so the pending anchor's `suppressed`
    /// flag was never set — the very next tick past `open_delay` opened
    /// it right on schedule, as if Escape had never been pressed.
    #[test]
    fn escape_during_the_opening_delay_cancels_it_and_it_does_not_open_later() {
        let open_delay = std::time::Duration::from_millis(30);
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::HoverCard::new("Hover me").open_delay(open_delay));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());
        let id = hover_card_trigger_node(&app);
        let rect = app.hit_tests.iter().find(|h| h.node == id).unwrap().rect;
        move_cursor_onto(&mut app, rect);

        // Arm the pending-open timer, well before `open_delay` elapses.
        app.update_hover_cards(std::time::Instant::now());
        assert!(!hover_card_open(&app, id), "not open yet — still pending");

        assert!(
            !app.apply_escape_press(),
            "nothing was open yet for Escape to visibly close"
        );
        assert!(!hover_card_open(&app, id));

        // Still hovering, same pointer position, well past the
        // original `open_delay` — must stay closed throughout.
        std::thread::sleep(open_delay + std::time::Duration::from_millis(5));
        let (changed, deadline) = app.update_hover_cards(std::time::Instant::now());
        assert!(!changed);
        assert!(!hover_card_open(&app, id));
        assert!(
            deadline.is_none(),
            "suppressed: no timer-driven deadline is pending"
        );
    }

    // #672 round 2: `AlertDialog` — regression tests for finding #1
    // (the component didn't exist at all).

    #[cfg(not(target_arch = "wasm32"))]
    fn alert_dialog_trigger_node(app: &WgpuApp) -> NodeId {
        let core_ref = app.core.as_ref().unwrap().borrow();
        let id = core_ref
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"))
            .expect("fixture must contain the alert_dialog_trigger node")
            .id;
        id
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn center_of(app: &WgpuApp, node: NodeId) -> crate::types::Point {
        let hit = app
            .hit_tests
            .iter()
            .find(|h| h.node == node)
            .expect("node must be hit-testable")
            .clone();
        crate::types::Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        )
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn renders_on_the_default_registry_and_a_left_click_opens_it() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete")
                .title("Are you sure?")
                .description("This cannot be undone."),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        let press = center_of(&app, trigger_id);
        let now = std::time::Instant::now();

        app.handle_mouse_press(press, now);
        assert!(app.handle_mouse_release(press));

        assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn opening_focuses_cancel() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        let press = center_of(&app, trigger_id);
        let now = std::time::Instant::now();

        app.handle_mouse_press(press, now);
        app.handle_mouse_release(press);

        let cancel_id = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            mikui_core::components::alert_dialog::cancel_button_id(core_ref.tree(), trigger_id)
        };
        assert_eq!(app.focused_node, cancel_id);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn tab_wraps_between_cancel_and_action_only_while_open() {
        use mikui_core::components::{Button as CoreButton, Mikui as CoreMikui};

        // A plain `Button` elsewhere on the page: `focus_order` must
        // *not* include it while the dialog is open (the modal trap),
        // but must once it's closed again.
        let core = CoreMikui::new()
            .child(CoreButton::new("Elsewhere").on_press(|| {}))
            .child(mikui_core::components::AlertDialog::new("Delete"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);

        mikui_core::components::alert_dialog::open_alert_dialog(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        let (cancel_id, action_id) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            (
                mikui_core::components::alert_dialog::cancel_button_id(core_ref.tree(), trigger_id)
                    .unwrap(),
                mikui_core::components::alert_dialog::action_button_id(core_ref.tree(), trigger_id)
                    .unwrap(),
            )
        };
        let order = app.focus_order();
        assert_eq!(order, vec![cancel_id, action_id]);

        app.focused_node = Some(cancel_id);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(action_id));
        assert!(app.apply_tab_press(false));
        assert_eq!(
            app.focused_node,
            Some(cancel_id),
            "Tab must wrap back to Cancel"
        );

        mikui_core::components::alert_dialog::close_alert_dialog(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        let order_after_close = app.focus_order();
        assert!(
            !order_after_close.contains(&cancel_id) && !order_after_close.contains(&action_id),
            "once closed, Cancel/Action (hidden again) must drop out of focus order: {order_after_close:?}"
        );
        assert!(
            order_after_close.contains(&trigger_id),
            "the rest of the page's focusables are reachable again: {order_after_close:?}"
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn a_click_outside_the_dialog_is_swallowed_entirely() {
        use mikui_core::components::{Button as CoreButton, Mikui as CoreMikui};

        let pressed_elsewhere = Rc::new(Cell::new(false));
        let pressed_in = Rc::clone(&pressed_elsewhere);
        let core = CoreMikui::new()
            .child(CoreButton::new("Elsewhere").on_press(move || pressed_in.set(true)))
            .child(mikui_core::components::AlertDialog::new("Delete"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        let elsewhere_id = app
            .hit_tests
            .iter()
            .find(|h| h.node != trigger_id)
            .expect("the other Button must be hit-testable")
            .node;
        let elsewhere_press = center_of(&app, elsewhere_id);

        mikui_core::components::alert_dialog::open_alert_dialog(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        let now = std::time::Instant::now();
        assert!(
            !app.handle_mouse_press(elsewhere_press, now),
            "a press outside the open dialog must not even arm anything"
        );
        app.handle_mouse_release(elsewhere_press);

        assert!(!pressed_elsewhere.get());
        assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    /// Review (PR #672 round 3 adversarial self-review, same class as
    /// finding #3's DOM focus-stealing bug): `handle_mouse_press`'s own
    /// modal gate (`mouse_input_allowed_given_open_alert_dialog`) stops
    /// an outside press from arming anything, but `handle_mouse_release`
    /// had no matching gate at all — the release still reached
    /// `sync_focused_node_on_click(None)` (a plain click-miss, since
    /// nothing was armed), which unconditionally clears `focused_node`
    /// whenever it disagrees with the miss's own `None`. A swallowed
    /// press's harmless-looking release silently knocked the Tab focus
    /// ring off Cancel/Action even though nothing else about the
    /// dialog's own state changed — confirmed by reverting the fix
    /// below locally and watching this exact test fail with
    /// `left: None, right: Some(cancel_id)`.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn an_outside_click_release_does_not_wipe_focus_off_cancel() {
        use mikui_core::components::{Button as CoreButton, Mikui as CoreMikui};

        let core = CoreMikui::new()
            .child(CoreButton::new("Elsewhere").on_press(|| {}))
            .child(mikui_core::components::AlertDialog::new("Delete"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        let press = center_of(&app, trigger_id);
        let now = std::time::Instant::now();
        app.handle_mouse_press(press, now);
        app.handle_mouse_release(press);
        let cancel_id = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            mikui_core::components::alert_dialog::cancel_button_id(core_ref.tree(), trigger_id)
        };
        assert_eq!(
            app.focused_node, cancel_id,
            "sanity: opening via a real click must focus Cancel"
        );

        let elsewhere_id = app
            .hit_tests
            .iter()
            .find(|h| h.node != trigger_id && Some(h.node) != cancel_id)
            .expect("the other Button must be hit-testable")
            .node;
        let elsewhere_press = center_of(&app, elsewhere_id);
        app.handle_mouse_press(elsewhere_press, now);
        app.handle_mouse_release(elsewhere_press);

        assert_eq!(
            app.focused_node, cancel_id,
            "focus must still be on Cancel after a swallowed outside click \
             — its release must be just as inert as its press was"
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn outside_click_cancels_alert_dialog_keyboard_press_and_requests_redraw() {
        use mikui_core::components::{alert_dialog, AlertDialog, Mikui};

        for action_button in [false, true] {
            let callbacks = Rc::new(Cell::new(0));
            let on_cancel = Rc::clone(&callbacks);
            let on_action = Rc::clone(&callbacks);
            let core = Mikui::new().child(
                AlertDialog::new("Delete")
                    .on_cancel(move || on_cancel.set(on_cancel.get() + 1))
                    .on_action(move || on_action.set(on_action.get() + 1)),
            );
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            let trigger = alert_dialog_trigger_node(&app);
            assert!(app.open_alert_dialog_if_trigger(trigger));
            app.rebuild_scene_from_tree();
            let button = {
                let core = app.core.as_ref().unwrap().borrow();
                if action_button {
                    alert_dialog::action_button_id(core.tree(), trigger)
                } else {
                    alert_dialog::cancel_button_id(core.tree(), trigger)
                }
                .unwrap()
            };
            if action_button {
                assert!(app.apply_tab_press(false));
            }
            assert_eq!(app.focused_node, Some(button));
            app.rebuild_scene_from_tree();
            let idle = app.scene.primitives.clone();
            let space = PhysicalKey::Code(KeyCode::Space);
            assert!(app.handle_activation_key(space, " ", true, false));
            assert_eq!(app.armed_node, Some(button));
            app.rebuild_scene_from_tree();
            assert_ne!(app.scene.primitives, idle, "held Space must paint pressed");

            let outside = crate::types::Point::new(-1000.0, -1000.0);
            assert!(!app.mouse_input_allowed_given_open_alert_dialog(outside));
            assert!(
                app.handle_mouse_press(outside, std::time::Instant::now()),
                "cancelling the held key must request a rebuild and redraw"
            );
            assert!(app.key_pressed_button.is_none());
            assert_eq!(app.armed_node, None);
            app.rebuild_scene_from_tree();
            assert_eq!(app.scene.primitives, idle, "pressed chrome must clear");
            assert!(!app.handle_mouse_release(outside));
            assert!(!app.handle_activation_key(space, " ", false, false));
            assert_eq!(app.focused_node, Some(button));
            assert_eq!(callbacks.get(), 0);
            assert!(alert_dialog::is_alert_dialog_open(
                app.core.as_ref().unwrap().borrow().tree(),
                trigger
            ));
            assert!(
                !app.handle_mouse_press(outside, std::time::Instant::now()),
                "an outside press with no pending key remains inert"
            );
        }
    }

    /// Review (request-changes): pressing Action, dragging outside the
    /// dialog, and releasing there must not leave Action armed for a
    /// *later*, unrelated release to accidentally fire. Before this
    /// fix, `handle_mouse_release`'s own modal gate returned early on
    /// the drag-outside release without touching `PointerState::armed`
    /// — a subsequent press outside the dialog is itself swallowed by
    /// `handle_mouse_press`'s matching gate (so it can't re-arm
    /// anything either), leaving Action's stale arm from the *first*
    /// press still in place for whatever release comes next. A release
    /// landing back on Action then wrongly read as "press and release
    /// both landed on Action", firing it despite no real press-release
    /// pair ever having completed on it. Confirmed by reverting the
    /// `self.pointer.cancel()` call this test exercises and watching it
    /// fail with the action firing.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn a_drag_outside_release_does_not_leave_action_armed_for_a_later_release() {
        let fired = Rc::new(Cell::new(false));
        let fired_in = Rc::clone(&fired);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete").on_action(move || {
                fired_in.set(true);
            }),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        mikui_core::components::alert_dialog::open_alert_dialog(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        // Opened directly via the tree API above, not a real click —
        // rebuild so `center_of` below can hit-test Action's own rect.
        app.rebuild_scene_from_tree();
        let action_id = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            mikui_core::components::alert_dialog::action_button_id(core_ref.tree(), trigger_id)
                .unwrap()
        };
        let action_press = center_of(&app, action_id);
        let now = std::time::Instant::now();

        // Press Action (arms it), then drag outside the dialog's own
        // trigger-plus-content subtree and release there — the modal
        // gate swallows this release.
        app.handle_mouse_press(action_press, now);
        let outside = crate::types::Point::new(-1000.0, -1000.0);
        app.handle_mouse_release(outside);

        // A press outside the dialog is itself swallowed (same gate),
        // so it cannot re-arm anything — exactly the scenario that
        // left the stale arm reachable before this fix.
        app.handle_mouse_press(outside, now);

        // Releasing back over Action, with no real press of its own
        // having landed there since the drag began, must not fire it.
        app.handle_mouse_release(action_press);

        assert!(
            !fired.get(),
            "Action must not fire from a release that never had a matching press"
        );
        assert!(
            mikui_core::components::alert_dialog::is_alert_dialog_open(
                app.core.as_ref().unwrap().borrow().tree(),
                trigger_id
            ),
            "the dialog must still be open — nothing legitimately closed it"
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn escape_closes_it_and_refocuses_the_trigger() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        mikui_core::components::alert_dialog::open_alert_dialog(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );

        assert!(app.apply_escape_press());

        assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
        assert_eq!(app.focused_node, Some(trigger_id));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn clicking_action_fires_on_action_and_closes_the_dialog() {
        let fired = Rc::new(Cell::new(false));
        let fired_in = Rc::clone(&fired);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete")
                .on_action(move || fired_in.set(true)),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        mikui_core::components::alert_dialog::open_alert_dialog(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        app.rebuild_scene_from_tree();
        let action_id = mikui_core::components::alert_dialog::action_button_id(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id,
        )
        .unwrap();
        let press = center_of(&app, action_id);
        let now = std::time::Instant::now();

        app.handle_mouse_press(press, now);
        assert!(app.handle_mouse_release(press));

        assert!(fired.get());
        assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
        assert_eq!(app.focused_node, Some(trigger_id));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn clicking_cancel_closes_the_dialog_even_with_no_caller_supplied_handler() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = alert_dialog_trigger_node(&app);
        mikui_core::components::alert_dialog::open_alert_dialog(
            app.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger_id,
        );
        app.rebuild_scene_from_tree();
        let cancel_id = mikui_core::components::alert_dialog::cancel_button_id(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id,
        )
        .unwrap();
        let press = center_of(&app, cancel_id);
        let now = std::time::Instant::now();

        app.handle_mouse_press(press, now);
        app.handle_mouse_release(press);

        assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn enter_on_the_focused_trigger_opens_it() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let trigger_id = alert_dialog_trigger_node(&app);
        app.focused_node = Some(trigger_id);

        assert!(app.apply_focused_alert_dialog_key(PhysicalKey::Code(KeyCode::Enter)));

        assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    // #582 round 4: `Collapsible`/`Accordion` — regression tests for
    // finding #1 (closed content was structurally absent from the tree,
    // and a `Button::on_press` closure could never reopen it without a
    // host-driven rebuild).

    #[cfg(not(target_arch = "wasm32"))]
    fn disclosure_trigger_nodes(app: &WgpuApp) -> Vec<NodeId> {
        let core_ref = app.core.as_ref().unwrap().borrow();
        core_ref
            .tree()
            .nodes()
            .filter(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger"))
            .map(|n| n.id)
            .collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn disclosure_content_hidden(app: &WgpuApp, trigger_id: NodeId) -> bool {
        let core_ref = app.core.as_ref().unwrap().borrow();
        let tree = core_ref.tree();
        let wrapper_id = tree.get(trigger_id).unwrap().parent.unwrap();
        let siblings = &tree.get(wrapper_id).unwrap().children;
        let trigger_index = siblings.iter().position(|&id| id == trigger_id).unwrap();
        let content_id = siblings[trigger_index + 1];
        tree.get(content_id).unwrap().resolved.hidden
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn clicking_a_closed_collapsible_trigger_opens_it_and_shows_its_content() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Collapsible::new("Section")
                .child(mikui_core::components::Text::new("content")),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = disclosure_trigger_nodes(&app)[0];
        assert!(disclosure_content_hidden(&app, trigger_id));

        let press = center_of(&app, trigger_id);
        let now = std::time::Instant::now();
        app.handle_mouse_press(press, now);
        assert!(app.handle_mouse_release(press));

        assert!(mikui_core::components::disclosure::is_disclosure_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
        assert!(!disclosure_content_hidden(&app, trigger_id));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn clicking_an_open_collapsible_trigger_closes_it_and_hides_its_content_again() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Collapsible::new("Section").default_open(true));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let trigger_id = disclosure_trigger_nodes(&app)[0];
        assert!(!disclosure_content_hidden(&app, trigger_id));

        let press = center_of(&app, trigger_id);
        let now = std::time::Instant::now();
        app.handle_mouse_press(press, now);
        app.handle_mouse_release(press);

        assert!(!mikui_core::components::disclosure::is_disclosure_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
        assert!(disclosure_content_hidden(&app, trigger_id));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn enter_and_space_on_the_focused_trigger_both_toggle_it() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Collapsible::new("Section"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let trigger_id = disclosure_trigger_nodes(&app)[0];
        app.focused_node = Some(trigger_id);

        assert!(app.apply_focused_disclosure_key(PhysicalKey::Code(KeyCode::Enter), false));
        assert!(mikui_core::components::disclosure::is_disclosure_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));

        assert!(app.apply_focused_disclosure_key(PhysicalKey::Code(KeyCode::Space), false));
        assert!(!mikui_core::components::disclosure::is_disclosure_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    /// Review (request-changes adversarial self-review): holding Enter
    /// down on a focused, closed trigger must open it once and not keep
    /// flapping open/closed on every OS auto-repeat keydown — the same
    /// `repeat`-must-require-a-fresh-press defect the review's own
    /// Context Menu finding named, just not yet noticed here.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn holding_enter_does_not_flap_the_trigger_open_and_closed() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Collapsible::new("Section"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let trigger_id = disclosure_trigger_nodes(&app)[0];
        app.focused_node = Some(trigger_id);

        // The real, non-repeat keydown that opens it.
        assert!(app.apply_focused_disclosure_key(PhysicalKey::Code(KeyCode::Enter), false));
        assert!(mikui_core::components::disclosure::is_disclosure_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));

        // The OS's own auto-repeat keydown, fired while Enter is still
        // physically held — not a second press.
        assert!(!app.apply_focused_disclosure_key(PhysicalKey::Code(KeyCode::Enter), true));
        assert!(
            mikui_core::components::disclosure::is_disclosure_open(
                app.core.as_ref().unwrap().borrow().tree(),
                trigger_id
            ),
            "an auto-repeat Enter must not close it back again"
        );

        // A genuine fresh press, after releasing, must still toggle it.
        assert!(app.apply_focused_disclosure_key(PhysicalKey::Code(KeyCode::Enter), false));
        assert!(!mikui_core::components::disclosure::is_disclosure_open(
            app.core.as_ref().unwrap().borrow().tree(),
            trigger_id
        ));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn clicking_an_accordion_item_in_single_mode_closes_the_previously_open_sibling() {
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Accordion::new()
                .item(mikui_core::components::AccordionItem::new("One").default_open(true))
                .item(mikui_core::components::AccordionItem::new("Two")),
        );
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.rebuild_scene_from_tree();
        let triggers = disclosure_trigger_nodes(&app);
        let (trigger_one, trigger_two) = (triggers[0], triggers[1]);
        assert!(!disclosure_content_hidden(&app, trigger_one));
        assert!(disclosure_content_hidden(&app, trigger_two));

        let press = center_of(&app, trigger_two);
        let now = std::time::Instant::now();
        app.handle_mouse_press(press, now);
        app.handle_mouse_release(press);

        assert!(disclosure_content_hidden(&app, trigger_one));
        assert!(!disclosure_content_hidden(&app, trigger_two));
    }

    #[test]
    fn alert_dialog_reopen_restores_focus_and_paints_like_cold_rebuild() {
        let result = Rc::new(Cell::new("none"));
        let cancelled = result.clone();
        let accepted = result.clone();
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete")
                .on_cancel(move || cancelled.set("cancel"))
                .on_action(move || accepted.set("action")),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        let enter = PhysicalKey::Code(KeyCode::Enter);
        assert!(app.apply_focused_alert_dialog_key(enter));
        app.rebuild_scene_from_tree();
        let cancel = app.focused_node;
        let first = app.scene.primitives.clone();
        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        let second = app.scene.primitives.clone();
        assert_ne!(app.focused_node, cancel);
        assert!(first != second);
        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        assert!(app.apply_focused_alert_dialog_key(enter));
        app.rebuild_scene_from_tree();
        assert_eq!(app.focused_node, cancel);
        let reopened = app.scene.primitives.clone();
        app.walk_cache = WalkCache::new();
        app.rebuild_scene_from_tree();
        assert!(
            reopened == app.scene.primitives,
            "warm and cold reopen must paint identically"
        );
        assert_eq!(result.get(), "none");
        for pressed in [true, false] {
            assert!(app
                .route_activation_key(enter, pressed, false, false)
                .is_some());
            app.rebuild_scene_from_tree();
        }
        assert_eq!(result.get(), "cancel", "Enter must run Cancel, not Action");
    }

    #[test]
    fn scaled_to_zero_button_is_not_hit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Button::new("Delete").on_press(|| {}));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        let id = app.hit_tests[0].node;
        let p = center_of(&app, id);
        assert!(crate::pointer::hit_test(&app.hit_tests, p).is_some());
        assert!(app
            .core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_scale(id, 0.0));
        app.rebuild_scene_from_tree();
        assert!(
            crate::pointer::hit_test(&app.hit_tests, p).is_none(),
            "scale-zero button still hit"
        );
    }

    /// Four-item Command fixture for the held-key tests; `on_select`
    /// records the confirmed index.
    fn command_with_four_items(picked: &Rc<Cell<Option<usize>>>) -> WgpuApp {
        let picked_in = Rc::clone(picked);
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana")
                .item("Cherry")
                .item("Damson")
                .on_select(move |index| picked_in.set(Some(index))),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.focused_node = Some(command_query_node(&app));
        app
    }

    fn command_query_text(app: &WgpuApp) -> serde_json::Value {
        let id = command_query_node(app);
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core_ref.tree().get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props["query"].clone()
    }

    #[test]
    fn command_held_arrow_down_moves_the_highlight_on_every_repeat() {
        let picked = Rc::new(Cell::new(None));
        let mut app = command_with_four_items(&picked);
        let down = PhysicalKey::Code(KeyCode::ArrowDown);
        // First press, then two OS key-repeat ticks.
        for repeat in [false, true, true] {
            assert!(app.apply_focused_command_key(down, None, repeat));
            app.rebuild_scene_from_tree();
        }
        assert!(app.apply_focused_command_key(PhysicalKey::Code(KeyCode::Enter), None, false));
        assert_eq!(picked.get(), Some(3), "each repeat must move one item");
    }

    #[test]
    fn command_held_backspace_keeps_deleting_the_query() {
        let picked = Rc::new(Cell::new(None));
        let mut app = command_with_four_items(&picked);
        for ch in ["a", "p"] {
            assert!(app.apply_focused_command_key(
                PhysicalKey::Code(KeyCode::KeyA),
                Some(ch),
                false
            ));
        }
        assert_eq!(command_query_text(&app), serde_json::json!("ap"));
        let backspace = PhysicalKey::Code(KeyCode::Backspace);
        assert!(app.apply_focused_command_key(backspace, None, false));
        assert_eq!(command_query_text(&app), serde_json::json!("a"));
        assert!(app.apply_focused_command_key(backspace, None, true));
        assert_eq!(command_query_text(&app), serde_json::json!(""));
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn appkit_command_held_arrow_down_moves_the_highlight_on_every_repeat() {
        let picked = Rc::new(Cell::new(None));
        let mut app = command_with_four_items(&picked);
        let down = PhysicalKey::Code(KeyCode::ArrowDown);
        for repeat in [false, true, true] {
            app.appkit_key(down, true, repeat, false);
            app.rebuild_scene_from_tree();
        }
        app.appkit_key(PhysicalKey::Code(KeyCode::Enter), true, false, false);
        assert_eq!(picked.get(), Some(3), "each repeat must move one item");
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn appkit_command_held_backspace_keeps_deleting_the_query() {
        let picked = Rc::new(Cell::new(None));
        let mut app = command_with_four_items(&picked);
        for ch in ["a", "p"] {
            let _ = app.appkit_key_text(
                PhysicalKey::Code(KeyCode::KeyA),
                true,
                false,
                false,
                Some(ch),
            );
        }
        assert_eq!(command_query_text(&app), serde_json::json!("ap"));
        let backspace = PhysicalKey::Code(KeyCode::Backspace);
        app.appkit_key(backspace, true, false, false);
        assert_eq!(command_query_text(&app), serde_json::json!("a"));
        app.appkit_key(backspace, true, true, false);
        assert_eq!(command_query_text(&app), serde_json::json!(""));
    }

    /// Mirrors the winit branch of `window_event` call for call (`route_activation_key`
    /// then `apply_focused_command_key`, both given `event.repeat`); a real
    /// `winit::event::KeyEvent` cannot be built outside winit, so `window_event`
    /// itself cannot be driven here.
    #[test]
    fn command_enter_key_repeat_selects_once() {
        let count = Rc::new(Cell::new(0));
        let seen = count.clone();
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Save")
                .on_select(move |_| seen.set(seen.get() + 1)),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.focused_node = Some(command_query_node(&app));
        let enter = PhysicalKey::Code(KeyCode::Enter);
        for repeat in [false, true] {
            assert!(app
                .route_activation_key(enter, true, repeat, false)
                .is_none());
            assert!(app.apply_focused_command_key(enter, None, repeat));
            app.rebuild_scene_from_tree();
        }
        assert_eq!(count.get(), 1);
    }

    // Cmd is the select-all chord on macOS only; elsewhere Ctrl+A is covered
    // by `select_all_tests`.
    #[cfg(target_os = "macos")]
    #[test]
    fn winit_cmd_a_selects_all_in_text_field() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let id = text_field_node(&app);
        app.handle_text_field_focus_click(Some(id));
        app.cmd_held = true;
        assert!(app
            .try_clipboard_shortcut(&Key::Character("a".into()))
            .is_none());
        assert!(
            app.apply_focused_text_field_logical_key(
                PhysicalKey::Code(KeyCode::KeyA),
                Some(&Key::Character("a".into())),
                Some("a")
            ),
            "winit Cmd+A ignored"
        );
        let core = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core.tree().get(id).unwrap().kind else {
            panic!("text field expected");
        };
        assert_eq!(f.value, "hi", "select-all must not edit the value");
        assert_eq!(
            (f.anchor, f.caret),
            (Some(0), 2),
            "Cmd+A selects the whole value"
        );
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn appkit_command_enter_key_repeat_selects_once() {
        let count = Rc::new(Cell::new(0));
        let seen = count.clone();
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Command::new()
                .item("Save")
                .on_select(move |_| seen.set(seen.get() + 1)),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.focused_node = Some(command_query_node(&app));
        let enter = PhysicalKey::Code(KeyCode::Enter);
        for repeat in [false, true] {
            app.appkit_key(enter, true, repeat, false);
            app.rebuild_scene_from_tree();
        }
        assert_eq!(count.get(), 1);
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn appkit_alert_dialog_reopen_restores_cancel_focus_and_paint() {
        let result = Rc::new(Cell::new("none"));
        let cancelled = result.clone();
        let accepted = result.clone();
        let core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete")
                .on_cancel(move || cancelled.set("cancel"))
                .on_action(move || accepted.set("action")),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        let press = |app: &mut WgpuApp, key: KeyCode| {
            for down in [true, false] {
                app.appkit_key(key.into(), down, false, false);
                app.rebuild_scene_from_tree();
            }
        };
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Enter);
        let cancel = app.focused_node;
        let first = app.scene.primitives.clone();
        press(&mut app, KeyCode::Tab);
        let action = app.scene.primitives.clone();
        assert!(action != first);
        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.focused_node, cancel);
        let reopened = app.scene.primitives.clone();
        assert_eq!(result.get(), "none");
        app.walk_cache = WalkCache::new();
        app.rebuild_scene_from_tree();
        assert!(
            reopened == app.scene.primitives,
            "warm and cold reopen must paint identically"
        );
        press(&mut app, KeyCode::Enter);
        assert_eq!(result.get(), "cancel");
        assert!(reopened == first, "AppKit reopen should paint Cancel");
    }
}
#[cfg(test)]
#[path = "app_focus_ring_tests.rs"]
mod focus_ring_tests;
