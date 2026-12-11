//! The Bevy half: scene, input plumbing and the render-world overlay pass.

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::upscaling::upscaling;
use bevy::core_pipeline::Core3d;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::renderer::{RenderContext, RenderQueue, ViewQuery};
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::render::view::ViewTarget;
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use bevy::window::{ExitCondition, PrimaryWindow};
use bevy::winit::WinitPlugin;
use mikui_text::CompositeTextSystem;
use mikui_wgpu::{EmbeddedColorSpace, EmbeddedRenderer, Point, Size, WgpuTheme};

use crate::hud::{build_scene, resolve_viewport, HudKey, HudState};

/// HUD state plus the logical viewport it is laid out for; extracted to the
/// render world every frame.
#[derive(Resource, Clone)]
struct Hud {
    state: HudState,
    viewport: Size,
}

impl Default for Hud {
    fn default() -> Self {
        Self {
            state: HudState::default(),
            viewport: Size::new(1280.0, 720.0),
        }
    }
}

/// Copy the main-world HUD into the render world each frame.
fn extract_hud(mut commands: Commands, hud: Extract<Res<Hud>>) {
    commands.insert_resource(hud.clone());
}

/// Marks meshes the "Spin" row rotates.
#[derive(Component)]
struct Spinner;

pub fn run() {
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
            primary_window: Some(Window {
                title: "mikui over Bevy".into(),
                ..default()
            }),
            ..default()
        }));
    }
    app.init_resource::<Hud>()
        .add_systems(Startup, setup_scene)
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
    app.run();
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

/// Feed Bevy's input state to the engine-independent HUD module.
fn hud_input(
    mut hud: ResMut<Hud>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    smoke: Option<Res<SmokeTarget>>,
) {
    let window = windows.single().ok();
    let offscreen = smoke.is_some().then_some(SMOKE_SIZE);
    let Some(viewport) =
        resolve_viewport(window.map(|w| Size::new(w.width(), w.height())), offscreen)
    else {
        return;
    };
    hud.viewport = viewport;
    hud.state.elapsed_secs = time.elapsed_secs();

    let pointer = window
        .and_then(|w| w.cursor_position())
        .map(|p| Point::new(p.x, p.y));
    match pointer {
        Some(p) => {
            hud.state.pointer_moved(viewport, p);
            if mouse.just_pressed(MouseButton::Left) {
                hud.state.pointer_pressed(viewport, p);
            }
        }
        None => hud.state.hovered = None,
    }
    for (code, key) in [
        (KeyCode::ArrowUp, HudKey::Up),
        (KeyCode::ArrowDown, HudKey::Down),
        (KeyCode::Enter, HudKey::Activate),
        (KeyCode::Tab, HudKey::TogglePanel),
    ] {
        if keys.just_pressed(code) {
            hud.state.key(key);
        }
    }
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

/// Smoke hook: with `MIKUI_BEVY_SCREENSHOT=<file.png>` set, save the primary
/// window after a few warm-up frames and exit. Lets the overlay be checked
/// without a human watching the window.
fn screenshot_smoke(
    mut commands: Commands,
    mut frames: Local<u32>,
    target: Option<Res<SmokeTarget>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(path) = smoke_path() else {
        return;
    };
    *frames += 1;
    if *frames == 30 {
        let Some(target) = target else { return };
        commands
            .spawn(Screenshot::image(target.0.clone()))
            .observe(save_to_disk(path));
    } else if *frames == 90 {
        exit.write(AppExit::Success);
    }
}
