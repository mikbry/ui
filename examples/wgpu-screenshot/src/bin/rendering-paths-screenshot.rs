//! Rendering-path captures (#1212): hand-authored scenes for clipping,
//! borders, shadows and translucent panels, each at whole and at fractional
//! bounds, rendered through `OffscreenRenderer`.
//!
//! ```sh
//! # Slug on (the default `slug` cargo feature)
//! cargo run -p wgpu-screenshot --release --features offscreen \
//!     --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-on
//! # Slug off
//! cargo run -p wgpu-screenshot --release --no-default-features --features offscreen \
//!     --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-off
//! ```
//!
//! "Slug on/off" is the `slug` cargo feature of `mikui-graphics`. The
//! binary reads its own build setting, writes eight PNGs and a `run.json`
//! (adapter, backend, file list) into `--out`, and changes no rendering
//! behaviour. See `docs/rendering-paths/README.md`.
//!
//! The clipping, borders and shadows scenes go through
//! `mikui_graphics::capture_scene_rgba`. Glass (`Primitive::Backdrop`) is
//! skipped by that function, so the translucent scene goes through
//! `EmbeddedRenderer::render_into_with_backdrop` on the same offscreen
//! target, with the same clear colour and the same sRGB encode.

#[cfg(not(feature = "offscreen"))]
fn main() {
    eprintln!(
        "rendering-paths-screenshot requires the `offscreen` feature — run with \
         `cargo run -p wgpu-screenshot --release --features offscreen \
         --bin rendering-paths-screenshot`."
    );
    std::process::exit(1);
}

#[cfg(feature = "offscreen")]
mod capture {
    use mikui_graphics::widgets::{glass_panel, panel};
    use mikui_graphics::{
        Color, CornerRadii, EmbeddedBackdropTarget, EmbeddedColorSpace, EmbeddedRenderer,
        GlassMode, OffscreenRenderer, Point, Primitive, Quad, Rect, Scene, Shadow, Size, Stroke,
        WgpuTheme,
    };
    use mikui_text::BitmapTextSystem;

    /// One cell of the grid: 140 x 80 logical px. The shape inside it is
    /// 120 x 60 at (10, 10) for whole bounds, and 120.5 x 60.5 at
    /// (10.5, 10.25) for fractional bounds.
    const CELL_W: f32 = 140.0;
    const CELL_H: f32 = 80.0;

    pub fn bounds(fractional: bool, col: u32, row: u32) -> Rect {
        let (x, y, w, h) = if fractional {
            (10.5, 10.25, 120.5, 60.5)
        } else {
            (10.0, 10.0, 120.0, 60.0)
        };
        Rect::new(
            Point::new(x + col as f32 * CELL_W, y + row as f32 * CELL_H),
            Size::new(w, h),
        )
    }

    fn viewport(cols: u32, rows: u32) -> Size {
        Size::new(cols as f32 * CELL_W, rows as f32 * CELL_H)
    }

    fn grow(rect: Rect, by: f32) -> Rect {
        Rect::new(
            Point::new(rect.origin.x - by, rect.origin.y - by),
            Size::new(rect.size.width + 2.0 * by, rect.size.height + 2.0 * by),
        )
    }

    /// Clipping: a filled quad larger than its clip. Left cell is a
    /// rounded clip, right cell is a rectangular clip.
    pub fn clipping(fractional: bool) -> Scene {
        let mut scene = Scene::new(viewport(2, 1));
        let rounded = bounds(fractional, 0, 0);
        scene.push_clip_rounded(rounded, CornerRadii::all(16.0));
        scene.quad(Quad {
            rect: grow(rounded, 8.0),
            fill: Color::rgba(0.15, 0.35, 0.85, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.push(Primitive::PopClip);
        let plain = bounds(fractional, 1, 0);
        scene.push_clip(plain);
        scene.quad(Quad {
            rect: grow(plain, 8.0),
            fill: Color::rgba(0.85, 0.35, 0.15, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.push(Primitive::PopClip);
        scene
    }

    fn opaque_border_style(theme: &WgpuTheme) -> mikui_graphics::PanelStyle {
        let mut style = theme.panel_style();
        style.fill = Color::rgba(1.0, 1.0, 1.0, 1.0);
        style.stroke = Stroke {
            color: Color::rgba(0.1, 0.1, 0.1, 1.0),
            width: 2.0,
        };
        style.shadow.color = Color::rgba(0.0, 0.0, 0.0, 0.0);
        style.corner_radius = 12.0;
        style
    }

    /// Borders: a stroked rounded shape with an opaque fill. Left cell is
    /// the `panel` component (the case `rounded_chrome` qualifies), right
    /// cell is the same shape authored as a plain `Quad`.
    pub fn borders(fractional: bool) -> Scene {
        let theme = WgpuTheme::default();
        let style = opaque_border_style(&theme);
        let mut scene = Scene::new(viewport(2, 1));
        panel(&mut scene, bounds(fractional, 0, 0), style);
        scene.quad(Quad {
            rect: bounds(fractional, 1, 0),
            fill: style.fill,
            corner_radii: CornerRadii::all(style.corner_radius),
            stroke: Some(style.stroke),
        });
        scene
    }

    fn drop_shadow(theme: &WgpuTheme) -> mikui_graphics::ShadowStyle {
        let mut shadow = theme.panel_style().shadow;
        shadow.color = Color::rgba(0.0, 0.0, 0.0, 0.8);
        shadow.blur_radius = 16.0;
        shadow.spread = 0.0;
        shadow.offset_x = 0.0;
        shadow.offset_y = 4.0;
        shadow
    }

    /// Shadows: left cell is a `Primitive::Shadow` plus a plain fill quad,
    /// right cell is the `panel` component with the same shadow.
    pub fn shadows(fractional: bool) -> Scene {
        let theme = WgpuTheme::default();
        let shadow = drop_shadow(&theme);
        let mut scene = Scene::new(viewport(2, 1));
        let rect = bounds(fractional, 0, 0);
        scene.push(Primitive::Shadow(Shadow {
            rect,
            blur_radius: shadow.blur_radius,
            spread: shadow.spread,
            color: shadow.color,
            corner_radii: CornerRadii::all(12.0),
            offset_x: shadow.offset_x,
            offset_y: shadow.offset_y,
        }));
        scene.quad(Quad {
            rect,
            fill: Color::rgba(1.0, 1.0, 1.0, 1.0),
            corner_radii: CornerRadii::all(12.0),
            stroke: None,
        });
        let mut style = opaque_border_style(&theme);
        style.shadow = shadow;
        panel(&mut scene, bounds(fractional, 1, 0), style);
        scene
    }

    /// Contrasting opaque stripes under the translucent shapes.
    fn stripes() -> Scene {
        let vp = viewport(2, 2);
        let mut scene = Scene::new(vp);
        let mut x = 0.0;
        let mut dark = true;
        while x < vp.width {
            scene.quad(Quad {
                rect: Rect::new(Point::new(x, 0.0), Size::new(14.0, vp.height)),
                fill: if dark {
                    Color::rgba(0.1, 0.1, 0.12, 1.0)
                } else {
                    Color::rgba(0.95, 0.85, 0.2, 1.0)
                },
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            dark = !dark;
            x += 14.0;
        }
        scene
    }

    /// Translucent panels over the stripes, 2 x 2 cells:
    /// translucent `Quad` with translucent stroke, `panel` with a
    /// translucent fill, glass (`GlassMode::Blur`), translucent fill-only
    /// `Quad`.
    fn translucent_items(fractional: bool) -> Scene {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(viewport(2, 2));
        scene.quad(Quad {
            rect: bounds(fractional, 0, 0),
            fill: Color::rgba(0.2, 0.4, 1.0, 0.5),
            corner_radii: CornerRadii::all(12.0),
            stroke: Some(Stroke {
                color: Color::rgba(1.0, 1.0, 1.0, 0.6),
                width: 2.0,
            }),
        });
        let mut style = opaque_border_style(&theme);
        style.fill = Color::rgba(1.0, 1.0, 1.0, 0.5);
        panel(&mut scene, bounds(fractional, 1, 0), style);
        glass_panel(
            &mut scene,
            bounds(fractional, 0, 1),
            theme.glass_panel_style(),
            GlassMode::Blur,
        );
        scene.quad(Quad {
            rect: bounds(fractional, 1, 1),
            fill: Color::rgba(0.9, 0.2, 0.2, 0.5),
            corner_radii: CornerRadii::all(12.0),
            stroke: None,
        });
        scene
    }

    /// Render `items` over `background`. The background is drawn first and
    /// copied into a separate snapshot texture; the items then draw with
    /// `render_into_with_backdrop`, so `Primitive::Backdrop` blurs the
    /// snapshot.
    fn render_with_backdrop(
        offscreen: &OffscreenRenderer,
        background: &Scene,
        items: &Scene,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let (width, height) = offscreen.size();
        let device = offscreen.device();
        let queue = offscreen.queue();
        let text_system = BitmapTextSystem;
        // Same default clear colour `capture_scene_rgba` uses: the default
        // theme's surface.
        let surface = WgpuTheme::default().tokens.surface;
        let [r, g, b, _] = surface.to_linear_rgba();
        offscreen.clear(wgpu::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: 1.0,
        });
        let snapshot = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rendering-paths backdrop snapshot"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: offscreen.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut renderer =
            EmbeddedRenderer::new(device, offscreen.format(), EmbeddedColorSpace::Linear);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rendering-paths encoder"),
        });
        renderer.render_into(
            device,
            queue,
            &mut encoder,
            offscreen.view(),
            (width, height),
            background,
            &text_system,
        );
        encoder.copy_texture_to_texture(
            offscreen.texture().as_image_copy(),
            snapshot.as_image_copy(),
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        renderer.render_into_with_backdrop(
            device,
            queue,
            &mut encoder,
            EmbeddedBackdropTarget {
                source: &snapshot,
                destination: offscreen.texture(),
            },
            items,
            &text_system,
        )?;
        queue.submit(Some(encoder.finish()));
        let mut pixels = offscreen.read_rgba()?;
        // The target is opaque, so the channels are not premultiplied by a
        // partial alpha: a plain sRGB encode is the same as the one in
        // `capture_scene_rgba`.
        for pixel in pixels.chunks_exact_mut(4) {
            for channel in &mut pixel[..3] {
                let linear = *channel as f32 / 255.0;
                let encoded = if linear <= 0.003_130_8 {
                    linear * 12.92
                } else {
                    1.055 * linear.powf(1.0 / 2.4) - 0.055
                };
                *channel = (encoded * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        Ok(pixels)
    }

    fn write_png(
        path: &std::path::Path,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let file = std::fs::File::create(path)?;
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(rgba)?;
        Ok(())
    }

    fn escape(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1);
        let mut out = None;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--out" => out = args.next(),
                other => return Err(format!("unknown argument {other}").into()),
            }
        }
        let out = std::path::PathBuf::from(out.ok_or("missing --out <dir>")?);
        std::fs::create_dir_all(&out)?;

        let slug = cfg!(feature = "slug");
        let text_system = BitmapTextSystem;
        let mut files: Vec<String> = Vec::new();
        let mut adapter = None;

        // (name, columns, rows)
        let cases: [(&str, u32, u32); 4] = [
            ("clipping", 2, 1),
            ("borders", 2, 1),
            ("shadows", 2, 1),
            ("translucent", 2, 2),
        ];
        for (name, cols, rows) in cases {
            let (w, h) = ((cols as f32 * CELL_W) as u32, (rows as f32 * CELL_H) as u32);
            let offscreen = OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, w, h)?;
            if adapter.is_none() {
                let info = offscreen.adapter_info();
                eprintln!(
                    "rendering-paths: adapter={:?} backend={:?} device_type={:?} slug={}",
                    info.name, info.backend, info.device_type, slug
                );
                adapter = Some((
                    info.name.clone(),
                    format!("{:?}", info.backend),
                    format!("{:?}", info.device_type),
                ));
            }
            for (suffix, fractional) in [("whole", false), ("fractional", true)] {
                let pixels = match name {
                    "clipping" => mikui_graphics::capture_scene_rgba(
                        &offscreen,
                        &clipping(fractional),
                        &text_system,
                        None,
                    )?,
                    "borders" => mikui_graphics::capture_scene_rgba(
                        &offscreen,
                        &borders(fractional),
                        &text_system,
                        None,
                    )?,
                    "shadows" => mikui_graphics::capture_scene_rgba(
                        &offscreen,
                        &shadows(fractional),
                        &text_system,
                        None,
                    )?,
                    _ => render_with_backdrop(
                        &offscreen,
                        &stripes(),
                        &translucent_items(fractional),
                    )?,
                };
                let file = format!("{name}-{suffix}.png");
                write_png(&out.join(&file), w, h, &pixels)?;
                println!("wrote {}", out.join(&file).display());
                files.push(file);
            }
        }

        let (name, backend, device_type) = adapter.ok_or("no adapter")?;
        let list = files
            .iter()
            .map(|f| format!("\"{f}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let json = format!(
            "{{\n  \"slug\": {slug},\n  \"adapter\": \"{}\",\n  \"backend\": \"{}\",\n  \"deviceType\": \"{}\",\n  \"files\": [{list}]\n}}\n",
            escape(&name),
            escape(&backend),
            escape(&device_type),
        );
        std::fs::write(out.join("run.json"), json)?;
        Ok(())
    }
}

#[cfg(feature = "offscreen")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    capture::run()
}
