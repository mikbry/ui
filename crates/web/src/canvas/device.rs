//! The graphics device of a canvas, and what happens when the browser takes
//! it away: a driver update, sleep, another graphics card, a crashed
//! graphics process.
//!
//! The canvas stops drawing and asks for a new device, after waits of 0,
//! 500, 1000, 2000 and 4000 ms. An attempt that does not answer in 10 s has
//! failed. Getting a device does not reset the count: only a device that
//! lived 30 s before it was lost does. Input, focus, text and theme changes
//! keep working meanwhile, and the new device draws what they left. A canvas
//! that is not in the document asks for nothing; back in the document, it
//! tries again at its next resize.
//!
//! When the last attempt has failed, the canvas dispatches, once, a
//! [`web_sys::CustomEvent`] named `mikui-graphics-lost`. It bubbles, can be
//! cancelled, and its `detail` is the reason as a string. Unless a listener
//! calls `preventDefault()`, a plain message (`<p role="alert"
//! data-mikui-canvas-message>`) then covers the visible part of the canvas.
//! An application that shows its own message cancels the event.

use super::{supports_readable_srgb, CanvasApp, CanvasRenderMode, ReadableCanvas};
use mikui_graphics::render::browser_present::OpaqueSrgbPresent;
use mikui_graphics::{clamped_physical_size, EmbeddedColorSpace, EmbeddedRenderer};
use mikui_text::FontId;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::{Rc, Weak};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::HtmlCanvasElement;

const WAITS_MS: [i32; 5] = [0, 500, 1000, 2000, 4000];
const ANSWER_MS: i32 = 10_000;
const SETTLED_MS: f64 = 30_000.0;
const EVENT: &str = "mikui-graphics-lost";
const MESSAGE: &str =
    "The graphics device was lost and could not be started again. Reload the page to continue.";

/// How many attempts the losses of one canvas have used. A device that does
/// not last shares the count of the one before it, so that attempts end.
#[derive(Default)]
struct Attempts {
    used: usize,
    /// When the present device was installed. `None` once it is lost.
    since: Option<f64>,
    reported: bool,
}

impl Attempts {
    fn started(&mut self, now: f64) {
        self.since = Some(now);
    }

    fn lost(&mut self, now: f64) {
        if self.since.take().is_some_and(|at| now - at >= SETTLED_MS) {
            self.used = 0;
            self.reported = false;
        }
    }

    /// The wait before the next attempt, or `None` when all are used.
    fn wait(&self) -> Option<i32> {
        WAITS_MS.get(self.used).copied()
    }

    /// The attempt that was waited for is made.
    fn begin(&mut self) {
        self.used += 1;
    }

    /// Whether there is anything left to do: an attempt or the report.
    fn pending(&self) -> bool {
        self.wait().is_some() || !self.reported
    }

    /// True once after the attempts have run out.
    fn give_up(&mut self) -> bool {
        self.wait().is_none() && !std::mem::replace(&mut self.reported, true)
    }
}

/// What a device is built for. It stays the same across devices.
#[derive(Clone)]
pub(super) struct Source {
    pub(super) instance: wgpu::Instance,
    pub(super) surface: Rc<wgpu::Surface<'static>>,
    pub(super) canvas: HtmlCanvasElement,
    pub(super) mode: CanvasRenderMode,
    /// The Slug faces: regular, bold and medium.
    pub(super) fonts: [Option<FontId>; 3],
}

/// Everything that belongs to one device.
pub(super) struct Built {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    /// Not yet given to the surface.
    pub(super) config: wgpu::SurfaceConfiguration,
    pub(super) renderer: EmbeddedRenderer,
    pub(super) readable: Option<ReadableCanvas>,
    pub(super) scrim_target_supported: bool,
}

pub(super) enum Failure {
    NoAdapter(String),
    /// An adapter was given and refused a device.
    NoDevice(String),
    Surface(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::NoAdapter(reason) | Self::NoDevice(reason) | Self::Surface(reason)) = self;
        f.write_str(reason)
    }
}

/// The part of a canvas's state that its devices come and go under.
pub(super) struct Graphics {
    instance: wgpu::Instance,
    mode: CanvasRenderMode,
    /// Which device is installed. The loss of an earlier one is ignored.
    generation: u64,
    pub(super) lost: bool,
    /// A recovery is under way.
    recovering: bool,
    attempts: Attempts,
    reason: String,
    /// The application left the message to the canvas.
    wants_message: bool,
    message: Option<web_sys::HtmlElement>,
}

impl Graphics {
    pub(super) fn new(source: &Source) -> Self {
        Self {
            instance: source.instance.clone(),
            mode: source.mode,
            generation: 0,
            lost: false,
            recovering: false,
            attempts: Attempts::default(),
            reason: String::new(),
            wants_message: false,
            message: None,
        }
    }
}

/// A later attempt says whether it is still `wanted`. One that is not, or
/// whose canvas has left the document, asks for no device.
async fn build(source: Source, wanted: Option<Rc<Cell<bool>>>) -> Result<Built, Failure> {
    let surface = &*source.surface;
    let adapter = source
        .instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(surface),
            ..Default::default()
        })
        .await
        .map_err(|err| Failure::NoAdapter(format!("no WebGPU adapter is available: {err}")))?;
    if wanted.is_some_and(|wanted| !wanted.get() || !source.canvas.is_connected()) {
        return Err(Failure::NoDevice("the request was dropped".into()));
    }
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("mikui-web canvas device"),
            // Preserve full resolution for tall documents on capable adapters.
            // clamped_physical_size still bounds both axes on smaller devices.
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
                ..Default::default()
            },
            ..Default::default()
        })
        .await
        .map_err(|err| Failure::NoDevice(format!("requesting a WebGPU device failed: {err}")))?;

    let refused = |reason: &str| {
        device.destroy();
        Failure::Surface(reason.into())
    };
    let surface_format = *surface
        .get_capabilities(&adapter)
        .formats
        .first()
        .ok_or_else(|| refused("the WebGPU surface advertised no texture formats"))?;
    // A plain (non-sRGB) UNORM canvas format needs the manual linear->sRGB
    // encode `EmbeddedColorSpace::EncodedUnorm` selects; an sRGB-view format
    // would auto-encode on write (`Linear`) — see `EmbeddedRenderer`'s own
    // "Color space" module docs for why this is decided by the specific
    // target format, not inferred generically.
    let color_space = if surface_format.is_srgb() {
        EmbeddedColorSpace::Linear
    } else {
        EmbeddedColorSpace::EncodedUnorm
    };
    let rect = source.canvas.get_bounding_client_rect();
    let (width, height) = clamped_physical_size(
        rect.width().max(1.0),
        rect.height().max(1.0),
        device_pixel_ratio(),
        device.limits().max_texture_dimension_2d,
    );
    let mut config = surface
        .get_default_config(&adapter, width, height)
        .ok_or_else(|| refused("the WebGPU surface rejected its default configuration"))?;
    config.format = surface_format;

    let [regular, bold, medium] = source.fonts;
    let make_renderer = |format, color_space| {
        let mut renderer = EmbeddedRenderer::new(&device, format, color_space);
        renderer.set_slug_font(regular);
        renderer.set_slug_font_bold(bold);
        renderer.set_slug_font_medium(medium);
        renderer
    };
    let renderer = make_renderer(surface_format, color_space);
    let readable = (source.mode == CanvasRenderMode::ReadableSrgb
        && supports_readable_srgb(
            &config,
            adapter.get_texture_format_features(OpaqueSrgbPresent::FORMAT),
        ))
    .then(|| ReadableCanvas {
        renderer: make_renderer(OpaqueSrgbPresent::FORMAT, EmbeddedColorSpace::Linear),
        present: OpaqueSrgbPresent::new(&device, surface_format),
    });
    let scrim_target_supported = adapter
        .get_texture_format_features(surface_format)
        .allowed_usages
        .contains(OpaqueSrgbPresent::USAGE);

    Ok(Built {
        device,
        queue,
        config,
        renderer,
        readable,
        scrim_target_supported,
    })
}

/// The device of a mount. A browser with no adapter fails at once. One that
/// gave an adapter and then no device may be restarting its graphics process,
/// so it is asked again.
pub(super) async fn first(source: Source) -> Result<Built, Failure> {
    let mut failure = match build(source.clone(), None).await {
        Err(failure @ Failure::NoDevice(_)) => failure,
        answer => return answer,
    };
    for wait in WAITS_MS {
        sleep(wait).await;
        if !source.canvas.is_connected() {
            break;
        }
        match answer_in_time(source.clone()).await {
            Ok(built) => return Ok(built),
            Err(next) => failure = next,
        }
    }
    Err(failure)
}

/// A later [`build`], with a time limit. A device that arrives late is destroyed.
async fn answer_in_time(source: Source) -> Result<Built, Failure> {
    let wanted = Rc::new(Cell::new(true));
    let work = build(source, Some(wanted.clone()));
    let answer = within(ANSWER_MS, work, |late| {
        if let Ok(built) = late {
            built.device.destroy();
        }
    })
    .await;
    wanted.set(false);
    answer.unwrap_or_else(|| {
        Err(Failure::NoDevice(
            "the browser did not answer the request for a device".into(),
        ))
    })
}

/// The answer of `work`, or `None` after `ms`, when `drop_late` gets it.
async fn within<T: 'static>(
    ms: i32,
    work: impl Future<Output = T> + 'static,
    drop_late: fn(T),
) -> Option<T> {
    // The answer, and whether it is still waited for.
    let slot = Rc::new(RefCell::new((None, true)));
    let mut wake = None;
    let woken = js_sys::Promise::new(&mut |resolve, _| wake = Some(resolve));
    let wake = wake.expect("a promise runs its executor at once");
    let timer = web_sys::window().and_then(|window| {
        window
            .set_timeout_with_callback_and_timeout_and_arguments_0(&wake, ms)
            .ok()
    });
    let answered = slot.clone();
    spawn_local(async move {
        let answer = work.await;
        if answered.borrow().1 {
            answered.borrow_mut().0 = Some(answer);
            let _ = wake.call0(&JsValue::NULL);
        } else {
            drop_late(answer);
        }
    });
    let _ = JsFuture::from(woken).await;
    if let (Some(window), Some(timer)) = (web_sys::window(), timer) {
        window.clear_timeout_with_handle(timer);
    }
    let mut slot = slot.borrow_mut();
    slot.1 = false;
    slot.0.take()
}

async fn sleep(ms: i32) {
    let timer = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = JsFuture::from(timer).await;
}

fn device_pixel_ratio() -> f64 {
    web_sys::window()
        .map(|window| window.device_pixel_ratio())
        .unwrap_or(1.0)
        .max(0.0001)
}

impl CanvasApp {
    /// Hear of the loss of the present device. A device that is lost already
    /// is reported too, so none is missed while it was being built.
    pub(super) fn watch_device(&mut self) {
        self.graphics.attempts.started(super::now_ms());
        let Some(device) = self.device.as_webgpu() else {
            return;
        };
        let lost = JsFuture::from(device.lost());
        let generation = self.graphics.generation;
        let app = self.self_weak.clone();
        spawn_local(async move {
            let Ok(info) = lost.await else { return };
            let Some(app) = app.upgrade() else { return };
            let mut app = app.borrow_mut();
            // Also a `destroyed` reason: this canvas destroys only devices it
            // has replaced, which are of an earlier generation.
            if app.graphics.generation != generation {
                return;
            }
            let message = js_sys::Reflect::get(&JsValue::from(info), &"message".into())
                .ok()
                .and_then(|message| message.as_string())
                .unwrap_or_default();
            app.graphics.lost = true;
            app.graphics.reason = format!("the graphics device was lost: {message}");
            app.graphics.attempts.lost(super::now_ms());
            app.recover();
        });
    }

    /// Start to ask for a new device, if one is needed, none is being asked
    /// for and the canvas is in the document.
    pub(super) fn recover(&mut self) {
        let graphics = &mut self.graphics;
        if !graphics.lost
            || graphics.recovering
            || !graphics.attempts.pending()
            || !self.canvas.is_connected()
        {
            return;
        }
        graphics.recovering = true;
        spawn_local(run(self.self_weak.clone()));
    }

    fn source(&self) -> Source {
        Source {
            instance: self.graphics.instance.clone(),
            surface: self.surface.clone(),
            canvas: self.canvas.clone(),
            mode: self.graphics.mode,
            fonts: [
                self.slug_font_id,
                self.slug_font_id_bold,
                self.slug_font_id_medium,
            ],
        }
    }

    fn install(&mut self, built: Built) {
        // First, so that the loss of the device destroyed below is ignored.
        self.graphics.generation += 1;
        self.graphics.lost = false;
        self.graphics.recovering = false;
        self.graphics.wants_message = false;
        let old = std::mem::replace(&mut self.device, built.device);
        self.queue = built.queue;
        self.config = built.config;
        self.renderer = built.renderer;
        self.readable = built.readable;
        self.scrim_target_supported = built.scrim_target_supported;
        self.scrim_present = None;
        old.destroy();
        self.watch_device();
        // Configure and draw, within the new device's limits.
        let rect = self.canvas.get_bounding_client_rect();
        self.resize(
            rect.width().max(1.0),
            rect.height().max(1.0),
            device_pixel_ratio(),
        );
    }

    /// Put the message over the visible part of the canvas, or take it away.
    pub(super) fn place_graphics_message(&mut self) {
        if !self.graphics.wants_message || !self.canvas.is_connected() {
            if let Some(message) = self.graphics.message.take() {
                message.remove();
            }
            return;
        }
        if self.graphics.message.is_none() {
            self.graphics.message = self.insert_message();
        }
        let Some(message) = &self.graphics.message else {
            return;
        };
        let style = message.style();
        let visible = self.visible_viewport();
        let surface = self.theme.tokens.surface;
        let text = self.theme.tokens.surface_foreground;
        for (name, value) in [
            ("background", css_color(surface)),
            ("color", css_color(text)),
            ("width", format!("{}px", visible.size.width)),
            ("height", format!("{}px", visible.size.height)),
            ("left", "0px".into()),
            ("top", "0px".into()),
        ] {
            let _ = style.set_property(name, &value);
        }
        // Later in the document than the canvas, so above it at the same level.
        if let Some(level) = web_sys::window()
            .and_then(|window| window.get_computed_style(&self.canvas).ok().flatten())
            .and_then(|canvas| canvas.get_property_value("z-index").ok())
        {
            let _ = style.set_property("z-index", &level);
        }
        // From where `0, 0` put it to the canvas's visible corner.
        let canvas = self.canvas.get_bounding_client_rect();
        let at = message.get_bounding_client_rect();
        let left = canvas.left() + f64::from(visible.origin.x) - at.left();
        let top = canvas.top() + f64::from(visible.origin.y) - at.top();
        let _ = style.set_property("left", &format!("{left}px"));
        let _ = style.set_property("top", &format!("{top}px"));
    }

    fn insert_message(&self) -> Option<web_sys::HtmlElement> {
        let message: web_sys::HtmlElement = self
            .canvas
            .owner_document()?
            .create_element("p")
            .ok()?
            .dyn_into()
            .ok()?;
        message.set_attribute("role", "alert").ok()?;
        message
            .set_attribute("data-mikui-canvas-message", "")
            .ok()?;
        message
            .set_attribute(
                "style",
                "position:absolute;margin:0;box-sizing:border-box;padding:1rem;\
                 display:flex;align-items:center;justify-content:center;\
                 text-align:center;font-family:system-ui,sans-serif",
            )
            .ok()?;
        message.set_text_content(Some(MESSAGE));
        self.canvas
            .parent_node()?
            .insert_before(&message, self.canvas.next_sibling().as_ref())
            .ok()?;
        Some(message)
    }
}

fn css_color(color: mikui_graphics::Color) -> String {
    let [r, g, b] = [color.r, color.g, color.b].map(|c| (c * 255.0).round() as u8);
    format!("rgba({r}, {g}, {b}, {})", color.a)
}

/// The attempts after a loss. Nothing of the canvas is held across a wait.
async fn run(owner: Weak<RefCell<CanvasApp>>) {
    loop {
        let Some(app) = owner.upgrade() else { return };
        let wait = app.borrow().graphics.attempts.wait();
        let Some(wait) = wait else { break };
        drop(app);
        sleep(wait).await;

        let Some(app) = owner.upgrade() else { return };
        let source = {
            let mut app = app.borrow_mut();
            if !app.canvas.is_connected() {
                app.graphics.recovering = false;
                return;
            }
            app.graphics.attempts.begin();
            app.source()
        };
        drop(app);
        let answer = answer_in_time(source).await;

        let app = owner.upgrade();
        let connected = app
            .as_ref()
            .is_some_and(|app| app.borrow().canvas.is_connected());
        match (answer, app) {
            (Ok(built), Some(app)) if connected => {
                CanvasApp::update(&app, |app| app.install(built));
                return;
            }
            (Ok(built), app) => {
                built.device.destroy();
                if let Some(app) = app {
                    app.borrow_mut().graphics.recovering = false;
                }
                return;
            }
            (Err(failure), Some(app)) => app.borrow_mut().graphics.reason = failure.to_string(),
            (Err(_), None) => return,
        }
    }
    report(&owner);
}

/// Tell the application, then the user unless the application does.
fn report(owner: &Weak<RefCell<CanvasApp>>) {
    let Some(app) = owner.upgrade() else { return };
    let (canvas, reason) = {
        let mut app = app.borrow_mut();
        app.graphics.recovering = false;
        if !app.canvas.is_connected() || !app.graphics.attempts.give_up() {
            return;
        }
        (app.canvas.clone(), app.graphics.reason.clone())
    };
    let init = web_sys::CustomEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_detail(&reason.into());
    // No borrow is held: a listener may call the canvas.
    let shows = web_sys::CustomEvent::new_with_event_init_dict(EVENT, &init)
        .ok()
        .and_then(|event| canvas.dispatch_event(&event).ok())
        .unwrap_or(true);
    let mut app = app.borrow_mut();
    app.graphics.wants_message = shows;
    app.place_graphics_message();
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn use_all(attempts: &mut Attempts) -> Vec<i32> {
        std::iter::from_fn(|| {
            let wait = attempts.wait()?;
            attempts.begin();
            Some(wait)
        })
        .collect()
    }

    #[wasm_bindgen_test]
    fn five_spaced_attempts_then_one_report() {
        let mut attempts = Attempts::default();
        attempts.started(0.0);
        attempts.lost(100.0);
        assert!(!attempts.give_up(), "attempts are left");
        assert_eq!(use_all(&mut attempts), [0, 500, 1000, 2000, 4000]);
        assert!(attempts.pending());
        assert!(attempts.give_up());
        assert!(!attempts.give_up());
        assert!(!attempts.pending());
    }

    #[wasm_bindgen_test]
    fn a_device_that_does_not_last_keeps_the_count() {
        let mut attempts = Attempts::default();
        attempts.started(0.0);
        attempts.lost(0.0);
        attempts.begin();
        attempts.begin();
        attempts.started(1_000.0);
        attempts.lost(30_999.0);
        assert_eq!(use_all(&mut attempts), [1000, 2000, 4000]);
    }

    #[wasm_bindgen_test]
    fn a_device_that_lived_thirty_seconds_resets_the_count() {
        let mut attempts = Attempts::default();
        use_all(&mut attempts);
        assert!(attempts.give_up());
        attempts.started(1_000.0);
        attempts.lost(31_000.0);
        assert_eq!(use_all(&mut attempts), [0, 500, 1000, 2000, 4000]);
        assert!(attempts.give_up());
    }

    #[wasm_bindgen_test]
    fn a_second_loss_report_does_not_reset_the_count() {
        let mut attempts = Attempts::default();
        attempts.started(0.0);
        attempts.lost(10.0);
        attempts.begin();
        attempts.lost(90_000.0);
        assert_eq!(attempts.wait(), Some(500));
    }
}
