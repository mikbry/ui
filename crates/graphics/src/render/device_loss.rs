//! The loss of the graphics device in native windows: a driver update or
//! reset, sleep, another graphics card.
//!
//! The application keeps one device for all its windows and replaces it here,
//! by the rules of [`crate::device_rules`]. Each window drops everything that
//! belongs to the lost device and builds it again on the new one.
//!
//! A lost device is never polled: that is fatal when its fence cannot be read.

use std::fmt;
use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use mikui_core::error::MikuiError;

#[cfg(feature = "slug")]
use mikui_text::{FontId, HintingMode};

use super::shared::{lock, ApplicationGpu, ApplicationRenderer};
use super::{buffer_init, NativeFrame, SurfaceRenderer};
use crate::device_rules::{lost_reason, Attempts};

/// Whether one device is lost. The device's callbacks hold this and nothing
/// else: holding the GPU state would keep it alive for ever.
#[derive(Debug, Default)]
pub(super) struct LossCell {
    lost: AtomicBool,
    message: OnceLock<String>,
}

impl LossCell {
    /// The first message is the one that counts.
    pub(super) fn mark(&self, message: &str) {
        let _ = self.message.set(message.to_owned());
        self.lost.store(true, Ordering::Release);
    }

    pub(super) fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    fn reason(&self) -> String {
        lost_reason(self.message.get().map_or("", String::as_str))
    }
}

/// Hear of the loss of `device`, and let the errors it causes pass.
fn watch(device: &wgpu::Device, cell: &Arc<LossCell>) {
    let lost = cell.clone();
    device.set_device_lost_callback(move |_, message| lost.mark(&message));
    let lost = cell.clone();
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
        // Running out of memory loses the device and then arrives here too.
        if !lost.is_lost() {
            panic!("wgpu error: {error}\n");
        }
    }));
}

/// One device of the application and what was built on it. The adapter goes
/// with it: Direct3D 12 refuses a new device while the old one is held.
#[derive(Debug)]
pub(super) struct Present {
    pub(super) adapter: wgpu::Adapter,
    pub(super) gpu: ApplicationGpu,
    pub(super) cell: Arc<LossCell>,
}

impl Present {
    /// Whether the device is lost, also when nothing has said so yet: a
    /// device that was destroyed is only reported when it is polled.
    pub(super) fn probe(&self) -> bool {
        if !self.cell.is_lost() && buffer_init::device_is_lost(&self.gpu.device) {
            self.cell.mark("the device maps no buffer");
        }
        self.cell.is_lost()
    }
}

/// The application's device over time.
#[derive(Debug)]
pub(super) struct DeviceState {
    start: Instant,
    present: Option<Arc<Present>>,
    attempts: Attempts,
    /// When the next attempt is due, if one is.
    due: Option<Duration>,
    reason: String,
    /// Why no further attempt is made, until it is handed out.
    failure: Option<String>,
    /// A window has had a device.
    opened: bool,
    /// Test seam: give no new device.
    refuse: bool,
    /// Test seam: a new device serves no window that was open.
    unserving: bool,
    /// Test seam: give surfaces the window's size as it is.
    unfitted: bool,
}

impl Default for DeviceState {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            present: None,
            attempts: Attempts::default(),
            due: None,
            reason: String::new(),
            failure: None,
            opened: false,
            refuse: false,
            unserving: false,
            unfitted: false,
        }
    }
}

impl DeviceState {
    fn install(&mut self, present: Arc<Present>, now: Duration) {
        self.present = Some(present);
        self.opened = true;
        self.due = None;
        self.failure = None;
        self.attempts.started(now);
    }

    fn schedule(&mut self, now: Duration) {
        self.due = self.attempts.wait().map(|wait| now + wait);
        if self.due.is_none() && self.attempts.give_up() {
            self.failure = Some(self.reason.clone());
        }
    }
}

/// The answer of a native request for an adapter or a device, which blocks and
/// is there at once.
fn at_once<T>(future: impl Future<Output = T>) -> Option<T> {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

fn request(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
    handles: &Arc<AtomicU64>,
) -> Result<Arc<Present>, String> {
    let adapter = at_once(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .ok_or("request_adapter gave no answer")?
    .map_err(|e| format!("request_adapter failed: {e}"))?;
    let descriptor = super::device_descriptor(super::device_limits(&adapter));
    let (device, queue) = at_once(adapter.request_device(&descriptor))
        .ok_or("request_device gave no answer")?
        .map_err(|e| format!("request_device failed: {e}"))?;
    let cell = Arc::new(LossCell::default());
    watch(&device, &cell);
    let gpu = ApplicationGpu::with_handles(device, queue, handles.clone());
    if cell.is_lost() {
        return Err(cell.reason());
    }
    Ok(Arc::new(Present { adapter, gpu, cell }))
}

impl ApplicationRenderer {
    /// The time the attempts are counted in.
    pub(super) fn now(&self) -> Duration {
        lock(&self.0.device).start.elapsed()
    }

    fn attempt(&self, state: &mut DeviceState, now: Duration, surface: Option<&wgpu::Surface<'_>>) {
        state.attempts.begin();
        let answer = match self.0.instance.get() {
            _ if state.refuse => Err("refused for a test".to_owned()),
            Some(instance) => request(instance, surface, &self.0.handles),
            None => Err("there is no graphics instance".to_owned()),
        };
        match answer {
            Ok(present) => state.install(present, now),
            Err(reason) => {
                state.reason = reason;
                state.schedule(now);
            }
        }
    }

    /// Ask the present device itself, before anything is built on it.
    fn probe(&self) {
        let present = lock(&self.0.device).present.clone();
        if let Some(present) = present {
            present.probe();
        }
    }

    /// Take note of the loss of the present device, and let go of it.
    pub(super) fn observe(&self, now: Duration) {
        let _old = {
            let mut state = lock(&self.0.device);
            let Some(old) = state.present.take_if(|present| present.cell.is_lost()) else {
                return;
            };
            state.reason = old.cell.reason();
            state.attempts.lost(now);
            state.schedule(now);
            // Also when an earlier run of attempts has been reported: this
            // is a device that a window opened since then.
            if state.due.is_none() {
                state.failure = Some(state.reason.clone());
            }
            old
        };
        // `_old` is dropped here, with the lock released.
    }

    /// The device a window that opens draws with. `None` while it is lost and
    /// attempts are left, which the window then recovers from as it draws. An
    /// error for the very first window without an adapter or device, and for a
    /// window that gets none after the last attempt.
    pub(super) fn open(
        &self,
        now: Duration,
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Option<Arc<Present>>, MikuiError> {
        self.probe();
        self.observe(now);
        let mut state = lock(&self.0.device);
        if !state.opened {
            let present =
                request(instance, surface, &self.0.handles).map_err(MikuiError::initialization)?;
            state.install(present, now);
        } else if state.present.is_none()
            && (state.due.is_some_and(|due| due <= now) || state.attempts.wait().is_none())
        {
            self.attempt(&mut state, now, surface);
            if state.present.is_none() && state.attempts.wait().is_none() {
                return Err(MikuiError::initialization(state.reason.clone()));
            }
        }
        Ok(state.present.clone())
    }

    /// The present device, after an attempt if one is due.
    pub(super) fn recover(
        &self,
        now: Duration,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Option<Arc<Present>> {
        self.probe();
        self.observe(now);
        let mut state = lock(&self.0.device);
        if state.present.is_none() && state.due.is_some_and(|due| due <= now) {
            self.attempt(&mut state, now, surface);
        }
        state.present.clone()
    }

    /// When a window without a device should draw again. `failed` is a device
    /// it could not use.
    pub(super) fn redraw_at(&self, now: Duration, failed: &Weak<Present>) -> Option<Instant> {
        self.observe(now);
        let state = lock(&self.0.device);
        match &state.present {
            Some(present) => {
                (!std::ptr::eq(Arc::as_ptr(present), failed.as_ptr())).then(|| state.start + now)
            }
            None => state.due.map(|due| state.start + due),
        }
    }

    pub(super) fn present(&self) -> Option<Arc<Present>> {
        lock(&self.0.device)
            .present
            .clone()
            .filter(|present| !present.cell.is_lost())
    }

    /// When the next attempt is due, in the time of [`Self::now`].
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) fn due(&self) -> Option<Duration> {
        lock(&self.0.device).due
    }

    /// Test seam: the state after the loss of a first device, with no device
    /// and no graphics instance, counting time from `start`.
    #[cfg(test)]
    pub(crate) fn __test_lost(&self, start: Instant) {
        let mut state = lock(&self.0.device);
        state.start = start;
        state.opened = true;
        state.refuse = true;
        state.reason = lost_reason("lost for a test");
        state.attempts.started(Duration::ZERO);
        state.attempts.lost(Duration::ZERO);
        state.schedule(Duration::ZERO);
    }

    /// Test seam: when a window without a device asks to be drawn.
    #[cfg(test)]
    pub(crate) fn __test_redraw_at(&self, now: Duration) -> Option<Instant> {
        self.redraw_at(now, &Weak::new())
    }

    /// Test seam: the turn of a window without a surface that is drawn.
    /// Whether there is a device afterwards.
    #[cfg(test)]
    pub(crate) fn __test_draw(&self, now: Duration) -> bool {
        self.recover(now, None).is_some()
    }

    fn unserving(&self) -> bool {
        lock(&self.0.device).unserving
    }

    /// A handle of a host texture that no device has.
    pub(super) fn unused_texture_handle(&self) -> u64 {
        self.0.handles.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Why the application gets no new graphics device, once, after the last
    /// attempt has failed.
    #[doc(hidden)]
    pub fn take_device_failure(&self) -> Option<String> {
        self.observe(self.now());
        lock(&self.0.device).failure.take()
    }

    /// Test seam: whether anything still holds the present device.
    #[doc(hidden)]
    pub fn __debug_held_device(&self) -> Weak<dyn std::any::Any + Send + Sync> {
        let held = lock(&self.0.device).present.as_ref().map(Arc::downgrade);
        let held: Weak<Present> = held.unwrap_or_default();
        held
    }

    /// Test seam: lose the present device as a driver loss does.
    #[doc(hidden)]
    pub fn __debug_lose_device(&self) {
        let present = lock(&self.0.device).present.clone();
        if let Some(present) = present {
            present.cell.mark("lost for a test");
            present.gpu.device.destroy();
        }
    }

    /// Test seam: give no new device until called with `false`.
    #[doc(hidden)]
    pub fn __debug_refuse_devices(&self, refuse: bool) {
        lock(&self.0.device).refuse = refuse;
    }

    /// Test seam: let new devices serve no window that is already open, as
    /// when a surface has no format on them.
    #[doc(hidden)]
    pub fn __debug_unserve_windows(&self, unserve: bool) {
        lock(&self.0.device).unserving = unserve;
    }

    /// Test seam: with `false`, a surface gets the window's size as it is, so
    /// that it refuses one larger than the device's largest texture.
    #[doc(hidden)]
    pub fn __debug_fit_windows(&self, fit: bool) {
        lock(&self.0.device).unfitted = !fit;
    }

    /// The size of the surface and frame of a window on `device`:
    /// [`fitted_size`] for its largest texture and the window's present scale.
    pub(super) fn fit_window(&self, device: &wgpu::Device, window: &Kept) -> (u32, u32) {
        if lock(&self.0.device).unfitted {
            return window.size;
        }
        let largest = device.limits().max_texture_dimension_2d;
        if window.size.0.max(window.size.1) <= largest {
            return window.size;
        }
        fitted_size(window.size, window.scale.now(), largest)
    }
}

/// `size` if no side is longer than `largest`, and otherwise both sides shrunk
/// by the same factor, to whole steps of an integer window `scale`: Wayland
/// ends an application whose buffer is not a multiple of it. A window with a
/// fractional scale has no such rule.
pub(super) fn fitted_size(size: (u32, u32), scale: f64, largest: u32) -> (u32, u32) {
    let (width, height) = size;
    if width.max(height) <= largest {
        return size;
    }
    let whole = scale >= 1.0 && scale.fract() == 0.0 && scale <= largest.into();
    let step = if whole { scale as u32 } else { 1 };
    let (width, height) = crate::types::clamped_physical_size(
        (width / step).into(),
        (height / step).into(),
        1.0,
        (largest / step).max(1),
    );
    (width * step, height * step)
}

/// Reads a window's scale factor, which changes with its display. Called on
/// the thread that resizes or draws, so it may not wait for another one.
pub(super) struct Scale(pub(super) Box<dyn Fn() -> f64 + Send + Sync>);

impl Scale {
    /// For a window system that takes a surface of any size.
    #[cfg_attr(not(any(winit_shell, target_os = "macos")), allow(dead_code))]
    pub(super) fn any() -> Self {
        Self(Box::new(|| 1.0))
    }

    fn now(&self) -> f64 {
        (self.0)()
    }
}

impl fmt::Debug for Scale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Scale")
    }
}

/// What a window keeps across devices.
#[derive(Debug)]
pub(super) struct Kept {
    pub(super) size: (u32, u32),
    pub(super) scale: Scale,
    /// The transparency that was asked for, not what a surface gave.
    pub(super) asked_transparent: bool,
    /// What the present or last surface gave.
    pub(super) transparent: bool,
    pub(super) sample_count: u32,
    /// The colour a new frame starts from, given by whoever opens the window.
    pub(super) first_clear: crate::types::Color,
    /// The last clear color given.
    pub(super) clear_color: Option<crate::types::Color>,
    pub(super) bounded_drawables: bool,
    /// The Slug faces: regular, bold and medium.
    #[cfg(feature = "slug")]
    pub(super) fonts: [Option<FontId>; 3],
    #[cfg(feature = "slug")]
    pub(super) hinting: HintingMode,
}

impl Kept {
    #[cfg_attr(not(any(winit_shell, target_os = "macos")), allow(dead_code))]
    pub(super) fn new(
        size: (u32, u32),
        scale: Scale,
        asked_transparent: bool,
        first_clear: crate::types::Color,
    ) -> Self {
        Self {
            first_clear,
            size,
            scale,
            asked_transparent,
            transparent: asked_transparent,
            sample_count: 1,
            clear_color: None,
            bounded_drawables: false,
            #[cfg(feature = "slug")]
            fonts: [None; 3],
            #[cfg(feature = "slug")]
            hinting: HintingMode::None,
        }
    }

    /// Give a new frame the settings of its window.
    pub(super) fn apply(&self, frame: &mut NativeFrame) {
        if let Some(color) = self.clear_color {
            frame.set_clear_color(color);
        }
        #[cfg(feature = "slug")]
        {
            [
                frame.slug_font_id,
                frame.slug_font_id_bold,
                frame.slug_font_id_medium,
            ] = self.fonts;
            frame.slug_hinting = self.hinting;
        }
    }
}

/// A window's part on one device.
#[derive(Debug)]
pub(super) struct Bound {
    pub(super) frame: NativeFrame,
    pub(super) config: wgpu::SurfaceConfiguration,
    pub(super) present: Arc<Present>,
}

impl Bound {
    pub(super) fn is_lost(&self) -> bool {
        self.present.cell.is_lost()
    }
}

type Make = dyn Fn(&wgpu::Instance) -> Option<wgpu::Surface<'static>> + Send + Sync;

/// Makes a window's surface again.
#[cfg_attr(not(any(winit_shell, target_os = "macos")), allow(dead_code))]
pub(super) struct Remake(pub(super) Box<Make>);

impl fmt::Debug for Remake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Remake")
    }
}

/// Configure `surface`, twice if need be: a frame that was acquired when its
/// device was lost makes the next configuration fail, and that failure frees
/// it. An error is one that the second try met too. The surface then has no
/// configuration, and acquiring a frame from it would panic.
pub(super) fn configure(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
    bounded_drawables: bool,
) -> Result<(), MikuiError> {
    let attempt = || {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(device, config);
        at_once(scope.pop()).flatten()
    };
    if let Some(error) = attempt().and_then(|_| attempt()) {
        return Err(MikuiError::initialization(format!(
            "the surface cannot be configured: {error}"
        )));
    }
    // #101: synchronous presents, against the fast-resize jerk. Configuring
    // also turns the drawable timeout off, so it is set again here.
    #[cfg(target_os = "macos")]
    super::enable_presents_with_transaction(surface);
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        if bounded_drawables {
            super::enable_drawable_timeout(surface);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let _ = bounded_drawables;
    Ok(())
}

impl<W> SurfaceRenderer<'_, W> {
    /// Drop everything that belongs to the window's device.
    pub(super) fn release(&mut self) {
        self.bound = None;
        // On macOS and iOS the surface is the layer of the view, which stays.
        // Elsewhere the surface holds the old device and its swap chain.
        if !cfg!(any(target_os = "macos", target_os = "ios")) {
            self.surface = None;
        }
    }

    /// Let go of a lost device without asking for a new one. An owner calls
    /// this on every turn of its loop, also while the window is not drawn:
    /// Direct3D 12 gives no new device while any window holds the old one.
    /// `true` when this call let go of one.
    pub fn release_lost_device(&mut self) -> bool {
        let lost = self.bound.as_ref().is_some_and(Bound::is_lost);
        if lost {
            self.release();
            self.application.observe(self.application.now());
        }
        lost
    }

    /// Build the window's part on the application's device, which may mean
    /// asking for one. `false` while there is none, or none for this window.
    pub(super) fn rebuild(&mut self) -> bool {
        let now = self.application.now();
        if self.surface.is_none() {
            self.surface = self
                .application
                .instance_if_made()
                .zip(self.remake.as_ref())
                .and_then(|(instance, remake)| (remake.0)(instance));
        }
        let Some(present) = self.application.recover(now, self.surface.as_ref()) else {
            return false;
        };
        if std::ptr::eq(Arc::as_ptr(&present), self.failed.as_ptr()) {
            return false;
        }
        let bound = if self.application.unserving() {
            Err(MikuiError::initialization("refused for a test"))
        } else {
            self.bind(present.clone())
        };
        if let Err(error) = bound {
            self.unserve(&present, &error);
            return false;
        }
        self.bound.is_some()
    }

    /// Go on without `present`, which gave `error` for this window.
    pub(super) fn unserve(&mut self, present: &Arc<Present>, error: &MikuiError) {
        // A device that went in the meantime is no fault of the window's.
        // Otherwise the window stays open without one: it holds what the user
        // would lose.
        if !present.probe() {
            self.failed = Arc::downgrade(present);
            self.unserved = Some(error.to_string());
        }
        self.release();
    }

    /// Configure the surface for `present` and build the frame's resources.
    pub(super) fn bind(&mut self, present: Arc<Present>) -> Result<(), MikuiError> {
        let surface = self
            .surface
            .as_ref()
            .ok_or_else(|| MikuiError::initialization("create_surface failed"))?;
        let size = self.application.fit_window(&present.gpu.device, &self.kept);
        let (config, mut frame) = super::surface_frame(&present, surface, &self.kept, size)?;
        self.kept.apply(&mut frame);
        self.kept.transparent = frame.transparent;
        self.kept.sample_count = frame.sample_count;
        self.bound = Some(Bound {
            frame,
            config,
            present,
        });
        if self.bound.as_ref().is_some_and(Bound::is_lost) {
            self.release();
        }
        Ok(())
    }

    /// When the owner should draw again because of a lost device: at once if
    /// this window has something to let go of, a newer device is there or an
    /// attempt is due, the time of the next attempt otherwise. `None` when all
    /// is well or no attempt is left.
    pub fn redraw_at(&self) -> Option<Instant> {
        let now = self.application.now();
        match &self.bound {
            Some(bound) => bound.is_lost().then(Instant::now),
            None => self.application.redraw_at(now, &self.failed),
        }
    }

    /// Test seam: the state the renderer shares with its application.
    #[doc(hidden)]
    pub fn __debug_application(&self) -> &ApplicationRenderer {
        &self.application
    }

    /// Why the window gets no graphics device, once: the last attempt has
    /// failed, or a new device cannot serve this window.
    #[doc(hidden)]
    pub fn take_device_failure(&mut self) -> Option<String> {
        self.unserved
            .take()
            .or_else(|| self.application.take_device_failure())
    }
}

impl<W> crate::window_renderer::WindowRenderer for SurfaceRenderer<'_, W> {
    fn size(&self) -> (u32, u32) {
        SurfaceRenderer::size(self)
    }

    fn resize(&mut self, width: u32, height: u32) {
        SurfaceRenderer::resize(self, width, height);
    }

    fn is_transparent(&self) -> bool {
        SurfaceRenderer::is_transparent(self)
    }

    fn set_clear_color(&mut self, color: crate::types::Color) {
        SurfaceRenderer::set_clear_color(self, color);
    }

    fn set_vector_fonts(
        &mut self,
        regular: Option<mikui_text::FontId>,
        bold: Option<mikui_text::FontId>,
        medium: Option<mikui_text::FontId>,
    ) {
        #[cfg(feature = "slug")]
        {
            self.set_slug_font(regular);
            self.set_slug_font_bold(bold);
            self.set_slug_font_medium(medium);
        }
        #[cfg(not(feature = "slug"))]
        let _ = (regular, bold, medium);
    }

    fn render(
        &mut self,
        scene: &crate::scene::Scene,
        text_system: &dyn mikui_text::TextSystem,
    ) -> Result<crate::render::RenderOutcome, MikuiError> {
        SurfaceRenderer::render(self, scene, text_system)
    }

    fn has_device(&self) -> bool {
        self.device().is_some()
    }

    fn redraw_at(&self) -> Option<Instant> {
        SurfaceRenderer::redraw_at(self)
    }

    fn release_lost_device(&mut self) -> bool {
        SurfaceRenderer::release_lost_device(self)
    }

    fn take_device_failure(&mut self) -> Option<String> {
        SurfaceRenderer::take_device_failure(self)
    }
}
