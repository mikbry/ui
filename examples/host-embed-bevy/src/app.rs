//! The Bevy half: scene, input plumbing and the render-world overlay pass.

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::upscaling::upscaling;
use bevy::core_pipeline::Core3d;
use bevy::input::ButtonState;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::renderer::{RenderContext, RenderQueue, ViewQuery};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::render::view::ViewTarget;
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use bevy::window::{ExitCondition, PrimaryWindow, RawHandleWrapper, WindowEvent};
use bevy::winit::WinitPlugin;
use mikui_graphics::{EmbeddedColorSpace, EmbeddedRenderer, Point, Size, WgpuTheme};
use mikui_text::CompositeTextSystem;

use std::sync::{Arc, Mutex};

use crate::hud::{build_scene, resolve_viewport, HudEvent, HudKey, HudState, MIN_VIEWPORT};
use crate::smoke::{
    hud_rendered, scene_rendered, verify_artifact, CaptureOutcome, Frame, Smoke, SmokeAction,
};

/// HUD state plus the logical viewport it is laid out for; extracted to the
/// render world every frame.
#[derive(Resource, Clone)]
struct Hud {
    state: HudState,
    viewport: Size,
    /// Display scale at the end of the previous frame.
    scale: f32,
}

impl Default for Hud {
    fn default() -> Self {
        Self {
            state: HudState::default(),
            viewport: Size::new(1280.0, 720.0),
            scale: 1.0,
        }
    }
}

/// The primary window's geometry at the moment the platform window was
/// created: logical size and display scale. Bevy's winit runner applies the
/// native resize / scale events of the first batch to the `Window` *before*
/// the first `app.update()`, so `Startup` can no longer see this geometry on
/// the window itself; it is captured by an observer at creation instead.
#[derive(Resource, Default)]
struct SpawnGeometry(Option<(Size, f32)>);

/// Record the primary window's geometry when `C` is added to it. Registered
/// for [`RawHandleWrapper`], which `create_windows` inserts right after the
/// platform window exists and before any native event is delivered.
fn capture_spawn_geometry<C: Component>(
    added: On<Add<C>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut spawn: ResMut<SpawnGeometry>,
) {
    if spawn.0.is_some() {
        return;
    }
    if let Ok(w) = windows.get(added.entity) {
        spawn.0 = Some((Size::new(w.width(), w.height()), w.scale_factor()));
    }
}

/// Seed the HUD with the geometry the window was created with, before any
/// window event is replayed: events of the first frame (a click, then a
/// resize or scale change) resolve against it, never against the window's
/// already-final state. Falls back to the window's current state when no
/// creation geometry was captured (no platform window event loop).
fn seed_hud(
    mut hud: ResMut<Hud>,
    spawn: Res<SpawnGeometry>,
    windows: Query<&Window, With<PrimaryWindow>>,
    smoke: Option<Res<SmokeTarget>>,
) {
    let offscreen = smoke.is_some().then_some(SMOKE_SIZE);
    let window = windows.single().ok();
    let seed = spawn.0.or_else(|| {
        let viewport =
            resolve_viewport(window.map(|w| Size::new(w.width(), w.height())), offscreen)?;
        Some((viewport, window.map_or(1.0, |w| w.scale_factor())))
    });
    if let Some((viewport, scale)) = seed {
        hud.viewport = viewport;
        hud.scale = scale;
        hud.state.scale = scale;
    }
}

/// Copy the main-world HUD into the render world each frame.
fn extract_hud(mut commands: Commands, hud: Extract<Res<Hud>>) {
    commands.insert_resource(hud.clone());
}

/// Marks meshes the "Spin" row rotates.
#[derive(Component)]
struct Spinner;

pub fn run() -> std::process::ExitCode {
    let mut app = App::new();
    if smoke_path().is_some() {
        // Headless: no window, no winit event loop (works without a display
        // server); a plain schedule runner drives frames and the camera
        // renders to an image.
        app.add_plugins((
            DefaultPlugins
                .build()
                .disable::<WinitPlugin>()
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                }),
            ScheduleRunnerPlugin::default(),
        ));
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(main_window()),
            ..default()
        }));
    }
    app.init_resource::<Hud>()
        .init_resource::<SpawnGeometry>()
        .init_resource::<CaptureResult>()
        .add_observer(capture_spawn_geometry::<RawHandleWrapper>)
        .add_systems(Startup, (setup_scene, seed_hud.after(setup_scene)))
        .add_systems(Update, (hud_input, animate_scene).chain())
        .add_systems(Update, screenshot_smoke);

    let render_app = app.sub_app_mut(RenderApp);
    render_app.add_systems(ExtractSchedule, extract_hud);
    render_app.add_systems(
        Core3d,
        // Bevy's own `upscaling` is ordered after `PostProcess`, so the
        // overlay must follow it directly (not join the `PostProcess` set).
        mikui_overlay.after(upscaling),
    );
    match app.run() {
        AppExit::Success => std::process::ExitCode::SUCCESS,
        AppExit::Error(code) => std::process::ExitCode::from(code.get()),
    }
}

/// The interactive window. It cannot be resized below [`MIN_VIEWPORT`], so
/// every HUD control stays reachable (Bevy's default minimum is 180 x 120).
fn main_window() -> Window {
    Window {
        title: "mikui over Bevy".into(),
        resize_constraints: WindowResizeConstraints {
            min_width: MIN_VIEWPORT.width,
            min_height: MIN_VIEWPORT.height,
            ..default()
        },
        ..default()
    }
}

/// `MIKUI_BEVY_SCREENSHOT=<file.png>` selects headless smoke mode.
fn smoke_path() -> Option<String> {
    std::env::var("MIKUI_BEVY_SCREENSHOT").ok()
}

/// Offscreen target used by the screenshot smoke (set in `setup_scene`).
#[derive(Resource)]
struct SmokeTarget(Handle<Image>);

fn setup_scene(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut camera = commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 3.5, 8.0).looking_at(Vec3::new(0.0, 0.5, 0.0), Vec3::Y),
    ));
    if smoke_path().is_some() {
        // Smoke mode renders to an image instead of the swapchain, so the
        // overlay can be verified headlessly (no visible window needed).
        let mut image = Image::new_target_texture(
            SMOKE_SIZE.0,
            SMOKE_SIZE.1,
            TextureFormat::Rgba8UnormSrgb,
            None,
        );
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let handle = images.add(image);
        camera.insert(RenderTarget::Image(handle.clone().into()));
        commands.insert_resource(SmokeTarget(handle));
    }
    commands.spawn((
        DirectionalLight {
            illuminance: LIGHT_BRIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(14.0, 14.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.25, 0.28, 0.32))),
    ));
    let shapes = [
        (
            meshes.add(Cuboid::new(1.4, 1.4, 1.4)),
            Color::srgb(0.9, 0.35, 0.3),
            -2.6,
        ),
        (
            meshes.add(Sphere::new(0.9)),
            Color::srgb(0.3, 0.7, 0.9),
            0.0,
        ),
        (
            meshes.add(Torus::new(0.35, 0.8)),
            Color::srgb(0.95, 0.8, 0.3),
            2.6,
        ),
    ];
    for (mesh, color, x) in shapes {
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(materials.add(color)),
            Transform::from_xyz(x, 1.0, 0.0),
            Spinner,
        ));
    }
}

const SMOKE_SIZE: (u32, u32) = (1280, 720);
const LIGHT_BRIGHT: f32 = 12_000.0;
const LIGHT_DIM: f32 = 2_500.0;

/// Decode one Bevy window event into the engine-independent HUD vocabulary.
/// `None` for everything the HUD does not care about.
fn decode(event: &WindowEvent) -> Option<HudEvent> {
    match event {
        WindowEvent::CursorMoved(m) => Some(HudEvent::PointerMoved(Point::new(
            m.position.x,
            m.position.y,
        ))),
        WindowEvent::WindowResized(r) => Some(HudEvent::Resized(Size::new(r.width, r.height))),
        WindowEvent::WindowScaleFactorChanged(s) => {
            Some(HudEvent::ScaleChanged(s.scale_factor as f32))
        }
        WindowEvent::CursorLeft(_) => Some(HudEvent::PointerLeft),
        WindowEvent::MouseButtonInput(b)
            if b.button == MouseButton::Left && b.state == ButtonState::Pressed =>
        {
            Some(HudEvent::PrimaryPressed)
        }
        WindowEvent::KeyboardInput(k) if k.state == ButtonState::Pressed && !k.repeat => {
            let key = match k.key_code {
                KeyCode::ArrowUp => HudKey::Up,
                KeyCode::ArrowDown => HudKey::Down,
                KeyCode::Enter => HudKey::Activate,
                KeyCode::Tab => HudKey::TogglePanel,
                _ => return None,
            };
            Some(HudEvent::Key(key))
        }
        _ => None,
    }
}

/// Feed Bevy's window events, in arrival order, to the engine-independent
/// HUD module.
fn hud_input(
    mut hud: ResMut<Hud>,
    mut events: MessageReader<WindowEvent>,
    windows: Query<&Window, With<PrimaryWindow>>,
    time: Res<Time>,
    smoke: Option<Res<SmokeTarget>>,
) {
    let offscreen = smoke.is_some().then_some(SMOKE_SIZE);
    let window = windows.single().ok();
    let Some(viewport) =
        resolve_viewport(window.map(|w| Size::new(w.width(), w.height())), offscreen)
    else {
        return;
    };
    let scale = window.map_or(1.0, |w| w.scale_factor());
    let events: Vec<HudEvent> = events.read().filter_map(decode).collect();
    // Events resolve against the geometry current when they arrived: the
    // previous frame's end state (the spawn geometry on the first frame),
    // followed in order through `Resized` and `ScaleChanged` events.
    let start = (hud.viewport, hud.scale);
    hud.state.elapsed_secs = time.elapsed_secs();
    hud.state.frame(start, events, viewport, scale);
    // The window's final geometry is the truth for this frame's drawing.
    hud.viewport = viewport;
    hud.scale = scale;
}

/// Apply the HUD's choices to the 3D scene.
fn animate_scene(
    hud: Res<Hud>,
    time: Res<Time>,
    mut spinners: Query<&mut Transform, With<Spinner>>,
    mut lights: Query<&mut DirectionalLight>,
) {
    if hud.state.spinning {
        for mut t in &mut spinners {
            t.rotate_y(time.delta_secs() * 0.9);
            t.rotate_x(time.delta_secs() * 0.4);
        }
    }
    let target = if hud.state.dimmed {
        LIGHT_DIM
    } else {
        LIGHT_BRIGHT
    };
    for mut l in &mut lights {
        l.illuminance = target;
    }
}

/// Render-world state: built lazily against Bevy's own device.
struct OverlayGpu {
    renderer: EmbeddedRenderer,
    format: bevy::render::render_resource::TextureFormat,
    text: CompositeTextSystem,
    theme: WgpuTheme,
}

/// Records mikui's UI pass into Bevy's encoder, onto the camera's final
/// output texture, after Bevy's own upscaling pass.
fn mikui_overlay(
    view: ViewQuery<(&ViewTarget, &ExtractedCamera)>,
    hud: Res<Hud>,
    queue: Res<RenderQueue>,
    mut gpu: Local<Option<OverlayGpu>>,
    mut ctx: RenderContext,
) {
    let (target, camera) = view.into_inner();
    let (Some(out), Some(format), Some(size)) = (
        target.out_texture(),
        target.out_texture_view_format(),
        camera.physical_target_size,
    ) else {
        return;
    };

    if gpu.as_ref().is_none_or(|g| g.format != format) {
        let color_space = if format.is_srgb() {
            EmbeddedColorSpace::Linear
        } else {
            EmbeddedColorSpace::EncodedUnorm
        };
        *gpu = Some(OverlayGpu {
            renderer: EmbeddedRenderer::new(ctx.render_device().wgpu_device(), format, color_space),
            format,
            text: CompositeTextSystem::new(),
            theme: WgpuTheme::default(),
        });
    }
    let gpu = gpu.as_mut().expect("just initialised");
    let scene = build_scene(hud.viewport, &hud.state, &gpu.theme);
    let device = ctx.render_device().wgpu_device().clone();
    gpu.renderer.render_into(
        &device,
        &queue,
        ctx.command_encoder(),
        out,
        (size.x, size.y),
        &scene,
        &gpu.text,
    );
}

/// Shared slot the capture observer fills once the screenshot is saved (or
/// failed to save).
#[derive(Resource, Default, Clone)]
struct CaptureResult(Arc<Mutex<Option<CaptureOutcome>>>);

/// Smoke hook: with `MIKUI_BEVY_SCREENSHOT=<file.png>` set, capture the
/// offscreen target after warm-up and exit. Success is reported only after
/// the file is confirmed written; a failed save or a timeout exits non-zero.
fn screenshot_smoke(
    mut commands: Commands,
    mut smoke: Local<Smoke>,
    target: Option<Res<SmokeTarget>>,
    result: Res<CaptureResult>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(path) = smoke_path() else {
        return;
    };
    let Some(target) = target else { return };
    let outcome = result.0.lock().expect("capture slot").clone();
    match smoke.step(outcome.as_ref()) {
        SmokeAction::Wait => {}
        SmokeAction::RequestCapture => {
            let slot = result.0.clone();
            *slot.lock().expect("capture slot") = None;
            commands.spawn(Screenshot::image(target.0.clone())).observe(
                move |captured: On<ScreenshotCaptured>| {
                    let outcome = captured
                        .image
                        .clone()
                        .try_into_dynamic()
                        .map_err(|e| format!("convert screenshot: {e}"))
                        .and_then(|img| {
                            let rgba = img.to_rgba8();
                            let (px, w, h) = (rgba.as_raw(), rgba.width(), rgba.height());
                            if !scene_rendered(px, w, h) {
                                return Ok(Frame::SceneMissing);
                            }
                            if !hud_rendered(px, w, h) {
                                return Ok(Frame::HudMissing);
                            }
                            img.save(&path)
                                .map_err(|e| format!("save {path}: {e}"))
                                .and_then(|()| verify_artifact(std::path::Path::new(&path)))
                                .map(|()| Frame::Ready)
                        });
                    *slot.lock().expect("capture slot") = Some(outcome);
                },
            );
        }
        SmokeAction::Exit(Ok(())) => {
            exit.write(AppExit::Success);
        }
        SmokeAction::Exit(Err(msg)) => {
            eprintln!("host-embed-bevy smoke failed: {msg}");
            exit.write(AppExit::error());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::mouse::MouseButtonInput;
    use bevy::window::CursorMoved;

    fn key(code: KeyCode, state: ButtonState, repeat: bool) -> WindowEvent {
        WindowEvent::KeyboardInput(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state,
            text: None,
            repeat,
            window: Entity::PLACEHOLDER,
        })
    }

    #[test]
    fn decodes_window_events_into_hud_events_in_order() {
        let stream = [
            WindowEvent::CursorMoved(CursorMoved {
                window: Entity::PLACEHOLDER,
                position: Vec2::new(10.0, 20.0),
                delta: None,
            }),
            WindowEvent::MouseButtonInput(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window: Entity::PLACEHOLDER,
            }),
            key(KeyCode::Enter, ButtonState::Pressed, false),
            key(KeyCode::ArrowDown, ButtonState::Pressed, false),
        ];
        let decoded: Vec<_> = stream.iter().filter_map(decode).collect();
        assert_eq!(
            decoded,
            [
                HudEvent::PointerMoved(Point::new(10.0, 20.0)),
                HudEvent::PrimaryPressed,
                HudEvent::Key(HudKey::Activate),
                HudEvent::Key(HudKey::Down),
            ]
        );
    }

    #[test]
    fn decodes_resize_in_order_with_pointer_events() {
        use bevy::window::WindowResized;
        let stream = [
            WindowEvent::MouseButtonInput(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window: Entity::PLACEHOLDER,
            }),
            WindowEvent::WindowResized(WindowResized {
                window: Entity::PLACEHOLDER,
                width: 1280.0,
                height: 764.0,
            }),
        ];
        let decoded: Vec<_> = stream.iter().filter_map(decode).collect();
        assert_eq!(
            decoded,
            [
                HudEvent::PrimaryPressed,
                HudEvent::Resized(Size::new(1280.0, 764.0)),
            ]
        );
    }

    #[test]
    fn decodes_scale_factor_change_in_order_with_pointer_events() {
        use bevy::window::WindowScaleFactorChanged;
        let stream = [
            WindowEvent::WindowScaleFactorChanged(WindowScaleFactorChanged {
                window: Entity::PLACEHOLDER,
                scale_factor: 2.0,
            }),
            WindowEvent::MouseButtonInput(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window: Entity::PLACEHOLDER,
            }),
        ];
        let decoded: Vec<_> = stream.iter().filter_map(decode).collect();
        assert_eq!(
            decoded,
            [HudEvent::ScaleChanged(2.0), HudEvent::PrimaryPressed]
        );
    }

    /// Stand-in for the component `create_windows` inserts at creation.
    #[derive(Component)]
    struct Created;

    /// Spawn a primary window of `spawned` (physical px, scale), mark it
    /// created, then — before the very first update — move the window to `end`
    /// and send `events` as one batch, as Bevy's winit runner does. The single
    /// `app.update()` runs Startup (seeding the HUD) and `hud_input` together.
    fn run_hud_input(
        spawned: ((u32, u32), f32),
        end: ((u32, u32), f32),
        events: Vec<WindowEvent>,
    ) -> Hud {
        use bevy::window::WindowResolution;
        let window = |(physical, scale): ((u32, u32), f32)| Window {
            resolution: WindowResolution::new(physical.0, physical.1)
                .with_scale_factor_override(scale),
            ..default()
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<WindowEvent>()
            .init_resource::<Hud>()
            .init_resource::<SpawnGeometry>()
            .add_observer(capture_spawn_geometry::<Created>)
            .add_systems(Startup, seed_hud)
            .add_systems(Update, hud_input);
        let entity = app.world_mut().spawn((window(spawned), PrimaryWindow)).id();
        app.world_mut().entity_mut(entity).insert(Created);
        *app.world_mut().get_mut::<Window>(entity).unwrap() = window(end);
        for e in events {
            app.world_mut().write_message(e);
        }
        app.update();
        app.world().resource::<Hud>().clone()
    }

    fn cursor(x: f32, y: f32) -> WindowEvent {
        WindowEvent::CursorMoved(CursorMoved {
            window: Entity::PLACEHOLDER,
            position: Vec2::new(x, y),
            delta: None,
        })
    }

    fn left_press() -> WindowEvent {
        WindowEvent::MouseButtonInput(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        })
    }

    fn scale_change(scale: f64) -> WindowEvent {
        use bevy::window::WindowScaleFactorChanged;
        WindowEvent::WindowScaleFactorChanged(WindowScaleFactorChanged {
            window: Entity::PLACEHOLDER,
            scale_factor: scale,
        })
    }

    fn resized(w: f32, h: f32) -> WindowEvent {
        use bevy::window::WindowResized;
        WindowEvent::WindowResized(WindowResized {
            window: Entity::PLACEHOLDER,
            width: w,
            height: h,
        })
    }

    fn row_center(viewport: Size, row: usize) -> Point {
        let r = crate::hud::HudLayout::new(viewport).rows[row];
        Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        )
    }

    #[test]
    fn hud_input_first_batch_move_at_1x_then_2x_then_click_hits_the_row() {
        // Spawned 1280x960 px at 1x; ends 2x = 640x480 logical.
        let viewport = Size::new(640.0, 480.0);
        let target = row_center(viewport, 1);
        let hud = run_hud_input(
            ((1280, 960), 1.0),
            ((1280, 960), 2.0),
            vec![
                cursor(target.x * 2.0, target.y * 2.0),
                scale_change(2.0),
                left_press(),
            ],
        );
        assert_eq!(hud.state.pointer, Some(target));
        assert!(hud.state.dimmed, "click hit \"Dim the light.\"");
        assert_eq!(hud.viewport, viewport);
        assert_eq!(hud.scale, 2.0);
    }

    #[test]
    fn hud_input_first_batch_click_then_resize_hits_the_pre_resize_row() {
        // Regression: the click on "Dim the light" at 1280x720 came before the
        // resize to 1280x780; it must not land on "Spin the scene".
        let target = row_center(Size::new(1280.0, 720.0), 1);
        let hud = run_hud_input(
            ((1280, 720), 1.0),
            ((1280, 780), 1.0),
            vec![
                cursor(target.x, target.y),
                left_press(),
                resized(1280.0, 780.0),
            ],
        );
        assert!(hud.state.dimmed);
        assert!(hud.state.spinning);
        assert_eq!(hud.viewport, Size::new(1280.0, 780.0));
    }

    #[test]
    fn hud_input_first_batch_starting_at_2x_then_1x_hits_the_row() {
        // Regression: spawned at 2x (640x480 logical), display drops to 1x.
        let target = row_center(Size::new(1280.0, 960.0), 1);
        let hud = run_hud_input(
            ((1280, 960), 2.0),
            ((1280, 960), 1.0),
            vec![
                cursor(target.x / 2.0, target.y / 2.0),
                scale_change(1.0),
                left_press(),
            ],
        );
        assert_eq!(hud.state.pointer, Some(target));
        assert!(hud.state.dimmed);
        assert_eq!(hud.scale, 1.0);
    }

    #[test]
    fn spawn_geometry_is_captured_once_for_the_primary_window_only() {
        let mut app = App::new();
        app.init_resource::<SpawnGeometry>()
            .add_observer(capture_spawn_geometry::<Created>);
        let secondary = app.world_mut().spawn(Window::default()).id();
        app.world_mut().entity_mut(secondary).insert(Created);
        assert!(app.world().resource::<SpawnGeometry>().0.is_none());
        let primary = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.world_mut().entity_mut(primary).insert(Created);
        let first = app.world().resource::<SpawnGeometry>().0;
        assert_eq!(first.map(|g| g.0), Some(Size::new(1280.0, 720.0)));
        app.world_mut()
            .get_mut::<Window>(primary)
            .unwrap()
            .resolution = bevy::window::WindowResolution::new(800, 600);
        app.world_mut()
            .entity_mut(primary)
            .remove::<Created>()
            .insert(Created);
        assert_eq!(app.world().resource::<SpawnGeometry>().0, first);
    }

    #[test]
    fn window_cannot_shrink_below_the_hud() {
        let c = main_window().resize_constraints;
        assert!(c.min_width >= MIN_VIEWPORT.width);
        assert!(c.min_height >= MIN_VIEWPORT.height);
    }

    #[test]
    fn releases_repeats_and_other_keys_are_ignored() {
        assert_eq!(
            decode(&key(KeyCode::Enter, ButtonState::Released, false)),
            None
        );
        assert_eq!(
            decode(&key(KeyCode::Enter, ButtonState::Pressed, true)),
            None
        );
        assert_eq!(
            decode(&key(KeyCode::KeyA, ButtonState::Pressed, false)),
            None
        );
    }
}
