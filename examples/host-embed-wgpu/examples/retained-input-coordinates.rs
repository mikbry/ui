//! Opt-in retained host input/coordinate proof for #173, after #748.
//! No window/event loop: physical cursor reports are supplied by this host.
//! --features input-coordinate-probe --example retained-input-coordinates [PNG directory]

mod support;

use mikui_core::{components::Mikui, input::Routed};
use mikui_graphics::{
    input_router::{InputRouter, RouteOutcome},
    walker::HitTestEntry,
    Color, CornerRadii, EmbeddedColorSpace, EmbeddedRenderer, Point, Primitive, Quad, Rect, Scene,
    Size, WgpuApp, WgpuRendererRegistry, WgpuTheme,
};
use mikui_runtime::{AppTree, ButtonVariant, NodeId, RuntimeCtx};
#[cfg(feature = "slug")]
use std::sync::Arc;
use std::{cell::RefCell, path::Path, rc::Rc};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[derive(Clone, Copy, Debug)]
struct Frame {
    target: (u32, u32),
    // Host viewport in physical target pixels, independent of DPR/UI scale.
    origin: (u32, u32),
    extent: (u32, u32),
    dpi: f32,
    ui_scale: f32,
}

impl Frame {
    fn scale(self) -> f32 {
        self.dpi * self.ui_scale
    }

    fn viewport(self) -> Size {
        Size::new(
            self.extent.0 as f32 / self.scale(),
            self.extent.1 as f32 / self.scale(),
        )
    }

    fn physical(self, p: Point) -> Point {
        Point::new(
            self.origin.0 as f32 + p.x * self.scale(),
            self.origin.1 as f32 + p.y * self.scale(),
        )
    }

    fn contains(self, p: Point) -> bool {
        p.x >= self.origin.0 as f32
            && p.y >= self.origin.1 as f32
            && p.x < (self.origin.0 + self.extent.0) as f32
            && p.y < (self.origin.1 + self.extent.1) as f32
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(w, h))
}

// Independent geometry: p-4/gap-4=16; short labels use the 64px
// intrinsic minimum; the diagnostic theme supplies a 48px button height.
fn controls(width: f32) -> [Rect; 3] {
    let row = width >= 768.0;
    [
        rect(16.0, 16.0, 64.0, 48.0),
        if row {
            rect(width - 80.0, 16.0, 64.0, 48.0)
        } else {
            rect(16.0, 80.0, 64.0, 48.0)
        },
        rect(16.0, if row { 80.0 } else { 144.0 }, width + 64.0, 48.0),
    ]
}

struct Fixture {
    app: WgpuApp,
    nodes: Vec<NodeId>,
    fired: Rc<RefCell<Vec<usize>>>,
}

impl Fixture {
    fn new() -> Self {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let mut tree = AppTree::new();
        let root = tree.root();
        let page = tree.push_view(root, "flex flex-col p-4 gap-4").unwrap();
        let row = tree
            .push_view(page, "flex flex-col md:flex-row justify-between gap-4")
            .unwrap();
        let mut nodes = Vec::new();
        for (index, label) in ["A".to_owned(), "B".to_owned(), "CLIP ".repeat(240)]
            .into_iter()
            .enumerate()
        {
            let calls = fired.clone();
            let action = tree
                .actions_mut()
                .register_local(move |_| calls.borrow_mut().push(index));
            nodes.push(
                tree.push_button(
                    if index == 2 { page } else { row },
                    label,
                    ButtonVariant::Primary,
                    "",
                    Some(action),
                )
                .unwrap(),
            );
        }
        assert!(tree.nodes().all(|node| node.resolved.unknown_count == 0));
        let mut app = WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        );
        let mut theme = WgpuTheme::light();
        theme.tokens.spacing.radius_card = 0.0;
        theme.tokens.spacing.button_height = 48.0;
        theme.tokens.button_default_idle_fill = Color::rgb(1.0, 0.0, 0.0);
        theme.tokens.button_default_idle_label = Color::rgb(1.0, 1.0, 1.0);
        app.set_theme(theme);
        #[cfg(feature = "slug")]
        {
            let mut text = mikui_text::CompositeTextSystem::new();
            let font = text
                .register_sfnt_face(
                    Arc::from(
                        include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf")
                            .as_slice(),
                    ),
                    0,
                )
                .unwrap();
            app.set_text_system(Arc::new(text));
            app.set_slug_font_id(Some(font));
        }
        Self { app, nodes, fired }
    }

    fn update(&mut self, frame: Frame, previous: Option<Frame>) {
        if previous.is_none_or(|p| p.extent != frame.extent || p.dpi != frame.dpi) {
            self.app
                .set_surface_size(frame.extent.0, frame.extent.1, frame.dpi);
        }
        self.app.set_ui_scale(frame.ui_scale);
        assert!(
            self.app.update_frame(),
            "first update must replace scene/hits"
        );
        assert!(!self.app.update_frame(), "retained clean update");
        assert_eq!(self.app.scene().viewport, frame.viewport());
        let hits = self.app.hit_test_entries();
        assert_eq!(hits.len(), 3, "{hits:?}");
        for ((hit, node), wanted) in hits
            .iter()
            .zip(&self.nodes)
            .zip(controls(frame.viewport().width))
        {
            assert_eq!(hit.node, *node);
            if hit.node == self.nodes[2] {
                assert_eq!(hit.rect.origin, wanted.origin);
                assert_eq!(hit.rect.size.height, wanted.size.height);
                assert!(
                    hit.rect.size.width > wanted.size.width,
                    "overflow must extend past viewport"
                );
            } else {
                assert_eq!(hit.rect, wanted, "fresh hit geometry");
            }
            assert!(hit.action.is_some() && !hit.disabled);
        }
        let quads: Vec<_> = self
            .app
            .scene()
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q.rect),
                _ => None,
            })
            .collect();
        assert_eq!(
            quads,
            hits.iter().map(|h| h.rect).collect::<Vec<_>>(),
            "render/hit geometry must agree"
        );
    }

    fn dispatch(&self, outcome: RouteOutcome, expected: Option<usize>, routed: Routed) {
        assert_eq!(outcome.routed, routed);
        assert_eq!(
            outcome.click.as_ref().map(|hit| hit.node),
            expected.map(|i| self.nodes[i])
        );
        let before = self.fired.borrow().len();
        if let Some(hit) = outcome.click {
            // Clone the registered callback, then drop the tree/core borrow before invoking it.
            let action = self
                .app
                .core()
                .unwrap()
                .borrow()
                .tree()
                .actions()
                .get(hit.action.unwrap())
                .unwrap()
                .clone();
            (action.borrow_mut())(&mut RuntimeCtx::default());
        }
        let calls = self.fired.borrow();
        assert_eq!(calls.len(), before + usize::from(expected.is_some()));
        if let Some(index) = expected {
            assert_eq!(calls.last(), Some(&index));
        }
    }

    fn click(&self, router: &mut InputRouter, frame: Frame, at: Point, expected: Option<usize>) {
        let routed = if expected.is_some() {
            Routed::Consumed
        } else {
            Routed::Ignored
        };
        let hits = self.app.hit_test_entries();
        self.dispatch(pointer(router, frame, at, true, hits), None, routed);
        self.dispatch(pointer(router, frame, at, false, hits), expected, routed);
    }
}

// Narrow host adapter: router expects viewport-local physical coordinates.
// Gate NEW hits at viewport bounds, but continue forwarding the gesture so
// the existing router retains consumption on captured motion/release outside.
fn pointer(
    router: &mut InputRouter,
    frame: Frame,
    at: Point,
    pressed: bool,
    hits: &[HitTestEntry],
) -> RouteOutcome {
    router.route_cursor_moved(
        f64::from(at.x - frame.origin.0 as f32),
        f64::from(at.y - frame.origin.1 as f32),
    );
    router.route_pointer_input(
        pressed,
        if frame.contains(at) { hits } else { &[] },
        f64::from(frame.scale()),
    )
}

// This fixture deliberately emits only Quad/Text primitives. Translate the
// retained scene to the host viewport using public scene primitives; fail if
// the fixture grows another lane. No renderer viewport API is invented.
fn host_scene(app: &WgpuApp, frame: Frame) -> Scene {
    let scale = frame.scale();
    let dx = frame.origin.0 as f32 / scale;
    let dy = frame.origin.1 as f32 / scale;
    let mut scene = Scene::new(Size::new(
        frame.target.0 as f32 / scale,
        frame.target.1 as f32 / scale,
    ));
    scene.push_clip(rect(
        dx,
        dy,
        frame.viewport().width,
        frame.viewport().height,
    ));
    for mut primitive in app.scene().primitives.clone() {
        let r = match &mut primitive {
            Primitive::Quad(q) => &mut q.rect,
            Primitive::Text(t) => &mut t.rect,
            _ => panic!("unexpected fixture primitive: {primitive:?}"),
        };
        r.origin.x += dx;
        r.origin.y += dy;
        scene.push(primitive);
    }
    scene.pop_clip();
    // Host sibling after the clip: a green 16px square at physical (8,8).
    scene.push(Primitive::Quad(Quad {
        rect: rect(8.0 / scale, 8.0 / scale, 16.0 / scale, 16.0 / scale),
        fill: Color::rgb(0.0, 1.0, 0.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    }));
    scene
}

fn check_pixels(pixels: &[u8], frame: Frame) {
    let panels = controls(frame.viewport().width);
    let mut ink = [0usize; 3];
    for y in 0..frame.target.1 {
        for x in 0..frame.target.0 {
            let at = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            let local = Point::new(
                (at.x - frame.origin.0 as f32) / frame.scale(),
                (at.y - frame.origin.1 as f32) / frame.scale(),
            );
            let panel = panels.iter().position(|r| {
                local.x >= r.origin.x
                    && local.x < r.origin.x + r.size.width
                    && local.y >= r.origin.y
                    && local.y < r.origin.y + r.size.height
            });
            let offset = ((y * frame.target.0 + x) * 4) as usize;
            let actual = &pixels[offset..offset + 4];
            // Bitmap/long-quad coverage has a one-physical-pixel edge
            // fringe. Guard only silhouette perimeters INSIDE the viewport;
            // viewport scissoring and the host sibling remain byte-exact.
            let guard = 1.0 / frame.scale();
            if frame.contains(at)
                && panels.iter().any(|r| {
                    let x = local.x - r.origin.x;
                    let y = local.y - r.origin.y;
                    x >= -guard
                        && y >= -guard
                        && x < r.size.width + guard
                        && y < r.size.height + guard
                        && (x < guard
                            || y < guard
                            || x >= r.size.width - guard
                            || y >= r.size.height - guard)
                })
            {
                assert_eq!(actual[3], 255);
                continue;
            }
            if let Some(slot) = panel.filter(|_| frame.contains(at)) {
                // A/B are centered; the overflow control's repeated CLIP
                // label extends across the visible portion. Bound its ink
                // vertically and still require solid fill at top/bottom.
                let r = panels[slot];
                let near_text = (slot == 2 || (local.x - (r.origin.x + 32.0)).abs() < 20.0)
                    && (local.y - (r.origin.y + 24.0)).abs() < 18.0;
                if near_text {
                    assert_eq!(actual[3], 255);
                    if actual[..3].iter().all(|v| *v > 128) {
                        ink[slot] += 1;
                    }
                } else {
                    assert_eq!(
                        actual,
                        [255, 0, 0, 255],
                        "control pixel ({x},{y}) {frame:?}"
                    );
                }
            } else {
                let wanted = if (8..24).contains(&x) && (8..24).contains(&y) {
                    [0, 255, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                assert_eq!(actual, wanted, "host/scissor pixel ({x},{y}) {frame:?}");
            }
        }
    }
    for count in &ink {
        assert!(
            *count as f32 > 16.0 * frame.scale().powi(2),
            "missing visible label"
        );
    }
}

fn frames() -> [Frame; 7] {
    let initial = Frame {
        target: (1280, 720),
        origin: (64, 48),
        extent: (1024, 600),
        dpi: 1.0,
        ui_scale: 1.0,
    };
    let resized = Frame {
        target: (1536, 960),
        origin: (96, 64),
        extent: (1280, 800),
        ..initial
    };
    [
        initial,
        resized,
        Frame {
            dpi: 2.0,
            ..resized
        },
        Frame {
            dpi: 2.0,
            ui_scale: 1.5,
            ..resized
        },
        Frame {
            dpi: 2.0,
            ui_scale: 2.0,
            ..resized
        },
        Frame {
            dpi: 2.0,
            ..resized
        },
        initial,
    ]
}

fn main() {
    let output = std::env::args_os().nth(1);
    pollster::block_on(run(output.as_deref().map(Path::new)));
}

async fn run(output: Option<&Path>) {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions::default())
        .await
        .expect("host adapter required; no silent skip");
    let info = adapter.get_info();
    println!(
        "retained_input_coordinates adapter={:?} backend={:?} device_type={:?} slug={}",
        info.name,
        info.backend,
        info.device_type,
        cfg!(feature = "slug")
    );
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .expect("host device required");
    let mut renderer = EmbeddedRenderer::new(&device, FORMAT, EmbeddedColorSpace::Linear);
    let mut fixture = Fixture::new();
    #[cfg(feature = "slug")]
    renderer.set_slug_font(fixture.app.slug_font_id());
    if let Some(output) = output {
        std::fs::create_dir_all(output).unwrap();
    }
    let cases = frames();
    let mut router = InputRouter::default();
    let mut previous = None;
    let mut previous_right = None;
    let mut first_pixels = None;
    for (index, frame) in cases.into_iter().enumerate() {
        if let (Some(old_frame), Some(stale)) = (previous, previous_right) {
            fixture.dispatch(
                pointer(
                    &mut router,
                    old_frame,
                    stale,
                    true,
                    fixture.app.hit_test_entries(),
                ),
                None,
                Routed::Consumed,
            );
        }
        fixture.update(frame, previous);
        if let Some(stale) = previous_right {
            // Held press must use the rebuilt hit list at release, even
            // without a fresh physical cursor event after the host change.
            fixture.dispatch(
                pointer(
                    &mut router,
                    frame,
                    stale,
                    false,
                    fixture.app.hit_test_entries(),
                ),
                None,
                Routed::Consumed,
            );
        }
        let scene = host_scene(&fixture.app, frame);
        let pixels = support::render_frame(
            &device,
            &queue,
            &mut renderer,
            &scene,
            fixture.app.text_system().as_ref(),
            frame.target.0,
            frame.target.1,
        );
        check_pixels(&pixels, frame);
        #[cfg(feature = "slug")]
        assert!(renderer.last_frame_slug_bytes() > 0);
        if index == 0 {
            first_pixels = Some(pixels.clone());
        }
        if index == cases.len() - 1 {
            assert_eq!(Some(&pixels), first_pixels.as_ref(), "return image");
        }
        if let Some(output) = output {
            let mut png = png::Encoder::new(
                std::io::BufWriter::new(
                    std::fs::File::create(output.join(format!("frame-{index:02}.png"))).unwrap(),
                ),
                frame.target.0,
                frame.target.1,
            );
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        let boxes = controls(frame.viewport().width);
        for (i, r) in boxes.iter().enumerate() {
            // CLIP is wider than the viewport: use its visible left portion.
            let local = Point::new(r.origin.x + 32.0, r.origin.y + 24.0);
            fixture.click(&mut router, frame, frame.physical(local), Some(i));
        }
        // Host background; negative coordinates; exact right/bottom and
        // all four outside edges, including the still-existing CLIP hit rect.
        for p in [
            Point::new(-1.0, -1.0),
            frame.physical(Point::new(4.0, 4.0)),
            Point::new(frame.origin.0 as f32 - 1.0, frame.origin.1 as f32 + 32.0),
            Point::new(frame.origin.0 as f32 + 32.0, frame.origin.1 as f32 - 1.0),
            frame.physical(Point::new(frame.viewport().width, boxes[2].origin.y + 24.0)),
            frame.physical(Point::new(32.0, frame.viewport().height)),
        ] {
            fixture.click(&mut router, frame, p, None);
        }
        let right = frame.physical(Point::new(
            boxes[1].origin.x + 32.0,
            boxes[1].origin.y + 24.0,
        ));
        if let Some(stale) = previous_right {
            fixture.click(&mut router, frame, stale, None);
        }
        // Capture belongs to UI through release outside. No callback fires.
        fixture.dispatch(
            pointer(
                &mut router,
                frame,
                right,
                true,
                fixture.app.hit_test_entries(),
            ),
            None,
            Routed::Consumed,
        );
        let outside = frame.physical(Point::new(
            frame.viewport().width + 4.0,
            boxes[2].origin.y + 24.0,
        ));
        let motion = router.route_cursor_moved(
            f64::from(outside.x - frame.origin.0 as f32),
            f64::from(outside.y - frame.origin.1 as f32),
        );
        fixture.dispatch(motion, None, Routed::Consumed);
        fixture.dispatch(
            pointer(
                &mut router,
                frame,
                outside,
                false,
                fixture.app.hit_test_entries(),
            ),
            None,
            Routed::Consumed,
        );
        fixture.click(&mut router, frame, outside, None);
        println!("case={index} target={:?} origin={:?} viewport={:?} dpi={} ui_scale={} pixels=pass callbacks=pass outside=pass capture=pass stale={} submissions=1", frame.target, frame.origin, frame.extent, frame.dpi, frame.ui_scale, previous_right.is_some());
        previous = Some(frame);
        previous_right = Some(right);
    }
    assert_eq!(fixture.fired.borrow().len(), cases.len() * 3);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_scene_and_routing_refresh_together() {
        let mut fixture = Fixture::new();
        let mut router = InputRouter::default();
        let mut previous = None;
        let mut old_hits: Vec<HitTestEntry> = Vec::new();
        for frame in frames() {
            fixture.update(frame, previous);
            let b = controls(frame.viewport().width)[1];
            let at = frame.physical(Point::new(b.origin.x + 32.0, b.origin.y + 24.0));
            if old_hits
                .iter()
                .find(|h| h.node == fixture.nodes[1])
                .is_some_and(|h| h.rect != b)
            {
                // A stale saved hit list cannot stand in for the new
                // retained frame: it misses B or fires the old CLIP control
                // at the newly painted B point.
                let mut stale_router = InputRouter::default();
                assert!(pointer(&mut stale_router, frame, at, true, &old_hits)
                    .click
                    .is_none());
                assert_ne!(
                    pointer(&mut stale_router, frame, at, false, &old_hits)
                        .click
                        .map(|hit| hit.node),
                    Some(fixture.nodes[1])
                );
            }
            fixture.click(&mut router, frame, at, Some(1));
            old_hits = fixture.app.hit_test_entries().to_vec();
            previous = Some(frame);
        }
        assert_eq!(&*fixture.fired.borrow(), &[1; 7]);
    }
}
