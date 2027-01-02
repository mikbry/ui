//! A window of winit as the neutral [`HostWindow`].

use std::any::Any;
use std::sync::Arc;

use mikui_core::platform::window_event::{PhysicalPosition, PhysicalSize, Theme};
use mikui_core::platform::{CursorKind, HostWindow};
use winit::window::{CursorIcon, ImePurpose, Window, WindowAttributes};

use crate::winit_events;

/// The window, shared with the renderer that draws in it.
#[derive(Clone, Debug)]
pub struct WinitWindow(Arc<Window>);

impl WinitWindow {
    pub fn new(window: Arc<Window>) -> Self {
        Self(window)
    }

    /// winit's own window.
    pub fn window(&self) -> &Arc<Window> {
        &self.0
    }
}

impl HostWindow for WinitWindow {
    fn inner_size(&self) -> PhysicalSize<u32> {
        winit_events::physical_size(self.0.inner_size())
    }

    fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }

    fn theme(&self) -> Option<Theme> {
        self.0.theme().map(winit_events::theme)
    }

    fn has_focus(&self) -> bool {
        self.0.has_focus()
    }

    fn request_redraw(&self) {
        self.0.request_redraw();
    }

    fn set_cursor(&self, cursor: CursorKind) {
        self.0.set_cursor(match cursor {
            CursorKind::Pointer => CursorIcon::Pointer,
            CursorKind::Text => CursorIcon::Text,
            _ => CursorIcon::Default,
        });
    }

    fn set_ime_allowed(&self, allowed: bool) {
        self.0.set_ime_allowed(allowed);
        #[cfg(target_os = "macos")]
        if !allowed {
            crate::macos_ime::discard_marked_text(&self.0);
        }
        #[cfg(target_os = "linux")]
        if !allowed {
            crate::wayland_ime::finish_session(&self.0);
        }
    }

    fn set_ime_cursor_area(&self, position: PhysicalPosition<f64>, size: PhysicalSize<f64>) {
        self.0.set_ime_cursor_area(
            winit::dpi::PhysicalPosition::new(position.x, position.y),
            winit::dpi::PhysicalSize::new(size.width, size.height),
        );
    }

    fn set_ime_password(&self, password: bool) {
        self.0.set_ime_purpose(if password {
            ImePurpose::Password
        } else {
            ImePurpose::Normal
        });
    }

    #[cfg(target_os = "linux")]
    fn ime_system(&self) -> Option<&'static str> {
        Some(if crate::wayland_ime::is_wayland(&self.0) {
            "wayland"
        } else {
            "x11"
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// What the window code asks of a window it opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowRequest {
    pub title: String,
    /// The size of the content in logical pixels.
    pub size: (f64, f64),
    /// macOS: the content reaches under a transparent titlebar.
    pub embedded_titlebar: bool,
    /// macOS: the window is transparent, for the blur behind it.
    pub vibrancy: bool,
}

/// winit's attributes for `request`.
pub fn attributes(request: &WindowRequest) -> WindowAttributes {
    let attrs = Window::default_attributes()
        .with_title(request.title.clone())
        .with_inner_size(winit::dpi::LogicalSize::new(request.size.0, request.size.1));
    #[cfg(target_os = "macos")]
    let attrs = if request.embedded_titlebar {
        apply_embedded_titlebar(attrs)
    } else {
        attrs
    };
    // #558 vibrancy review Finding 2: `install_vibrancy` only installs
    // the `NSVisualEffectView` behind the window's content — nothing
    // shows through it unless the window itself (and, separately, the
    // renderer's surface and clear) is actually configured for
    // transparency. Gated to macOS (not just `vibrancy`): elsewhere
    // `install_vibrancy` is a documented no-op, so an always-transparent
    // window there would just be see-through with no blur behind it.
    #[cfg(target_os = "macos")]
    let attrs = if request.vibrancy {
        attrs.with_transparent(true)
    } else {
        attrs
    };
    attrs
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
/// `mikui_graphics::__debug_embedded_titlebar_window_attributes` can build the exact same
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
pub fn apply_embedded_titlebar(attrs: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attrs
        .with_fullsize_content_view(true)
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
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
/// `apply_embedded_titlebar`, so `mikui_graphics::__debug_apply_vibrancy` can drive it
/// against a real window without a live `WgpuApp` to call it on.
///
/// Silently returns without calling into `mikui_native` if `window`'s
/// raw handle isn't the `AppKit` variant (should be unreachable — this
/// is only ever called from the `#[cfg(target_os = "macos")]` call site
/// in `resumed` below — but there is no sound way to turn an unexpected
/// `RawWindowHandle` variant into a `*mut c_void` to pass on regardless).
/// Returns the [`crate::VibrancyHandle`] the caller must keep
/// alive for as long as the installed effect should stay visible (#558
/// vibrancy review round 14, Finding 2) — `None` if `window`'s raw
/// handle isn't the `AppKit` variant (see this function's own doc
/// above for why that's unreachable in practice). `resumed` below
/// threads this into `WgpuAppState` so it lives exactly as long as the
/// window itself; dropping it immediately instead would remove the
/// installed view right away.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
#[must_use = "dropping the returned handle immediately removes the installed NSVisualEffectView"]
pub fn apply_vibrancy(window: &Window) -> Option<crate::VibrancyHandle> {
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
        Some(crate::install_vibrancy(
            ns_view,
            crate::VibrancyMaterial::default(),
            crate::VibrancyState::default(),
        ))
    }
}

/// [`apply_vibrancy`] for a window behind the neutral contract. `None` for a
/// window that is not winit's.
#[cfg(target_os = "macos")]
#[must_use = "dropping the returned handle immediately removes the installed NSVisualEffectView"]
pub fn vibrancy_behind(window: &dyn HostWindow) -> Option<crate::VibrancyHandle> {
    let window = window.as_any().downcast_ref::<WinitWindow>()?;
    apply_vibrancy(window.window())
}
