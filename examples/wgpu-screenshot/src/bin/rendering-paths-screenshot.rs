//! Rendering-path captures (#1212): hand-authored scenes for clipping,
//! borders, shadows and translucent panels, each at whole and at fractional
//! bounds, rendered through `OffscreenRenderer`.
//!
//! ```sh
//! # Slug on (the default `slug` cargo feature)
//! cargo run -p wgpu-screenshot --release --features offscreen \
//!     --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-on \
//!     --manifest docs/rendering-paths/captures/manifest.json
//! # Slug off
//! cargo run -p wgpu-screenshot --release --no-default-features --features offscreen \
//!     --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/slug-off \
//!     --manifest docs/rendering-paths/captures/manifest.json
//! ```
//!
//! "Slug on/off" is the `slug` cargo feature of `mikui-graphics`. The
//! binary reads its own build setting, writes eight PNGs and a `run.json`
//! into `--out`, and changes no rendering behaviour. `run.json` records the
//! source revision and `crates` tree this binary was built from (the
//! `MIKUI_BUILD_*` stamp of `build.rs`), the count of uncommitted build
//! paths, the adapter, the backend and the file list. With `--manifest`,
//! the binary then rewrites that manifest from the `run.json` of every
//! Slug setting found next to `--out`, so a regenerated PNG is never
//! attributed to another run's commit or GPU. See
//! `docs/rendering-paths/README.md`.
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

    /// One cell layout of a capture grid. The shape inside each cell is
    /// 120 x 60 at (`inset`, `inset`) for whole bounds, and 120.5 x 60.5 at
    /// (`inset` + 0.5, `inset` + 0.25) for fractional bounds.
    #[derive(Clone, Copy)]
    pub struct Layout {
        pub cell_w: f32,
        pub cell_h: f32,
        pub inset: f32,
    }

    /// Clipping and borders: nothing is drawn outside the shape.
    pub const COMPACT: Layout = Layout {
        cell_w: 140.0,
        cell_h: 80.0,
        inset: 10.0,
    };

    /// Shadows and translucent panels: room for the whole shadow halo on
    /// every side. The largest halo is the glass panel's theme shadow (blur
    /// 24, so 16.8 px of blur extent plus the shadow quad's margin); the
    /// drop shadow below reaches 11.2 px plus its 4 px offset.
    pub const PADDED: Layout = Layout {
        cell_w: 180.0,
        cell_h: 120.0,
        inset: 30.0,
    };

    impl Layout {
        pub fn bounds(self, fractional: bool, col: u32, row: u32) -> Rect {
            let (dx, dy, w, h) = if fractional {
                (0.5, 0.25, 120.5, 60.5)
            } else {
                (0.0, 0.0, 120.0, 60.0)
            };
            Rect::new(
                Point::new(
                    self.inset + dx + col as f32 * self.cell_w,
                    self.inset + dy + row as f32 * self.cell_h,
                ),
                Size::new(w, h),
            )
        }

        pub fn viewport(self, cols: u32, rows: u32) -> Size {
            Size::new(cols as f32 * self.cell_w, rows as f32 * self.cell_h)
        }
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
        let mut scene = Scene::new(COMPACT.viewport(2, 1));
        let rounded = COMPACT.bounds(fractional, 0, 0);
        scene.push_clip_rounded(rounded, CornerRadii::all(16.0));
        scene.quad(Quad {
            rect: grow(rounded, 8.0),
            fill: Color::rgba(0.15, 0.35, 0.85, 1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        scene.push(Primitive::PopClip);
        let plain = COMPACT.bounds(fractional, 1, 0);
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
        let mut scene = Scene::new(COMPACT.viewport(2, 1));
        panel(&mut scene, COMPACT.bounds(fractional, 0, 0), style);
        scene.quad(Quad {
            rect: COMPACT.bounds(fractional, 1, 0),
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
        let mut scene = Scene::new(PADDED.viewport(2, 1));
        let rect = PADDED.bounds(fractional, 0, 0);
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
        panel(&mut scene, PADDED.bounds(fractional, 1, 0), style);
        scene
    }

    /// Contrasting opaque stripes under the translucent shapes.
    fn stripes() -> Scene {
        let vp = PADDED.viewport(2, 2);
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
        let mut scene = Scene::new(PADDED.viewport(2, 2));
        scene.quad(Quad {
            rect: PADDED.bounds(fractional, 0, 0),
            fill: Color::rgba(0.2, 0.4, 1.0, 0.5),
            corner_radii: CornerRadii::all(12.0),
            stroke: Some(Stroke {
                color: Color::rgba(1.0, 1.0, 1.0, 0.6),
                width: 2.0,
            }),
        });
        let mut style = opaque_border_style(&theme);
        style.fill = Color::rgba(1.0, 1.0, 1.0, 0.5);
        panel(&mut scene, PADDED.bounds(fractional, 1, 0), style);
        glass_panel(
            &mut scene,
            PADDED.bounds(fractional, 0, 1),
            theme.glass_panel_style(),
            GlassMode::Blur,
        );
        scene.quad(Quad {
            rect: PADDED.bounds(fractional, 1, 1),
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
        writer.finish()?;
        Ok(())
    }

    fn escape(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    /// A `build.rs` stamp, or `unknown` when git could not answer.
    fn stamp(value: &str) -> &str {
        if value.is_empty() {
            "unknown"
        } else {
            value
        }
    }

    /// The Slug setting directories, in manifest order.
    const RUN_DIRS: [&str; 2] = ["slug-on", "slug-off"];

    /// Rewrite `manifest` from the `run.json` of every Slug setting in the
    /// manifest's directory. Each run keeps its own commit, tree, dirty
    /// count and adapter, so regenerating one setting never relabels the
    /// other.
    fn write_manifest(manifest: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
        let dir = manifest.parent().ok_or("manifest path has no directory")?;
        let mut runs = Vec::new();
        for run_dir in RUN_DIRS {
            let path = dir.join(run_dir).join("run.json");
            if let Ok(text) = std::fs::read_to_string(&path) {
                let indented = text
                    .trim_end()
                    .lines()
                    .map(|line| format!("    {line}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                runs.push(indented);
            }
        }
        if runs.is_empty() {
            return Err("no run.json next to the manifest".into());
        }
        let layout = |l: Layout, cases: &str| {
            format!(
                "{{\"cases\": [{cases}], \"cell\": \"{} x {}\", \"whole\": \"x={} y={} w=120 h=60\", \"fractional\": \"x={} y={} w=120.5 h=60.5\"}}",
                l.cell_w,
                l.cell_h,
                l.inset,
                l.inset,
                l.inset + 0.5,
                l.inset + 0.25,
            )
        };
        let json = format!(
            "{{\n  \"generatedBy\": \"rendering-paths-screenshot --manifest\",\n  \"boundsAreRelativeToEachCell\": true,\n  \"layouts\": {{\n    \"compact\": {},\n    \"padded\": {}\n  }},\n  \"runs\": [\n{}\n  ]\n}}\n",
            layout(COMPACT, "\"clipping\", \"borders\""),
            layout(PADDED, "\"shadows\", \"translucent\""),
            runs.join(",\n"),
        );
        std::fs::write(manifest, json)?;
        println!("wrote {}", manifest.display());
        Ok(())
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1);
        let mut out = None;
        let mut manifest = None;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--out" => out = args.next(),
                "--manifest" => manifest = args.next(),
                other => return Err(format!("unknown argument {other}").into()),
            }
        }
        let out = std::path::PathBuf::from(out.ok_or("missing --out <dir>")?);
        std::fs::create_dir_all(&out)?;

        let slug = cfg!(feature = "slug");
        let run_dir = if slug { RUN_DIRS[0] } else { RUN_DIRS[1] };
        let features = if slug {
            "--features offscreen"
        } else {
            "--no-default-features --features offscreen"
        };
        let command = format!(
            "cargo run -p wgpu-screenshot --release {features} --bin rendering-paths-screenshot -- --out docs/rendering-paths/captures/{run_dir} --manifest docs/rendering-paths/captures/manifest.json"
        );
        let text_system = BitmapTextSystem;
        let mut files: Vec<String> = Vec::new();
        let mut adapter = None;

        // (name, layout, columns, rows)
        let cases: [(&str, Layout, u32, u32); 4] = [
            ("clipping", COMPACT, 2, 1),
            ("borders", COMPACT, 2, 1),
            ("shadows", PADDED, 2, 1),
            ("translucent", PADDED, 2, 2),
        ];
        for (name, layout, cols, rows) in cases {
            let size = layout.viewport(cols, rows);
            let (w, h) = (size.width as u32, size.height as u32);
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
        // Source identity baked by `build.rs`: the HEAD revision, the git
        // tree of `crates` at HEAD, and the count of uncommitted paths
        // under `crates`, this package and the other build inputs.
        let json = format!(
            "{{\n  \"slug\": {slug},\n  \"dir\": \"{run_dir}\",\n  \"commit\": \"{}\",\n  \"cratesTree\": \"{}\",\n  \"dirtyPaths\": \"{}\",\n  \"adapter\": \"{}\",\n  \"backend\": \"{}\",\n  \"deviceType\": \"{}\",\n  \"command\": \"{}\",\n  \"files\": [{list}]\n}}\n",
            escape(stamp(env!("MIKUI_BUILD_HEAD"))),
            escape(stamp(env!("MIKUI_BUILD_PRODUCTION_TREE"))),
            escape(stamp(env!("MIKUI_BUILD_DIRTY_PATHS"))),
            escape(&name),
            escape(&backend),
            escape(&device_type),
            escape(&command),
        );
        std::fs::write(out.join("run.json"), json)?;
        println!("wrote {}", out.join("run.json").display());
        if let Some(manifest) = manifest {
            write_manifest(std::path::Path::new(&manifest))?;
        }
        Ok(())
    }
}

#[cfg(feature = "offscreen")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    capture::run()
}
