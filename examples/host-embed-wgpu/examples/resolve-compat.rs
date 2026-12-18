//! Public-API host compatibility probe: resolve host MSAA, then overlay UI.
//!
//! Run with `cargo run -p host-embed-wgpu --example resolve-compat --locked`.
//! No display or mikui-owned GPU harness is used. Adapter/device failures,
//! unsupported formats and incorrect pixels fail the process, never skip.

use mikui_graphics::{
    Color, CornerRadii, EmbeddedColorSpace, EmbeddedRenderer, Point, Primitive, Quad, Rect, Scene,
    Size,
};
use mikui_text::BitmapTextSystem;

fn main() {
    pollster::block_on(run());
}

async fn run() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions::default())
        .await
        .expect("host adapter required");
    let info = adapter.get_info();
    println!(
        "resolve_compat adapter={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .expect("host device required");

    for (format, color_space, expected) in [
        (
            wgpu::TextureFormat::Rgba8UnormSrgb,
            EmbeddedColorSpace::Linear,
            [188, 92],
        ),
        (
            wgpu::TextureFormat::Rgba8Unorm,
            EmbeddedColorSpace::EncodedUnorm,
            [128, 64],
        ),
        // Half-float 0.5 = 0x3800; half of sRGB-decoded 0.5 is
        // ~0.10702057 = 0x2ed9. A non-endpoint source channel catches
        // erroneous manual encoding on a linear float target.
        (
            wgpu::TextureFormat::Rgba16Float,
            EmbeddedColorSpace::Linear,
            [0x3800, 0x2ed9],
        ),
    ] {
        let flags = adapter.get_texture_format_features(format).flags;
        assert!(
            flags.contains(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE
            ),
            "host format {format:?} requires 4x MSAA resolve"
        );
        let mut renderer = EmbeddedRenderer::new(&device, format, color_space);
        // Keep the renderer alive while the host replaces its targets and
        // changes its physical/logical ratio, including returning to 2x.
        for (width, height, scale) in [(64, 32, 2.0), (80, 48, 1.0), (64, 32, 2.0)] {
            check_frame(
                &device,
                &queue,
                &mut renderer,
                (width, height),
                scale,
                expected,
            );
            println!("resolve_compat format={format:?} color_space={color_space:?} target={width}x{height} scale={scale} host_samples=4 ui_samples=1 render_submissions=1 pixels=pass");
        }
    }
}

fn check_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut EmbeddedRenderer,
    (width, height): (u32, u32),
    scale: f32,
    expected: [u16; 2],
) {
    let format = renderer.target_format();
    let descriptor = wgpu::TextureDescriptor {
        label: Some("Host resolved output"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    };
    let resolved = device.create_texture(&descriptor);
    let msaa = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Host MSAA output"),
        sample_count: 4,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        ..descriptor
    });
    let view = resolved.create_view(&Default::default());
    let msaa_view = msaa.create_view(&Default::default());
    let viewport = Size::new(width as f32 / scale, height as f32 / scale);
    let mut scene = Scene::new(viewport);
    scene.push(Primitive::Quad(Quad {
        rect: Rect::new(
            Point::new(0.0, 0.0),
            Size::new(viewport.width / 2.0, viewport.height),
        ),
        fill: Color::rgba(0.0, 0.0, 0.5, 0.5),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    }));

    let mut encoder = device.create_command_encoder(&Default::default());
    // A constant host clear isolates resolve/composition from 3D shader
    // behavior. The regular host binary already proves the lit 3D scene.
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Host MSAA then resolve"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &msaa_view,
            depth_slice: None,
            resolve_target: Some(&view),
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 1.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Discard,
            },
        })],
        ..Default::default()
    }));
    renderer.render_into(
        device,
        queue,
        &mut encoder,
        &view,
        (width, height),
        &scene,
        &BitmapTextSystem::new(),
    );

    // Readback is verification only, after both rendering passes; it is
    // not a texture-copy bridge for embedding. One encoder/submission
    // contains host resolve, UI overlay and this diagnostic copy.
    let is_float = format == wgpu::TextureFormat::Rgba16Float;
    let bytes_per_pixel = if is_float { 8 } else { 4 };
    let row_bytes = (width * bytes_per_pixel).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Diagnostic pixel readback"),
        size: u64::from(row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        resolved.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(height),
            },
        },
        descriptor.size,
    );
    queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            sender.send(result).unwrap();
        });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("host GPU completion");
    receiver
        .recv()
        .expect("map callback")
        .expect("readback map");
    let bytes = readback
        .slice(..)
        .get_mapped_range()
        .expect("mapped pixels");
    let one = if is_float { 0x3c00 } else { 255 };
    // Check every texel, including both sides of the physical half-width
    // boundary. A stale size/scale, clear, double encode or missing UI
    // pass cannot pass via a lucky center sample.
    for y in 0..height {
        for x in 0..width {
            let offset = (y * row_bytes + x * bytes_per_pixel) as usize;
            let wanted = if x < width / 2 {
                [expected[0], 0, expected[1], one]
            } else {
                [one, 0, 0, one]
            };
            for (channel, wanted) in wanted.into_iter().enumerate() {
                let actual = if is_float {
                    let start = offset + channel * 2;
                    u16::from_le_bytes([bytes[start], bytes[start + 1]])
                } else {
                    u16::from(bytes[offset + channel])
                };
                let tolerance = if is_float || x >= width / 2 { 0 } else { 1 };
                assert!(actual.abs_diff(wanted) <= tolerance, "{format:?} {width}x{height} scale={scale} pixel=({x},{y}) channel={channel}: {actual}, expected {wanted} ±{tolerance}");
            }
        }
    }
    drop(bytes);
    readback.unmap();
}
