use std::collections::HashSet;

use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
use mikui_wgpu::{
    components::{label, WgpuResizable},
    CornerRadii, Insets, Point, Quad, Rect, Scene, Size, WgpuApp, WgpuTheme,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalPosition,
    event::{DeviceId, ElementState, KeyEvent, MouseButton, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey, PhysicalKey},
    window::WindowId,
};

#[cfg(all(test, feature = "offscreen"))]
#[path = "acceptance.rs"]
mod acceptance;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pointer {
    Mouse(DeviceId),
    Touch(DeviceId, u64),
}

struct Demo<P> {
    splits: [WgpuResizable<P>; 2],
    owner: Option<(usize, P)>,
}

impl<P: Copy + Eq> Demo<P> {
    fn new(rtl: bool) -> Self {
        let limits = PanelLimits {
            min: 20.0,
            max: 75.0,
        };
        let splits = [
            ResizableOrientation::Horizontal,
            ResizableOrientation::Vertical,
        ]
        .map(|axis| WgpuResizable::new(Resizable::new(axis, 40.0, limits, limits).unwrap(), rtl));
        Self {
            splits,
            owner: None,
        }
    }

    fn scene(&mut self, size: Size, theme: &WgpuTheme) -> Scene {
        let mut scene = Scene::new(size);
        let viewport = Rect::new(Point::new(0.0, 0.0), size);
        let width = ((size.width - 48.0) / 2.0).max(0.0);
        label(
            &mut scene,
            Rect::new(
                Point::new(16.0, 16.0),
                Size::new((size.width - 32.0).max(0.0), 24.0),
            ),
            "Drag a divider, or use Tab, arrow keys, Home and End.",
            theme.body_style(),
        );
        for (index, split) in self.splits.iter_mut().enumerate() {
            let bounds = Rect::new(
                Point::new(16.0 + index as f32 * (width + 16.0), 56.0),
                Size::new(width, (size.height - 72.0).max(0.0)),
            );
            split.set_bounds(bounds, viewport);
            split.paint(&mut scene, theme, |scene, panel, rect| {
                scene.quad(Quad {
                    // Deliberate overflow, clipped by the split.
                    rect: rect.expand(12.0),
                    fill: [theme.tokens.muted, theme.tokens.surface_sunken][panel],
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
                label(
                    scene,
                    rect.inset(Insets::all(12.0)),
                    [["Left / right", "Secondary"], ["Up / down", "Secondary"]][index][panel],
                    theme.body_style(),
                );
            });
        }
        scene
    }

    fn focus(&mut self, index: Option<usize>) {
        for (i, split) in self.splits.iter_mut().enumerate() {
            split.set_focused(index == Some(i));
        }
    }

    fn tab(&mut self, reverse: bool) -> bool {
        let focused = self.splits.iter().position(WgpuResizable::is_focused);
        let first = usize::from(reverse);
        let start = focused.map_or(first, |i| 1 - i);
        let next = [start, 1 - start].into_iter().find(|&index| {
            self.splits[index]
                .regions()
                .is_some_and(|r| r.divider_hit.is_some())
        });
        self.focus(next);
        next.is_some()
    }

    fn key_down(&mut self, key: &str, modified: bool) -> bool {
        self.splits
            .iter_mut()
            .any(|split| split.key_down(key, modified))
    }

    fn pointer_down(&mut self, pointer: P, point: Point) -> bool {
        if self.owner.is_some() {
            return self.owner.is_some_and(|(_, owner)| owner == pointer);
        }
        let target = self
            .splits
            .iter_mut()
            .rposition(|split| split.pointer_down(pointer, point));
        self.focus(target);
        self.owner = target.map(|index| (index, pointer));
        target.is_some()
    }

    fn pointer_moved(&mut self, pointer: P, point: Point) -> bool {
        let Some((index, _)) = self.owner.filter(|(_, owner)| *owner == pointer) else {
            return false;
        };
        self.splits[index].pointer_moved(&pointer, point);
        true
    }

    fn pointer_up(&mut self, pointer: P, cancelled: bool) -> bool {
        let Some((index, _)) = self.owner.filter(|(_, owner)| *owner == pointer) else {
            return false;
        };
        self.owner = None;
        if cancelled {
            self.splits[index].pointer_cancelled(&pointer);
        } else {
            self.splits[index].pointer_up(&pointer);
        }
        true
    }

    fn cancel_drag(&mut self) {
        if let Some((index, _)) = self.owner {
            self.splits[index].cancel_drag();
        }
        // Keep ownership until release, even if a resize rolled back the preview.
    }
}

struct Host {
    app: WgpuApp,
    demo: Demo<Pointer>,
    cursor: Option<(DeviceId, Point)>,
    modifiers: ModifiersState,
    keys: HashSet<PhysicalKey>,
    smoke_frames: Option<u32>,
}

impl Host {
    fn point(&self, position: PhysicalPosition<f64>) -> Point {
        // The surface and scene viewport already include OS DPI and UI scale.
        let viewport = self.app.scene().viewport;
        let (width, height) = self.app.renderer().map_or((0, 0), |r| r.size());
        logical_point(position, viewport, (width, height))
    }

    fn key(&mut self, event: &KeyEvent) -> bool {
        if event.state == ElementState::Released {
            return self.keys.remove(&event.physical_key);
        }
        let owned = self.keys.contains(&event.physical_key);
        if event.repeat && !owned {
            return false;
        }
        let Key::Named(key) = event.logical_key else {
            return owned;
        };
        let other_modifier =
            self.modifiers.control_key() || self.modifiers.alt_key() || self.modifiers.super_key();
        let shift = self.modifiers.shift_key();
        let handled = match key {
            NamedKey::Tab => !other_modifier && (owned || self.demo.tab(shift)),
            NamedKey::ArrowLeft => self.demo.key_down("ArrowLeft", other_modifier || shift),
            NamedKey::ArrowRight => self.demo.key_down("ArrowRight", other_modifier || shift),
            NamedKey::ArrowUp => self.demo.key_down("ArrowUp", other_modifier || shift),
            NamedKey::ArrowDown => self.demo.key_down("ArrowDown", other_modifier || shift),
            NamedKey::Home => self.demo.key_down("Home", other_modifier || shift),
            NamedKey::End => self.demo.key_down("End", other_modifier || shift),
            _ => false,
        };
        if handled {
            self.keys.insert(event.physical_key);
        }
        handled || owned
    }

    fn reset_input(&mut self) {
        self.demo.cancel_drag();
        self.demo.owner = None;
        self.demo.focus(None);
        self.cursor = None;
        self.keys.clear();
        self.modifiers = ModifiersState::empty();
    }
}

// Use the ratio of the two coordinate spaces even on fractional-DPI surfaces.
fn logical_point(position: PhysicalPosition<f64>, viewport: Size, surface: (u32, u32)) -> Point {
    let (width, height) = surface;
    Point::new(
        (position.x * f64::from(viewport.width) / f64::from(width.max(1))) as f32,
        (position.y * f64::from(viewport.height) / f64::from(height.max(1))) as f32,
    )
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.app.resumed(event_loop);
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.reset_input();
    }

    fn window_event(&mut self, loop_: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        let mut repaint = false;
        let consumed = match &event {
            WindowEvent::RedrawRequested => {
                let scene = self.demo.scene(self.app.scene().viewport, self.app.theme());
                self.app.set_scene(scene);
                false
            }
            WindowEvent::CursorMoved {
                device_id,
                position,
            } => {
                let point = self.point(*position);
                self.cursor = Some((*device_id, point));
                self.demo.pointer_moved(Pointer::Mouse(*device_id), point)
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                false
            }
            WindowEvent::MouseInput {
                device_id,
                state,
                button: MouseButton::Left,
            } => {
                let pointer = Pointer::Mouse(*device_id);
                if *state == ElementState::Released {
                    self.demo.pointer_up(pointer, false)
                } else {
                    repaint = true;
                    self.cursor
                        .filter(|(device, _)| device == device_id)
                        .is_some_and(|(_, point)| self.demo.pointer_down(pointer, point))
                }
            }
            WindowEvent::Touch(touch) => {
                let pointer = Pointer::Touch(touch.device_id, touch.id);
                let point = self.point(touch.location);
                match touch.phase {
                    TouchPhase::Started => {
                        repaint = true;
                        self.demo.pointer_down(pointer, point)
                    }
                    TouchPhase::Moved => self.demo.pointer_moved(pointer, point),
                    TouchPhase::Ended => {
                        self.demo.pointer_moved(pointer, point);
                        self.demo.pointer_up(pointer, false)
                    }
                    TouchPhase::Cancelled => self.demo.pointer_up(pointer, true),
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(event),
            WindowEvent::ModifiersChanged(event) => {
                self.modifiers = event.state();
                false
            }
            WindowEvent::Focused(false) => {
                self.reset_input();
                repaint = true;
                false
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.cursor = None;
                self.demo.cancel_drag();
                repaint = true;
                false
            }
            _ => false,
        };
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        if !consumed {
            self.app.window_event(loop_, window, event);
        }
        if repaint || consumed {
            let scene = self.demo.scene(self.app.scene().viewport, self.app.theme());
            self.app.set_scene(scene);
            self.app.request_redraw();
        }
        if redraw {
            if let Some(frames) = &mut self.smoke_frames {
                *frames += 1;
                if *frames == 3 {
                    assert!(self.app.renderer().is_some());
                    assert!(self
                        .demo
                        .splits
                        .iter()
                        .all(|split| split.regions().is_some()));
                    println!("Resizable native window smoke: three redraws");
                    loop_.exit();
                } else {
                    self.app.request_redraw();
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.app.about_to_wait(event_loop);
    }
}

fn app(size: Size) -> WgpuApp {
    let scene = Scene::new(size);
    #[cfg(feature = "slug")]
    {
        let mut text = mikui_text::CompositeTextSystem::new();
        let font = text
            .register_sfnt_face(
                std::sync::Arc::from(
                    &include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf")[..],
                ),
                0,
            )
            .unwrap();
        let mut app = WgpuApp::with_text_system(scene, std::sync::Arc::new(text));
        app.set_slug_font_id(Some(font));
        app
    }
    #[cfg(not(feature = "slug"))]
    WgpuApp::new(scene)
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = app(Size::new(800.0, 480.0)).with_window_title("Resizable panels");
    if std::env::args().any(|arg| arg == "--ui-scale=1.25") {
        app.set_ui_scale(1.25);
    }
    EventLoop::new()?.run_app(&mut Host {
        app,
        demo: Demo::new(std::env::args().any(|arg| arg == "--rtl")),
        cursor: None,
        modifiers: ModifiersState::empty(),
        keys: HashSet::new(),
        smoke_frames: std::env::args()
            .any(|arg| arg == "--window-smoke")
            .then_some(0),
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_pointer_owns_release_even_after_the_viewport_changes() {
        let viewport = Size::new(400.0, 280.0);
        let surface = (1000, 700);
        let theme = WgpuTheme::default();
        let mut demo = Demo::<u8>::new(false);
        demo.scene(viewport, &theme);
        let divider = demo.splits[0].regions().unwrap().divider.center();
        let physical =
            PhysicalPosition::new(f64::from(divider.x) * 2.5, f64::from(divider.y) * 2.5);
        let origin = logical_point(physical, viewport, surface);
        assert!(demo.pointer_down(1, origin));
        let moved = logical_point(
            PhysicalPosition::new(physical.x + 38.0, physical.y),
            viewport,
            surface,
        );
        assert!(demo.pointer_moved(1, moved));
        assert!((demo.splits[0].model().sizes()[0] - 50.0).abs() < 0.00001);
        demo.scene(Size::new(320.0, 240.0), &theme);
        assert_eq!(demo.splits[0].model().sizes(), [40.0, 60.0]);
        assert!(!demo.pointer_up(2, false));
        assert!(demo.pointer_up(1, false));
        assert!(!demo.pointer_up(1, false));
    }
}
