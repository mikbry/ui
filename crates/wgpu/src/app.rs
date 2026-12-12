//! Winit `ApplicationHandler` shell that drives the mikui-wgpu renderer.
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
use mikui_text::{BitmapTextSystem, TextSystem};

use crate::bridge::WgpuRendererRegistry;
#[cfg(not(target_arch = "wasm32"))]
use crate::components::BlendSpace;
use crate::theme::WgpuTheme;
use crate::types::{Scene, Size};
use mikui_core::theme::ThemeMode;

#[cfg(not(target_arch = "wasm32"))]
use winit::{
    application::ApplicationHandler,
    event::{Ime, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    window::{CursorIcon, Theme, Window, WindowAttributes, WindowId},
};

#[cfg(not(target_arch = "wasm32"))]
use crate::pointer::{left_button_state, PointerCursor, PointerState};
#[cfg(not(target_arch = "wasm32"))]
use crate::render::{RenderOutcome, Renderer};
#[cfg(not(target_arch = "wasm32"))]
use crate::walker::{
    walk_app_tree_cached_with_ime_composing, HitTestEntry, NodeLayout, WalkCache, WalkOptions,
};
#[cfg(not(target_arch = "wasm32"))]
use mikui_core::headless::{Button as HeadlessButton, KeyboardInteractable};
#[cfg(not(target_arch = "wasm32"))]
use mikui_runtime::{ActionId, NodeId, NodeKind, RuntimeSignal};
#[cfg(not(target_arch = "wasm32"))]
use winit::event::ElementState;
#[cfg(not(target_arch = "wasm32"))]
use winit::keyboard::{Key, KeyCode, PhysicalKey};

/// Application shell. Owns the active scene + text system (for the
/// scene-only escape hatch path) and, when constructed via
/// [`WgpuApp::with_app_tree`], the runtime [`mikui_core::components::Mikui`]
/// + the [`WgpuRendererRegistry`] for custom-component dispatch.
///
/// Native targets additionally hold the `Renderer` state and the
/// per-frame hit-test buffer. Both are `Option` so the same struct shape
/// compiles on wasm consumers that don't pull in winit.
pub struct WgpuApp {
    scene: Scene,
    text_system: Arc<dyn TextSystem>,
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
    /// Either a runtime tree (declarative path) or `None` (raw-scene
    /// escape hatch). When `Some`, `Renderer::render` is called against
    /// a tree-derived scene the app rebuilds per frame; when `None`, the
    /// original `scene` field is rendered verbatim.
    core: Option<Rc<RefCell<mikui_core::components::Mikui>>>,
    registry: Option<WgpuRendererRegistry>,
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
    #[cfg(not(target_arch = "wasm32"))]
    pointer: PointerState,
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
    /// The real-OS-clipboard seam (#447) a focused `TextField`'s
    /// Ctrl/Cmd+C/X/V routes through, rather than this module calling an
    /// OS clipboard API inline — see
    /// [`mikui_core::platform::PlatformHost`]'s own module doc for why.
    ///
    /// `None` until [`WgpuApp::set_platform_host`] is called (a real
    /// clipboard is an embedding-host decision, same as
    /// [`WgpuApp::set_theme`]'s theme or [`WgpuApp::set_slug_font_id`]'s
    /// font — `mikui-wgpu` ships no OS-touching implementation of its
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
    /// Live Cmd/Super-key state (#329) — macOS's Command key, read from the
    /// same `ModifiersChanged` event as `ctrl_held`. Not wired to any
    /// shortcut of its own yet; tracked solely so `apply_focused_text_field_key`
    /// can treat a Cmd-held key the same as a Ctrl-held one for
    /// insertion-suppression purposes — macOS users hold Cmd, not Ctrl,
    /// for the shortcuts this guards against.
    #[cfg(not(target_arch = "wasm32"))]
    cmd_held: bool,
    /// Whether the live window currently has `Window::set_ime_allowed`
    /// turned on (#317) — tracked here (rather than re-deriving it every
    /// tick) purely so [`WgpuApp::sync_ime_allowed`] only calls through to
    /// the real winit API on an actual change, the same "diff before you
    /// touch the OS" discipline [`WgpuApp::update_cursor_icon`] already
    /// uses for the cursor icon. Kept in sync with "is a `TextField`
    /// currently focused" — see `sync_ime_allowed`'s own doc for why IME
    /// must only be allowed while one is, not unconditionally: winit
    /// suppresses `WindowEvent::KeyboardInput` for a composing keystroke
    /// whenever IME is allowed, so leaving it on with nothing focused
    /// would make ordinary keys (menu shortcuts, game input) start
    /// routing through the system IME instead. Reset to `false` whenever
    /// [`WgpuApp::resumed`] creates a new window — a fresh `WinitView`
    /// starts with IME disallowed (winit's own `Cell<bool>` default), so a
    /// stale `true` left over from a previous window would otherwise skip
    /// the real `set_ime_allowed(true)` call the new window still needs.
    #[cfg(not(target_arch = "wasm32"))]
    ime_allowed: bool,
    /// The `TextField` [`WgpuApp::resolve_ime_on_focus_change`] or
    /// [`WgpuApp::cancel_ime_composition_and_reset_native_session`] wants
    /// IME re-enabled for, as soon as this app's own `disable()` call —
    /// already issued, synchronously, the moment this was set — has had
    /// one full event-loop iteration to actually reach the compositor.
    /// `None` whenever no re-enable is outstanding.
    ///
    /// **Supersedes rounds 7/8's time-bounded `ime_stale_guard_until`
    /// entirely (#317 review round 9, P2).** Round 9's own finding 1
    /// pointed out that *any* filter applied to events arriving after
    /// B's IME is already re-enabled — content-based (round 6), a fixed
    /// window (round 7), a narrower window (round 8) — inherits the same
    /// two failures: it either drops B's own fresh input (inside the
    /// window) or lets A's stale tail through (past the deadline,
    /// worsened by a render stall that delays this app's own processing
    /// without pausing the OS's). Every version was a guess about how
    /// long A's stale tail might take, raced against the same wall
    /// clock B's genuinely fresh input runs on — there is no guess that
    /// doesn't trade one failure for the other.
    ///
    /// **The actual fix is not a better guess, it's not needing one.**
    /// `winit::event::Ime`'s own doc is explicit: "After receiving
    /// [`Ime::Disabled`] you won't get any more [`Ime::Preedit`] or
    /// [`Ime::Commit`] events until the next [`Ime::Enabled`]." So long
    /// as `WgpuApp::ime_allowed` is `false`, any `Preedit`/`Commit` this
    /// app still receives is — by that contract — provably stale, not a
    /// guess bounded by a clock (see the drop check at the top of
    /// [`WgpuApp::apply_focused_text_field_ime`]). The fix, then, is to
    /// make that `false` window span long enough for the stale tail to
    /// actually drain, but *only on platforms where there is actually
    /// something async to drain* — see [`WgpuApp::ime_disable_is_synchronous`]
    /// and [`WgpuApp::ime_drain_ticks_remaining`]'s own docs (#317 review
    /// round 10 reworked round 9's single always-deferred design into
    /// this platform-conditional one; the mechanics below describe what
    /// survived unchanged).
    ///
    /// **Why this actually satisfies round 9's complaint, not just round
    /// 8's, on the platforms that still defer.** While `ime_allowed` is
    /// `false`, B cannot possibly have fresh IME input yet — winit's own
    /// contract above says so, and B's `KeyboardInput` events (ordinary,
    /// non-IME keystrokes) are unaffected and still reach
    /// [`WgpuApp::apply_focused_text_field_key`] the whole time — so
    /// nothing legitimate is ever dropped *there*. (Round 10, finding 2,
    /// is the other half of that same sentence: on platforms where
    /// disabling is synchronous, deferring would have suppressed
    /// *IME-composed* input too, for no benefit — see
    /// `ime_disable_is_synchronous`'s own doc.) And because a deferred
    /// re-enable still rides the event loop's own tick boundaries rather
    /// than a wall clock, a render stall delays *both* halves of the
    /// race in lockstep (the compositor dispatch that could deliver a
    /// stale tail *and* this app's own re-enable), instead of only
    /// letting more real time pass for the stale side while a clock-based
    /// deadline kept ticking regardless.
    ///
    /// **One residual remains on the platforms that still defer, and is
    /// precisely a protocol-level one, not an app-processing-time one.**
    /// winit's Wayland backend (pinned 0.30.13 source,
    /// `platform_impl/linux/wayland/seat/text_input/mod.rs`,
    /// `TextInputEvent::Done`'s handler) translates the compositor's
    /// pending preedit/commit state into public `Ime` events
    /// unconditionally — it does not itself check
    /// `WindowState::ime_allowed()` first. The `text-input-v3` protocol's
    /// own `done` spec permits applying a pending state even when its
    /// serial doesn't match the input method's most recent request, so a
    /// commit A's input method issues in response to this app's
    /// `disable()` can, in principle, still race the eventual `enable()`
    /// *at the compositor*, landing after this app has already
    /// re-enabled for B. This is a real gap in winit's Wayland
    /// implementation against its own `Ime` doc, not a tunable this app
    /// controls — there is no local wall-clock number that closes it,
    /// and none is claimed to. What the deferred-enable design removes
    /// is the *other* failure (dropping B's own fresh input), which is
    /// the one actually caused by this app's own processing time, not
    /// the compositor's.
    /// `a_commit_arriving_after_the_drain_resolves_is_treated_as_fresh_input_for_whichever_field_is_now_focused`
    /// pins this precisely rather than asserting it away.
    ///
    /// **Whether disabling this platform's native IME is itself
    /// synchronous enough that re-enabling immediately afterward is
    /// safe** — a plain runtime `bool`, not a `cfg`-gated code path,
    /// specifically so tests can exercise *both* branches regardless of
    /// which OS actually runs them (#317 review round 10, findings 1 and
    /// 2). Initialized from `cfg!(...)` at construction (see the
    /// constructor) and never touched again outside tests.
    ///
    /// **macOS and Windows are `true`, confirmed by reading winit
    /// 0.30.13's own platform backends.** macOS:
    /// `platform_impl/macos/view.rs`, `WinitView::set_ime_allowed` clears
    /// `marked_text` and queues `Ime::Disabled` inline, in the same call
    /// — no compositor, no second process, nothing outstanding by the
    /// time the call returns. Windows: `platform_impl/windows/ime.rs`,
    /// `ImeContext::set_ime_allowed` is a direct `ImmAssociateContextEx`
    /// call — again a synchronous, in-process Win32 API — and
    /// `platform_impl/windows/event_loop.rs`'s
    /// `EventLoopThreadExecutor::execute_in_thread` runs its closure
    /// inline whenever called from the event-loop thread, which every
    /// call site in this file is. On both, there is nothing async left
    /// for a later tick to wait out, so this app's own re-enable must not
    /// wait either — see the next paragraph for what waiting would cost
    /// there for no benefit.
    ///
    /// **Why deferring unconditionally — round 9's actual design — was
    /// wrong on these platforms, not just unnecessary (review round 10,
    /// finding 2).** While `ime_allowed` is `false`, macOS's own
    /// `keyDown:` (`view.rs`) skips `interpretKeyEvents` entirely and
    /// queues the raw keystroke as a plain `KeyboardInput` instead — not
    /// merely delayed, but never routed through IME composition for that
    /// keystroke at all. A user starting a *new* composition in the
    /// newly-focused field during a deferred window would get literal
    /// garbage characters inserted into it, not just a short delay before
    /// correct ones — the exact class of defect round 9's own
    /// `ordinary_keystrokes_are_never_dropped_while_the_ime_reenable_is_deferred`
    /// test checked for and, on these platforms, got backwards.
    ///
    /// **Linux (Wayland and X11) are `false`.** Wayland's `disable()`/
    /// `enable()` are queued requests, only flushed to the compositor at
    /// the top of the *next* event-loop iteration
    /// (`platform_impl/linux/wayland/event_loop/mod.rs`) — confirmed
    /// async, hence the drain this field's own sibling,
    /// `WgpuApp::ime_drain_ticks_remaining`, exists to wait out. X11's
    /// `set_ime_allowed` (`platform_impl/linux/x11/window.rs`) sends
    /// through an `mpsc` channel to the main X11 event-processing loop
    /// (`event_processor.rs`, drained once per `XEvent`) rather than
    /// calling a synchronous in-process API directly — not proven
    /// synchronous the way macOS/Windows are, so it stays in the
    /// conservative (deferred) group by default rather than being
    /// assumed safe without the same kind of direct evidence.
    #[cfg(not(target_arch = "wasm32"))]
    ime_disable_is_synchronous: bool,
    /// Ticks left before it's safe to re-enable IME after a real disable
    /// (#317 review round 10, finding 1) — `0` means safe right now; set
    /// to `2` by [`WgpuApp::sync_ime_allowed`] on every real
    /// (diff-checked) disable while [`WgpuApp::ime_disable_is_synchronous`]
    /// is `false`, decremented by exactly one per
    /// [`WgpuApp::advance_ime_enable`] call (i.e. once per
    /// `on_about_to_wait_tick`) — two ticks, not one, for the same
    /// "`disable()` must flush, *and* one full dispatch cycle must run
    /// before `enable()` is ever queued" reasoning
    /// [`WgpuApp::ime_pending_enable`]'s old doc worked out against
    /// winit's Wayland event-loop source; that reasoning didn't change,
    /// only which platforms it applies to.
    ///
    /// Deliberately **not** keyed to a specific target node the way
    /// round 9's `ime_pending_enable`/`ime_enable_armed` fields were
    /// (round 10, finding 1's actual bug): blurring A to focus *nothing*
    /// reset those fields to `None` outright, on the theory that
    /// "nothing to re-enable for" meant "nothing left to protect
    /// against." But the disable blur issues for A is exactly as async
    /// as any other — a stale tail from A can still be in flight when B
    /// is focused moments later, and A's own disable may already have
    /// used up part of its drain by then. Tracking "ticks remaining"
    /// instead of "a specific pending target" means a blur-then-refocus
    /// inherits whatever drain A's disable already started, rather than
    /// resetting to "nothing in flight" just because focus passed
    /// through `None` on the way — see
    /// [`WgpuApp::try_enable_ime_for_current_focus`]'s own doc for how
    /// this plays out, and the round-10 regression test named for this
    /// exact sequence.
    #[cfg(not(target_arch = "wasm32"))]
    ime_drain_ticks_remaining: u8,
    /// The focused `TextField` an in-progress `winit::event::Ime`
    /// composition is actually being applied to, plus the exact
    /// [`crate::text_edit::TextEditState`] (composing range included)
    /// [`WgpuApp::apply_focused_text_field_ime`] last wrote into the tree
    /// from it (#317). `None` whenever no composition is in progress.
    ///
    /// Carrying the full `TextEditState` here — not just the composing
    /// byte range — is why IME composition needs a persistent field at
    /// all, unlike every other focused-`TextField` key path in this file:
    /// `mikui_runtime::TextFieldProps` only round-trips `value`/`caret`/
    /// `anchor` (the same shape `AppTree::set_text_field_value` takes),
    /// with no `composing` field, so a `TextEditState` rebuilt fresh from
    /// the tree via `TextEditState::from_parts` (the pattern
    /// `apply_focused_text_field_key`/`try_clipboard_shortcut` both use)
    /// always comes back with `composing: None`. A second `Ime::Preedit`
    /// in the same composition needs to know the *previous* preedit's
    /// exact byte range so [`crate::text_edit::TextEditState::set_composing`]
    /// replaces it instead of inserting a duplicate beside it — losing
    /// that range every event would do exactly that.
    ///
    /// The stored node is which later `Ime::Preedit`/`Ime::Commit`/
    /// `Ime::Disabled` events actually apply to — *not* necessarily
    /// whatever `AppTree::focused_text_field` reports at the time (review
    /// follow-up): a mouse click away from the composing field blurs it
    /// (an ordinary `WindowEvent::MouseInput`, never suppressed during
    /// preedit) *before* the OS gets around to sending the `Ime::Disabled`
    /// that `set_ime_allowed(false)` triggers — by the time that
    /// `Disabled` arrives, `focused_text_field()` already names the *next*
    /// field (or none), so resolving the event against it instead of the
    /// node composing actually started on would strand the half-typed
    /// preedit text permanently baked into the field the user has already
    /// left. [`WgpuApp::apply_focused_text_field_ime`]'s own doc has the
    /// full resolution order.
    ///
    /// Re-validated against the tree on every event, not trusted blindly
    /// (review follow-up, same "snapshot must still match" discipline
    /// [`apply_clipboard_paste_to_core`] uses via [`FocusedTextFieldSnapshot`]):
    /// if the stored node's `value`/`caret`/`anchor` no longer match
    /// exactly what this field last wrote — a programmatic
    /// `AppTree::set_text_field_value` call, an FFI `set_value`, anything
    /// else mutating the field mid-composition — the stored state is
    /// discarded and the next event starts fresh from whatever the tree
    /// holds now, rather than resuming a composing range that would
    /// silently clobber the external write.
    #[cfg(not(target_arch = "wasm32"))]
    ime_composing: Option<(NodeId, crate::text_edit::TextEditState)>,
    /// `AppTree::focused_text_field` as of the *previous*
    /// `on_about_to_wait_tick` (#317 review follow-up) — not the same
    /// thing [`WgpuApp::ime_allowed`] tracks. `ime_allowed` only toggles
    /// on a focused/unfocused *bool* flip, so a plain click from one
    /// focused `TextField` straight into another (still "focused: true"
    /// both before and after) never touched it at all — [`WgpuApp::
    /// sync_ime_allowed`]'s own diff-check saw no change and skipped
    /// calling through to winit entirely. Without also resolving any
    /// in-progress composition at the exact moment the *node* changes
    /// (not just the bool), a composition started in field A would keep
    /// targeting A via [`WgpuApp::ime_composing`] even after the user
    /// clicked straight into field B and started composing there too —
    /// A's stale `TextEditState` still matches whatever's in the tree
    /// (nothing wrote to A in between), so [`WgpuApp::
    /// apply_focused_text_field_ime`]'s own "snapshot must still match"
    /// guard would never catch it. [`WgpuApp::resolve_ime_on_focus_change`]
    /// is what actually acts on a change here. `None` until the first
    /// tick, and reset alongside `ime_allowed`/`ime_composing` whenever
    /// [`WgpuApp::resumed`] creates a new window.
    #[cfg(not(target_arch = "wasm32"))]
    ime_focused_node: Option<NodeId>,
    /// The physical-pixel `(position, size)` last pushed to
    /// `Window::set_ime_cursor_area` by [`WgpuApp::update_ime_cursor_area`]
    /// (#317 review follow-up) — diffed the same "skip the real OS call
    /// on no actual change" way [`WgpuApp::ime_allowed`] already gates
    /// [`WgpuApp::sync_ime_allowed`], since that method would otherwise
    /// make a real AppKit/Win32 call on *every* `on_about_to_wait_tick`
    /// a `TextField` stays focused through — including every idle caret-
    /// blink tick and every mouse-move tick, not just the ticks where the
    /// field's own screen position actually changed. `None` before the
    /// first call, and whenever nothing is focused (so a field that loses
    /// and regains focus at the same position still re-issues the call
    /// once, rather than wrongly trusting a stale "unchanged" from before
    /// the gap).
    #[cfg(not(target_arch = "wasm32"))]
    ime_cursor_area: Option<(
        winit::dpi::PhysicalPosition<f64>,
        winit::dpi::PhysicalSize<u32>,
    )>,
    /// Whether the *native* IME/text-input session is currently torn
    /// down — set by a real `Ime::Disabled`, cleared by a real
    /// `Ime::Enabled`, and *only* by those (#317 review round 6, P2).
    /// On Wayland, `TextInputEvent::Leave` (the window's surface losing
    /// focus at the compositor — switching away to another app)
    /// disables text input and detaches the compositor's own
    /// text-input object independently of anything this app does; a
    /// `Window::set_ime_cursor_area` call made while this is `true`
    /// goes nowhere (winit's own wrapper silently drops it — see
    /// `set_ime_allowed`'s own early-return in winit's Wayland
    /// backend), so [`WgpuApp::update_ime_cursor_area`] gates on this
    /// rather than wastefully diffing the cache against a request that
    /// can never actually reach the compositor. Deliberately *not* set
    /// by this app's own synthetic cancel path
    /// ([`WgpuApp::cancel_composing_in_tree`]) — only a cancellation
    /// routed through a genuine incoming `Ime::Disabled` reflects an
    /// actual native detachment; this app proactively tearing down its
    /// own composition is not one. Reset to `false` alongside
    /// `ime_allowed`/`ime_composing` whenever [`WgpuApp::resumed`]
    /// creates a new window.
    #[cfg(not(target_arch = "wasm32"))]
    ime_native_disabled: bool,
    /// Live scroll offset per `ScrollArea` node (#328), in logical pixels
    /// down from the top. `NodeId`s are stable across frames (the tree
    /// persists; frames re-render a dirty tree rather than rebuilding it
    /// — see `AppTree::mark_dirty`), so keying on them directly (rather
    /// than, say, a per-frame rebuilt index) is safe. Threaded into
    /// [`WalkOptions::scroll_offsets`] every rebuild. `WindowEvent::MouseWheel`
    /// (#328), a scrollbar-thumb drag (`WindowEvent::MouseInput` +
    /// `CursorMoved`), and arrow/Page Up/Down/Home/End keys
    /// (`WindowEvent::KeyboardInput`) all write here now (#335); gamepad
    /// stick/d-pad input remains a follow-up — `apply_stick` has no
    /// device-polling abstraction to read from yet (`ScrollState` itself
    /// already implements all four, #194).
    #[cfg(not(target_arch = "wasm32"))]
    scroll_offsets: HashMap<NodeId, f32>,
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
    /// In-progress `Slider` press-and-hold drag (#580/#598), mirroring
    /// `scroll_drag`'s own lifecycle exactly: set by
    /// [`WgpuApp::begin_slider_drag`] on a press landing on an enabled
    /// `"slider"` `HitTestEntry` (which also immediately jumps the value
    /// to that press position, matching a native `<input type="range">`),
    /// updated on every `CursorMoved` via [`WgpuApp::update_slider_drag`]
    /// against a *fresh* lookup of the node's current `HitTestEntry` in
    /// `self.hit_tests` (not a cached rect — unlike `scroll_drag`, which
    /// carries its own `ScrollState`, a slider has no extra state to
    /// carry beyond which node is being dragged, so there is nothing to
    /// seed once and reuse), and cleared on `MouseInput::Released` via
    /// [`WgpuApp::end_slider_drag`]. Also cleared (drag ends, not
    /// cancelled — the value already written stands) if the node drops
    /// out of `self.hit_tests` mid-drag, same as `scroll_drag`'s own
    /// "dragged id no longer appears" guard. `None` when no drag is in
    /// progress.
    #[cfg(not(target_arch = "wasm32"))]
    slider_drag: Option<NodeId>,
    /// `Some((node, anchor))` from [`WgpuApp::begin_text_field_drag`]
    /// landing on an enabled `TextField`, until the matching
    /// `MouseInput::Released` (#446) — `anchor` is the caret byte offset
    /// the press itself resolved. Every `CursorMoved` while this is `Some`
    /// extends that field's selection from the fixed anchor to the drag's
    /// current position ([`WgpuApp::extend_text_field_drag_selection`]) —
    /// the same anchor/caret mechanics keyboard Shift+Arrow already drives
    /// through `TextEditState`, just driven by mouse position instead of a
    /// key repeat. Mirrors `mikui-web`'s `canvas::CanvasApp::text_field_drag`
    /// exactly — the two backends share the hit-test
    /// ([`crate::pointer::text_field_caret_hit`]) but each keeps its own
    /// copy of this transient drag state, same as `scroll_drag` above.
    ///
    /// Needs no `mikui-web`-style pointer-capture equivalent (codex
    /// review follow-up, verified rather than assumed): unlike a DOM
    /// `pointerup`, which the Pointer Events spec dispatches to whatever
    /// element is actually under the cursor unless the page opts in via
    /// `setPointerCapture`, winit's `WindowEvent::MouseInput` keeps
    /// targeting the window a button was pressed over for the rest of
    /// that press/release cycle regardless of where the cursor visually
    /// ends up — the OS-level implicit capture every native GUI drag
    /// gesture already relies on. `scroll_drag`'s own doc above already
    /// depends on exactly this guarantee (a release arriving after
    /// `CursorLeft` still ends that drag normally), and this field is
    /// deliberately not cleared on `CursorLeft` for the identical reason
    /// — see [`WgpuApp::handle_cursor_left`]'s own doc.
    #[cfg(not(target_arch = "wasm32"))]
    text_field_drag: Option<(NodeId, usize)>,
    /// `(node, cursor, instant, click_count)` from the most recent
    /// `MouseInput::Pressed` that resolved to a live, enabled `TextField`
    /// — a plain single click via [`WgpuApp::begin_text_field_drag`], a
    /// double-click's word-select via
    /// [`WgpuApp::select_word_at_text_field_click`], or a triple-click's
    /// select-all via [`WgpuApp::select_all_at_text_field_click`] (#571).
    /// `click_count` is `1`/`2`/`3`, capped at `3` — a single-line
    /// `TextField` has nothing further to extend to past "select
    /// everything". Compared against the *next* press by
    /// [`WgpuApp::text_field_click_count`] to decide whether that press
    /// continues this same click chain: same node, within
    /// [`WgpuApp::DOUBLE_CLICK_INTERVAL`] and
    /// [`WgpuApp::DOUBLE_CLICK_RADIUS`] logical pixels of this one. `None`
    /// whenever the most recent press missed every `TextField` (or hit a
    /// disabled one) — a miss must not let some unrelated later click on
    /// the same field be treated as a continuation of this chain.
    #[cfg(not(target_arch = "wasm32"))]
    last_text_field_press: Option<(NodeId, crate::types::Point, std::time::Instant, u8)>,
    /// The `TextField` that owns the in-progress press/release gesture
    /// (#571 follow-up review), independent of
    /// [`WgpuApp::text_field_drag`] — `Some(node)` for every press that
    /// resolves to a live, enabled `TextField` (a plain single click
    /// *and* a double-/triple-click alike), until the matching
    /// `MouseInput::Released`. `text_field_drag` is only ever `Some` for
    /// a plain single click — a word-/select-all-click deliberately
    /// never begins a drag (see [`WgpuApp::handle_mouse_press`]'s own
    /// doc) — so [`WgpuApp::handle_mouse_release`]'s focus-retention
    /// decision (a release landing outside the field's own hit-test
    /// rect must still keep it focused, not blur it — #446's own fix)
    /// can't derive that decision from `text_field_drag` alone: doing so
    /// dropped focus, and the selection a double-/triple-click had just
    /// made, whenever such a release landed outside the field. Cleared
    /// alongside `text_field_drag` on `Escape` (same cancel semantics);
    /// deliberately not cleared on `CursorLeft`, for the identical
    /// reason `text_field_drag` isn't — see that field's own doc.
    #[cfg(not(target_arch = "wasm32"))]
    text_field_click_gesture: Option<NodeId>,
    /// The real pointer's currently-hovered `NodeId` (#294), as last
    /// computed by [`WgpuApp::update_hovered_node`] — threaded into
    /// [`WalkOptions::hovered_node`] every rebuild, same lifetime as
    /// `scroll_offsets`. Only ever `Some` for an enabled `Button` whose own
    /// `ResolvedStyle::hover` carries a color override — see
    /// `update_hovered_node`'s doc for why that filter matters (an
    /// unfiltered hover `NodeId` would mark the tree dirty, and so flush
    /// [`crate::walker::WalkCache`] wholesale, on every plain mouse move
    /// over *any* node, not just a `hover:`-styled `Button`).
    #[cfg(not(target_arch = "wasm32"))]
    hovered_node: Option<NodeId>,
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
    /// The keyboard Tab-focus cycle's current `NodeId`, if any (#388), as
    /// last set by [`WgpuApp::apply_tab_press`] — threaded into
    /// [`WalkOptions::focused_node`] every rebuild, same lifetime and
    /// `WalkCache`-epoch-flush contract as `hovered_node`/`armed_node`
    /// above. `None` until the first Tab press. Unlike those two, nothing
    /// filters this down from a wider pointer-derived signal — it *is*
    /// the signal, written directly by `apply_tab_press`.
    #[cfg(not(target_arch = "wasm32"))]
    focused_node: Option<NodeId>,
    /// Node currently held down by a real keyboard Enter/Space activation
    /// press on a focused, actionable `Button` (#588) — `Some` from
    /// `KeyDown` until the matching `KeyUp` *of the same physical key*, a
    /// `Tab`/mouse click that moves focus elsewhere, `Escape`, or the
    /// window losing input focus. Paired with the physical key that armed
    /// it (#588 review: a `KeyUp` for a *different* key than the one that
    /// armed this — e.g. holding Space on a focused Button, then also
    /// tapping Enter before releasing Space — must not resolve it; both
    /// map to the same `KeyboardInteractable` `"Enter"`/`" "` strings, so
    /// nothing else here distinguishes them) and the
    /// [`mikui_core::headless::Button`] built for that key (`mikui-wgpu`'s
    /// keyboard dispatch previously consumed none of `mikui-core::headless`
    /// at all, hand-tracking only mouse press state via `armed_node`,
    /// derived from [`crate::pointer::PointerState::armed`]); this
    /// delegates the actual "does this key press/release this button"
    /// decision — including the disabled/loading guard — to the same
    /// `KeyboardInteractable` impl `ButtonState` already carries, rather
    /// than a second hand-rolled `" " | "Enter"` match. See
    /// [`WgpuApp::handle_activation_key`]. Folded into
    /// [`WgpuApp::armed_node`] (via [`WgpuApp::update_armed_node`]) so the
    /// pressed visual matches a real mouse press exactly, per the original
    /// issue's "should also visually arm/press the button briefly" ask.
    #[cfg(not(target_arch = "wasm32"))]
    key_pressed_button: Option<(NodeId, PhysicalKey, HeadlessButton)>,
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

/// Maps [`PointerCursor`] onto the equivalent `winit::window::CursorIcon`
/// (#445) — the one platform-specific step [`WgpuApp::update_cursor_icon`]
/// needs around the otherwise backend-neutral `PointerCursor` both
/// `mikui-wgpu` and `mikui-web` share.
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
/// clear to `surface` every frame as of #549 — see `Renderer::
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
#[cfg(not(target_arch = "wasm32"))]
fn root_backdrop_for_window_state(
    has_window: bool,
    surface: crate::types::Color,
) -> Option<crate::types::Color> {
    has_window.then_some(crate::types::Color { a: 1.0, ..surface })
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct WgpuAppState {
    window: Arc<Window>,
    renderer: Renderer,
}

impl WgpuApp {
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            text_system: Arc::new(BitmapTextSystem::new()),
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: None,
            theme: WgpuTheme::default(),
            // #555: light-first, matching `WgpuTheme::default()`'s own
            // light preset (#549/#550) — `System` is an explicit opt-in
            // via `set_theme_mode`, never the un-asked-for starting point.
            theme_mode: ThemeMode::Light,
            core: None,
            registry: None,
            #[cfg(not(target_arch = "wasm32"))]
            state: None,
            #[cfg(not(target_arch = "wasm32"))]
            window_title: "mikui".to_string(),
            #[cfg(not(target_arch = "wasm32"))]
            headless: false,
            #[cfg(not(target_arch = "wasm32"))]
            hit_tests: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            layouts: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            walk_cache: WalkCache::new(),
            #[cfg(not(target_arch = "wasm32"))]
            pointer: PointerState::new(),
            #[cfg(not(target_arch = "wasm32"))]
            first_paint_pending: true,
            #[cfg(not(target_arch = "wasm32"))]
            first_paint_skip_retries: FIRST_PAINT_MAX_SKIP_RETRIES,
            #[cfg(not(target_arch = "wasm32"))]
            resize_redraw_pending: 0,
            #[cfg(not(target_arch = "wasm32"))]
            frame_counter: 0,
            #[cfg(not(target_arch = "wasm32"))]
            last_resize_frame: None,
            ui_scale: 1.0,
            platform_host: None,
            theme_toggle_enabled: false,
            theme_toggle_requested: Rc::new(Cell::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            embedded_titlebar: false,
            #[cfg(not(target_arch = "wasm32"))]
            last_surface_size: None,
            #[cfg(not(target_arch = "wasm32"))]
            redraw_requested: false,
            #[cfg(not(target_arch = "wasm32"))]
            shift_held: false,
            #[cfg(not(target_arch = "wasm32"))]
            ctrl_held: false,
            #[cfg(not(target_arch = "wasm32"))]
            cmd_held: false,
            #[cfg(not(target_arch = "wasm32"))]
            ime_allowed: false,
            // #317 review round 10: see `WgpuApp::ime_disable_is_synchronous`'s
            // own doc for exactly which platforms land in which group
            // and why, sourced from winit 0.30.13 itself.
            #[cfg(not(target_arch = "wasm32"))]
            ime_disable_is_synchronous: cfg!(any(target_os = "macos", target_os = "windows")),
            #[cfg(not(target_arch = "wasm32"))]
            ime_drain_ticks_remaining: 0,
            #[cfg(not(target_arch = "wasm32"))]
            ime_composing: None,
            #[cfg(not(target_arch = "wasm32"))]
            ime_focused_node: None,
            #[cfg(not(target_arch = "wasm32"))]
            ime_cursor_area: None,
            #[cfg(not(target_arch = "wasm32"))]
            ime_native_disabled: false,
            #[cfg(not(target_arch = "wasm32"))]
            scroll_offsets: HashMap::new(),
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
            text_field_drag: None,
            #[cfg(not(target_arch = "wasm32"))]
            last_text_field_press: None,
            #[cfg(not(target_arch = "wasm32"))]
            text_field_click_gesture: None,
            #[cfg(not(target_arch = "wasm32"))]
            hovered_node: None,
            #[cfg(not(target_arch = "wasm32"))]
            armed_node: None,
            #[cfg(not(target_arch = "wasm32"))]
            current_cursor: PointerCursor::default(),
            #[cfg(not(target_arch = "wasm32"))]
            focused_node: None,
            #[cfg(not(target_arch = "wasm32"))]
            key_pressed_button: None,
            #[cfg(not(target_arch = "wasm32"))]
            caret_blink_anchor: std::time::Instant::now(),
            #[cfg(not(target_arch = "wasm32"))]
            caret_blink_last_visible: None,
            #[cfg(not(target_arch = "wasm32"))]
            caret_blink_redraw_pending: false,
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
        app.text_system = text_system;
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
        app.text_system = text_system;
        app
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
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
    pub fn set_text_system(&mut self, text_system: Arc<dyn TextSystem>) {
        self.text_system = text_system;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.walk_cache = WalkCache::new();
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
            self.walk_cache = WalkCache::new();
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
            self.walk_cache = WalkCache::new();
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
            self.walk_cache = WalkCache::new();
        }
    }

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
        if let Some(state) = self.state.as_mut() {
            state.renderer.set_clear_color(self.theme.tokens.surface);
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
    }

    /// Swap the active theme. Goes through `WgpuApp::apply_theme` for
    /// the actual swap, then pins [`WgpuApp::theme_mode`] to whichever of
    /// `Light`/`Dark` the resulting [`WgpuApp::theme`] matches (`Light`
    /// for any theme that isn't literally [`WgpuTheme::dark`] — `ThemeMode`
    /// has no "custom palette" variant of its own, so an arbitrary
    /// non-preset theme is tracked as `Light` the same way `toggle_theme`
    /// already treats "not currently dark" as the single non-dark case).
    /// Leaves `System`, matching `mikui-web`'s `WebApp::set_theme_mode`'s
    /// own explicit-choice-wins contract (#555) — see [`WgpuApp::theme_mode`]'s
    /// own doc.
    pub fn set_theme(&mut self, theme: WgpuTheme) {
        self.apply_theme(theme);
        self.theme_mode = if self.theme == WgpuTheme::dark() {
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
    /// point.
    pub fn toggle_theme(&mut self) {
        let next = if self.theme == WgpuTheme::dark() {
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
    /// default on every `mikui-wgpu` consumer until it opts in —
    /// matching [`WgpuApp::set_theme`]/[`WgpuApp::set_slug_font_id`]'s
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
    /// `false` by default on every `mikui-wgpu` consumer until it opts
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
    /// `Rc` to hand the button via `mikui_wgpu::high_level::Mikui::theme_toggle_flag`,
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

    /// Override the window title used on the next `resumed` event.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_window_title(mut self, title: impl Into<String>) -> Self {
        self.window_title = title.into();
        self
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
    /// every `mikui-wgpu` consumer until it opts in, matching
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
        if self.core.is_none() || self.registry.is_none() {
            return false;
        }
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
        let hidden_focus = match self.core.as_ref() {
            Some(core) => {
                let core_ref = core.borrow();
                let tree = core_ref.tree();
                match tree.focused_text_field() {
                    Some(id) => tree.is_hidden_at_viewport(id, self.scene.viewport.width),
                    None => false,
                }
            }
            None => false,
        };
        if hidden_focus {
            self.blur_focused_text_field();
        }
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
        let hidden_node_focus = match (self.focused_node, self.core.as_ref()) {
            (Some(id), Some(core)) => core
                .borrow()
                .tree()
                .is_hidden_at_viewport(id, self.scene.viewport.width),
            _ => false,
        };
        if hidden_node_focus {
            self.focused_node = None;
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
                let (delta, done) =
                    mikui_runtime::animation::focus_ring_fade_progress(anchor.elapsed());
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
                scroll_offsets: &self.scroll_offsets,
                hovered_node: self.hovered_node,
                armed_node: self.armed_node,
                focused_node: self.focused_node,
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
                caret_visible: self.state.is_none()
                    || mikui_runtime::animation::caret_visible(self.caret_blink_anchor.elapsed()),
                focus_ring_fade_delta,
                #[cfg(not(target_arch = "wasm32"))]
                root_backdrop: root_backdrop_for_window_state(
                    self.state.is_some(),
                    self.theme.tokens.surface,
                ),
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
            // Read directly through the field (not via
            // `WgpuApp::ime_composing_for_walk`) so this borrows only
            // `self.ime_composing`, not all of `self` — NLL then lets the
            // disjoint `&mut self.walk_cache` borrow just below coexist
            // with it.
            let ime_composing = self
                .ime_composing
                .as_ref()
                .map(|(node, state)| (*node, state));
            let (output, scroll_areas) = {
                let core_ref = core.borrow();
                let (out, _stats) = match walk_app_tree_cached_with_ime_composing(
                    core_ref.tree(),
                    registry,
                    &options,
                    &mut self.walk_cache,
                    ime_composing,
                ) {
                    Ok(pair) => pair,
                    Err(err) => {
                        eprintln!("mikui-wgpu: walk_app_tree error: {err}");
                        return false;
                    }
                };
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
                        matches!(
                            core_ref.tree().get(l.node).map(|n| &n.kind),
                            Some(NodeKind::ScrollArea(_))
                        )
                    })
                    .map(|l| (l.node, l.rect))
                    .collect();
                (out, scroll_areas)
            };
            // Clear dirty after the walk completes so a future action
            // firing mid-walk does not get its dirty bit clobbered.
            core.borrow_mut().tree_mut().clear_dirty();
            self.scene = output.scene;
            self.hit_tests = output.hit_tests;
            self.layouts = output.layouts;
            self.scroll_areas = scroll_areas;
            // #328: write back the *clamped* offsets this walk actually
            // used, not the raw ones `options.scroll_offsets` fed in —
            // otherwise an over-scroll (a fast wheel flick past the
            // content's end, or a resize that shrank `content_len`) would
            // only ever grow in `self.scroll_offsets`, and scrolling the
            // other way would do nothing visible until the stored value
            // worked its way back under the real max. This also drops any
            // id for a `ScrollArea` that no longer exists in the tree.
            self.scroll_offsets = output.scroll_offsets;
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
            if !self.update_hovered_node() {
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
    /// Returns `true` only when the scene was actually replaced (the host
    /// should re-tessellate / re-upload against the new `scene()`).
    /// Returns `false` when the tree is clean, when the app is in
    /// scene-only mode (`with_scene` — no tree to be dirty), and when a
    /// custom renderer's `walk_app_tree` call errors (the tree stays
    /// dirty in that case, so the next frame's call retries).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn update_frame(&mut self) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        if !core.borrow().tree().is_dirty() {
            return false;
        }
        self.try_rebuild_scene_from_tree()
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
            winit::dpi::PhysicalSize::new(physical_width, physical_height),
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
                winit::dpi::PhysicalSize::new(width, height),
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
    /// - `Skipped`: retry while `first_paint_pending` and retries remain;
    ///   once the flag is cleared, `Skipped` is a no-op so idle frames idle.
    ///   `Skipped` never touches the resize pump — skipped frames don't burn
    ///   its budget (StoneSketch-style).
    /// - `NeedsReconfigure`: surface was reconfigured by the caller; drive
    ///   another frame and keep first paint pending.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_render_outcome_for_redraw(&mut self, outcome: RenderOutcome) -> bool {
        match outcome {
            RenderOutcome::Drawn => {
                self.first_paint_pending = false;
                self.consume_resize_redraw_frame();
                false
            }
            RenderOutcome::Skipped => {
                if self.first_paint_pending && self.first_paint_skip_retries > 0 {
                    self.first_paint_skip_retries -= 1;
                    true
                } else {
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
    /// drained by being asked whether to redraw (StoneSketch-style — the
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
    /// successful `RenderOutcome::Drawn` (operator's 2026-06-09 StoneSketch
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

    #[cfg(not(target_arch = "wasm32"))]
    fn window_attributes(&self) -> WindowAttributes {
        let viewport = self.scene.viewport;
        let attrs = Window::default_attributes()
            .with_title(self.window_title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(
                viewport.width as f64,
                viewport.height as f64,
            ));
        #[cfg(target_os = "macos")]
        let attrs = if self.embedded_titlebar {
            apply_embedded_titlebar(attrs)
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
        let action_id = {
            let mut core_mut = core.borrow_mut();
            match crate::pointer::dispatch_custom_click(
                core_mut.tree_mut(),
                click_hit.node,
                click_hit.value_rect.unwrap_or(click_hit.rect),
                cursor,
            ) {
                Some(action_id) => {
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
            }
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

        // Borrow scoping: `fire` only needs `&self`, so we drop the
        // immutable borrow before re-borrowing mutably to propagate the
        // dirty bit. Holding both at once is the round-7 anti-pattern.
        let mut ctx = core.borrow().tree().actions().fire(action_id);
        if ctx.is_dirty() {
            core.borrow_mut().tree_mut().mark_dirty();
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
            .filter(|(_, rect)| crate::types::rect_contains(*rect, cursor))
            .min_by(|(_, a), (_, b)| {
                (a.size.width * a.size.height).total_cmp(&(b.size.width * b.size.height))
            })
    }

    /// Routes a `WindowEvent::MouseWheel` to whichever `ScrollArea` the
    /// latched cursor sits over (#328) — see [`Self::scroll_area_at`].
    /// Returns `true` if the stored offset actually changed, so the
    /// caller knows to rebuild/redraw.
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
        let Some((scroll_id, _)) = self.scroll_area_at(cursor) else {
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
        let current = self.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        let mut state = crate::scroll::ScrollState::new(f32::MAX / 4.0, 0.0);
        state.scroll_to(current);
        state.apply_wheel(wheel_delta, WHEEL_LINE_HEIGHT_PX);
        let new_offset = state.offset();
        if (new_offset - current).abs() < f32::EPSILON {
            return false;
        }
        self.scroll_offsets.insert(scroll_id, new_offset);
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
            state.scroll_to(self.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0));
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
        self.scroll_offsets.insert(scroll_id, state.offset());
        true
    }

    /// Recompute [`WgpuApp::hovered_node`] from the live cursor against the
    /// last rebuild's `hit_tests` (#294) and update it if it changed.
    /// Returns `true` exactly when it changed — the caller's signal to
    /// `mark_dirty` + rebuild, the same "something changed outside the
    /// tracked setters" escape hatch `AppTree::mark_dirty`'s own docs
    /// describe (hover is host-side view state no `subtree_revision`
    /// tracks, same category as #328's scroll offsets).
    ///
    /// Deliberately filters `self.pointer.hovered`'s raw result down to
    /// `Some` only for an enabled `Button` (#366 — widened from the pre-#366
    /// filter's extra `node.resolved.hover_colors().is_some()` requirement:
    /// `render_button` now paints every enabled button's `active_*` tokens
    /// on hover by default, not only ones with a class-declared `hover:`
    /// override, so hover must be tracked for all of them to actually
    /// change a pixel), **or** (#382) any other hit-testable node — today,
    /// only `Card` (see `crate::walker::render_card`) — whose own
    /// `ResolvedStyle::hover` is `Some`. Unlike `Button`, a `Card` has no
    /// built-in `active_*` hover fallback look of its own, so reporting one
    /// as hovered with no class-declared `hover:` override would change the
    /// walk's *input* without ever changing a painted pixel — exactly the
    /// wasted-flush case this filter exists to avoid; restoring the pre-#366
    /// `hover_colors().is_some()` requirement, but only for the
    /// non-`Button` branch, keeps a plain mouse move over an un-styled
    /// `Card`/`View`/`Text` costing nothing: no `mark_dirty` call, no
    /// rebuild, no [`crate::walker::WalkCache`] flush. A caller that
    /// skipped this filter and fed every raw hovered `NodeId` through would
    /// flush the whole walk cache on every pixel of cursor motion, since
    /// [`WalkOptions`]'s docs tie `hovered_node` changes to a whole-cache
    /// flush via `AppTree::epoch`.
    #[cfg(not(target_arch = "wasm32"))]
    fn update_hovered_node(&mut self) -> bool {
        let scale = self.cursor_scale_factor();
        let raw_hover = self.pointer.hovered(&self.hit_tests, scale);
        let filtered_hover = raw_hover.filter(|&id| {
            let Some(core) = self.core.as_ref() else {
                return false;
            };
            let core_ref = core.borrow();
            core_ref.tree().get(id).is_some_and(|node| {
                matches!(&node.kind, NodeKind::Button(b) if !b.disabled)
                    || node.resolved.hover.is_some()
            })
        });
        if filtered_hover == self.hovered_node {
            return false;
        }
        self.hovered_node = filtered_hover;
        if let Some(core) = self.core.as_ref() {
            core.borrow_mut().tree_mut().mark_dirty();
        }
        true
    }

    /// Recompute [`WgpuApp::armed_node`] from [`crate::pointer::PointerState::armed`]
    /// *or* [`WgpuApp::key_pressed_button`] (#588 — a real mouse press and a
    /// held keyboard Enter/Space both arm the same visual, so the renderer
    /// never needs to know which one is live) and update it if it changed
    /// (#366) — mirrors [`WgpuApp::update_hovered_node`] exactly, including
    /// the enabled-`Button`-only filter and the `mark_dirty`-on-change
    /// contract, since `armed_node` rides the same `WalkCache` epoch-flush
    /// escape hatch `hovered_node` does. Returns `true` exactly when it
    /// changed — the caller's signal to rebuild.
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
            core_ref
                .tree()
                .get(id)
                .is_some_and(|node| matches!(&node.kind, NodeKind::Button(b) if !b.disabled))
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
            Some(core) => {
                let core_ref = core.borrow();
                self.pointer
                    .cursor_icon(core_ref.tree(), &self.hit_tests, scale)
            }
            None => PointerCursor::Default,
        };
        if desired == self.current_cursor {
            return;
        }
        self.current_cursor = desired;
        if let Some(state) = self.state.as_ref() {
            state.window.set_cursor(winit_cursor_icon(desired));
        }
    }

    /// Keyboard Tab order for the current frame (#388, extended by #390):
    /// every enabled, actionable `Button` (one with a live `on_press`,
    /// matching the same "something Enter/Space could fire" bar a real
    /// `<button>` with no handler wouldn't meaningfully stop at), every
    /// enabled `TextField`, and every non-empty `ScrollArea` (#390 — the
    /// `<div tabindex="0">`-style scroll-container stop; gamepad/D-pad
    /// traversal stays #203, out of scope), in document order.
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
    /// its own clipped viewport, so a control scrolled out of view inside a
    /// `ScrollArea` would never show up there at all, even though it's
    /// still a perfectly real, focusable node (`WgpuApp::scroll_into_view`
    /// can look up its real rect to bring it on screen once Tab lands on
    /// it). The `walked` filter also still rules out a `Custom` renderer's
    /// subtree the walker skipped outright via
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
        let walked: HashSet<NodeId> = self.layouts.iter().map(|layout| layout.node).collect();

        fn is_focusable(node: &mikui_runtime::Node) -> bool {
            match &node.kind {
                NodeKind::Button(b) => !b.disabled && b.on_press.is_some(),
                NodeKind::TextField(f) => !f.disabled,
                NodeKind::ScrollArea(_) => !node.children.is_empty(),
                _ => false,
            }
        }

        fn visit(
            tree: &mikui_runtime::AppTree,
            id: NodeId,
            walked: &HashSet<NodeId>,
            out: &mut Vec<NodeId>,
        ) {
            let Some(node) = tree.get(id) else {
                return;
            };
            if walked.contains(&id) && is_focusable(node) {
                out.push(id);
            }
            for &child in &node.children {
                visit(tree, child, walked, out);
            }
        }

        let mut order = Vec::new();
        visit(tree, tree.root(), &walked, &mut order);
        order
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
        self.pointer.cancel();
        // #446: Escape is a cancel for an in-progress `TextField`
        // drag-selection too, same as the scrollbar-thumb drag just below.
        self.text_field_drag = None;
        // #571 follow-up: and for an in-progress word-/select-all-click
        // gesture — `blur_focused_text_field` below already blurs the
        // field itself, but without also clearing this, the *next*
        // `MouseInput::Released` would still see `text_field_click_gesture`
        // pointing at it and wrongly re-focus the field Escape just
        // blurred.
        self.text_field_click_gesture = None;
        // #588: and for an in-progress keyboard Enter/Space activation
        // press on a focused `Button` — same user-driven cancel as the
        // mouse's armed slot just below, so a held key that's then
        // Escaped out of never fires on whatever `KeyUp` eventually
        // arrives.
        self.key_pressed_button = None;
        // #366: `cancel` also clears the armed slot — repaint a mid-press
        // button back to idle on Escape, too. One call covers both: the
        // mouse's `pointer.cancel()` above and the `key_pressed_button`
        // clear just above both feed the same merge in
        // `update_armed_node`.
        let armed_changed = self.update_armed_node();
        let drag_ended = self.end_scroll_thumb_drag();
        // #580/#598: Escape also cancels an in-progress `Slider` drag,
        // same as the scrollbar-thumb drag just above.
        let slider_drag_ended = self.end_slider_drag();
        self.blur_focused_text_field() || drag_ended || slider_drag_ended || armed_changed
    }

    /// Cancel an in-progress keyboard Enter/Space activation press, if
    /// any, and refresh [`WgpuApp::armed_node`] to match (#588 review) —
    /// the shared half of `Escape`'s and a lost window focus's own
    /// cancellation, so a held key that's then interrupted by either never
    /// fires on whatever `KeyUp` eventually arrives, and the pressed
    /// visual doesn't linger. Returns `true` if a press was actually
    /// cancelled.
    #[cfg(not(target_arch = "wasm32"))]
    fn cancel_pending_activation_key(&mut self) -> bool {
        if self.key_pressed_button.take().is_none() {
            return false;
        }
        self.update_armed_node();
        true
    }

    /// Move [`WgpuApp::focused_node`] to the next (`shift == false`) or
    /// previous (`shift == true`, i.e. Shift+Tab) entry in
    /// [`WgpuApp::focus_order`], wrapping at both ends — ordinary browser
    /// Tab behavior (#388). Also syncs the tree's own `TextField` focus
    /// (#312): landing on a `TextField` focuses it for typing exactly the
    /// way a click would (mirrors `handle_text_field_focus_click`'s own
    /// rule, including its blink-phase restart); leaving one blurs it.
    /// Returns `true` if anything changed — the caller's signal to
    /// rebuild + redraw; `false` only when nothing in the current frame
    /// is focusable at all. Tab landing back on the same node (the
    /// single-focusable-entry wrap-around case) still returns `true` when
    /// that re-scrolls the node into view (#388 review follow-up), and
    /// `false` only when even that is a no-op.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_tab_press(&mut self, shift: bool) -> bool {
        // #588: Tab explicitly moves focus — cancel any in-flight keyboard
        // Enter/Space activation press the same way Escape already cancels
        // a mouse press ([`crate::pointer::PointerState::cancel`]), rather
        // than leaving a stale [`WgpuApp::key_pressed_button`] that could
        // still fire on a later `KeyUp` after focus (and so the intended
        // target) has already moved elsewhere.
        self.key_pressed_button = None;
        let armed_changed = self.update_armed_node();
        let order = self.focus_order();
        if order.is_empty() {
            return armed_changed;
        }
        let len = order.len();
        let current = self
            .focused_node
            .and_then(|id| order.iter().position(|&candidate| candidate == id));
        let next = match current {
            None => {
                if shift {
                    len - 1
                } else {
                    0
                }
            }
            Some(index) => {
                if shift {
                    (index + len - 1) % len
                } else {
                    (index + 1) % len
                }
            }
        };
        let new_focus = order[next];
        if Some(new_focus) == self.focused_node {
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
            return self.scroll_into_view(new_focus) || armed_changed;
        }
        self.focused_node = Some(new_focus);
        // #388 review follow-up: `new_focus` may be a real, focusable node
        // that `focus_order` found in `self.layouts`, but which currently
        // sits scrolled out of its ancestor `ScrollArea`'s own viewport —
        // bring it on screen the same way a browser scrolls a newly-
        // `Tab`bed-to control into a scrolled container's view.
        self.scroll_into_view(new_focus);

        let Some(core) = self.core.as_ref() else {
            return true;
        };
        // Cloning the `Rc` (cheap) ends the borrow of `self.core` itself,
        // so `self.restart_caret_blink()` below — a `&mut self` method
        // call — can run while `core` is still alive and used again
        // further down (`core.borrow_mut().tree_mut().mark_dirty()`).
        let core = Rc::clone(core);
        let new_is_text_field = {
            let core_ref = core.borrow();
            core_ref
                .tree()
                .get(new_focus)
                .is_some_and(|node| matches!(&node.kind, NodeKind::TextField(f) if !f.disabled))
        };
        let focus_changed = {
            let mut core_mut = core.borrow_mut();
            let tree = core_mut.tree_mut();
            if new_is_text_field {
                tree.focus_text_field(new_focus)
            } else {
                tree.blur_text_field()
            }
        };
        if focus_changed && new_is_text_field {
            // #351: restart the blink phase so a newly Tab-focused field's
            // caret starts visible instead of silently joining whatever
            // phase already happens to be running, same as a click-focus.
            self.restart_caret_blink();
            // #457: start this field's focus-ring fade from idle chrome,
            // same as a click-focus.
            self.focus_ring_fade_anchor = Some(std::time::Instant::now());
        } else if focus_changed {
            // #457: Tab moved away from a text field (or there wasn't one
            // to begin with) — no fade to animate into idle chrome.
            self.focus_ring_fade_anchor = None;
        }
        // `focus_text_field`/`blur_text_field` only `touch()` the node(s)
        // whose own focus actually changed — they say nothing about a
        // `Button` gaining/losing the ring, which needs the same whole-
        // cache flush `update_hovered_node`/`update_armed_node` trigger on
        // every change, since `render_button` reads `focused_node` the
        // same way it reads those.
        core.borrow_mut().tree_mut().mark_dirty();
        // #317 review round 7 (P2): resolve IME against the new focus
        // synchronously, right here — same reasoning `WgpuApp::
        // handle_text_field_focus_click`'s own call gives, since Tab
        // moves tree focus exactly the same way a click does.
        self.resolve_ime_for_current_tree_focus();
        true
    }

    /// `(NodeId, ActionId)` for [`WgpuApp::focused_node`] *only* if it is
    /// currently an enabled, *visible* `Button` with a live `on_press` —
    /// the exact same bar [`WgpuApp::focus_order`]'s `is_focusable` filter
    /// already applies for `Tab` to ever land there (#588). `None` for
    /// every other focus state: a focused `TextField`/`ScrollArea`, a
    /// `Button` that went `disabled` after focus landed, or no focus at
    /// all. The single read-path [`WgpuApp::handle_activation_key`]
    /// consults, both to decide whether a real Enter/Space press arms
    /// anything and, on release, to re-check that focus hasn't moved to
    /// (or the button hasn't gone disabled on) a different node in the
    /// meantime.
    ///
    /// The visibility check (#588 review follow-up) is defense in depth:
    /// [`WgpuApp::try_rebuild_scene_from_tree`] already proactively clears
    /// `focused_node`/[`WgpuApp::key_pressed_button`] the moment the
    /// focused node becomes hidden (e.g. a `hidden sm:block` button after
    /// a resize crosses `sm:`), the same way #473 already does for a
    /// focused `TextField`. This re-checks it here too, so a focused,
    /// hidden `Button` is never treated as a real activation target even
    /// if that proactive clear is ever bypassed or races a stale read.
    #[cfg(not(target_arch = "wasm32"))]
    fn focused_actionable_button(&self) -> Option<(NodeId, ActionId)> {
        let id = self.focused_node?;
        let core = self.core.as_ref()?;
        let core_ref = core.borrow();
        if core_ref
            .tree()
            .is_hidden_at_viewport(id, self.scene.viewport.width)
        {
            return None;
        }
        match core_ref.tree().get(id).map(|node| &node.kind) {
            Some(NodeKind::Button(b)) if !b.disabled => b.on_press.map(|action| (id, action)),
            _ => None,
        }
    }

    /// Routes a real keyboard Enter/Space press to the focused node's own
    /// `mikui-core::headless` state (#588): `mikui-wgpu`'s keyboard dispatch
    /// previously consumed none of `headless` at all, so Tab-focusing a
    /// `Button` and pressing Enter/Space did nothing (the headless
    /// activation logic `Button::handle_key_down`/`handle_key_up` already
    /// implements, correctly, was simply never called from here). Only
    /// [`NodeKind::Button`] is wired in today — `Toggle`/`MenuList` aren't
    /// `NodeKind` variants `focus_order` can ever Tab to in the first place
    /// (tracked at #601, blocked on their own `NodeKind` promotion), so
    /// there is nothing yet for a focused node of either kind to delegate
    /// to here.
    ///
    /// `physical_key` is the real key that generated this event — tracked
    /// alongside the stored press (#588 review) so an unrelated key's
    /// `KeyUp` can never resolve a press a *different* physical key armed
    /// (holding Space on a focused Button, then also tapping Enter before
    /// releasing Space, must not fire it on Enter's release: `" "` and
    /// `"Enter"` both map to the same `KeyboardInteractable` match arms,
    /// so nothing else here would otherwise tell them apart). `key` is the
    /// `KeyboardInteractable`-shaped string (`" "` or `"Enter"`, matching
    /// [`HeadlessButton::handle_key_down`]'s own match arms exactly,
    /// rather than re-deriving a second mapping from `KeyCode`); `pressed`
    /// distinguishes a `KeyDown` from a `KeyUp`; `repeat` is the OS
    /// auto-repeat flag, consulted only on `KeyDown` so a held key arms
    /// the visual once per physical press rather than every repeat tick —
    /// the same convention the `F6` theme-toggle handler's own `!event.repeat`
    /// guard already uses in `window_event`. Returns `true` when the caller
    /// should rebuild + redraw.
    ///
    /// On `KeyDown` (non-repeat): a pending press from a *different*
    /// physical key is left alone rather than overwritten — the first key
    /// still owns the arm, and its own eventual release is what resolves
    /// it. Otherwise, [`WgpuApp::focused_actionable_button`] already
    /// requires an *enabled* `Button`, so a fresh [`HeadlessButton`]
    /// (default-built, so not disabled) is enough to run
    /// [`KeyboardInteractable::handle_key_down`]'s own match on `key` — if
    /// that decides to press, the button and `physical_key` are stored as
    /// [`WgpuApp::key_pressed_button`], folded into [`WgpuApp::armed_node`]
    /// for the pressed visual via [`WgpuApp::update_armed_node`] (the
    /// original issue's "should also visually arm/press the button briefly"
    /// ask).
    ///
    /// On `KeyUp`: if `physical_key` doesn't match the one that armed the
    /// stored press, it's left untouched (not even peeked at) and this
    /// returns `false` — this `KeyUp` belongs to some other key entirely.
    /// Otherwise, takes the stored press and re-reads whether `id` is
    /// still both focused and a `Button` at all (a structural identity
    /// check this method must make itself — `HeadlessButton` has no
    /// notion of `NodeId` or the tree — mirroring the mouse's
    /// press-to-arm contract, [`crate::pointer::PointerState::on_release`]:
    /// a `KeyUp` after `Tab` moved focus to a different node never fires,
    /// exactly like a mouse release landing on a different node than the
    /// one its press armed). If it's still the same `Button`, feeds its
    /// *current* `disabled` flag into the same `HeadlessButton` via
    /// [`HeadlessButton::set_disabled`] and calls
    /// [`KeyboardInteractable::handle_key_up`] — this is the genuinely
    /// delegated part: whether a disabled-mid-hold button still releases
    /// (and so fires) is `ButtonState`'s own guard, not a second copy of it
    /// written here. Only on an actual pressed→released transition does it
    /// fire the real tree action through [`WgpuApp::fire_action_id`], via a
    /// fresh [`WgpuApp::focused_actionable_button`] lookup for the current
    /// `ActionId`.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_activation_key(
        &mut self,
        physical_key: PhysicalKey,
        key: &str,
        pressed: bool,
        repeat: bool,
    ) -> bool {
        if pressed {
            if repeat || self.key_pressed_button.is_some() {
                return false;
            }
            let Some((id, _)) = self.focused_actionable_button() else {
                return false;
            };
            let mut headless = HeadlessButton::builder().build();
            headless.handle_key_down(key);
            if !headless.is_pressed() {
                return false;
            }
            self.key_pressed_button = Some((id, physical_key, headless));
            self.update_armed_node()
        } else {
            let armed_key = self.key_pressed_button.as_ref().map(|&(_, key, _)| key);
            if armed_key != Some(physical_key) {
                return false;
            }
            let Some((id, _, mut headless)) = self.key_pressed_button.take() else {
                return false;
            };
            let armed_changed = self.update_armed_node();
            let Some(core) = self.core.as_ref() else {
                return armed_changed;
            };
            let current_disabled = {
                let core_ref = core.borrow();
                match core_ref.tree().get(id).map(|node| &node.kind) {
                    Some(NodeKind::Button(b)) if self.focused_node == Some(id) => Some(b.disabled),
                    _ => None,
                }
            };
            let Some(current_disabled) = current_disabled else {
                return armed_changed;
            };
            headless.set_disabled(current_disabled);
            let was_pressed = headless.is_pressed();
            headless.handle_key_up(key);
            if !was_pressed || headless.is_pressed() {
                return armed_changed;
            }
            let Some((_, action_id)) = self.focused_actionable_button() else {
                return armed_changed;
            };
            let fired = self.fire_action_id(action_id);
            armed_changed || fired
        }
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
    /// on `KeyDown`, no focused actionable `Button`; on `KeyUp`, no
    /// pending [`WgpuApp::key_pressed_button`] to resolve. `None` means
    /// "fall through, untouched" — critically, Space must still reach a
    /// focused `TextField` as an ordinary character, not be swallowed
    /// here. `KeyUp` is deliberately *not* gated on
    /// [`WgpuApp::focused_actionable_button`] the same way `KeyDown` is —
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
            self.focused_actionable_button().is_some()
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
    /// just far enough that `target`'s own rect — as of the last rebuild,
    /// in `self.layouts` — lands fully inside each one's viewport (#388
    /// review follow-up): ordinary browser `Tab`-into-a-scrolled-container
    /// behavior, so a Tab-focused control never sits off screen painting a
    /// ring nobody can see. A no-op (returns `false`) when `target` has no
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
        let mut changed = false;
        for (scroll_id, outer_rect) in areas {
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
            let current = self.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
            let desired = if target_top < viewport_top {
                current - (viewport_top - target_top)
            } else if target_bottom > viewport_bottom {
                current + (target_bottom - viewport_bottom)
            } else {
                continue;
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
            self.scroll_offsets.insert(scroll_id, new_offset);
            target_rect.origin.y -= applied;
            changed = true;
        }
        changed
    }

    /// Decide and apply a mouse click's consequence for
    /// [`WgpuApp::focused_node`] (#388), alongside
    /// [`WgpuApp::handle_text_field_focus_click`]'s own, separate
    /// text-editing-focus decision for the very same click — `clicked`
    /// is the same `NodeId` that call is handed. A click landing on an
    /// enabled `TextField` sets `focused_node` to it, keeping a later Tab
    /// press's "current position" in sync with what the click just
    /// focused for typing. Any other outcome — a miss, a `Button`,
    /// anything else — clears it, so a Tab-focused `Button`'s ring never
    /// lingers once the mouse clicks elsewhere: real `:focus-visible`
    /// convention is that a mouse-driven focus change shows no ring of
    /// its own. Also cancels an in-progress keyboard activation press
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
                .is_some_and(|node| matches!(&node.kind, NodeKind::TextField(f) if !f.disabled))
        });
        if new_focus == self.focused_node {
            return false;
        }
        self.focused_node = new_focus;
        if let Some(core) = self.core.as_ref() {
            core.borrow_mut().tree_mut().mark_dirty();
        }
        self.cancel_pending_activation_key();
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

    /// Begin a `Slider` press-and-hold drag if `cursor` lands on a live,
    /// enabled `"slider"` `HitTestEntry` (#580/#598) — mirrors
    /// [`WgpuApp::begin_scroll_thumb_drag`]'s own role in
    /// [`WgpuApp::handle_mouse_press`], called just ahead of it so a press
    /// on a slider's track never also runs the normal press-to-arm click
    /// gesture. Unlike a scrollbar thumb (which must be grabbed exactly),
    /// a press *anywhere* on the track jumps the value to that position
    /// immediately — the same "click-to-position" behavior a native
    /// `<input type="range">` gives for free — via
    /// [`crate::pointer::dispatch_custom_click`], the identical helper
    /// `WgpuApp::fire_action`'s release path and `mikui-web`'s canvas mode
    /// both already call, so the click-to-position math lives in exactly
    /// one place regardless of whether a drag follows. Returns `true` if
    /// a drag began — the caller must not also run its normal press-to-
    /// arm click handling for this press.
    #[cfg(not(target_arch = "wasm32"))]
    fn begin_slider_drag(&mut self, cursor: crate::types::Point) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let Some(hit) = crate::pointer::hit_test(&self.hit_tests, cursor) else {
            return false;
        };
        let mut core_mut = core.borrow_mut();
        let is_slider = matches!(
            core_mut.tree().get(hit.node).map(|n| &n.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "slider"
        );
        if !is_slider {
            return false;
        }
        crate::pointer::dispatch_custom_click(
            core_mut.tree_mut(),
            hit.node,
            hit.value_rect.unwrap_or(hit.rect),
            cursor,
        );
        drop(core_mut);
        self.slider_drag = Some(hit.node);
        true
    }

    /// Continue an in-progress `Slider` drag to `cursor` (#580/#598); a
    /// no-op returning `false` if no drag is in progress. Re-reads the
    /// dragged node's *current* `HitTestEntry` from `self.hit_tests` each
    /// call — not a rect cached at drag start — so a window resize or
    /// scroll mid-drag re-targets against fresh geometry instead of a
    /// stale snapshot, the same freshness [`WgpuApp::update_scroll_thumb_drag`]
    /// gets from recomputing its own regions every call. If the dragged
    /// node has dropped out of `self.hit_tests` (removed from the tree
    /// mid-gesture), ends the drag rather than dragging against stale
    /// geometry — mirroring [`WgpuApp::update_scroll_thumb_drag`]'s
    /// identical guard.
    #[cfg(not(target_arch = "wasm32"))]
    fn update_slider_drag(&mut self, cursor: crate::types::Point) -> bool {
        let Some(node) = self.slider_drag else {
            return false;
        };
        let Some(entry) = self.hit_tests.iter().find(|e| e.node == node) else {
            self.slider_drag = None;
            return false;
        };
        let rect = entry.value_rect.unwrap_or(entry.rect);
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        crate::pointer::dispatch_custom_click(core.borrow_mut().tree_mut(), node, rect, cursor);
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

            if let Some(focused) = self.focused_node {
                if matches!(
                    tree.get(focused).map(|node| &node.kind),
                    Some(NodeKind::ScrollArea(_))
                ) {
                    if let Some(hit) = self.scroll_areas.iter().find(|&&(sid, _)| sid == focused) {
                        return Some(*hit);
                    }
                }
            }

            if let Some(mut id) = tree.focused_text_field() {
                while let Some(node) = tree.get(id) {
                    if matches!(node.kind, NodeKind::ScrollArea(_)) {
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
        let current = self.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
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
        self.scroll_offsets.insert(scroll_id, new_offset);
        true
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
        self.caret_blink_anchor = std::time::Instant::now();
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
            true
        } else {
            false
        }
    }

    /// Decide and apply the click-to-focus/blur consequence of a mouse
    /// release (#312). `clicked` is whatever `NodeId` the press-to-arm
    /// gesture resolved to (`None` on a miss). Focuses `clicked` if it
    /// names a live, enabled `TextField`; otherwise blurs whichever field
    /// (if any) was focused — covering both "clicked empty space" and
    /// "clicked some other control" the same way a real `<input>` loses
    /// focus to a click anywhere else on the page. Returns whether the
    /// tree's focus state actually changed (the caller's signal to
    /// rebuild + redraw).
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_text_field_focus_click(&mut self, clicked: Option<NodeId>) -> bool {
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let focusable = clicked.filter(|id| {
            core.borrow()
                .tree()
                .get(*id)
                .is_some_and(|node| matches!(&node.kind, NodeKind::TextField(f) if !f.disabled))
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
            self.focus_ring_fade_anchor = Some(std::time::Instant::now());
        } else if changed {
            // #457: clicked away from a text field (empty space or another
            // control) — no fade to animate into idle chrome.
            self.focus_ring_fade_anchor = None;
        }
        // #317 review round 7 (P2): resolve IME against the new focus
        // synchronously, right here, rather than waiting for the next
        // `on_about_to_wait_tick` — see `WgpuApp::
        // resolve_ime_for_current_tree_focus`'s own doc for the race
        // that gap otherwise leaves open. A no-op when `changed` is
        // `false` (nothing to resolve differently) or when focus moved
        // to/from something other than a `TextField`'s own tracked node.
        self.resolve_ime_for_current_tree_focus();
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
    /// `AppTree::set_text_field_value`, collapsing any prior selection
    /// (`anchor: None`), matching a plain, non-Shift click. Previously only
    /// [`WgpuApp::handle_text_field_focus_click`] (on release) touched a
    /// clicked field at all, and only to focus it — never to move the
    /// caret under the click point. Returns `Some((armed, caret))` to seed
    /// [`WgpuApp::text_field_drag`]'s anchor, or `None` when `armed` missed
    /// every `TextField` (nothing to drag-select) or no tree is mounted.
    /// Shares the actual hit-test with `mikui-web`'s `canvas::CanvasApp::
    /// begin_text_field_drag` via [`crate::pointer::text_field_caret_hit`]
    /// rather than reimplementing it here.
    ///
    /// #459: restarts the caret blink whenever this actually moves the
    /// caret (`set_text_field_value`'s own `bool` return — the "did the
    /// caret's position actually change" signal, independent of whether
    /// focus itself changed). A click within a field that's *already*
    /// focused reaches this same path but never touches
    /// `handle_text_field_focus_click`'s `changed && newly_focused` gate
    /// (focus itself didn't change), so without this the caret could land
    /// mid-click on the hidden half of the blink cycle and stay invisible.
    #[cfg(not(target_arch = "wasm32"))]
    fn begin_text_field_drag(&mut self, armed: Option<NodeId>, x: f32) -> Option<(NodeId, usize)> {
        // #317 review follow-up: resolve any composition in progress on
        // the field this click is about to land in *before* computing
        // the hit-test, exactly as a focus change already does via
        // `WgpuApp::resolve_ime_on_focus_change` — not after. Cancelling
        // the composition can shrink the field's value (removing the
        // uncommitted preedit range), so hit-testing against the
        // pre-cancel value first and only resolving IME afterward could
        // compute a caret offset the post-cancel value no longer has
        // room for. Without resolving at all, the caret write below
        // invalidates `ime_composing`'s own "snapshot still matches"
        // check (its `caret` no longer agrees) on the very next IME
        // event — discarding the stored composing range entirely rather
        // than cancelling it, leaving the composed text permanently
        // baked into the field with no way to remove it (a real
        // `Ime::Disabled` arriving afterward found nothing reusable to
        // cancel).
        // #317 review round 3 (P2): also forces the real OS/native IME
        // session to drop, not just this app's own bookkeeping — see
        // `WgpuApp::cancel_ime_composition_and_reset_native_session`'s
        // own doc for why `apply_focused_text_field_ime(Ime::Disabled)`
        // alone isn't enough here (unlike every other place that calls
        // it reactively, in response to a *real* `Ime::Disabled` the OS
        // already decided to send).
        self.resolve_stranded_ime_composition_on(armed);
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
            .set_text_field_value(node_id, &value, caret, None);
        if changed {
            self.restart_caret_blink();
        }
        Some((node_id, caret))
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

    /// #571: how many consecutive clicks the press landing on `armed` at
    /// `cursor` continues — `1` for a plain click, `2` when it lands on
    /// the same node as [`WgpuApp::last_text_field_press`] within
    /// [`WgpuApp::DOUBLE_CLICK_INTERVAL`]/[`WgpuApp::DOUBLE_CLICK_RADIUS`]
    /// of it (a double-click), `3` when it does the same again right
    /// after that (a triple-click) — capped at `3`, since a single-line
    /// `TextField` has nothing further to extend to past "select
    /// everything". Resets to `1` whenever `armed` is `None` (missed
    /// everything), the node differs from the last press, or no prior
    /// press resolved to a `TextField` at all.
    #[cfg(not(target_arch = "wasm32"))]
    fn text_field_click_count(
        &self,
        armed: Option<NodeId>,
        cursor: crate::types::Point,
        now: std::time::Instant,
    ) -> u8 {
        let Some(node) = armed else {
            return 1;
        };
        let Some((last_node, last_cursor, last_time, last_count)) = self.last_text_field_press
        else {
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
    /// [`WgpuApp::text_field_drag`] (the issue's own fix bullet — "rather
    /// than starting a drag from a single caret position").
    ///
    /// #459: restarts the caret blink whenever this actually changes the
    /// selection — same "did the caret move" signal
    /// [`WgpuApp::begin_text_field_drag`] uses, for the identical reason:
    /// a double-click within an already-focused field never changes
    /// `focus_text_field`'s own return value either.
    #[cfg(not(target_arch = "wasm32"))]
    fn select_word_at_text_field_click(&mut self, armed: Option<NodeId>, x: f32) -> Option<NodeId> {
        // #317 review round 4 (P2): resolve any composition in progress
        // on the clicked field *before* hit-testing — same reasoning,
        // and the same ordering, [`WgpuApp::begin_text_field_drag`]'s
        // own doc gives for the plain single-click case; a double-click
        // landing on a composing field writes straight into the tree
        // just the same.
        self.resolve_stranded_ime_composition_on(armed);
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
            .set_text_field_value(node_id, &value, end, anchor);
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
        // #317 review round 4 (P2): same reasoning as
        // [`WgpuApp::select_word_at_text_field_click`]'s own doc — a
        // triple-click landing on a composing field writes straight
        // into the tree just the same as a plain or double click does.
        self.resolve_stranded_ime_composition_on(armed);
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
                .set_text_field_value(node_id, &value, value.len(), anchor);
        if changed {
            self.restart_caret_blink();
        }
        Some(node_id)
    }

    /// `WindowEvent::MouseInput`'s `ElementState::Pressed` arm's full
    /// decision, factored out (#571, same rationale as
    /// [`WgpuApp::handle_mouse_release`]) so the click-count path —
    /// [`WgpuApp::text_field_click_count`] choosing between
    /// [`WgpuApp::begin_text_field_drag`],
    /// [`WgpuApp::select_word_at_text_field_click`], and
    /// [`WgpuApp::select_all_at_text_field_click`], and the
    /// [`WgpuApp::last_text_field_press`] bookkeeping each leaves behind
    /// — is driven by real presses through the one method the event
    /// handler itself calls, rather than a test re-implementing that
    /// wiring by hand and silently drifting from it. `now` is taken as a
    /// parameter (rather than read via `Instant::now()` internally)
    /// purely so a test can control click timing deterministically; the
    /// real event handler always passes `Instant::now()`. Returns
    /// whether the caller should rebuild the scene and request a redraw.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_mouse_press(&mut self, cursor: crate::types::Point, now: std::time::Instant) -> bool {
        // #335: a press on a scrollbar thumb begins a drag instead of
        // the normal press-to-arm click gesture — it must not also arm a
        // tree node, and (matching this arm's pre-#571 behavior) triggers
        // no rebuild of its own.
        if self.begin_scroll_thumb_drag(cursor) {
            return false;
        }
        // #580/#598: same reasoning as the scrollbar-thumb check above,
        // for a `Slider` press — it also immediately jumps the value to
        // the press position, so the caller's rebuild/redraw is already
        // covered by that write-back, not by the plain "nothing changed
        // on press" `false` the scrollbar case returns.
        if self.begin_slider_drag(cursor) {
            return true;
        }
        // Press-to-arm: record the topmost-hit node; never fire on press
        // (Codex round-10 Q4).
        let armed = self.pointer.on_press(&self.hit_tests, cursor);
        let click_count = self.text_field_click_count(armed, cursor, now);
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
                self.text_field_drag = self.begin_text_field_drag(armed, cursor.x);
                self.text_field_drag.map(|(node, _)| node)
            }
            2 => {
                self.text_field_drag = None;
                self.select_word_at_text_field_click(armed, cursor.x)
            }
            _ => {
                self.text_field_drag = None;
                self.select_all_at_text_field_click(armed)
            }
        };
        self.last_text_field_press = text_field_hit.map(|node| (node, cursor, now, click_count));
        // #571 follow-up: record this press's field, independent of
        // whether it began a drag, so a release landing outside the
        // field still knows which one to keep focused — see
        // `text_field_click_gesture`'s own doc.
        self.text_field_click_gesture = text_field_hit;
        // #366: repaint the newly-armed button's `active_*` press
        // feedback immediately, rather than waiting for the eventual
        // release/action rebuild.
        self.update_armed_node() || text_field_hit.is_some()
    }

    /// #446: while [`WgpuApp::text_field_drag`] holds a `(node, anchor)`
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
        let Some((node_id, anchor)) = self.text_field_drag else {
            return false;
        };
        // #317 review round 5 (P2): resolve any composition in progress
        // on the dragged field *before* this drag update writes to it —
        // same reasoning, and the same ordering,
        // [`WgpuApp::begin_text_field_drag`]'s own doc gives for the
        // initial press. A composition can start *after* the press that
        // seeded this drag (the field was already focused and
        // composing, or starts composing mid-drag) — the next
        // `CursorMoved` here would otherwise write a new caret/anchor
        // straight into the tree via a snapshot that knows nothing
        // about the composing range, invalidating `ime_composing`'s own
        // "snapshot still matches" check the exact same way an
        // unresolved click/key/paste does.
        self.resolve_stranded_ime_composition_on(Some(node_id));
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
                .set_text_field_value(node_id, &value, caret, Some(anchor));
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
        // #446 regression: a release that ends a text-field drag can
        // land outside the field's own rect (dragging past its edge) —
        // capture which field (if any) was mid-drag BEFORE clearing, so
        // that case is handled as completing the drag rather than
        // falling through to the ordinary click-miss path below, which
        // would otherwise blur it.
        let drag_node = self.text_field_drag.take().map(|(node, _)| node);
        // #571 follow-up: a word-/select-all-click (double-/triple-
        // click) never sets `text_field_drag` (see
        // `WgpuApp::handle_mouse_press`'s own doc) — without this
        // separate token, a release landing outside the field after one
        // of those gestures had no way to know which field to keep
        // focused, and fell through to the click-miss path below,
        // wrongly blurring the field and dropping the selection the
        // double-/triple-click had just made.
        let gesture_node = self.text_field_click_gesture.take();
        // #335: ending a drag is not a click — it must not fire an
        // action or blur a focused text field just because the release
        // landed outside every hit-test entry.
        if self.end_scroll_thumb_drag() {
            return false;
        }
        if self.end_slider_drag() {
            // #580/#598 review follow-up: the *value* at release time was
            // already written (and its redraw already requested) by
            // `begin_slider_drag`/`update_slider_drag`, so there is
            // nothing further to fire there — but unlike the scrollbar
            // thumb above (not a focusable form control, same as a real
            // native scrollbar), a `Slider` press/drag is itself a click
            // on an interactive control and must apply the exact same
            // focus cleanup an ordinary click does below
            // (`handle_text_field_focus_click`/`sync_focused_node_on_click`)
            // — without this, a previously-focused `TextField` silently
            // stayed focused through a slider interaction elsewhere, so
            // subsequent typing kept editing it. The generic path below
            // would instead pass `Some(this slider's node)` here, but
            // both helpers treat any non-`TextField` node the same as
            // `None` — a slider is never a `TextField`, so passing `None`
            // directly reaches the exact same blur/clear-focus outcome.
            let focus_changed = self.handle_text_field_focus_click(None);
            let keyboard_focus_changed = self.sync_focused_node_on_click(None);
            return focus_changed || keyboard_focus_changed;
        }
        let click = self.pointer.on_release(&self.hit_tests, cursor);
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
        let focus_target = gesture_node.or(drag_node).or_else(|| click.map(|c| c.node));
        let focus_changed = self.handle_text_field_focus_click(focus_target);
        // #388: a click's keyboard-focus consequence, independent of
        // `focus_changed`'s text-editing one above — see
        // `sync_focused_node_on_click`'s own doc for why a Button click
        // still clears a stale Tab-focus ring even though it changes
        // nothing `handle_text_field_focus_click` cares about.
        let keyboard_focus_changed = self.sync_focused_node_on_click(focus_target);
        let Some(click) = click else {
            // Release on different node / empty space / after cancel —
            // armed slot already cleared inside `on_release`. Nothing to
            // fire, but a drag/gesture that just completed (or a
            // focus/armed change) still needs a repaint.
            return focus_changed
                || keyboard_focus_changed
                || armed_changed
                || drag_node.is_some()
                || gesture_node.is_some();
        };
        self.fire_action(click, cursor) || focus_changed || keyboard_focus_changed || armed_changed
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
    /// Deliberately does NOT clear [`WgpuApp::text_field_drag`] (#446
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
        hover_changed || armed_changed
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
            self.focused_node = None;
            // #457: no fade to animate into idle chrome on an Escape blur.
            self.focus_ring_fade_anchor = None;
        }
        // #317 review round 7 (P2): resolve IME against the new (lack
        // of) focus synchronously, right here — same reasoning
        // `WgpuApp::handle_text_field_focus_click`'s own call gives,
        // since Escape clears tree focus exactly the same way clicking
        // away does.
        self.resolve_ime_for_current_tree_focus();
        changed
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
    /// `winit::event::Ime` composition events are a separate entry point
    /// (#317): [`WgpuApp::apply_focused_text_field_ime`], reached from
    /// `WindowEvent::Ime` rather than `WindowEvent::KeyboardInput` — see
    /// that method's own doc. While IME is composing, winit suppresses
    /// `KeyboardInput` for the keystrokes the IME itself consumes, so this
    /// function and that one are never racing to apply the same physical
    /// keystroke to the same field.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_text_field_key(
        &mut self,
        physical_key: PhysicalKey,
        text: Option<&str>,
    ) -> bool {
        let Some(id) = self
            .core
            .as_ref()
            .and_then(|core| core.borrow().tree().focused_text_field())
        else {
            return false;
        };
        // #317 review round 5 (P2): decide whether this key performs a
        // text-field action at all *before* resolving any composition
        // in progress below — this mirrors the real mutating match
        // further down exactly (an unassigned Ctrl/Cmd shortcut, or a
        // bare control character with no composed text, falls through
        // to the same `return false` there), on purpose: a key this
        // function doesn't actually handle must not discard a live
        // preedit just because winit forwarded it here at all — e.g. an
        // unimplemented shortcut like Ctrl+Z, which already correctly
        // no-ops the field itself, was still cancelling the composition
        // as a side effect before this fix.
        let is_handled = match physical_key {
            PhysicalKey::Code(
                KeyCode::ArrowLeft
                | KeyCode::ArrowRight
                | KeyCode::Home
                | KeyCode::End
                | KeyCode::Backspace
                | KeyCode::Delete,
            ) => true,
            PhysicalKey::Code(KeyCode::KeyA) if self.ctrl_held => true,
            _ if self.ctrl_held || self.cmd_held => false,
            _ => {
                matches!(text, Some(text) if !text.is_empty() && !text.chars().any(|c| c.is_control()))
            }
        };
        if !is_handled {
            return false;
        }
        // #317 review round 4 (P2): resolve any composition in progress
        // on this field *before* reading its value/caret/anchor below —
        // same reasoning `begin_text_field_drag` already applies for a
        // pointer-driven caret move (its own doc has the full story),
        // needed here too: winit can forward certain keys (command
        // keys, on macOS at least) to this handler even while a
        // composition is active. Applying one through the
        // `TextEditState::from_parts` snapshot built below — which
        // knows nothing about the composing range `self.ime_composing`
        // separately tracks — would treat the still-uncommitted preedit
        // as ordinary text and write it straight into the tree as such.
        // The caret that write leaves behind then invalidates
        // `ime_composing`'s own "snapshot still matches" check, so a
        // later `Ime::Disabled` finds nothing reusable to cancel —
        // permanently baking the uncommitted preedit in. Resolving
        // first, like the pointer path does, means the key below
        // always applies to a field that was never composing to begin
        // with — the ordinary, already-correct case this function
        // handled before IME composition existed at all. (Borrowed
        // `id` above, not `core` itself, specifically so this call —
        // which needs `&mut self` — isn't fighting an outstanding
        // borrow of `self.core`; `core` is bound fresh below instead.)
        if self
            .ime_composing
            .as_ref()
            .is_some_and(|(composing_node, _)| *composing_node == id)
        {
            self.cancel_ime_composition_and_reset_native_session();
        }
        let Some(core) = self.core.as_ref() else {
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
            PhysicalKey::Code(KeyCode::KeyA) if self.ctrl_held => state.select_all(),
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

        core.borrow_mut().tree_mut().set_text_field_value(
            id,
            state.text(),
            state.caret(),
            state.anchor(),
        );
        // #351: restart the blink phase on every applied edit, so the
        // caret is visible right at the insertion point instead of
        // silently invisible for up to half a blink period purely because
        // of when the key happened to land.
        self.restart_caret_blink();
        true
    }

    /// Apply one `winit::event::Ime` composition event to whichever
    /// `TextField` it actually belongs to (#317), reusing
    /// [`crate::text_edit::TextEditState::set_composing`]/
    /// [`commit_composing`](crate::text_edit::TextEditState::commit_composing)/
    /// [`cancel_composing`](crate::text_edit::TextEditState::cancel_composing)
    /// unchanged — the exact logic #185 shipped and already unit-tests,
    /// driven through a new entry path rather than a parallel
    /// reimplementation, same promotion shape
    /// [`WgpuApp::apply_focused_text_field_key`]'s own doc describes for
    /// the plain-key path.
    ///
    /// **Which node an event applies to.** A brand new composition (no
    /// [`WgpuApp::ime_composing`] stored yet) targets whichever field
    /// [`mikui_runtime::AppTree::focused_text_field`] currently names.
    /// Every subsequent event for that *same* composition targets the
    /// node `ime_composing` already recorded, not necessarily the
    /// currently-focused one — see that field's own doc for why a mouse
    /// click away from the field mid-composition would otherwise strand
    /// the preedit text in whichever field the user has already left:
    /// the blurring `WindowEvent::MouseInput` isn't suppressed during
    /// preedit the way `KeyboardInput` is, so it reaches
    /// [`WgpuApp::blur_focused_text_field`] and moves focus *before* the
    /// OS gets around to sending the `Ime::Disabled` that disallowing IME
    /// on the blur triggers.
    ///
    /// **Reuse vs. rebuild.** `ime_composing`'s stored state is reused
    /// only if the tree still holds exactly the `value`/`caret`/`anchor`
    /// it was last written with (an external write between two events —
    /// a programmatic `set_text_field_value`, an FFI `set_value` — drops
    /// it instead of silently clobbering that write); otherwise a fresh
    /// `TextEditState` is built from the tree via `TextEditState::from_parts`,
    /// same as every other focused-`TextField` entry point in this file.
    /// A fresh build always comes back with no composing range of its
    /// own, which is exactly correct for a brand new composition and for
    /// `Ime::Commit`'s own "no preedit phase at all" fallback
    /// (`commit_composing`'s own doc) — only a *continued* composition
    /// needs the stored range at all.
    ///
    /// Returns whether anything was applied, same convention as
    /// [`WgpuApp::apply_focused_text_field_key`] — `false` for
    /// `Ime::Enabled` (nothing to do until a `Preedit`/`Commit` actually
    /// arrives) and for every case with no live composition to act on.
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_focused_text_field_ime(&mut self, ime: Ime) -> bool {
        // #317 review round 7 (P2) adversarial self-review: resolve a
        // tree-focus change against IME *before* reading `ime_composing`
        // below, not only from the three click/Tab/Escape handlers —
        // see `WgpuApp::resolve_ime_for_current_tree_focus`'s own doc
        // for why every other way focus can change needed this too.
        self.resolve_ime_for_current_tree_focus();
        // #317 review round 9 (P2): gate on `ime_allowed` itself, not a
        // guessed time window (see `WgpuApp::ime_disable_is_synchronous`'s
        // own doc for why rounds 7/8's clock-based guard was replaced
        // outright).
        // `winit::event::Ime`'s own doc: no `Preedit`/`Commit` follows a
        // `Disabled` until the next real `Enabled` — so while this app
        // hasn't (yet) told winit to re-enable, any `Preedit`/`Commit`
        // still arriving is provably stale by that contract, not by a
        // guess. `Enabled`/`Disabled` fall through unaffected; they
        // never carried text to begin with.
        if !self.ime_allowed && matches!(ime, Ime::Preedit(_, _) | Ime::Commit(_)) {
            return false;
        }
        let stored_node = self.ime_composing.as_ref().map(|(node, _)| *node);
        let Some(core) = self.core.as_ref() else {
            self.ime_composing = None;
            return false;
        };
        let target = stored_node.or_else(|| core.borrow().tree().focused_text_field());
        let Some(id) = target else {
            self.ime_composing = None;
            return false;
        };

        // Reuse the stored state only while it still matches the tree
        // exactly — see `ime_composing`'s own doc for why an unmatched
        // snapshot must be dropped rather than resumed.
        let reused = self.ime_composing.take().and_then(|(node, state)| {
            if node != id {
                return None;
            }
            let core_ref = core.borrow();
            let still_matches = matches!(
                core_ref.tree().get(id).map(|n| &n.kind),
                Some(NodeKind::TextField(f))
                    if !f.disabled
                        && f.value == state.text()
                        && f.caret == state.caret()
                        && f.anchor == state.anchor()
            );
            still_matches.then_some(state)
        });
        let fresh_state = || {
            let core_ref = core.borrow();
            core_ref.tree().get(id).and_then(|node| match &node.kind {
                NodeKind::TextField(f) if !f.disabled => Some(
                    crate::text_edit::TextEditState::from_parts(f.value.clone(), f.caret, f.anchor),
                ),
                _ => None,
            })
        };

        match ime {
            Ime::Enabled => {
                // #317 review round 6/7/9/10 (P2): never touches
                // `ime_drain_ticks_remaining` — a real `Ime::Enabled` is
                // winit's own local echo of whatever this app's own
                // `sync_ime_allowed(true)` call just requested
                // (`WgpuApp::try_enable_ime_for_current_focus`'s own
                // doc), not an independent signal this app still needs
                // to react to here.
                //
                // Still clears `ime_native_disabled`, which tracks
                // something real and distinct: on Wayland, this is also
                // the event the window's surface re-entering the
                // compositor's text-input focus sends (`TextInputEvent::
                // Enter`) after switching back from another app — at
                // that point `Window::set_ime_cursor_area` calls can
                // reach the compositor again.
                self.ime_native_disabled = false;
                // #317 review round 4 (P2): resend the cursor area right
                // away rather than waiting for the next
                // `on_about_to_wait_tick` — winit's own `Ime::Enabled`
                // doc says to "start performing IME related requests
                // like `Window::set_ime_cursor_area`" here. #317 review
                // round 6 (P2): invalidate the cache first, unconditionally
                // — while `ime_native_disabled` was `true` (just cleared
                // above), any `update_ime_cursor_area` call in between
                // returned early without updating the cache at all (see
                // its own doc), so the cache can still hold the position
                // from *before* the native disable — identical to the
                // field's real, unchanged position — which would make
                // this call wrongly see "no change" and skip resending a
                // rectangle the compositor no longer actually has.
                self.ime_cursor_area = None;
                self.update_ime_cursor_area();
                false
            }
            Ime::Disabled => {
                // #317 review round 6/7/9/10 (P2): never touches
                // `ime_drain_ticks_remaining` — see `WgpuApp::
                // try_enable_ime_for_current_focus`'s own doc.
                //
                // Tracks something real and distinct: a genuine native
                // IME detachment, set here (and only here — never by
                // this app's own synthetic cancel path,
                // `WgpuApp::cancel_composing_in_tree`) so
                // `WgpuApp::update_ime_cursor_area` can gate on it — see
                // `ime_native_disabled`'s own doc.
                self.ime_native_disabled = true;
                // #317 review round 5 (P2): invalidate the cursor-area
                // cache on *every* real `Ime::Disabled`, not only the
                // off/on cycle this app forces itself through
                // `WgpuApp::sync_ime_allowed` (round 4's fix, which only
                // covers disables *this app* initiates). Winit disables
                // and re-enables text input on its own as the window's
                // native surface loses and regains OS focus — switching
                // away and back entirely — without this app ever calling
                // `sync_ime_allowed` for it. On Wayland that native cycle
                // clears the compositor's own idea of the cursor
                // rectangle the exact same way a self-initiated one
                // does, but the field's own position never changed, so
                // `WgpuApp::update_ime_cursor_area`'s cache would
                // otherwise see the identical `(position, size)` on the
                // following `Ime::Enabled` and skip resending a rectangle
                // the compositor no longer actually has.
                self.ime_cursor_area = None;
                let Some(mut state) = reused else {
                    return false;
                };
                if !state.is_composing() {
                    return false;
                }
                state.cancel_composing();
                core.borrow_mut().tree_mut().set_text_field_value(
                    id,
                    state.text(),
                    state.caret(),
                    state.anchor(),
                );
                self.restart_caret_blink();
                true
            }
            Ime::Preedit(text, cursor_range) => {
                let Some(mut state) = reused.or_else(fresh_state) else {
                    return false;
                };
                if text.is_empty() {
                    // With nothing actually composing, this is a true
                    // no-op — not a (no-op) edit worth a redraw/blink
                    // restart over.
                    if !state.is_composing() {
                        return false;
                    }
                    // #317 review round 3 (P2): an empty `Preedit` clears
                    // a composition two different ways depending on what
                    // comes next — winit always sends one immediately
                    // before the matching `Commit` (clearing the preedit
                    // ahead of the final insert), but on at least some
                    // platforms it's also the *entire* signal for a
                    // user-cancelled composition (e.g. Escape), with no
                    // `Ime::Disabled`/`Ime::Commit` ever following.
                    // Treating this the same as a later, non-empty
                    // `set_composing` call — as this arm used to —
                    // reduced `composing` to a zero-width range without
                    // ever consulting `composing_snapshot`, so a genuine
                    // cancel-via-empty-preedit still lost whatever
                    // selection the composition had replaced (the same
                    // bug `Ime::Disabled` fixes below, just reachable
                    // through a path that never sends `Disabled` at
                    // all). Routing it through `cancel_composing`
                    // instead — exactly what the `Ime::Disabled` arm
                    // does — handles both cases correctly: fully
                    // restored if this really was a cancel, or restored
                    // to exactly the selection a following `Commit`'s
                    // own `insert_str` then replaces, reproducing the
                    // same result as if the preedit phase had never
                    // happened.
                    state.cancel_composing();
                    core.borrow_mut().tree_mut().set_text_field_value(
                        id,
                        state.text(),
                        state.caret(),
                        state.anchor(),
                    );
                    self.restart_caret_blink();
                    return true;
                }
                // #317 review round 9 (P2), finding 2: winit's own doc on
                // `Ime::Preedit`'s cursor field — "When it's `None`, the
                // cursor should be hidden" — a signal `cursor_range.map(
                // |(_, end)| end)` alone collapses indistinguishably into
                // the exact same `None` this function's *position*
                // parameter already uses to mean "no explicit position,
                // default to the end," losing the hidden request
                // entirely. Recorded via the separate, additive
                // `set_composing_cursor_hidden` call right after (#317
                // review round 10, finding 3: `set_composing` itself
                // keeps its original two-argument signature — see its
                // own doc), so `TextEditState::composing_cursor_hidden`
                // (and from there, `WgpuApp::render_text_field`'s own
                // `show_caret` computation) can act on it.
                state.set_composing(&text, cursor_range.map(|(_, end)| end));
                state.set_composing_cursor_hidden(cursor_range.is_none());
                core.borrow_mut().tree_mut().set_text_field_value(
                    id,
                    state.text(),
                    state.caret(),
                    state.anchor(),
                );
                self.restart_caret_blink();
                self.ime_composing = Some((id, state));
                true
            }
            Ime::Commit(text) => {
                let Some(mut state) = reused.or_else(fresh_state) else {
                    return false;
                };
                state.commit_composing(&text);
                core.borrow_mut().tree_mut().set_text_field_value(
                    id,
                    state.text(),
                    state.caret(),
                    state.anchor(),
                );
                self.restart_caret_blink();
                true
            }
        }
    }

    /// Ctrl/Cmd+C's and +X's shared read-only half (#447): read the
    /// focused `TextField`'s selection via `TextEditState::copy`, same
    /// `from_parts`-on-the-node's-current-value shape as
    /// [`Self::apply_focused_text_field_key`]. Never mutates `self.core`
    /// — Ctrl+C never needs to, and Ctrl+X's destructive half is the
    /// separate [`delete_focused_text_field_selection_if_unchanged`],
    /// kept apart so [`Self::try_clipboard_shortcut`] can order the real
    /// clipboard write between the two. Returns `None` in the same cases
    /// [`Self::apply_focused_text_field_key`] returns `false` in (nothing
    /// focused, the focused node disabled/stale) — plus when there's no
    /// selection, same as a real OS text field's Ctrl+C/X with nothing
    /// selected.
    #[cfg(not(target_arch = "wasm32"))]
    fn copy_focused_text_field_selection(&self) -> Option<String> {
        let core = self.core.as_ref()?;
        let core_ref = core.borrow();
        let id = core_ref.tree().focused_text_field()?;
        let (value, caret, anchor) = match core_ref.tree().get(id).map(|n| &n.kind) {
            Some(NodeKind::TextField(f)) if !f.disabled => (f.value.clone(), f.caret, f.anchor),
            _ => return None,
        };
        crate::text_edit::TextEditState::from_parts(value, caret, anchor).copy()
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
    /// before [`delete_focused_text_field_selection_if_unchanged`] (#447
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
        let id = self
            .core
            .as_ref()
            .and_then(|core| core.borrow().tree().focused_text_field())?;
        // #317 review round 5 (P2): fetched *before* the composition
        // resolve below, not after — same "decide whether this is
        // actually handled first" reasoning as
        // [`WgpuApp::apply_focused_text_field_key`]'s own fix: a
        // Ctrl/Cmd+V this function is about to no-op anyway because no
        // host is configured must not discard a live preedit for
        // nothing.
        let platform_host = self.platform_host.clone()?;
        // #317 review round 4 (P2): resolve any composition in progress
        // on the focused field before a paste can overwrite it — same
        // reasoning [`WgpuApp::apply_focused_text_field_key`]'s own doc
        // gives for a forwarded key, and just as real here: Ctrl/Cmd+V
        // is exactly the kind of command-key combination winit can
        // forward to this handler even while a composition is active
        // (#447 wires this path in independently of that function, so
        // its round 4 fix doesn't cover this one). `copy`/`cut` don't
        // need the same treatment: composing and an active selection
        // are mutually exclusive
        // ([`crate::text_edit::TextEditState::normalize`]'s own
        // invariant), so [`WgpuApp::copy_focused_text_field_selection`]
        // is already always `None` while composing, making both
        // naturally no-ops already. (`id` borrowed above, not `core`
        // itself, for the same reason `apply_focused_text_field_key`
        // does — `core` is bound fresh below instead.)
        if ch.eq_ignore_ascii_case("v")
            && self
                .ime_composing
                .as_ref()
                .is_some_and(|(composing_node, _)| *composing_node == id)
        {
            self.cancel_ime_composition_and_reset_native_session();
        }
        let core = self.core.as_ref()?;
        if ch.eq_ignore_ascii_case("c") {
            if let Some(text) = self.copy_focused_text_field_selection() {
                let _ = platform_host.copy_to_clipboard(&text);
            }
            Some(false)
        } else if ch.eq_ignore_ascii_case("x") {
            let Some(text) = self.copy_focused_text_field_selection() else {
                return Some(false);
            };
            // #447 review regression: `copy_to_clipboard`'s `Ok` only
            // means the write was *dispatched*, not that it actually
            // succeeded — see `copy_to_clipboard_then`'s own doc. The
            // snapshot here is what
            // `delete_focused_text_field_selection_if_unchanged`
            // re-checks once that callback actually resolves, same
            // reason the Ctrl/Cmd+V arm above needs one.
            let Some(snapshot) = focused_text_field_snapshot(core) else {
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
                        && delete_focused_text_field_selection_if_unchanged(&core, &snapshot)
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
            let Some(snapshot) = focused_text_field_snapshot(core) else {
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

/// Snapshots the focused `TextField`'s `(id, value, caret, anchor)`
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
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, PartialEq, Debug)]
struct FocusedTextFieldSnapshot {
    field: NodeId,
    value: String,
    caret: usize,
    anchor: Option<usize>,
}

#[cfg(not(target_arch = "wasm32"))]
fn focused_text_field_snapshot(
    core: &Rc<RefCell<mikui_core::components::Mikui>>,
) -> Option<FocusedTextFieldSnapshot> {
    let core_ref = core.borrow();
    let field = core_ref.tree().focused_text_field()?;
    match core_ref.tree().get(field).map(|n| &n.kind) {
        Some(NodeKind::TextField(f)) if !f.disabled => Some(FocusedTextFieldSnapshot {
            field,
            value: f.value.clone(),
            caret: f.caret,
            anchor: f.anchor,
        }),
        _ => None,
    }
}

/// Ctrl/Cmd+V's post-callback half (#447): apply clipboard `text` at the
/// focused `TextField`'s caret via `TextEditState::paste`, same
/// `from_parts`/`set_text_field_value` shape as
/// [`WgpuApp::apply_focused_text_field_key`]. A free function (not a
/// `WgpuApp` method) because [`WgpuApp::try_clipboard_shortcut`]'s
/// `platform_host.paste_from_clipboard` callback can only close over a
/// cloned `Rc<RefCell<mikui_core::components::Mikui>>`, never `&mut
/// WgpuApp` itself — see that method's own doc for why. Returns whether
/// anything was applied, same cases as
/// [`delete_focused_text_field_selection_if_unchanged`].
///
/// Only applies when the focused field's current `(id, value, caret,
/// anchor)` still matches `snapshot` *exactly* (review follow-up on
/// #447) — without this, a callback that fires after the user has
/// blurred, refocused a different field, or retyped would apply
/// `text` to whichever field happens to be focused *now*, not the one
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
    snapshot: &FocusedTextFieldSnapshot,
    text: &str,
) -> bool {
    if text.is_empty() {
        return false;
    }
    if focused_text_field_snapshot(core).as_ref() != Some(snapshot) {
        return false;
    }
    let mut state = crate::text_edit::TextEditState::from_parts(
        snapshot.value.clone(),
        snapshot.caret,
        snapshot.anchor,
    );
    state.paste(text);
    core.borrow_mut().tree_mut().set_text_field_value(
        snapshot.field,
        state.text(),
        state.caret(),
        state.anchor(),
    );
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
/// Only deletes when the focused field's current `(id, value, caret,
/// anchor)` still matches `snapshot` *exactly* — by the time the
/// callback fires, the user may have blurred, retyped, or re-selected,
/// and deleting "whatever is currently selected" at that point could
/// delete text the clipboard write was never actually about. Returns
/// `false` in that case, and in the same cases
/// [`WgpuApp::copy_focused_text_field_selection`] returns `None` in.
#[cfg(not(target_arch = "wasm32"))]
fn delete_focused_text_field_selection_if_unchanged(
    core: &Rc<RefCell<mikui_core::components::Mikui>>,
    snapshot: &FocusedTextFieldSnapshot,
) -> bool {
    if focused_text_field_snapshot(core).as_ref() != Some(snapshot) {
        return false;
    }
    let mut state = crate::text_edit::TextEditState::from_parts(
        snapshot.value.clone(),
        snapshot.caret,
        snapshot.anchor,
    );
    if state.cut().is_none() {
        return false;
    }
    core.borrow_mut().tree_mut().set_text_field_value(
        snapshot.field,
        state.text(),
        state.caret(),
        state.anchor(),
    );
    true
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
    size: winit::dpi::PhysicalSize<u32>,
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
/// `crates/wgpu/tests/macos_embedded_titlebar.rs` exercises the full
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
#[cfg(target_os = "macos")]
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
/// reason: `crates/wgpu/tests/macos_embedded_titlebar.rs` needs to drive a
/// real winit event loop to get a real `NSWindow` to inspect, and doing
/// that through this exact seam — rather than reimplementing the flag
/// combination in the test — is what makes the test actually verify
/// production code instead of its own copy of it.
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub fn __debug_embedded_titlebar_window_attributes() -> WindowAttributes {
    apply_embedded_titlebar(Window::default_attributes())
}

#[cfg(not(target_arch = "wasm32"))]
impl ApplicationHandler for WgpuApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Headless mode: walk once for the smoke gate, then exit without
        // ever creating a window or wgpu surface. Lets CI validate the
        // walker + registry wiring end-to-end on machines without a
        // display server (acceptance criterion #18).
        if self.headless {
            self.rebuild_scene_from_tree();
            event_loop.exit();
            return;
        }

        // `resumed` can fire more than once on Android-style lifecycles;
        // bail out if we already have a window so we don't drop the
        // current renderer.
        if self.state.is_some() {
            return;
        }
        // #317: a freshly created window's `WinitView` starts with IME
        // disallowed (winit's own `Cell<bool>` default) — reset the
        // tracked flag to match, or `sync_ime_allowed`'s diff-before-you-
        // touch-the-OS check would see a stale `true` left over from a
        // previous window (Android-style `resumed` lifecycle) and skip
        // the real `set_ime_allowed(true)` call this new window still
        // needs the first time a `TextField` is focused.
        self.ime_allowed = false;
        self.ime_drain_ticks_remaining = 0;
        self.ime_composing = None;
        self.ime_focused_node = None;
        self.ime_cursor_area = None;
        self.ime_native_disabled = false;
        let window = match event_loop.create_window(self.window_attributes()) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                eprintln!("mikui-wgpu: failed to create window: {error}");
                event_loop.exit();
                return;
            }
        };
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
        match pollster::block_on(Renderer::new(window.clone())) {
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
                renderer.set_clear_color(self.theme.tokens.surface);
                self.state = Some(WgpuAppState { window, renderer });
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
                if let Some(state) = self.state.as_ref() {
                    state.window.request_redraw();
                }
            }
            Err(error) => {
                eprintln!("mikui-wgpu: failed to initialize renderer: {error}");
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let window_matches = self
            .state
            .as_ref()
            .is_some_and(|state| state.window.id() == window_id);
        if !window_matches {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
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
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
            }
            WindowEvent::Resized(size) => {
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
                    if self.update_scroll_thumb_drag(cursor) {
                        self.rebuild_scene_from_tree();
                        if let Some(state) = self.state.as_ref() {
                            state.window.request_redraw();
                        }
                    }
                    // #580/#598: continue an in-progress `Slider` drag on
                    // every move, same "redraw regardless of the
                    // active-resize window" rationale as the scroll-thumb
                    // drag just above.
                    if self.update_slider_drag(cursor) {
                        self.rebuild_scene_from_tree();
                        if let Some(state) = self.state.as_ref() {
                            state.window.request_redraw();
                        }
                    }
                    // #446: extend an in-progress `TextField` drag-selection
                    // on every move, same "redraw regardless of the
                    // active-resize window" rationale as the scroll-thumb
                    // drag just above.
                    if self.extend_text_field_drag_selection(cursor.x) {
                        self.rebuild_scene_from_tree();
                        if let Some(state) = self.state.as_ref() {
                            state.window.request_redraw();
                        }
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
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
                // #294: a `hover:`-styled `Button` entered or left — see
                // `update_hovered_node`'s own doc for why this is cheap on
                // every other cursor motion. Independent of the M2 bridge
                // above: this must redraw on every platform, not just
                // macOS during an active resize.
                if self.update_hovered_node() {
                    self.rebuild_scene_from_tree();
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
                // #445: an I-beam (or pointer/default) cursor over whatever
                // this move landed on — no rebuild/redraw needed, see
                // `update_cursor_icon`'s own doc for why.
                self.update_cursor_icon();
            }
            WindowEvent::CursorLeft { .. } => {
                if self.handle_cursor_left() {
                    self.rebuild_scene_from_tree();
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
            }
            WindowEvent::Focused(false) => {
                // #588 review: the window losing input focus mid-hold must
                // cancel any pending keyboard activation press — belt and
                // braces alongside `route_activation_key`'s own
                // `is_synthetic` rejection (X11 sends a synthetic `KeyUp`
                // *before* this event for keys still held at focus loss;
                // other platforms may never deliver a release at all while
                // unfocused). Without this, a button the user was mid-hold
                // on when they Alt-Tabbed away would otherwise stay
                // visibly pressed indefinitely.
                if self.cancel_pending_activation_key() {
                    self.rebuild_scene_from_tree();
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.apply_wheel_to_scroll_area(delta) {
                    self.rebuild_scene_from_tree();
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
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
                self.cmd_held = modifiers.state().super_key();
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if matches!(event.physical_key, PhysicalKey::Code(KeyCode::Escape))
                    && event.state == ElementState::Pressed
                {
                    if self.apply_escape_press() {
                        self.rebuild_scene_from_tree();
                        if let Some(state) = self.state.as_ref() {
                            state.window.request_redraw();
                        }
                    }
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
                        if let Some(state) = self.state.as_ref() {
                            state.window.request_redraw();
                        }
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
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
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
                        if let Some(state) = self.state.as_ref() {
                            state.window.request_redraw();
                        }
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
                            if let Some(state) = self.state.as_ref() {
                                state.window.request_redraw();
                            }
                        }
                        return;
                    }
                    // #335: only try scroll-area keys once the focused
                    // `TextField` path (if any) has already declined this
                    // key — Home/End stay the field's own caret-move keys
                    // while one is focused.
                    let changed = self
                        .apply_focused_text_field_key(event.physical_key, event.text.as_deref())
                        || self.apply_key_to_scroll_area(event.physical_key);
                    if changed {
                        self.rebuild_scene_from_tree();
                        if let Some(state) = self.state.as_ref() {
                            state.window.request_redraw();
                        }
                    }
                }
            }
            // #317: a focused `TextField`'s IME composition. Winit only
            // ever sends these while `Window::set_ime_allowed` is on —
            // `WgpuApp::sync_ime_allowed` (driven from
            // `on_about_to_wait_tick`) keeps that in lockstep with "is a
            // `TextField` currently focused" — so there is nothing to
            // fall through to here the way the scroll-area/key paths
            // above fall through from an unhandled `KeyboardInput`.
            WindowEvent::Ime(ime) => {
                if self.apply_focused_text_field_ime(ime) {
                    self.rebuild_scene_from_tree();
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(state) = left_button_state(button, state) else {
                    return;
                };
                let Some(cursor) = self.pointer.cursor_logical(self.cursor_scale_factor()) else {
                    return;
                };
                match state {
                    ElementState::Pressed => {
                        if self.handle_mouse_press(cursor, std::time::Instant::now()) {
                            self.rebuild_scene_from_tree();
                            if let Some(state) = self.state.as_ref() {
                                state.window.request_redraw();
                            }
                        }
                    }
                    ElementState::Released => {
                        if self.handle_mouse_release(cursor) {
                            self.rebuild_scene_from_tree();
                            if let Some(state) = self.state.as_ref() {
                                state.window.request_redraw();
                            }
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.sync_renderer_to_current_window_size();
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
                            eprintln!("mikui-wgpu: render error: {error}");
                            event_loop.exit();
                            return;
                        }
                    }
                };
                // Schedule another redraw when the outcome warrants it — a
                // reconfigure, or a first-paint `Skipped` retry (#93).
                if self.handle_render_outcome_for_redraw(outcome) {
                    if let Some(state) = self.state.as_ref() {
                        state.window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }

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
    /// Also arms the caret blink's own wakeup (#351): unlike the
    /// resize/`redraw_requested` pumps above (which ride the default
    /// `ControlFlow::Wait` and simply request another redraw as fast as
    /// the OS presents one), an idle window with a focused text field has
    /// no other event to ride — nothing else would ever wake this loop
    /// again. `on_about_to_wait_tick`'s return value is the next instant
    /// the blink phase flips, or `None` while nothing is focused; this is
    /// the one call site with a real `ActiveEventLoop` to arm or disarm
    /// `ControlFlow::WaitUntil` with it, so idle-with-nothing-focused stays
    /// true `Wait` (no periodic wakeups) while idle-with-focus wakes
    /// exactly on each transition, never more often.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let next_blink_deadline = self.on_about_to_wait_tick();
        event_loop.set_control_flow(match next_blink_deadline {
            Some(deadline) => ControlFlow::WaitUntil(deadline),
            None => ControlFlow::Wait,
        });
    }
}

impl WgpuApp {
    /// `about_to_wait`'s actual logic, factored out so it's callable from
    /// a unit test without a live `ActiveEventLoop` (which can't be
    /// constructed outside a running winit event loop) — `about_to_wait`
    /// itself never reads its `_event_loop` parameter beyond the
    /// `set_control_flow` call this method's return value feeds, so
    /// delegating costs nothing. See [`WgpuApp::redraw_requested`]'s doc
    /// for why this tick also doubles as that flag's sole consumer.
    ///
    /// Returns the next instant the caret blink phase (#351) flips, or
    /// `None` when no text field is currently focused — `about_to_wait`
    /// arms/disarms `ControlFlow::WaitUntil` from this directly. A tick
    /// fires for many reasons unrelated to blink (any `WindowEvent` drives
    /// one), so this only requests a redraw / sets
    /// `caret_blink_redraw_pending` on an actual on→off or off→on
    /// transition versus `caret_blink_last_visible`, never merely because
    /// a tick happened to land while a field is focused.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_about_to_wait_tick(&mut self) -> Option<std::time::Instant> {
        self.frame_counter = self.frame_counter.saturating_add(1);
        // #459 review follow-up: drains unconditionally (not folded into
        // the `||` chain below as a lazily-evaluated operand) so a
        // genuinely deferred clipboard callback's restart is never
        // delayed an extra tick purely because `resize_redraw_pump_armed`
        // or `redraw_requested` already short-circuited past it.
        let blink_restarted_from_clipboard = self.drain_pending_caret_blink_restart();
        if self.resize_redraw_pump_armed()
            || self.redraw_requested
            || self.focus_ring_fade_in_progress()
            || blink_restarted_from_clipboard
        {
            if let Some(state) = self.state.as_ref() {
                state.window.request_redraw();
            }
        }
        self.redraw_requested = false;

        // #317 review round 7 (P2): this used to be the *only* place
        // detecting a focus change and resolving IME against it — see
        // `WgpuApp::resolve_ime_for_current_tree_focus`'s own doc for why
        // that left a window open between a click/Tab moving focus and
        // this tick actually running, in which a real, in-flight
        // `Ime::Preedit("")`/`Ime::Commit` pair for the *old* field could
        // slip through and land in the *new* one instead. Resolving is
        // now also done synchronously the moment focus changes
        // (`WgpuApp::handle_text_field_focus_click`/`WgpuApp::
        // apply_tab_press`/`WgpuApp::blur_focused_text_field`); this call
        // remains as the catch-all for any other way focus can change —
        // a scroll-into-view, an FFI `set_focus`, anything this app's own
        // click/Tab/Escape handlers don't cover — where it's a no-op
        // whenever one of those synchronous calls already resolved it.
        let focused_node = self.resolve_ime_for_current_tree_focus();
        // #317 review round 9/10 (P2): advance the drain countdown
        // exactly once per tick — see `WgpuApp::ime_drain_ticks_remaining`'s
        // own doc for why this is what actually keeps `disable()` and
        // `enable()` in two separate event-loop iterations rather than
        // the same one, on the platforms where it ever runs at all.
        self.advance_ime_enable();
        if focused_node.is_some() {
            self.update_ime_cursor_area();
        }
        if focused_node.is_none() {
            self.caret_blink_last_visible = None;
            return None;
        }

        let elapsed = self.caret_blink_anchor.elapsed();
        let now_visible = mikui_runtime::animation::caret_visible(elapsed);
        if self.caret_blink_last_visible != Some(now_visible) {
            self.caret_blink_last_visible = Some(now_visible);
            self.caret_blink_redraw_pending = true;
            if let Some(state) = self.state.as_ref() {
                state.window.request_redraw();
            }
        }
        Some(next_caret_blink_deadline(self.caret_blink_anchor, elapsed))
    }

    /// Turn the live window's real IME on/off to match `allowed`, once,
    /// no-op on no actual change (#317) — the same "diff before you touch
    /// the OS" shape [`WgpuApp::update_cursor_icon`] already uses for the
    /// cursor icon, via the tracked [`WgpuApp::ime_allowed`] flag.
    ///
    /// Must track "is a `TextField` focused" exactly, never left
    /// unconditionally on: per `winit::window::Window::set_ime_allowed`'s
    /// own doc, "during the preedit phase the window will NOT get
    /// `KeyboardInput` events" — leaving IME allowed while nothing is
    /// focused would make an ordinary keystroke (a menu shortcut, game
    /// input) liable to vanish into the system IME instead of reaching
    /// [`WgpuApp::window_event`]'s normal `KeyboardInput` handling at all.
    ///
    /// Invalidates [`WgpuApp::ime_cursor_area`]'s cache on an actual
    /// disable (#317 review round 4, P2) — on Wayland, disabling text
    /// input clears the compositor's own idea of the cursor rectangle,
    /// but [`WgpuApp::update_ime_cursor_area`]'s cache has no way to
    /// know that happened on its own; left stale, it would see the same
    /// `(position, size)` as before once IME is re-enabled for a field
    /// that never moved, and skip resending a rectangle the compositor
    /// no longer actually has. This covers every real disable, not just
    /// the forced off-then-back-on cycle
    /// [`WgpuApp::cancel_ime_composition_and_reset_native_session`]/
    /// [`WgpuApp::resolve_ime_on_focus_change`] use — simplest to fix
    /// once here, where every disable already passes through, than at
    /// each of their call sites individually.
    #[cfg(not(target_arch = "wasm32"))]
    fn sync_ime_allowed(&mut self, allowed: bool) {
        if self.ime_allowed == allowed {
            return;
        }
        self.ime_allowed = allowed;
        if !allowed {
            self.ime_cursor_area = None;
            // #317 review round 10, finding 1: only platforms where
            // disabling is *not* already synchronous need a drain at
            // all — see `WgpuApp::ime_disable_is_synchronous`'s own doc.
            if !self.ime_disable_is_synchronous {
                self.ime_drain_ticks_remaining = 2;
            }
        }
        if let Some(state) = self.state.as_ref() {
            state.window.set_ime_allowed(allowed);
        }
    }

    /// Re-enable IME for whatever `TextField` is actually focused right
    /// now, if any, and if the drain from the last real disable has
    /// finished (#317 review round 10, finding 1) — the single place
    /// this app ever calls `sync_ime_allowed(true)`. Deliberately reads
    /// `AppTree::focused_text_field` fresh each time rather than taking
    /// a target parameter the way round 9's `arm_ime_enable` did: that
    /// was exactly what let a blur-then-refocus slip through (see
    /// [`WgpuApp::ime_drain_ticks_remaining`]'s own doc) — tracking
    /// "whose turn is it" as separate state from "is the drain done"
    /// is what let the two fall out of sync.
    ///
    /// Called from [`WgpuApp::resolve_ime_on_focus_change`] and
    /// [`WgpuApp::cancel_ime_composition_and_reset_native_session`]
    /// immediately after their own `sync_ime_allowed(false)` call — where
    /// it resolves on the spot whenever the drain is already `0`, either
    /// because nothing async was actually outstanding or because
    /// [`WgpuApp::ime_disable_is_synchronous`] skipped arming a drain at
    /// all — and once per tick from [`WgpuApp::advance_ime_enable`],
    /// where it resolves once the countdown reaches `0` on its own.
    #[cfg(not(target_arch = "wasm32"))]
    fn try_enable_ime_for_current_focus(&mut self) {
        if self.ime_allowed || self.ime_drain_ticks_remaining > 0 {
            return;
        }
        let focused = self
            .core
            .as_ref()
            .is_some_and(|core| core.borrow().tree().focused_text_field().is_some());
        if focused {
            self.sync_ime_allowed(true);
        }
    }

    /// Advance the drain countdown by exactly one tick (#317 review
    /// round 10, finding 1) — called once per
    /// [`WgpuApp::on_about_to_wait_tick`]. See
    /// [`WgpuApp::ime_drain_ticks_remaining`]'s own doc for why two
    /// ticks, not one, separate a real `disable()` from the matching
    /// `enable()` on the platforms where this ever runs down from a
    /// nonzero value at all.
    #[cfg(not(target_arch = "wasm32"))]
    fn advance_ime_enable(&mut self) {
        if self.ime_drain_ticks_remaining > 0 {
            self.ime_drain_ticks_remaining -= 1;
        }
        self.try_enable_ime_for_current_focus();
    }

    /// Check whether `AppTree::focused_text_field` has actually changed
    /// since the last time anything looked (`WgpuApp::ime_focused_node`),
    /// and if so, resolve IME against it via
    /// [`WgpuApp::resolve_ime_on_focus_change`] (#317 review round 7,
    /// P2). Returns the current focused field either way, so a caller
    /// that also needs it (`WgpuApp::on_about_to_wait_tick`) doesn't have
    /// to re-query the tree itself.
    ///
    /// Called from every place this app's own click/Tab/Escape handling
    /// can change which `TextField` is focused
    /// ([`WgpuApp::handle_text_field_focus_click`],
    /// [`WgpuApp::apply_tab_press`],
    /// [`WgpuApp::blur_focused_text_field`]) — *synchronously*, before
    /// returning to the event loop — from `on_about_to_wait_tick` itself
    /// as a catch-all for any other way focus can change, and —
    /// adversarial self-review on top of the round-7 report itself —
    /// from the very top of
    /// [`WgpuApp::apply_focused_text_field_ime`], before it reads
    /// `WgpuApp::ime_composing` at all. That last call is what actually
    /// makes the guarantee unconditional rather than "unconditional for
    /// the three handlers this app happens to have": tree focus can also
    /// change through paths none of those three cover at all — an FFI/
    /// embedder `set_focus`, a focused node silently removed and
    /// `AppTree::focused_text_field` falling back on its own, a
    /// `try_rebuild_scene_from_tree` discovering the focused node no
    /// longer exists — and for every one of those, `on_about_to_wait_tick`
    /// used to be the *only* resolver, leaving exactly the click/Tab gap
    /// round 7's P2 reported open for them too. Calling it again here
    /// is never redundant work in the way calling it from the tick right
    /// after one of the three handlers is: [`WgpuApp::ime_focused_node`]'s
    /// own diff-check (unchanged) makes every call a no-op whenever
    /// nothing has actually changed since the last one, from *any*
    /// caller, so stacking a fourth call site costs nothing on the
    /// common path and closes the gap on every uncommon one.
    ///
    /// Without any of these calls, a real, perfectly legitimate
    /// `Ime::Preedit("")` + `Ime::Commit` pair for the field that just
    /// lost focus (winit sends exactly this pair on *every* commit, not
    /// only a cancelled one — see `ime_composing`'s own doc) could land
    /// in the gap between the focus actually changing and whichever
    /// resolver runs next: the empty `Preedit` resolves through
    /// `apply_focused_text_field_ime`'s own `reused` snapshot (still
    /// pinned to the old field via `ime_composing`, unaffected by the
    /// tree's focus having already moved on) and clears `ime_composing`
    /// as part of its own cancel-or-make-way handling, but the following
    /// `Commit` then has nothing left to pin it to the old field with —
    /// `apply_focused_text_field_ime`'s own "no stored node -> whatever's
    /// currently focused" fallback picks up the *new* field instead,
    /// inserting what was meant for the old one there, possibly
    /// replacing its selection. Resolving before any IME event can read
    /// `ime_composing` closes that window entirely: by the time any such
    /// pair is actually matched against a node,
    /// `resolve_ime_on_focus_change` has already either finalized the
    /// old field's composition (so `ime_composing` no longer names it at
    /// all, and the stale-event guard drops the pair outright) or left
    /// it alone (if focus didn't actually move away from the composing
    /// field).
    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_ime_for_current_tree_focus(&mut self) -> Option<NodeId> {
        let focused_node = self
            .core
            .as_ref()
            .and_then(|core| core.borrow().tree().focused_text_field());
        if focused_node != self.ime_focused_node {
            self.resolve_ime_on_focus_change(focused_node);
            self.ime_focused_node = focused_node;
        }
        focused_node
    }

    /// React to `AppTree::focused_text_field` actually changing to
    /// `new_focused` (#317 review follow-up) — never called except
    /// through [`WgpuApp::resolve_ime_for_current_tree_focus`], and only
    /// when it detects a real change.
    ///
    /// **Finalize a stranded composition.** If [`WgpuApp::ime_composing`]
    /// names a node that isn't `new_focused`, that composition's owner
    /// just lost focus without an `Ime::Disabled` necessarily having
    /// arrived for it yet (most platforms do send one on blur, but
    /// nothing here may assume that ordering — see `ime_composing`'s own
    /// doc). Finalizing it exactly here, proactively, through
    /// [`WgpuApp::apply_focused_text_field_ime`]'s own `Ime::Disabled`
    /// arm — which resolves against the *stored* node, not whatever is
    /// newly focused — is what actually fixes the bug this follow-up
    /// exists for: without it, a composition started in field A kept
    /// targeting A (A's `TextEditState` still matched the tree, since
    /// nothing else had touched it) even after the user clicked straight
    /// into field B and started composing *there* too, because a plain
    /// `Some(A) -> Some(B)` focus change never toggles `ime_allowed` at
    /// all — both ends are "a field is focused" — so no real
    /// `Ime::Disabled` would reach this app from the OS until something
    /// later actually turns IME off.
    ///
    /// **Force winit to drop its own marked text on a field-to-field
    /// change.** [`WgpuApp::sync_ime_allowed`]'s diff-check is exactly
    /// why that same `Some(A) -> Some(B)` transition needs a push here at
    /// all: toggling allowed off, then re-enabling — immediately on a
    /// synchronous platform, or once [`WgpuApp::try_enable_ime_for_current_focus`]
    /// says the drain is done otherwise (a real no-op from this app's
    /// own perspective either way: both calls change `self.ime_allowed`,
    /// so neither is skipped) — is what makes the OS IME actually treat
    /// B as a fresh input instead of carrying over whatever marked-text
    /// state it still had cached for A. `new_focused.is_none()` disables
    /// the same way, just with nothing left to re-enable *for* once the
    /// drain (if any) finishes.
    ///
    /// **Disables unconditionally whenever focus actually changes at all
    /// — including to `None` — and always tries to re-enable right
    /// after (#317 review round 10 reworked round 8/9's node-keyed
    /// arming into this, for the reason in the next paragraph).** Never
    /// gated on whether [`WgpuApp::ime_composing`] was populated (round
    /// 8, P2, finding 2's own lesson still holds: a commit-only input
    /// method can deliver a native session's entire output as a bare
    /// `Ime::Commit` with no visible `Ime::Preedit` ever arriving first,
    /// so gating on `ime_composing` would miss that session's trailing
    /// pair entirely) — any real `TextField` focus brings `ime_allowed`
    /// with it regardless of whether it's visibly composing, so a real
    /// disable always needs issuing, drain or no drain.
    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_ime_on_focus_change(&mut self, new_focused: Option<NodeId>) {
        // Cancels through `WgpuApp::cancel_composing_in_tree` directly,
        // not `apply_focused_text_field_ime(Ime::Disabled)` (#317 review
        // round 6, P2) — this is this app's own decision that a
        // composition is stranded, not a real native IME event, and
        // must not be mistaken for one (`ime_native_disabled`'s own doc
        // explains why that distinction matters).
        if let Some((composing_node, _)) = self.ime_composing {
            if Some(composing_node) != new_focused {
                self.cancel_composing_in_tree();
            }
        }
        self.sync_ime_allowed(false);
        self.ime_cursor_area = None;
        // #317 review round 10, finding 1: deliberately unconditional —
        // a no-op whenever nothing is focused (nothing to re-enable
        // for) or the drain from a *previous* disable (A's, from a
        // blur that already happened) hasn't finished yet. See
        // `WgpuApp::ime_drain_ticks_remaining`'s own doc for exactly
        // why a blur-then-refocus must inherit that drain rather than
        // resetting it.
        self.try_enable_ime_for_current_focus();
    }

    /// Cancel this app's own in-progress IME composition *and* force the
    /// real OS/native IME session to drop along with it (#317 review
    /// round 3, P2) — needed anywhere a composition is cancelled
    /// *proactively*, from inside this app, rather than reactively in
    /// response to a real `Ime::Disabled` the OS already decided to
    /// send on its own.
    ///
    /// `apply_focused_text_field_ime(Ime::Disabled)` alone only resets
    /// this app's own `ime_composing` bookkeeping and the tree's value —
    /// it has no way to reach into the OS's side of the IME session at
    /// all. Left alone, that native session can still be "live" from the
    /// OS's point of view and later deliver a late `Ime::Commit` for the
    /// exact composition this app already cancelled. With `ime_composing`
    /// now `None` and focus never having moved off the field (this is
    /// the same-field case, e.g. a click mid-composition —
    /// [`WgpuApp::resolve_ime_on_focus_change`]'s own focus-changing case
    /// forces the same cycle unconditionally, for the same underlying
    /// reason), that late commit would fall through
    /// `apply_focused_text_field_ime`'s own "no stored node → whatever's
    /// currently focused" default and land at wherever the caret is
    /// *now* — the newly-clicked position — not where composing
    /// actually happened. Cycling `sync_ime_allowed` off then back on is
    /// the same trick [`WgpuApp::resolve_ime_on_focus_change`] already
    /// uses to make winit drop stale marked-text state on a field-to-
    /// field focus change; here it's forced explicitly, since staying on
    /// the same field never flips the allowed/disallowed bool on its own.
    /// Re-enables the same way [`WgpuApp::resolve_ime_on_focus_change`]
    /// does, for the same reason — see
    /// [`WgpuApp::try_enable_ime_for_current_focus`]'s own doc.
    #[cfg(not(target_arch = "wasm32"))]
    fn cancel_ime_composition_and_reset_native_session(&mut self) {
        // #317 review round 6 (P2): cancels through `WgpuApp::
        // cancel_composing_in_tree` directly, not `apply_focused_text_
        // field_ime(Ime::Disabled)` — this is this app's own decision
        // to tear a composition down, not a real native IME event, and
        // must not be mistaken for one. Routing it through the real
        // `Ime::Disabled` match arm would have set `ime_native_disabled`
        // (that field's own doc) from a call that doesn't correspond to
        // any actual native detachment at the compositor — in a
        // no-window test harness in particular, nothing would ever
        // clear it again, wedging `WgpuApp::update_ime_cursor_area`
        // permanently for a field that was never really detached.
        self.cancel_composing_in_tree();
        self.sync_ime_allowed(false);
        self.try_enable_ime_for_current_focus();
    }

    /// Cancel whatever composition is in progress on the tree right
    /// now (if any, and if its snapshot still matches), restoring via
    /// `TextEditState::cancel_composing` exactly as a real
    /// `Ime::Disabled` would (#317 review round 6, P2) — but as a
    /// standalone operation, deliberately *not* routed through
    /// `WgpuApp::apply_focused_text_field_ime(Ime::Disabled)` itself.
    /// That match arm now also sets `ime_native_disabled` (its own
    /// doc), which must reflect only a genuine native IME detachment —
    /// never this app's own proactive cancel, which both of this
    /// method's callers
    /// ([`WgpuApp::cancel_ime_composition_and_reset_native_session`],
    /// [`WgpuApp::resolve_ime_on_focus_change`]) need instead. Returns
    /// whether the tree actually changed.
    #[cfg(not(target_arch = "wasm32"))]
    fn cancel_composing_in_tree(&mut self) -> bool {
        let stored_node = self.ime_composing.as_ref().map(|(node, _)| *node);
        let Some(core) = self.core.as_ref() else {
            self.ime_composing = None;
            return false;
        };
        let target = stored_node.or_else(|| core.borrow().tree().focused_text_field());
        let Some(id) = target else {
            self.ime_composing = None;
            return false;
        };
        // Reuse the stored state only while it still matches the tree
        // exactly — same "snapshot still matches" discipline
        // `apply_focused_text_field_ime`'s own doc explains in full.
        let reused = self.ime_composing.take().and_then(|(node, state)| {
            if node != id {
                return None;
            }
            let core_ref = core.borrow();
            let still_matches = matches!(
                core_ref.tree().get(id).map(|n| &n.kind),
                Some(NodeKind::TextField(f))
                    if !f.disabled
                        && f.value == state.text()
                        && f.caret == state.caret()
                        && f.anchor == state.anchor()
            );
            still_matches.then_some(state)
        });
        let Some(mut state) = reused else {
            return false;
        };
        if !state.is_composing() {
            return false;
        }
        state.cancel_composing();
        core.borrow_mut().tree_mut().set_text_field_value(
            id,
            state.text(),
            state.caret(),
            state.anchor(),
        );
        self.restart_caret_blink();
        true
    }

    /// Cancel any composition in progress on `node` specifically — a
    /// no-op if `node` isn't the field actually composing, or nothing
    /// is (#317 review round 4, P2). Shared by every pointer gesture
    /// that can write a text field's caret/selection straight into the
    /// tree: a plain click
    /// ([`WgpuApp::begin_text_field_drag`]), a double-click word-select
    /// ([`WgpuApp::select_word_at_text_field_click`]), and a
    /// triple-click select-all
    /// ([`WgpuApp::select_all_at_text_field_click`]) all need the exact
    /// same resolve-before-write discipline `begin_text_field_drag`'s
    /// own doc explains in full — originally only applied to the
    /// plain-click case, the other two gestures land on the identical
    /// `TextField` surface and are just as able to catch a field
    /// mid-composition.
    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_stranded_ime_composition_on(&mut self, node: Option<NodeId>) {
        if self
            .ime_composing
            .as_ref()
            .is_some_and(|(composing_node, _)| Some(*composing_node) == node)
        {
            self.cancel_ime_composition_and_reset_native_session();
        }
    }

    /// Position the OS IME candidate window over the focused `TextField`'s
    /// own box (#317) — `winit::event::Ime::Enabled`'s own doc: "you
    /// should also start performing IME related requests like
    /// `Window::set_ime_cursor_area`." Without this, a CJK candidate
    /// window lands wherever the OS defaults it (commonly the window's
    /// top-left corner) instead of near the text the user is actually
    /// composing.
    ///
    /// Looks the focused node's rect up in [`WgpuApp::hit_tests`] (the
    /// same per-frame hit-test vector pointer/click handling already
    /// reads) rather than walking the tree again — a no-op if the node
    /// isn't in it (nothing painted it this frame, e.g. the very first
    /// tick before any rebuild). Converts via [`WgpuApp::cursor_scale_factor`]
    /// into physical pixels (not `winit::dpi::LogicalPosition`/`LogicalSize`
    /// directly): `hit_tests` rects are in this app's own "logical after
    /// `ui_scale`" space (`WgpuApp::effective_scale_factor_for`'s own
    /// doc), which only equals winit's own OS-logical pixel definition
    /// when `ui_scale` is exactly `1.0` — the same reason
    /// [`crate::pointer::PointerState::cursor_logical`] divides an
    /// incoming *physical* position by this exact factor instead of
    /// trusting winit's own logical/physical split unscaled.
    #[cfg(not(target_arch = "wasm32"))]
    fn update_ime_cursor_area(&mut self) {
        // #317 review round 6 (P2): while the native IME session is
        // detached (`ime_native_disabled`'s own doc), a
        // `Window::set_ime_cursor_area` call goes nowhere — winit's own
        // Wayland wrapper silently drops it without even reaching the
        // compositor. Returning early here, rather than diffing and
        // updating the cache anyway, keeps the cache describing the
        // last rectangle actually *sent*, not one this call merely
        // computed — so the following real `Ime::Enabled`'s own forced
        // cache invalidation (that arm's own doc) is resending into an
        // accurate "nothing got through yet" state, not papering over a
        // cache this call already (uselessly) updated while detached.
        if self.ime_native_disabled {
            return;
        }
        let Some(core) = self.core.as_ref() else {
            return;
        };
        let Some(id) = core.borrow().tree().focused_text_field() else {
            return;
        };
        let Some(rect) = self
            .hit_tests
            .iter()
            .find(|entry| entry.node == id)
            .map(|entry| entry.rect)
        else {
            return;
        };
        let scale = self.cursor_scale_factor();
        let position = winit::dpi::PhysicalPosition::new(
            rect.origin.x as f64 * scale,
            rect.origin.y as f64 * scale,
        );
        let size = winit::dpi::PhysicalSize::new(
            (rect.size.width as f64 * scale).max(0.0) as u32,
            (rect.size.height as f64 * scale).max(0.0) as u32,
        );
        // #317 review follow-up: skip the real OS call on no actual
        // change — this runs on every `on_about_to_wait_tick` a
        // `TextField` stays focused through (every idle caret-blink
        // tick, every mouse-move tick), not only when the field's own
        // screen position actually moved. See `WgpuApp::ime_cursor_area`'s
        // own doc for why `None` (not just "unchanged") also forces a
        // real call once more the next time something *is* focused.
        if self.ime_cursor_area == Some((position, size)) {
            return;
        }
        self.ime_cursor_area = Some((position, size));
        if let Some(state) = self.state.as_ref() {
            state.window.set_ime_cursor_area(position, size);
        }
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
    /// theme's own `surface` (forced opaque), not the fixed
    /// `native_clear_color` — `WgpuApp`'s real `Renderer` clears to
    /// `surface` too as of this PR (`Renderer::clear_color`'s own doc).
    #[test]
    fn root_backdrop_for_window_state_only_claims_the_real_clear_color_with_a_window() {
        let surface = crate::types::Color::rgba(0.2, 0.3, 0.4, 0.9);
        assert_eq!(
            root_backdrop_for_window_state(true, surface),
            Some(crate::types::Color::rgba(0.2, 0.3, 0.4, 1.0)),
            "the winit-owned path always renders through this app's own Renderer, which \
             really does clear to the theme's own (forced-opaque) surface every frame"
        );
        assert_eq!(
            root_backdrop_for_window_state(false, surface),
            None,
            "with no window, this app can't know what (if anything) actually clears the \
             frame a host-embedding caller or the headless smoke walk ends up with"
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
        let viewport =
            logical_viewport_from_physical_size(winit::dpi::PhysicalSize::new(1600, 1200), 2.0);
        assert_eq!(viewport.width, 800.0);
        assert_eq!(viewport.height, 600.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn logical_viewport_handles_fractional_scale_factor() {
        // Fractional scale (1.5×) is preserved, not rounded (Codex Q8):
        // 1200×900 physical → 800×600 logical.
        let viewport =
            logical_viewport_from_physical_size(winit::dpi::PhysicalSize::new(1200, 900), 1.5);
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
                let physical = winit::dpi::PhysicalSize::new(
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
        app.redraw_requested = true;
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
    /// for `Button` — `mikui-wgpu`'s paint walker previously hit-tested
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

    /// #382: the other half of the widened filter — a `Card` with *no*
    /// `hover:` class declared must never become [`WgpuApp::hovered_node`],
    /// even while the cursor sits directly over its hit-test entry. A
    /// `Card` has no built-in `active_*` hover fallback the way `Button`
    /// does, so admitting one here would flip `hovered_node`'s *input* on
    /// every plain mouse move over otherwise-unstyled content without ever
    /// changing a painted pixel — exactly the wasted
    /// `mark_dirty`/`WalkCache`-flush case the filter exists to avoid.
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
        // `update_hovered_node` already called `mark_dirty` on the change
        // (mirroring the `CursorMoved`/`CursorLeft` handlers' own
        // `rebuild_scene_from_tree` call right after it) — `update_frame`
        // must therefore see the tree dirty and actually rebuild.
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

    /// #388: with nothing focusable in the current frame, Tab must be a
    /// pure no-op — no panic on an empty `focus_order`, no spurious
    /// `focused_node` change, no rebuild signal.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn apply_tab_press_is_a_no_op_with_nothing_focusable() {
        use mikui_core::components::{Mikui as CoreMikui, Text as CoreText};

        let core = CoreMikui::new().child(CoreText::new("hi"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        assert!(app.update_frame());

        assert!(!app.apply_tab_press(false));
        assert_eq!(app.focused_node, None);
        assert!(!app.apply_tab_press(true));
        assert_eq!(app.focused_node, None);
    }

    /// #588: Tab-focusing a `Button`, then a real Enter `KeyDown` +
    /// `KeyUp`, must fire its `on_press` exactly once — on the `KeyUp`,
    /// not the `KeyDown` (mirrors the mouse's press-to-arm contract: the
    /// visual arms on press, the action fires on release) — and arm the
    /// pressed visual (`armed_node`) in between.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn handle_activation_key_fires_on_key_up_not_key_down() {
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Mikui as CoreMikui, TextField};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
    /// [`KeyboardInteractable::handle_key_down`] matches on, same as a
    /// real keyboard's main and numpad Enter keys are interchangeable.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn route_activation_key_intercepts_enter_numpad_enter_and_space_for_a_focused_button() {
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
            app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0.0, -3.0)),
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
            winit::dpi::PhysicalPosition::new(0.0, -20.0)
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
        use mikui_vector2d::{SlugBlobCache, SlugConfig};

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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn update_frame_reports_false_and_stays_dirty_on_a_walker_error() {
        // #177 review P2: a custom renderer erroring out of `walk_app_tree`
        // must not make `update_frame` report "rebuilt" — the old scene
        // and hit-tests are left in place, and the tree must stay dirty
        // so a future frame retries instead of going silently quiet.
        use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
        use mikui_core::components::Mikui as CoreMikui;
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

        let core = CoreMikui::new();
        let mut registry = WgpuRendererRegistry::with_defaults();
        registry.register(FailingWidget);
        let mut app = WgpuApp::with_app_tree(core, registry);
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
    // in `crates/wgpu/tests/macos_embedded_titlebar.rs` instead, which
    // can inspect the live AppKit object this unit test cannot reach.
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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
            app.cancel_pending_activation_key(),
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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
    /// `focused_actionable_button`'s own visibility check is what this
    /// exercises directly, by restoring the stale focus by hand after a
    /// hiding resize has already cleared it once.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn hidden_focused_button_is_rejected_as_an_activation_target_even_with_stale_focus() {
        use mikui_core::components::{Button, Mikui as CoreMikui};
        use winit::keyboard::{KeyCode, PhysicalKey};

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
        // bypasses the proactive clear — `focused_actionable_button`'s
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
        let track_rect = hit
            .value_rect
            .expect("SliderRenderer always sets value_rect to its own unwidened track rect");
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
        app.handle_mouse_press(press, now);
        assert!(
            app.handle_mouse_release(press),
            "a release that blurs a focused text field must report a \
             change, so the caller rebuilds + redraws to reflect it"
        );

        let core_ref = app.core.as_ref().unwrap().borrow();
        assert_eq!(
            core_ref.tree().focused_text_field(),
            None,
            "pressing and releasing on a slider must blur an unrelated \
             previously-focused text field, the same as clicking any \
             other non-text-field control does"
        );
        assert_eq!(
            app.focused_node, None,
            "the Tab-focus ring must likewise clear"
        );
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
        // StoneSketch-style (operator's 2026-06-09 deep-read): the pump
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
        // StoneSketch-style: skipped frames don't burn the pump budget.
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
        // seeds `last_text_field_press` for the next press to compare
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
        app.last_text_field_press = Some((field, press, first_time, 1));
        let too_late =
            first_time + WgpuApp::DOUBLE_CLICK_INTERVAL + std::time::Duration::from_millis(1);
        assert_eq!(app.text_field_click_count(Some(field), press, too_late), 1);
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
        app.last_text_field_press = Some((field, first_press, now, 1));

        let far_press =
            crate::types::Point::new(first_press.x + WgpuApp::DOUBLE_CLICK_RADIUS + 1.0, 0.0);
        assert_eq!(app.text_field_click_count(Some(field), far_press, now), 1);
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
        app.last_text_field_press = Some((field, press, now, 1));

        assert_eq!(app.text_field_click_count(Some(other_field), press, now), 1);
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
        app.last_text_field_press = Some((field, press, now, 3));
        assert_eq!(app.text_field_click_count(Some(field), press, now), 3);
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

    /// #317 review round 4 (P2): winit can forward certain keys (command
    /// keys, on macOS at least) to `apply_focused_text_field_key` even
    /// while a composition is active. Applying one straight through —
    /// as this function used to — treated the still-uncommitted preedit
    /// as ordinary text and wrote it into the tree as such; the caret
    /// that write left behind then invalidated `ime_composing`'s own
    /// "snapshot still matches" check, so a later `Ime::Disabled` found
    /// nothing reusable to cancel and the preedit stayed permanently
    /// baked in. Resolving the composition first, same as the pointer
    /// path already does, must leave the field in exactly the
    /// cancelled, non-composing state the forwarded key then applies to.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_forwarded_key_mid_composition_resolves_it_instead_of_baking_in_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        // A caret-move key winit forwarded despite the live composition.
        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::ArrowLeft), None));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 1, None),
            "the forwarded key must land on the already-cancelled, \
             non-composing field, not on the preedit treated as plain text"
        );

        // A later `Ime::Disabled` — the OS still sends one eventually —
        // must be a harmless no-op now that nothing is composing, not a
        // panic or a second, spurious edit.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");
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
        app.ctrl_held = true;

        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyA), Some("a")));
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
        app.ctrl_held = true;
        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyA), Some("a")));
        app.ctrl_held = false;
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

    /// #317 review round 4 (P2): Ctrl/Cmd+V is exactly the kind of
    /// command-key combination winit can forward even while a
    /// composition is active (same class of bug
    /// `a_forwarded_key_mid_composition_resolves_it_instead_of_baking_in_the_preedit`
    /// covers for a plain caret-move key) — pasting straight over a
    /// live preedit without resolving it first would treat the
    /// uncommitted preedit as ordinary text, permanently baking it in
    /// once the write invalidates `ime_composing`'s own "snapshot
    /// still matches" check.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_mid_composition_resolves_it_instead_of_baking_in_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        let host = Rc::new(RecordingPlatformHost::default());
        *host.paste_result.borrow_mut() = Some(Ok("Z".to_string()));
        app.set_platform_host(Rc::clone(&host) as Rc<dyn mikui_core::platform::PlatformHost>);
        app.ctrl_held = true;

        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            Some(true)
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("abZ".to_string(), 3, None),
            "the paste must land on the already-cancelled, non-composing \
             field — not insert into the preedit treated as plain text"
        );

        // A later `Ime::Disabled` must be a harmless no-op now that
        // nothing is composing, not a panic or a second, spurious edit.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abZ");
    }

    /// #317 review round 4 (P2) — sibling to
    /// `clicking_to_move_the_caret_mid_composition_resolves_it_instead_of_
    /// stranding_the_preedit`, which only covered a plain single click.
    /// A double-click lands on the exact same `TextField` surface and
    /// writes straight into the tree just the same
    /// (`select_word_at_text_field_click`), so it needs the identical
    /// resolve-before-write treatment.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn double_clicking_mid_composition_resolves_it_instead_of_stranding_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);

        assert_eq!(
            app.select_word_at_text_field_click(Some(field), text_rect.origin.x),
            Some(field)
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field).0,
            "ab",
            "the double-click must resolve against the post-cancel value, \
             not the stale composing one"
        );

        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");
    }

    /// #317 review round 4 (P2) — same sibling case as the double-click
    /// test above, for a triple-click (`select_all_at_text_field_click`).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn triple_clicking_mid_composition_resolves_it_instead_of_stranding_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        assert_eq!(app.select_all_at_text_field_click(Some(field)), Some(field));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 2, Some(0)),
            "the triple-click must select-all against the post-cancel \
             value, not the stale composing one"
        );

        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");
    }

    /// #317 review round 5 (P2): a drag update mid-composition had the
    /// identical bug `clicking_to_move_the_caret_mid_composition_resolves_
    /// it_instead_of_stranding_the_preedit` fixed only for the initial
    /// press — a composition that starts *after* the mouse-down seeding
    /// this drag (the field was already focused and composing, or starts
    /// composing while the button stays held) hits
    /// `extend_text_field_drag_selection` on the very next `CursorMoved`,
    /// which wrote straight into the tree too.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_drag_update_mid_composition_resolves_it_instead_of_baking_in_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("abcd"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);

        // The press that seeds the drag — no composition active yet.
        app.text_field_drag = app.begin_text_field_drag(Some(field), text_rect.origin.x);
        assert!(app.text_field_drag.is_some());

        // Composition starts while the button is still held down.
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("Z".into(), Some((1, 1)))));
        assert!(
            text_field_value_caret_anchor(&app, field).0.contains('Z'),
            "sanity: the preedit must actually be live before the drag update"
        );

        // The next `CursorMoved` extends the drag — must resolve the
        // composition first instead of writing a new caret/anchor
        // through a snapshot that still thinks "Zabcd" is ordinary text.
        app.extend_text_field_drag_selection(text_rect.origin.x + text_rect.size.width / 2.0);
        assert_eq!(
            text_field_value_caret_anchor(&app, field).0,
            "abcd",
            "the drag update must land on the already-cancelled, \
             non-composing field, not bake the preedit in as plain text"
        );
        assert!(app.ime_composing.is_none());

        // A later `Ime::Disabled` must be a harmless no-op now that
        // nothing is composing, not a panic or a second, spurious edit.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abcd");
    }

    /// #317 review round 5 (P2): the keyboard handler used to resolve a
    /// live composition before even deciding whether the forwarded key
    /// does anything at all — an unassigned Ctrl-held shortcut (Ctrl+Z,
    /// with no `select_all`/arrow/backspace/delete meaning here) already
    /// correctly no-ops the field, but was still discarding the preedit
    /// as a side effect on the way to that no-op. Fixed by deciding
    /// whether the key is handled first.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_unhandled_forwarded_key_mid_composition_does_not_cancel_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        app.ctrl_held = true;
        assert!(!app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyZ), None));
        assert!(
            app.ime_composing.is_some(),
            "an unhandled Ctrl-held key must leave the live composition untouched"
        );
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        // The composition is still perfectly cancellable afterward — it
        // was never silently invalidated by the no-op key. (This is a
        // real cancel of a still-live composition, so it returns `true`
        // — unlike the no-op `Disabled` the other tests in this module
        // send *after* an earlier call already resolved it.)
        assert!(app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");
    }

    /// #317 review round 5 (P2) — same class as the keyboard case above,
    /// via the separate clipboard-shortcut path: a Ctrl/Cmd+V this
    /// function is about to no-op anyway (no `platform_host` configured)
    /// must not discard a live preedit for nothing.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ctrl_v_with_no_platform_host_mid_composition_does_not_cancel_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        app.ctrl_held = true;
        assert_eq!(
            app.try_clipboard_shortcut(&Key::Character("v".into())),
            None
        );
        assert!(
            app.ime_composing.is_some(),
            "a paste this function can't actually perform must leave the \
             live composition untouched"
        );
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        // A real cancel of a still-live composition — returns `true`,
        // same reasoning as the keyboard sibling test above.
        assert!(app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");
    }

    /// #317 review round 5 (P2), updated rounds 7 and 9: a same-field
    /// click cancels a composition and defers IME re-enabling via
    /// [`WgpuApp::cancel_ime_composition_and_reset_native_session`], but
    /// the OS hasn't acknowledged that reset yet when focus then moves to
    /// a *different* field entirely. `resolve_ime_on_focus_change` finds
    /// nothing of its own left to cancel (the click already did), but
    /// still must re-arm the deferred re-enable for B rather than
    /// leaving it armed for the no-longer-focused A.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_same_field_click_cancel_still_blocks_a_late_commit_after_focus_moves_elsewhere() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        // #317 review round 10: exercise the deferred (non-synchronous)
        // path explicitly, regardless of which OS actually runs this
        // test — see `WgpuApp::ime_disable_is_synchronous`'s own doc.
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // A same-field click cancels the composition right away — before
        // any tick runs — and disables IME, deferring the re-enable.
        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field_a)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        app.begin_text_field_drag(Some(field_a), text_rect.origin.x);
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");
        assert!(!app.ime_allowed);

        // Before the OS ever acknowledges that reset, focus moves to B
        // — the click's own synchronous resolve finds nothing of its
        // own to cancel (A's composition is already gone) but must
        // still re-arm the deferred re-enable for B, not leave it
        // targeting the no-longer-focused A.
        app.handle_text_field_focus_click(Some(field_b));
        assert_eq!(app.ime_drain_ticks_remaining, 2);
        assert!(!app.ime_allowed);

        // The stale commit from A's click-cancelled session must be
        // dropped outright, not land in B just because B is now focused
        // — `ime_allowed` is still `false`, so by winit's own contract
        // nothing legitimate for B could exist yet either.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b).0,
            "yo",
            "a stale commit from A's click-cancelled session must not leak into B"
        );
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");

        // Still dropped with zero ticks elapsed — no guessed deadline to
        // race against.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yo");

        // Only once the deferred re-enable actually resolves does a
        // fresh commit for B land normally.
        drain_ime_enable_ticks(&mut app);
        assert!(app.ime_allowed);
        assert!(app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yoz");
    }

    /// #317 review round 6 (P2) — the review's exact reported sequence,
    /// through the same-field-click entry point: `Disabled → Enabled →
    /// Preedit("") → Commit("stale")`. On Wayland, `Window::
    /// set_ime_allowed` pushes `Ime::Enabled`/`Ime::Disabled` into
    /// winit's event queue *synchronously*, the moment this app calls
    /// it — not as an echo of anything the compositor sent back — and
    /// winit drains that local queue before ever delivering the
    /// compositor's own, separately-arriving stale `Preedit`/`Commit`
    /// from the session this click just cancelled. Clearing the guard
    /// on either `Enabled` or `Disabled` (every round before this one)
    /// therefore cleared it *before* the stale event it exists to
    /// catch ever showed up — this reproduces that exact failure mode
    /// end to end.
    ///
    /// Adversarial self-review finding, same class: this app's own
    /// proactive cancel (`WgpuApp::cancel_composing_in_tree`, called
    /// here via `begin_text_field_drag`) must not be mistaken for a
    /// genuine native IME detachment — `ime_native_disabled` must stay
    /// `false` through it, and the stale-event guard must stay set,
    /// exactly as before this test's own sibling above checks via the
    /// real event path. Before round 6's fix extracted the standalone
    /// helper, this cancel went through `apply_focused_text_field_ime
    /// (Ime::Disabled)` itself, which would have wrongly set `ime_
    /// native_disabled` from a call with no real native disable behind
    /// it at all — permanently, in a no-window harness like this one,
    /// since nothing would ever send the matching real `Ime::Enabled`
    /// needed to clear it again.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_same_field_click_cancel_does_not_mark_the_native_ime_session_as_disabled() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));

        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        app.begin_text_field_drag(Some(field), text_rect.origin.x);

        assert!(
            !app.ime_native_disabled,
            "this app's own proactive cancel is not a real native IME \
             detachment and must not be recorded as one"
        );
        assert!(
            !app.ime_allowed,
            "the cancel must disable IME right away, deferring only the re-enable"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_reviews_exact_stale_commit_sequence_is_still_dropped_after_a_same_field_click_cancel() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        app.begin_text_field_drag(Some(field), text_rect.origin.x);
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");
        assert!(!app.ime_allowed);

        // Winit's own locally-queued echo of the off/on cycle the click
        // above just forced — delivered strictly before anything the
        // compositor itself sends. These never touch `ime_allowed`
        // themselves (see the `Ime::Enabled`/`Ime::Disabled` arms' own
        // doc), so they cannot race ahead of the deferred re-enable.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert!(!app.apply_focused_text_field_ime(Ime::Enabled));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 0, None),
            "winit's own local echo of the reset is not the compositor's \
             real stale event, and must not be mistaken for it"
        );
        assert!(!app.ime_allowed);

        // The compositor's actual, separately-arriving stale session
        // tail — must still be dropped, not inserted at the caret the
        // click above left behind, since `ime_allowed` is still `false`.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("stale".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 0, None),
            "the stale commit must still be dropped even after winit's \
             own Disabled/Enabled pair has already drained"
        );

        // Still dropped with zero ticks elapsed — nothing legitimate for
        // this field could exist yet either.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");

        // Once the deferred re-enable actually resolves, the next
        // genuinely new input lands normally.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "zab");
    }

    /// #317 review round 6 (P2) — the same sequence as the test above,
    /// through the A→B focus-change entry point instead, with B
    /// carrying its own selection the whole time: the stale commit from
    /// A's cancelled session must disturb neither B's value nor its
    /// caret/anchor.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_reviews_exact_stale_commit_sequence_is_still_dropped_after_a_focus_change_and_does_not_disturb_bs_selection(
    ) {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        app.handle_text_field_focus_click(Some(field_b));
        app.on_about_to_wait_tick();
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");

        // B has a selection of its own by the time the stale events
        // arrive — the whole point is that none of this touches it.
        {
            let mut core_ref = app.core.as_ref().unwrap().borrow_mut();
            core_ref
                .tree_mut()
                .set_text_field_value(field_b, "yo", 2, Some(0));
        }
        let b_before = text_field_value_caret_anchor(&app, field_b);
        assert_eq!(b_before, ("yo".to_string(), 2, Some(0)));

        // Winit's own locally-queued echo of the off/on cycle the focus
        // change just forced for B.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert!(!app.apply_focused_text_field_ime(Ime::Enabled));
        assert_eq!(text_field_value_caret_anchor(&app, field_b), b_before);

        // The compositor's actual stale tail from A's cancelled session.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("stale".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b),
            b_before,
            "A's stale commit must not touch B's value, caret, or \
             selection, even after winit's own Disabled/Enabled pair \
             has already drained"
        );
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");

        // Still dropped with `ime_allowed` still `false` — a fresh
        // `Preedit` for B is indistinguishable at the event level from a
        // stale, non-empty `Preedit` from A's own cancelled session, so
        // winit's own contract (no `Preedit`/`Commit` before the next
        // `Enabled`) is what this app leans on, not event content.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_b), b_before);

        // Once the deferred re-enable actually resolves, B's next,
        // genuinely new input lands right away. B's selection covered
        // the whole value, so composing replaces it entirely, same as
        // typing over a selection always does.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "x");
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
        // `delete_focused_text_field_selection_if_unchanged` ever touched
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
        let snapshot_a = focused_text_field_snapshot(&core).expect("field A is focused");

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

    fn text_field_value_caret_anchor(
        app: &WgpuApp,
        field: NodeId,
    ) -> (String, usize, Option<usize>) {
        let core_ref = app.core.as_ref().unwrap().borrow();
        let NodeKind::TextField(f) = &core_ref.tree().get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        (f.value.clone(), f.caret, f.anchor)
    }

    /// #317 review round 9/10 (P2): advance a mid-drain deferred IME
    /// re-enable all the way through to a real `sync_ime_allowed(true)`
    /// call — exactly two `on_about_to_wait_tick` calls, no more, no
    /// fewer (see [`WgpuApp::ime_drain_ticks_remaining`]'s own doc for
    /// why it's exactly two) — rather than the `std::thread::sleep`-free
    /// `checked_sub` backdating round 7/8's time-bounded guard needed; a
    /// tick-based design has nothing to backdate. Callers must have set
    /// `app.ime_disable_is_synchronous = false` first — on the
    /// synchronous path the drain never starts counting down in the
    /// first place, so there is nothing for ticks to resolve.
    #[cfg(not(target_arch = "wasm32"))]
    fn drain_ime_enable_ticks(app: &mut WgpuApp) {
        app.on_about_to_wait_tick();
        app.on_about_to_wait_tick();
        assert_eq!(
            app.ime_drain_ticks_remaining, 0,
            "sanity: two ticks must fully resolve any outstanding deferred re-enable"
        );
    }

    /// #317: the real winit sequence a CJK IME sends for one composed
    /// character — `Preedit("n")`, `Preedit("ni")`, the empty `Preedit`
    /// winit always sends right before a `Commit` (see
    /// `winit::platform_impl::macos::view::WinitView::insert_text`), then
    /// `Commit("你")` — must land as exactly `"你"`, never `"你ni"` or any
    /// other leftover of the intermediate preedit text. Reusing a stale
    /// `TextEditState` with the wrong composing range (the bug this
    /// sequence actually exercises) would insert the new preedit beside
    /// the old one instead of replacing it.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ime_composition_sequence_commits_once_with_no_leftover_preedit() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::TextField::new(""));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("n".to_string(), 1, None)
        );

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("ni".into(), Some((2, 2)))));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ni".to_string(), 2, None),
            "a second Preedit must replace the first preedit's text, not \
             insert beside it"
        );

        // Winit's own empty `Preedit` immediately ahead of `Commit`.
        assert!(app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            (String::new(), 0, None)
        );

        assert!(app.apply_focused_text_field_ime(Ime::Commit("你".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("你".to_string(), "你".len(), None),
            "the committed text must be exactly the final character, with \
             no leftover intermediate preedit text"
        );
    }

    /// #317: an IME that commits directly with no preedit phase at all
    /// (`TextEditState::commit_composing`'s own documented fallback) must
    /// still insert the text at the caret.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ime_commit_with_no_prior_preedit_inserts_at_the_caret() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Commit("X".into())));

        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("abX".to_string(), 3, None)
        );
    }

    /// #317: `Ime::Disabled` while a composition is in progress must
    /// cancel it — removing the uncommitted preedit text entirely, per
    /// `TextEditState::cancel_composing`'s own doc — rather than leaving
    /// it stuck in the field as if it had been committed.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ime_disabled_mid_composition_cancels_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        assert!(app.apply_focused_text_field_ime(Ime::Disabled));

        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 2, None),
            "Disabled mid-composition must cancel the preedit back out, \
             restoring the caret to where composition started"
        );
    }

    /// #317 review round 3 (P2): cancelling a composition that replaced
    /// an active selection must restore that selection in the tree, not
    /// just leave the preedit removed with the selection it replaced
    /// gone. `crate::text_edit::TextEditState` itself already covers
    /// this (`cancelling_a_composition_that_replaced_a_selection_
    /// restores_it` in `mikui-core`); this covers the same case through
    /// the actual `Ime::Preedit`/`Ime::Disabled` handler, proving the
    /// snapshot survives the "still matches" reuse check between the
    /// two events and that the restored anchor actually gets written
    /// back to the tree, not just kept in the local `TextEditState`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ime_disabled_mid_composition_restores_the_selection_it_replaced() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        // Select "ell" (byte range [1, 4)) before composing starts.
        {
            let core = app.core.as_ref().unwrap();
            let mut core_mut = core.borrow_mut();
            core_mut
                .tree_mut()
                .set_text_field_value(field, "hello", 4, Some(1));
        }
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("hello".to_string(), 4, Some(1))
        );

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("x".into(), None)));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "hxo");

        assert!(app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("hello".to_string(), 4, Some(1)),
            "cancelling must restore both the text the selection deleted \
             and the selection itself, in the tree"
        );
    }

    /// #317 review round 3 (P2): on at least some platforms, a
    /// user-cancelled composition (Escape) arrives as nothing but an
    /// empty `Ime::Preedit` — no `Ime::Disabled`/`Ime::Commit` ever
    /// follows. The `Ime::Preedit` arm used to treat an empty preedit
    /// the same as any other `set_composing` call, which only ever
    /// reduced the composing range to zero width and never consulted
    /// `composing_snapshot` — so this exact sequence still lost the
    /// selection the composition had replaced, the same bug
    /// `ime_disabled_mid_composition_restores_the_selection_it_replaced`
    /// covers for the `Ime::Disabled` path.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn empty_preedit_alone_cancels_the_composition_and_restores_the_selection() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        {
            let core = app.core.as_ref().unwrap();
            let mut core_mut = core.borrow_mut();
            core_mut
                .tree_mut()
                .set_text_field_value(field, "hello", 4, Some(1));
        }

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("x".into(), None)));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "hxo");

        // No `Ime::Disabled` ever arrives — just the empty `Preedit` a
        // real Escape-cancel sends on some platforms.
        assert!(app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("hello".to_string(), 4, Some(1)),
            "an empty preedit with nothing following it must restore the \
             selection the composition replaced, same as a real Disabled"
        );
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
    }

    /// #317 review follow-up originally: a mouse click away from the
    /// composing field blurs it (an ordinary `WindowEvent::MouseInput`,
    /// never suppressed during preedit) *before* the OS gets around to
    /// sending the `Ime::Disabled` that disallowing IME on the blur
    /// triggers. Review round 7 (P2) moved that resolution to happen
    /// synchronously, in the click handler itself (`WgpuApp::
    /// resolve_ime_for_current_tree_focus`'s own doc has the full
    /// story), so this test's own premise changed: the click itself now
    /// cancels A's composition immediately, and the following
    /// `Ime::Disabled` — the OS still sends one eventually — finds
    /// nothing left to cancel and must be a harmless no-op, not the
    /// thing that actually does the cancelling anymore.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_blur_click_mid_composition_cancels_the_original_field_synchronously() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // The blur: an ordinary click into the other field — must
        // already cancel A's composition by the time this call
        // returns, not wait for any `Ime::Disabled` at all.
        app.handle_text_field_focus_click(Some(field_b));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(field_b)
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field_a),
            ("ab".to_string(), 2, None),
            "the stale preedit must already be cancelled out of field A, \
             the node the composition actually started on, synchronously \
             with the click — not left for a later Ime::Disabled"
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b).0,
            "yo",
            "field B, never part of this composition, must be untouched"
        );

        // The OS still eventually sends `Ime::Disabled` for the session
        // this click's own synchronous cancel already tore down — a
        // harmless no-op, not a second cancellation.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yo");
    }

    /// #317 review follow-up originally — the real bug the test above
    /// doesn't catch: a `Some(A) -> Some(B)` focus change (a plain
    /// click from one focused `TextField` straight into another, both
    /// ends "a field is focused") never flips `WgpuApp::ime_allowed`'s
    /// own bool at all, so nothing drove `resolve_ime_on_focus_change`
    /// before it existed — the stranded composition in A was only ever
    /// cleaned up if the OS *happened* to deliver a real `Ime::Disabled`
    /// for it, which this exact transition has no reason to produce
    /// (IME never actually turned off). Rewritten twice since: review
    /// round 6 (P2) moved the stale-event release rule off `Ime::Enabled`/
    /// `Ime::Disabled` entirely (both are winit's own synchronous local
    /// echo, not a real OS ack); review round 7 (P2) moved the click
    /// handler's own resolve to be synchronous
    /// (`WgpuApp::resolve_ime_for_current_tree_focus`'s own doc); review
    /// round 9 (P2) replaced rounds 7/8's time-bounded guard with a
    /// deferred-enable split, reworked again in round 10
    /// (`WgpuApp::ime_drain_ticks_remaining`'s own doc) to fix a real bug
    /// in how it was armed — forced onto that path explicitly below,
    /// since it's the only platform group any of this drain applies to
    /// at all — which is why the body below calls `on_about_to_wait_tick`
    /// once, the first of the two ticks the drain actually needs, and
    /// still expects B's own fresh composition to be dropped until the
    /// second one resolves it, not let through immediately.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_click_from_one_composing_field_straight_into_another_does_not_leak_preedit_across_fields()
    {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // The click straight into B — never an `Ime::Disabled` of its
        // own. `on_about_to_wait_tick` is what must notice the focused
        // node changed and resolve A's stranded composition.
        app.handle_text_field_focus_click(Some(field_b));
        app.on_about_to_wait_tick();

        assert_eq!(
            text_field_value_caret_anchor(&app, field_a),
            ("ab".to_string(), 2, None),
            "A's stranded preedit must be cancelled out once focus has \
             moved on to B, even with no real Ime::Disabled event \
             involved at all"
        );

        // #317 review round 9/10 (P2): `ime_allowed` is still `false`
        // here (the re-enable for B is deferred, not immediate — see
        // `WgpuApp::ime_drain_ticks_remaining`'s own doc) — a non-empty
        // `Preedit` arriving before it resolves is dropped by that gate
        // alone, misrouting to neither A nor B, with nothing to guess
        // about how stale it might be.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yo");
        assert_eq!(
            text_field_value_caret_anchor(&app, field_a).0,
            "ab",
            "A must stay exactly as the earlier cancel left it"
        );

        // Once the deferred re-enable actually resolves, a genuinely
        // new composition for B goes through normally, targeting B and
        // leaving A alone.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b).0,
            "yox",
            "the new composition must target B, the actually-focused field"
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field_a).0,
            "ab",
            "A must stay exactly as the earlier cancel left it"
        );
    }

    /// #317 review round 4 (P2) originally — first half of the reported
    /// race: "Focus cleanup runs in `AboutToWait`, so a commit
    /// delivered after the focus change but before that callback still
    /// edits A." That was true back when `WgpuApp::
    /// handle_text_field_focus_click` left IME resolution to the next
    /// `on_about_to_wait_tick`. Review round 7 (P2) found the sharper
    /// bug that gap allowed — a *legitimate* `Ime::Preedit("")` +
    /// `Ime::Commit` pair for A's own, real composition (winit sends
    /// exactly this pair on every commit, not only a cancelled one)
    /// could slip into the same window and land in B instead, since the
    /// tree's focus had already moved — and fixed it by resolving
    /// synchronously, in the click handler itself, closing the window
    /// entirely. This test now proves the *consequence* of that fix: a
    /// commit arriving after the click is **not** "still in A" anymore
    /// — it finds A's composition already finalized, and `ime_allowed`
    /// already `false` (review round 9/10's deferred-enable split —
    /// `WgpuApp::ime_drain_ticks_remaining`'s own doc), so it is dropped
    /// outright rather than landing anywhere at all. B's own content is
    /// never put at risk, which is what actually matters here. Only
    /// meaningful on a platform where disabling is itself async (see
    /// `WgpuApp::ime_disable_is_synchronous`'s own doc) — forced
    /// explicitly below regardless of which OS actually runs this test.
    #[test]
    fn a_commit_delivered_right_after_a_focus_changing_click_is_dropped_not_misrouted() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        // #317 review round 10: a late stale commit for A can only
        // actually arrive on a platform where disabling IME is async —
        // see `WgpuApp::ime_disable_is_synchronous`'s own doc.
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // The click into B now resolves A's composition synchronously,
        // right here — not deferred to the next `on_about_to_wait_tick`.
        app.handle_text_field_focus_click(Some(field_b));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_a).0,
            "ab",
            "A's composition must already be finalized by the time the \
             click handler returns, not left stranded for the tick"
        );

        // The real `Preedit("")` + `Commit` pair winit still delivers
        // for A's own, legitimate composition — now strictly a stale
        // tail of an already-resolved session, dropped by the guard.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("m".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_a).0,
            "ab",
            "the late commit must not land in A — its composition was \
             already finalized by the synchronous resolve"
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b).0,
            "yo",
            "and it must certainly not land in B either"
        );
    }

    /// #317 review round 7 (P2) — the review's own words for why this
    /// matters: a late commit misrouted to the newly focused field "can
    /// replace its selection." Same race as the test above, but B has
    /// an active selection of its own the whole time the stale pair
    /// from A arrives — proving the fix protects more than just B's
    /// text, it protects B's selection state too.
    #[test]
    fn a_commit_delivered_right_after_a_focus_changing_click_does_not_replace_bs_selection() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));

        // B already has a selection before the click lands on it — a
        // separate concern from B's focus itself.
        {
            let mut core_ref = app.core.as_ref().unwrap().borrow_mut();
            core_ref
                .tree_mut()
                .set_text_field_value(field_b, "yo", 2, Some(0));
        }

        app.handle_text_field_focus_click(Some(field_b));
        let b_before = text_field_value_caret_anchor(&app, field_b);
        assert_eq!(b_before, ("yo".to_string(), 2, Some(0)));

        // The real `Preedit("")` + `Commit` pair for A's own, legitimate
        // composition, arriving after the click already resolved it.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("m".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b),
            b_before,
            "A's late commit must not touch B's value, caret, or selection"
        );
    }

    /// #317 review round 7 (P2) adversarial self-review: the three
    /// synchronous call sites
    /// ([`WgpuApp::handle_text_field_focus_click`],
    /// [`WgpuApp::apply_tab_press`], [`WgpuApp::blur_focused_text_field`])
    /// only close the click/Tab/Escape gap report finding 1 describes —
    /// tree focus can also change through paths none of those three
    /// cover: an FFI/embedder `set_focus`, programmatic focus changes
    /// driven from outside this app's own input handling entirely. This
    /// test moves focus the same way one of those would — directly
    /// through `AppTree::focus_text_field`, calling neither
    /// `WgpuApp::handle_text_field_focus_click` nor
    /// `WgpuApp::on_about_to_wait_tick` — and proves
    /// `WgpuApp::apply_focused_text_field_ime`'s own call to
    /// `WgpuApp::resolve_ime_for_current_tree_focus`, right at its top,
    /// is what makes the fix unconditional rather than tied to this
    /// app's own three handlers.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_focus_change_with_no_handler_and_no_tick_still_resolves_before_the_next_ime_event() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // Move tree focus directly, the way an FFI `set_focus` would —
        // neither `handle_text_field_focus_click` nor
        // `on_about_to_wait_tick` runs in between. B already carries a
        // selection of its own.
        {
            let mut core_ref = app.core.as_ref().unwrap().borrow_mut();
            core_ref.tree_mut().focus_text_field(field_b);
            core_ref
                .tree_mut()
                .set_text_field_value(field_b, "yo", 2, Some(0));
        }
        let b_before = text_field_value_caret_anchor(&app, field_b);
        assert_eq!(b_before, ("yo".to_string(), 2, Some(0)));

        // The real `Preedit("")` + `Commit` pair for A's own, legitimate
        // composition — with no handler or tick ever having resolved
        // the focus change, `apply_focused_text_field_ime`'s own call
        // must do it instead, right as this first event arrives.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("m".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_a).0,
            "ab",
            "A's composition must be finalized once this app notices the \
             focus change, even with no handler or tick involved"
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b),
            b_before,
            "and the late commit must not touch B's value, caret, or \
             selection either"
        );
    }

    /// #317 review round 4 (P2) originally — second half of the
    /// reported race: "After the callback cancels A's composition, a
    /// late commit can instead fall back to B because the focus-change
    /// path clears the stale-event guard." Review round 7 (P2) moved
    /// the cancel from the tick into the click handler itself
    /// (`WgpuApp::resolve_ime_for_current_tree_focus`'s own doc has the
    /// full story) — the first `on_about_to_wait_tick` call below is
    /// one of the two ticks review round 9/10's deferred-enable split
    /// (`WgpuApp::ime_drain_ticks_remaining`'s own doc) actually needs
    /// before B's IME re-enables, which is why a subsequent commit for B
    /// below is still dropped until the second tick resolves it. Forced
    /// onto the deferred path explicitly (`WgpuApp::ime_disable_is_synchronous`'s
    /// own doc) since that's the only platform group where any of this
    /// drain even runs.
    #[test]
    fn a_late_commit_after_the_focus_change_tick_lands_on_neither_field() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // The click into B already resolves A's composition
        // synchronously (round 7); the tick call right after is a
        // deliberately redundant no-op, not what does the resolving.
        app.handle_text_field_focus_click(Some(field_b));
        app.on_about_to_wait_tick();
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");

        // A stale commit from A's just-cancelled session, arriving only
        // once the OS gets around to it — after the tick already
        // resolved A's composition and moved on — must not land in B
        // just because B is what's currently focused.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b).0,
            "yo",
            "a stale commit from A's cancelled session must not leak into B"
        );
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");

        // `ime_allowed` is still `false` — the tick above only promoted
        // the deferred re-enable, it didn't resolve it yet — so a
        // commit for B is still dropped too.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yo");

        // Once the deferred re-enable actually resolves, a subsequent,
        // genuinely new commit for B goes through normally.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yoz");
    }

    /// #317 review follow-up: a write to the composing field between two
    /// `Preedit` events (a programmatic `set_text_field_value`, an FFI
    /// `set_value`, …) must not be silently clobbered by resuming a
    /// composing range that no longer matches what's actually in the
    /// tree — the stored state must be dropped, and the next event must
    /// start fresh from the field's new, externally-written content.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_external_write_mid_composition_is_not_clobbered_by_the_next_preedit() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::TextField::new(""));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "n");

        // Something outside the IME path overwrites the field entirely —
        // e.g. an FFI `set_value` call.
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(field, "external", 8, None);

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));

        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("externalx".to_string(), "externalx".len(), None),
            "the next Preedit must build on the externally-written value, \
             not resume a stale composing range that predates it"
        );
    }

    /// #317: `sync_ime_allowed` must call through to the real
    /// `Window::set_ime_allowed` only on an actual change — diffed via
    /// the tracked `ime_allowed` flag, the same discipline
    /// `update_cursor_icon` already uses for the cursor icon. No live
    /// window is needed to exercise the diffing itself.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn sync_ime_allowed_tracks_the_requested_state_idempotently() {
        let mut app = WgpuApp::new(Scene::new(Size::new(100.0, 100.0)));
        assert!(!app.ime_allowed);

        app.sync_ime_allowed(true);
        assert!(app.ime_allowed);

        app.sync_ime_allowed(true);
        assert!(
            app.ime_allowed,
            "a repeat call with the same value is a no-op"
        );

        app.sync_ime_allowed(false);
        assert!(!app.ime_allowed);
    }

    /// #317 review round 4 (P2): on Wayland, disabling text input
    /// clears the compositor's own idea of the IME cursor rectangle —
    /// `WgpuApp::update_ime_cursor_area`'s cache has no way to know
    /// that happened on its own, so a disable must invalidate it
    /// outright. Without this, re-enabling for a field that never
    /// moved would compute the same `(position, size)` as before, see
    /// no change against the stale cache, and skip resending a
    /// rectangle the compositor no longer actually has.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn sync_ime_allowed_invalidates_the_cursor_area_cache_on_a_real_disable() {
        let mut app = WgpuApp::new(Scene::new(Size::new(100.0, 100.0)));

        app.sync_ime_allowed(true);
        app.ime_cursor_area = Some((
            winit::dpi::PhysicalPosition::new(4.0, 8.0),
            winit::dpi::PhysicalSize::new(16, 20),
        ));

        // A repeat call with the same value is a no-op — must not
        // invalidate a cache that's still perfectly valid.
        app.sync_ime_allowed(true);
        assert!(app.ime_cursor_area.is_some());

        app.sync_ime_allowed(false);
        assert_eq!(
            app.ime_cursor_area, None,
            "an actual disable must invalidate the cursor-area cache"
        );
    }

    /// #317 review round 4 (P2): sibling to the cache-invalidation test
    /// above — winit's own `Ime::Enabled` doc says to "start performing
    /// IME related requests like `Window::set_ime_cursor_area`" right
    /// then, rather than waiting for the next `on_about_to_wait_tick`.
    /// Proves `apply_focused_text_field_ime(Ime::Enabled)` actually
    /// resends it immediately: the cache (invalidated to `None` by the
    /// disable this re-enable follows) must already hold the focused
    /// field's real rect by the time this call returns, not just
    /// whenever the next tick happens to run.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ime_enabled_resends_the_cursor_area_immediately() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        app.rebuild_scene_from_tree();

        app.sync_ime_allowed(true);
        app.update_ime_cursor_area();
        assert!(app.ime_cursor_area.is_some());

        // The disable/re-enable cycle a reset forces — invalidates the
        // cache, same as the test above.
        app.sync_ime_allowed(false);
        assert_eq!(app.ime_cursor_area, None);

        assert!(!app.apply_focused_text_field_ime(Ime::Enabled));
        assert!(
            app.ime_cursor_area.is_some(),
            "Ime::Enabled must resend the cursor area right away, not \
             leave the cache empty until the next tick"
        );
    }

    /// #317 review round 5 (P2): sibling to the two tests above, for a
    /// real `Ime::Disabled`/`Ime::Enabled` pair this app never asked for
    /// at all — winit disables and re-enables text input on its own as
    /// the window's native surface loses and regains OS focus (switching
    /// away to another app and back), with neither
    /// [`WgpuApp::sync_ime_allowed`] nor
    /// [`WgpuApp::cancel_ime_composition_and_reset_native_session`]
    /// ever called for it. Round 4's cache invalidation lived only in
    /// `sync_ime_allowed`, which this path never touches — this test
    /// drives `apply_focused_text_field_ime` directly with the raw
    /// `Disabled`/`Enabled` pair, bypassing both helpers, to prove the
    /// cache is invalidated by the real event itself too.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_native_disable_enable_cycle_outside_any_reset_this_app_initiated_still_resends_the_cursor_area(
    ) {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        app.rebuild_scene_from_tree();
        app.update_ime_cursor_area();
        assert!(app.ime_cursor_area.is_some());

        // The field never moved and nothing about this app's own state
        // changed — exactly winit's native window-focus-lifecycle
        // disable, not anything `sync_ime_allowed`/`cancel_ime_
        // composition_and_reset_native_session` drove.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(
            app.ime_cursor_area, None,
            "a real Ime::Disabled must invalidate the cache on its own, \
             even when nothing in this app triggered the disable"
        );

        assert!(!app.apply_focused_text_field_ime(Ime::Enabled));
        assert!(
            app.ime_cursor_area.is_some(),
            "the following Ime::Enabled must resend the rectangle rather \
             than finding a stale cache that looks unchanged"
        );
    }

    /// #317 review round 6 (P2): the sibling test above proves
    /// `Ime::Disabled` invalidates the cache; this one proves an idle
    /// tick in between a real `Disabled` and the matching `Enabled`
    /// must not *repopulate* it. On Wayland, `TextInputEvent::Leave`
    /// detaches the compositor's text-input object — any
    /// `Window::set_ime_cursor_area` call made before the matching
    /// `Enter` goes nowhere (`ime_native_disabled`'s own doc) — but the
    /// field the review's repro describes never moved at all, so
    /// without gating `WgpuApp::update_ime_cursor_area` on that,
    /// `on_about_to_wait_tick`'s own unconditional call would compute
    /// the exact same `(position, size)` as before, happily cache it as
    /// "sent", and then the real `Ime::Enabled` — seeing a cache that
    /// already "matches" — would skip resending the one rectangle the
    /// compositor actually needs.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_idle_tick_between_a_native_disable_and_enable_does_not_repopulate_the_cursor_area_cache()
    {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        app.rebuild_scene_from_tree();
        app.update_ime_cursor_area();
        assert!(app.ime_cursor_area.is_some());

        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(app.ime_cursor_area, None);

        // The field stays focused and in the exact same place — nothing
        // about the tick's own `update_ime_cursor_area` call should see
        // any reason to do anything while natively detached.
        app.on_about_to_wait_tick();
        assert_eq!(
            app.ime_cursor_area, None,
            "an idle tick while the native session is detached must not \
             repopulate the cache with a rectangle that never actually \
             reached the compositor"
        );

        assert!(!app.apply_focused_text_field_ime(Ime::Enabled));
        assert!(
            app.ime_cursor_area.is_some(),
            "Ime::Enabled must still resend the rectangle for real, not \
             find a cache the idle tick already (wrongly) populated"
        );
    }

    /// #317 review round 2 (P2): clicking to move the caret inside a
    /// field that's still composing must resolve the composition first
    /// — before this fix, `begin_text_field_drag`'s caret write
    /// invalidated `ime_composing`'s "snapshot still matches" check with
    /// no resolution happening at all, so a later `Ime::Disabled` found
    /// nothing reusable to cancel and the uncommitted preedit text
    /// ("abn") stayed permanently baked into the field. Reproduces the
    /// review's exact repro: `"ab"` → preedit `"n"` → click at the
    /// field's own start (caret 0) → `Ime::Disabled` → must land back on
    /// `"ab"`, not `"abn"`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn clicking_to_move_the_caret_mid_composition_resolves_it_instead_of_stranding_the_preedit() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);

        let drag = app.begin_text_field_drag(Some(field), text_rect.origin.x);
        assert_eq!(
            drag,
            Some((field, 0)),
            "the click must resolve against the post-cancel value, not \
             the stale composing one"
        );
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 0, None),
            "resolving the composition on click must cancel the preedit, \
             not merely lose track of it"
        );

        // A later `Ime::Disabled` — the OS still sends one eventually —
        // must be a harmless no-op now that nothing is composing.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");
    }

    /// #317 review round 3 (P2) — sibling to the test above, which only
    /// covered a late `Ime::Disabled` arriving after the click. A late
    /// `Ime::Commit` from the stale session the click just cancelled
    /// must not land either, even though nothing is tracked in
    /// `ime_composing` to resolve it against (`apply_focused_text_field_ime`
    /// would otherwise fall back to whatever's currently focused — the
    /// same field, at its new, post-click caret). Also proves the
    /// deferred re-enable this relies on (review round 9/10 —
    /// `WgpuApp::ime_drain_ticks_remaining`'s own doc) doesn't wedge the
    /// field forever: once it actually resolves, a genuinely new commit goes
    /// through normally — not because the OS's own `Ime::Enabled`
    /// acknowledged anything (round 6 already established it never
    /// does), and not because dropping the stale commit resolved
    /// anything either.
    #[test]
    fn clicking_mid_composition_drops_a_late_commit_from_the_cancelled_session() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        app.begin_text_field_drag(Some(field), text_rect.origin.x);
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 0, None)
        );

        // A late commit from the session the click above just cancelled
        // must be dropped outright — not inserted at the new caret.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("zz".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("ab".to_string(), 0, None),
            "a stale commit from the cancelled session must not reach the field"
        );

        // The off/on cycle `cancel_ime_composition_and_reset_native_session`
        // forced still eventually delivers this pair for real — exercised
        // here to prove it's harmless and does not touch the deferred
        // re-enable either way (round 6 already established `Enabled`/
        // `Disabled` never did). A commit before the re-enable resolves
        // stays dropped.
        assert!(!app.apply_focused_text_field_ime(Ime::Disabled));
        assert!(!app.apply_focused_text_field_ime(Ime::Enabled));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("y".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "ab");

        // Only once the deferred re-enable actually resolves does a
        // genuinely new commit go through normally.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Commit("y".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field),
            ("yab".to_string(), 1, None),
            "a real commit once IME has re-enabled must not be dropped"
        );
    }

    /// #317 review round 7 (P2), finding 2, second half: "an in-flight
    /// nonempty preedit from the cancelled Wayland session clears the
    /// guard, allowing that session's subsequent commit through."
    /// Round 6's release rule treated *any* non-empty `Preedit` arriving
    /// while the guard was set as proof of a genuinely new composition,
    /// reasoning that nothing this app's own reset could produce ever
    /// carries real composed text. That reasoning missed a real shape
    /// winit's own Wayland `TextInputEvent::Done` handler can emit: a
    /// *bare* non-empty `Preedit`, with no empty one first and no
    /// `Commit` at all, whenever the compositor's own pending state at
    /// `Done` time was "a preedit update, nothing committed yet" — which
    /// is exactly what a leftover, in-flight update from the very
    /// session just cancelled looks like if the compositor had already
    /// queued it before processing this app's own disable/commit
    /// request. Round 6's rule would have cleared the guard here and let
    /// the stale session's own subsequent `Commit` through, landing in
    /// B. Review round 9/10's `ime_allowed`-gated drop
    /// (`WgpuApp::ime_drain_ticks_remaining`'s own doc) drops the
    /// `Preedit` too, for the same reason it drops everything else
    /// before the deferred re-enable resolves — no event content is
    /// ever consulted.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_stale_non_empty_preedit_from_the_cancelled_session_does_not_release_the_guard() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // The click into B already cancels A's composition and extends
        // the guard synchronously.
        app.handle_text_field_focus_click(Some(field_b));
        {
            let mut core_ref = app.core.as_ref().unwrap().borrow_mut();
            core_ref
                .tree_mut()
                .set_text_field_value(field_b, "yo", 2, Some(0));
        }
        let b_before = text_field_value_caret_anchor(&app, field_b);
        assert_eq!(b_before, ("yo".to_string(), 2, Some(0)));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");
        assert!(!app.ime_allowed);

        // A's cancelled session's own leftover, non-empty `Preedit` —
        // no empty one first, no `Commit` either, the exact bare shape
        // winit emits for "a preedit update, nothing committed yet."
        // Must not be mistaken for a genuinely new composition on B.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit("ni".into(), Some((2, 2)))));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b),
            b_before,
            "the stale, non-empty preedit must not land in B"
        );
        assert!(
            app.ime_composing.is_none(),
            "a dropped preedit must never establish a composition, or a \
             following commit would have something to target"
        );

        // The same stale session's eventual, matching tail — must still
        // be dropped, not let through just because the preedit above
        // was non-empty.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("你".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b),
            b_before,
            "the stale session's commit must not land in B either"
        );

        // Once the deferred re-enable actually resolves, a fresh
        // composition for B works normally.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "x");
    }

    /// #317 review round 7 (P2), finding 2, first half: "if cancellation
    /// produces no trailing event, the first legitimate commit without a
    /// nonempty preedit is discarded." Some input methods commit plain
    /// characters as a bare `Commit` with no preceding `Preedit` at all
    /// — the very next character the user types this way, before the
    /// deferred re-enable (review round 9/10 —
    /// `WgpuApp::ime_drain_ticks_remaining`'s own doc) actually resolves,
    /// is dropped rather than any stale event being let through. This is
    /// the one real cost the `ime_allowed` gate pays on a platform where
    /// disabling is async, in exchange for never dropping input once
    /// IME has genuinely re-enabled; forced onto that path explicitly
    /// since it is the only group that pays it at all (round 10, finding
    /// 2 — `WgpuApp::ime_disable_is_synchronous`'s own doc).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_bare_commit_with_no_trailing_event_is_dropped_until_the_deferred_reenable_resolves() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::TextField::new(""));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "n");

        // A same-field click cancels the composition and disables IME,
        // deferring the re-enable — no trailing stale event of any kind
        // follows it.
        app.rebuild_scene_from_tree();
        let field_rect = app
            .hit_tests
            .iter()
            .find(|h| h.node == field)
            .expect("the field is hit-testable once rebuilt")
            .rect;
        let text_rect = field_rect.inset(app.theme.input(true).padding);
        app.begin_text_field_drag(Some(field), text_rect.origin.x);
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "");
        assert!(!app.ime_allowed);

        // The documented residual: a bare `Commit`, with no preceding
        // `Preedit` at all, before the re-enable resolves — dropped
        // deliberately, not inserted.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("、".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field).0,
            "",
            "a bare commit before the deferred re-enable resolves is dropped, by design"
        );

        // Once the deferred re-enable actually resolves, the same shape
        // lands normally.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Commit("、".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "、");
    }

    /// #317 review round 9 (P2), narrowed by round 10, finding 2: this
    /// app's own `WgpuApp::apply_focused_text_field_key` never reads
    /// `ime_allowed` at all (`WgpuApp::sync_ime_allowed`'s own doc:
    /// disallowing IME only suppresses winit's own `KeyboardInput`
    /// suppression *during a preedit*, it does not suppress
    /// `KeyboardInput` itself), so a plain `KeyboardInput` event this
    /// app actually receives for B lands immediately even while B's own
    /// IME re-enable is still pending. **This is not the same claim as
    /// "no keystroke typed during the deferred window is ever harmed"**
    /// — round 10, finding 2 found a real platform-level gap in that
    /// stronger claim: on macOS specifically, a keystroke that *should*
    /// have started a new IME composition never reaches this app as an
    /// `Ime::Preedit` at all while `ime_allowed` is `false` — it is
    /// rerouted to plain `KeyboardInput` *by AppKit itself*, before
    /// winit ever hands it to this app, and lands as literal raw text
    /// instead of a composition. See
    /// `WgpuApp::ime_disable_is_synchronous`'s own doc for why that
    /// platform is in the immediate-re-enable group now specifically to
    /// avoid ever opening this window at all, rather than this app
    /// somehow telling the two kinds of `KeyboardInput` apart after the
    /// fact. What this test actually proves, forced explicitly onto the
    /// deferred path, is narrower and still true there: an *already-
    /// literal* keystroke is never additionally held up by the gate
    /// meant for `Preedit`/`Commit`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ordinary_keystrokes_are_never_dropped_while_the_ime_reenable_is_deferred() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));

        app.handle_text_field_focus_click(Some(field_b));
        assert!(
            !app.ime_allowed,
            "the re-enable for B must still be deferred at this point"
        );

        assert!(app.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyX), Some("x")));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b).0,
            "yox",
            "an ordinary keystroke for B must land immediately, even \
             while B's own IME re-enable is still deferred"
        );
    }

    /// #317 review round 9/10 (P2): pins the exact tick count
    /// [`WgpuApp::ime_drain_ticks_remaining`]'s own doc argues for — two
    /// ticks to count down from, not one, which would resolve the
    /// re-enable in the same flushed batch as `disable()`, exactly what
    /// this design exists to avoid. Only meaningful on a platform where
    /// the drain runs at all, so forced there explicitly.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_deferred_reenable_takes_exactly_two_ticks_not_one() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        app.handle_text_field_focus_click(Some(field_b));
        assert!(!app.ime_allowed, "sanity: the re-enable starts deferred");
        assert_eq!(app.ime_drain_ticks_remaining, 2);

        app.on_about_to_wait_tick();
        assert!(
            !app.ime_allowed,
            "the first tick must only count the drain down, not resolve \
             it — resolving here would flush enable() in the same batch \
             as disable(), exactly what this design exists to avoid"
        );
        assert_eq!(app.ime_drain_ticks_remaining, 1);

        app.on_about_to_wait_tick();
        assert!(
            app.ime_allowed,
            "the second tick must actually resolve the re-enable, once \
             the drain reaches zero"
        );
        assert_eq!(app.ime_drain_ticks_remaining, 0);
    }

    /// #317 review round 8 (P2), finding 2: "a commit-only IME can
    /// bypass the guard altogether. If A has a commit in flight without
    /// a preceding nonempty preedit, switching to B leaves
    /// `ime_composing` empty and never arms the guard." Round 5/7's
    /// `resolve_ime_on_focus_change` only extended the guard when
    /// `ime_composing` actually named a node to cancel — but a
    /// commit-only input method can run its *entire* native session
    /// without ever sending a visible, non-empty `Ime::Preedit`, so
    /// `ime_composing` stays `None` throughout even though the native
    /// text-input object was genuinely live. This test moves focus away
    /// from A with *no* `Ime::Preedit` for A ever having been sent at
    /// all — reproducing exactly that shape — and proves IME is still
    /// disabled by the focus change itself, not by anything
    /// `ime_composing` tracked.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_commit_only_session_with_no_visible_preedit_still_arms_the_guard_on_focus_change() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };

        // A is focused, but never receives any `Ime::Preedit` at all —
        // `ime_composing` never gets populated, exactly the commit-only
        // shape the review describes.
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.ime_composing.is_none());

        // The click into B — B already has a selection of its own.
        app.handle_text_field_focus_click(Some(field_b));
        {
            let mut core_ref = app.core.as_ref().unwrap().borrow_mut();
            core_ref
                .tree_mut()
                .set_text_field_value(field_b, "yo", 2, Some(0));
        }
        let b_before = text_field_value_caret_anchor(&app, field_b);
        assert_eq!(b_before, ("yo".to_string(), 2, Some(0)));
        assert!(
            !app.ime_allowed,
            "IME must be disabled by the focus change itself, even \
             though ime_composing was never populated for A"
        );

        // A's commit-only native session's trailing tail — must not
        // land in B just because B is now focused.
        assert!(!app.apply_focused_text_field_ime(Ime::Preedit(String::new(), None)));
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("stale".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b),
            b_before,
            "A's stale commit-only tail must not touch B's value, caret, \
             or selection"
        );
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "ab");

        // Once the deferred re-enable actually resolves, a fresh
        // composition for B works normally. B's selection covered the
        // whole value, so the commit replaces it entirely, same as
        // typing over a selection always does.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "z");
    }

    /// #317 review round 8 (P2), finding 2, sibling check: moving focus
    /// *into* the very first focused field — nothing was focused a
    /// moment ago — must not defer the re-enable at all. There is no old
    /// native session to drain, so a brand new composition on the first
    /// field a user ever focuses must not be penalized for a
    /// cancellation that never happened.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn focusing_the_first_field_with_nothing_focused_before_it_enables_ime_right_away() {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::TextField::new(""));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        assert!(
            app.ime_allowed,
            "nothing was focused before this click, so there is no \
             old session to drain — IME must be allowed right away"
        );
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "n");
    }

    /// #317 review round 10, finding 1 — the review's own words: "focusing
    /// B after blurring A re-enables IME immediately and clears the
    /// pending reset." Round 9's `arm_ime_enable` was keyed to a specific
    /// target `NodeId`, and blurring A to focus *nothing* reset it to
    /// `None` outright, reasoning that "no target to re-enable for" meant
    /// "nothing left to protect against." It didn't: the `disable()` blur
    /// issued for A is exactly as async as any other, and a stale tail
    /// from A's session can still be in flight when B is focused only a
    /// moment later — rearming for B at that point must still wait out
    /// whatever drain A's own disable already started, not treat B's
    /// focus as if it were the very first field anyone ever focused. See
    /// [`WgpuApp::ime_drain_ticks_remaining`]'s own doc for the fix
    /// (tracking a tick countdown, not a specific pending target) and
    /// [`WgpuApp::focusing_the_first_field_with_nothing_focused_before_it_enables_ime_right_away`]
    /// for the *genuine* nothing-to-protect case this must not be
    /// confused with.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_blur_then_quick_refocus_still_defers_the_reenable() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_a).0, "abn");

        // Blur A to nothing focused at all — not a direct A -> B switch.
        assert!(app.blur_focused_text_field());
        assert!(!app.ime_allowed);
        assert_eq!(
            app.ime_drain_ticks_remaining, 2,
            "the blur's own disable must start draining even though \
             nothing is focused to re-enable for yet"
        );

        // B is focused only a moment later — before any tick has run —
        // the exact sequence the review reported as re-enabling right
        // away and clearing the pending reset.
        app.handle_text_field_focus_click(Some(field_b));
        assert!(
            !app.ime_allowed,
            "B must not be enabled immediately just because focus passed \
             through None on the way — A's drain was never allowed to \
             finish"
        );
        assert_eq!(
            app.ime_drain_ticks_remaining, 2,
            "B's own focus click must inherit A's already-started drain, \
             not reset it, and must not be treated as having nothing to \
             protect against"
        );

        // A's stale tail must still be dropped, not land in B.
        assert!(!app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yo");

        // Once the inherited drain actually finishes, B's own input
        // lands normally.
        drain_ime_enable_ticks(&mut app);
        assert!(app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yoz");
    }

    /// #317 review round 10, finding 2 — confirmed by reading winit
    /// 0.30.13's own macOS/Windows backends (see
    /// [`WgpuApp::ime_disable_is_synchronous`]'s own doc for the exact
    /// source citations): disabling IME on those platforms is already
    /// synchronous, so round 9's unconditional deferred re-enable bought
    /// nothing there while actively breaking brand-new IME composition
    /// attempts during the deferral window (AppKit's `keyDown:` skips
    /// `interpretKeyEvents` whenever `ime_allowed` is `false`, routing
    /// the raw keystroke as plain `KeyboardInput` instead). This test
    /// pins the fix: on that platform group, a field-to-field switch
    /// re-enables immediately, with zero ticks and zero drain.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_synchronous_platform_reenables_immediately_with_no_drain() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = true;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));

        app.handle_text_field_focus_click(Some(field_b));
        assert!(
            app.ime_allowed,
            "a synchronous platform's own disable already fully settles \
             before this call returns, so the matching re-enable has \
             nothing left to wait for"
        );
        assert_eq!(app.ime_drain_ticks_remaining, 0);

        // A brand-new composition for B must work immediately — no
        // deferral window for it to be misrouted into raw keystrokes
        // during, on this platform group.
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field_b).0, "yox");
    }

    /// #317 review round 9/10: the one residual this design does not
    /// claim to fix, pinned precisely rather than asserted away (review
    /// round 10's own instruction: "record the choice ... with the
    /// source citation," not a quiet heuristic). On the deferred
    /// (non-synchronous) platform group, once the drain actually
    /// resolves and B is re-enabled, this app has no way left to tell a
    /// *genuinely new* event for B apart from a *stale* one the
    /// compositor only now got around to delivering for A's old session
    /// — `WgpuApp::ime_composing` has long since moved on, and winit's
    /// own Wayland `TextInputEvent::Done` handler does not itself gate
    /// on `WindowState::ime_allowed()` before translating pending state
    /// into a public event (`WgpuApp::ime_drain_ticks_remaining`'s own
    /// doc has the exact pinned source). This is not a bug this app can
    /// fix from its own side of winit's public API — see that doc for
    /// why — so this test documents the actual guarantee (everything
    /// before the drain resolves is dropped unconditionally) without
    /// overclaiming anything about what happens after.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_commit_arriving_after_the_drain_resolves_is_treated_as_fresh_input_for_whichever_field_is_now_focused(
    ) {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"))
            .child(mikui_core::components::TextField::new("yo"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        app.ime_disable_is_synchronous = false;
        let root = app.core.as_ref().unwrap().borrow().tree().root();
        let (field_a, field_b) = {
            let core_ref = app.core.as_ref().unwrap().borrow();
            let children = &core_ref.tree().get(root).unwrap().children;
            (children[0], children[1])
        };
        app.handle_text_field_focus_click(Some(field_a));
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        app.handle_text_field_focus_click(Some(field_b));

        // The drain fully resolves — B is now genuinely re-enabled.
        drain_ime_enable_ticks(&mut app);
        assert!(app.ime_allowed);

        // A commit this app can no longer distinguish from B's own fresh
        // input — by construction, not by a missed check — lands in B.
        // This is the documented residual, not a regression: everything
        // *before* this point was dropped unconditionally (every other
        // test in this module proves that half).
        assert!(app.apply_focused_text_field_ime(Ime::Commit("z".into())));
        assert_eq!(
            text_field_value_caret_anchor(&app, field_b).0,
            "yoz",
            "once re-enabled, this app treats any Preedit/Commit as \
             belonging to whichever field is now focused — the gap \
             winit's own Wayland Done handler leaves open, documented \
             here rather than silently relied upon"
        );
    }

    /// #317 review round 2 (P2): `render_text_field` must not keep
    /// painting a stale `ime_composing` snapshot once the tree's value
    /// no longer matches it — an external write mid-composition (a
    /// programmatic `set_text_field_value`, an FFI `set_value`) must be
    /// visible on the very next rebuild, not only once another real IME
    /// event happens to arrive and refresh/drop `ime_composing` itself.
    /// Reproduces the review's exact repro: preedit `"n"` into `"ab"`,
    /// then an external write to `"external"`, then rebuild — must paint
    /// `"external"`, not the stale `"abn"`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_external_write_mid_composition_is_painted_on_the_very_next_rebuild() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        assert_eq!(text_field_value_caret_anchor(&app, field).0, "abn");

        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(field, "external", 8, None);

        app.rebuild_scene_from_tree();
        let has_stale_text = app.scene().primitives.iter().any(
            |p| matches!(p, crate::types::Primitive::Text(text) if text.content.contains("abn")),
        );
        assert!(
            !has_stale_text,
            "a rebuild right after an external write mid-composition must \
             never paint the stale composing text"
        );
        let has_external_text = app.scene().primitives.iter().any(
            |p| matches!(p, crate::types::Primitive::Text(text) if text.content.contains("external")),
        );
        assert!(
            has_external_text,
            "the rebuild must paint the tree's real, current value instead"
        );
    }

    /// #317 review follow-up: the composing underline must actually reach
    /// `WgpuApp::scene` through the real `rebuild_scene_from_tree` path —
    /// `crate::components::text_field_editable`'s own
    /// `text_field_editable_draws_composing_underline` test already covers
    /// that primitive in isolation given a `TextEditState` with
    /// `composing` populated; this is the proof the walk itself actually
    /// hands `render_text_field` the *stored* `WgpuApp::ime_composing`
    /// state end to end — not a `TextEditState` rebuilt fresh from
    /// `TextFieldProps` (which has no `composing` field at all, so would
    /// always paint `composing: None`).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_ime_preedit_rebuilds_the_scene_with_a_composing_underline() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        // The underline quad is 1px tall; the caret bar and the field's
        // own box fill are both much taller than that — a cheap, reliable
        // way to isolate it without needing a fill-color match (the
        // underline and the caret bar both paint with `style.caret_color`,
        // see `crate::components::text_field_editable`).
        let has_thin_quad = |app: &WgpuApp| {
            app.scene()
                .primitives
                .iter()
                .any(|p| matches!(p, crate::types::Primitive::Quad(q) if q.rect.size.height <= 1.5))
        };

        app.rebuild_scene_from_tree();
        assert!(
            !has_thin_quad(&app),
            "no composing underline before any IME event at all"
        );

        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        app.rebuild_scene_from_tree();
        assert!(
            has_thin_quad(&app),
            "an in-progress composition must paint the underline \
             `text_field_editable` already knows how to draw"
        );

        assert!(app.apply_focused_text_field_ime(Ime::Commit("n".into())));
        app.rebuild_scene_from_tree();
        assert!(
            !has_thin_quad(&app),
            "a committed composition must not leave the underline behind"
        );
    }

    /// #317 review round 9 (P2), finding 2: `winit::event::Ime::Preedit`'s
    /// own doc — `Preedit(text, None)` means "the cursor should be
    /// hidden" — must actually suppress the caret bar through the real
    /// `rebuild_scene_from_tree` path, not just at the
    /// `TextEditState::composing_cursor_hidden` level
    /// (`headless::text_edit::tests::set_composing_cursor_hidden_*`
    /// already cover that in isolation). The caret bar and the
    /// composing underline both paint with `style.caret_color`
    /// (`crate::components::text_field_editable`'s own doc), so this
    /// distinguishes them by aspect ratio instead: the underline is wide
    /// and 1px *tall*; the caret bar is 1px *wide* and as tall as the
    /// text row.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_ime_preedit_with_a_hidden_cursor_paints_no_caret_bar() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("ab"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));

        let has_caret_bar = |app: &WgpuApp| {
            app.scene().primitives.iter().any(|p| {
                matches!(p, crate::types::Primitive::Quad(q) if q.rect.size.width <= 1.5 && q.rect.size.height > 1.5)
            })
        };

        // A normal, visible composing cursor still paints the caret bar
        // — the control this test's own absence-of-it check is only
        // meaningful against.
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("n".into(), Some((1, 1)))));
        app.rebuild_scene_from_tree();
        assert!(
            has_caret_bar(&app),
            "sanity: a visible composing cursor must paint the caret bar"
        );

        // `None` — winit's own "hide the cursor" signal — must suppress
        // it, not leave it blinking through its normal on/off phase.
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("候補".into(), None)));
        app.rebuild_scene_from_tree();
        assert!(
            !has_caret_bar(&app),
            "a hidden composing cursor must paint no caret bar at all"
        );

        // A later update with an explicit position must restore it.
        assert!(app.apply_focused_text_field_ime(Ime::Preedit("候補2".into(), Some((6, 6)))));
        app.rebuild_scene_from_tree();
        assert!(
            has_caret_bar(&app),
            "an explicit cursor position in a later preedit update must \
             un-hide the caret bar again"
        );
    }

    /// #317: the user-reported bug this PR fixes, exercised through the
    /// real `WgpuApp` focus-change path (not `AppTree::blur_text_field`
    /// called directly, the way `walker`'s own
    /// `text_field_selection_highlight_only_renders_while_focused` test
    /// does) — selecting text, then actually tabbing away via
    /// `WgpuApp::apply_tab_press`, must visually clear the highlight.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn tabbing_away_from_a_text_field_clears_its_selection_highlight_in_the_real_app() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello"))
            .child(mikui_core::components::TextField::new("world"));
        let registry = WgpuRendererRegistry::with_defaults();
        let mut app = WgpuApp::with_app_tree(core, registry);
        let field = text_field_node(&app);
        app.handle_text_field_focus_click(Some(field));
        // A real click also syncs the keyboard Tab-focus cycle's own
        // pointer, not just the tree's `focused_text_field` — without
        // this, `apply_tab_press(false)` below starts from
        // `self.focused_node == None` and lands back on `field` itself
        // (the first entry in `focus_order`) instead of advancing past
        // it, since nothing told it `field` was already the Tab cycle's
        // current position.
        app.sync_focused_node_on_click(Some(field));
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(field, "hello", 0, Some(3));

        let theme = crate::theme::WgpuTheme::default();
        let has_selection_highlight = |app: &WgpuApp| {
            app.scene().primitives.iter().any(|p| {
                matches!(p, crate::types::Primitive::Quad(q) if q.fill == theme.input(true).selection_fill)
            })
        };

        app.rebuild_scene_from_tree();
        assert!(
            has_selection_highlight(&app),
            "a focused field with an active selection must paint the highlight"
        );

        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        assert!(
            !has_selection_highlight(&app),
            "tabbing away must clear the rendered highlight, even though \
             the selection itself survives internally"
        );
    }
}
