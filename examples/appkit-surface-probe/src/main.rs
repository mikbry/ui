//! Standalone #676 surface, host attachment, text and chrome proofs.
#[cfg(target_os = "macos")]
mod appkit;
mod chrome;
mod text;

#[cfg(all(target_os = "macos", feature = "surface"))]
mod gpu {
    use super::appkit::{Metrics, Size, SurfaceTarget};
    use raw_window_handle::{
        AppKitDisplayHandle, AppKitWindowHandle, RawDisplayHandle, RawWindowHandle,
    };

    #[derive(Debug, PartialEq)]
    pub enum FrameOutcome {
        Presented(Metrics),
        ZeroExtent,
        Occluded,
    }

    // Field order releases the surface before queue/device. The child borrow
    // and main-thread marker also constrain destruction, including unwinding.
    pub struct SurfaceLease<'child> {
        surface: wgpu::Surface<'child>,
        queue: wgpu::Queue,
        device: wgpu::Device,
        child: SurfaceTarget<'child>,
        config: wgpu::SurfaceConfiguration,
        configured: Option<(u32, u32, f64)>,
        pub frames: usize,
        pub configurations: usize,
    }
    impl<'child> SurfaceLease<'child> {
        pub fn attach(instance: &wgpu::Instance, child: SurfaceTarget<'child>) -> Self {
            child.check().expect("current surface target");
            // SAFETY: The target borrows a +1 NSView attached to its host.
            // This return lifetime prevents child/host teardown while the
            // surface exists. The target keeps all surface use/drop on the
            // process main thread. The adapter never replaces host content.
            let surface = unsafe {
                instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())),
                    raw_window_handle: RawWindowHandle::AppKit(AppKitWindowHandle::new(
                        child.raw_view(),
                    )),
                })
            }
            .expect("attach surface");
            let adapter =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    compatible_surface: Some(&surface),
                    ..Default::default()
                }))
                .expect("Metal adapter");
            let info = adapter.get_info();
            assert_eq!(info.backend, wgpu::Backend::Metal);
            let (device, queue) =
                pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                    .expect("Metal device");
            // Merely obtain supported presentation settings. No configure or
            // acquisition occurs until real backing metrics have been read.
            let config = surface
                .get_default_config(&adapter, 1, 1)
                .expect("surface config");
            println!(
                "surface_probe attach: arch={} adapter={info:?} format={:?} present_mode={:?}",
                std::env::consts::ARCH,
                config.format,
                config.present_mode
            );
            Self {
                surface,
                queue,
                device,
                child,
                config,
                configured: None,
                frames: 0,
                configurations: 0,
            }
        }

        pub fn try_frame(
            &mut self,
            stage: &str,
            round: usize,
            require_retina: bool,
        ) -> Result<FrameOutcome, String> {
            // A lease can survive a host's session revocation through interior
            // state. Check its immutable provenance before configure/acquire.
            self.child.check()?;
            // The main-thread observation is authoritative. A resize request
            // never reaches this method; no stale request can size the GPU.
            let metrics = self.child.metrics();
            assert!(metrics.scale.is_finite() && metrics.scale >= 1.0);
            for (logical, physical) in [
                (metrics.logical.width, metrics.backing.width),
                (metrics.logical.height, metrics.backing.height),
            ] {
                assert!(logical.is_finite() && logical >= 0.0);
                assert!(physical.is_finite() && physical >= 0.0 && physical <= u32::MAX as f64);
                assert!((physical - logical * metrics.scale).abs() < 0.01);
                assert!((physical - physical.round()).abs() < 0.01);
            }
            if require_retina {
                assert!(metrics.scale > 1.0, "Retina backing required");
            }
            let width = metrics.backing.width.round() as u32;
            let height = metrics.backing.height.round() as u32;
            if width == 0 || height == 0 {
                println!("surface_probe round {round} stage={stage}: zero backing; configure/acquire/present skipped");
                return Ok(FrameOutcome::ZeroExtent);
            }
            assert!(width <= self.device.limits().max_texture_dimension_2d);
            assert!(height <= self.device.limits().max_texture_dimension_2d);
            if self.configured != Some((width, height, metrics.scale)) {
                // Previous frame/view are local to the preceding call, and
                // its GPU submission completed before we can reconfigure.
                self.config.width = width;
                self.config.height = height;
                self.surface.configure(&self.device, &self.config);
                self.configured = Some((width, height, metrics.scale));
                self.configurations += 1;
            }
            let expected = Size {
                width: width as f64,
                height: height as f64,
            };
            assert_eq!(self.child.layer_metrics(), (expected, metrics.scale));
            println!("surface_probe round {round} stage={stage}: observed={metrics:?} configured={width}x{height} layer={:?}; acquiring drawable", self.child.layer_metrics());
            let frame = match self.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) => frame,
                wgpu::CurrentSurfaceTexture::Occluded => return Ok(FrameOutcome::Occluded),
                other => return Err(format!("drawable unavailable at {stage}: {other:?}")),
            };
            let texture_extent = frame.texture.size();
            assert_eq!(
                texture_extent,
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1
                }
            );
            let view = frame.texture.create_view(&Default::default());
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let color = [
                    wgpu::Color {
                        r: 0.02,
                        g: 0.30,
                        b: 0.25,
                        a: 1.0,
                    },
                    wgpu::Color {
                        r: 0.08,
                        g: 0.12,
                        b: 0.40,
                        a: 1.0,
                    },
                    wgpu::Color {
                        r: 0.35,
                        g: 0.08,
                        b: 0.18,
                        a: 1.0,
                    },
                ][(round + self.frames) % 3];
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("AppKit observed-size frame"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(color),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            let submission = self.queue.submit([encoder.finish()]);
            self.queue.present(frame);
            self.device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: Some(std::time::Duration::from_secs(5)),
                })
                .expect("GPU completion");
            drop(view); // no acquired texture/view survives to the next resize
            assert_eq!(
                metrics,
                self.child.metrics(),
                "metrics changed during frame"
            );
            assert_eq!(self.child.layer_metrics(), (expected, metrics.scale));
            self.frames += 1;
            println!("surface_probe round {round} stage={stage} frame={} configurations={}: metrics={metrics:?} configured={}x{} layer={:?} texture={texture_extent:?} submitted=1 presented=1 GPU-complete", self.frames, self.configurations, self.config.width, self.config.height, self.child.layer_metrics());
            Ok(FrameOutcome::Presented(metrics))
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if matches!(args.as_slice(), [mode] if mode == "--chrome-smoke" || mode == "--chrome-interactive")
    {
        appkit::chrome::run(args[0] == "--chrome-interactive");
        return;
    }
    if args == ["--host-smoke"] || args == ["--host-surface"] {
        let complete = appkit::attachment::run(args == ["--host-surface"]);
        if !complete {
            std::process::exit(2);
        }
        return;
    }
    if args == ["--text-smoke"] {
        appkit::text_input::run();
        return;
    }
    if args == ["--input-interactive"] {
        appkit::input::run();
        return;
    }
    #[cfg(feature = "surface")]
    surface(args);
    #[cfg(not(feature = "surface"))]
    {
        eprintln!("use --host-smoke, --text-smoke, --input-interactive or --chrome-smoke/--chrome-interactive; GPU modes require the surface feature");
        std::process::exit(1);
    }
}

#[cfg(all(target_os = "macos", feature = "surface"))]
fn surface(args: Vec<String>) {
    use appkit::{Child, Host, MainThread, Pool, Size};
    use gpu::FrameOutcome;
    use std::time::{Duration, Instant};
    assert!(
        args.iter().all(|arg| matches!(
            arg.as_str(),
            "--interactive" | "--smoke" | "--require-retina"
        )),
        "use --text-smoke, or --interactive/--smoke optionally with --require-retina"
    );
    let interactive = args.iter().any(|arg| arg == "--interactive");
    assert!(
        interactive ^ args.iter().any(|arg| arg == "--smoke"),
        "choose --interactive or --smoke"
    );
    let require_retina = args.iter().any(|arg| arg == "--require-retina");
    let main = MainThread::acquire();
    let _pool = Pool::new(&main);
    let host = Host::new(&main, require_retina);
    host.pump(Duration::from_millis(100));
    let original = host.state();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let initial = Size {
        width: 513.0,
        height: 317.0,
    };
    for round in 0..3 {
        let _turn = Pool::new(&main);
        host.resize(initial);
        let child = Child::attach(&host);
        host.pump(Duration::from_millis(100));
        child.assert_attached(&original);
        let mut surface = gpu::SurfaceLease::attach(&instance, child.surface_target());
        let mut draw = |stage: &str| {
            child.assert_attached(&original);
            let outcome = surface
                .try_frame(stage, round, require_retina)
                .expect("drawable unavailable");
            let FrameOutcome::Presented(metrics) = outcome else {
                panic!("scripted frame at {stage} did not present: {outcome:?}");
            };
            child.assert_attached(&original);
            metrics
        };
        let first = draw("initial");
        for (stage, request) in [
            (
                "small",
                Size {
                    width: 161.0,
                    height: 97.0,
                },
            ),
            (
                "large",
                Size {
                    width: 901.0,
                    height: 557.0,
                },
            ),
        ] {
            host.pump(Duration::from_millis(if interactive { 1500 } else { 100 }));
            host.resize(request);
            host.pump(Duration::from_millis(30));
            let observed = draw(stage);
            // Fixture acceptance only: WGPU was already configured from
            // observed bounds, independently of this requested-size check.
            assert_eq!(
                observed.logical, request,
                "AppKit did not apply fixture size"
            );
        }
        host.pump(Duration::from_millis(if interactive { 1500 } else { 30 }));
        // Bounded rapid shrink/grow, no observation delay between frames.
        // Each drawable is presented/completed/released before reconfigure.
        for index in 0..12 {
            let request = if index % 2 == 0 {
                Size {
                    width: 197.0 + index as f64,
                    height: 131.0 + index as f64,
                }
            } else {
                Size {
                    width: 883.0 - index as f64,
                    height: 541.0 - index as f64,
                }
            };
            host.resize(request);
            assert_eq!(draw("rapid").logical, request);
        }
        // Several native changes may precede the next GPU turn. Only the
        // latest actual bounds configure the same surface, once.
        for index in 0..24 {
            host.resize(Size {
                width: 241.0 + index as f64 * 8.0,
                height: 151.0 + index as f64 * 5.0,
            });
            child.assert_attached(&original);
        }
        let latest = Size {
            width: 641.0,
            height: 389.0,
        };
        host.resize(latest);
        assert_eq!(draw("coalesced-25").logical, latest);
        host.resize(initial);
        assert_eq!(draw("restore").logical, first.logical);
        assert_eq!(surface.frames, 17);
        assert_eq!(surface.configurations, 17);
        // The scripted frames already consumed the latest size. Subsequent
        // frames follow the owner's coalesced AppKit notifications.
        host.take_visible_redraw_request();
        let draw_observed_change = |surface: &mut gpu::SurfaceLease<'_>| {
            host.take_visible_redraw_request().then(|| {
                surface
                    .try_frame("observed-change", round, require_retina)
                    .expect("drawable unavailable")
            })
        };
        if !interactive && round == 0 {
            let counters = (surface.frames, surface.configurations);
            host.order_window(false);
            host.pump(Duration::from_millis(100));
            assert!(host.is_occluded());
            host.resize(latest);
            assert_eq!(draw_observed_change(&mut surface), None);
            assert_eq!((surface.frames, surface.configurations), counters);

            host.order_window(true);
            let deadline = Instant::now() + Duration::from_secs(2);
            while host.is_occluded() && Instant::now() < deadline {
                host.pump(Duration::from_millis(20));
            }
            assert!(!host.is_occluded(), "restored window stayed occluded");
            let Some(FrameOutcome::Presented(metrics)) = draw_observed_change(&mut surface) else {
                panic!("visible window did not present its deferred redraw");
            };
            assert_eq!(metrics.logical, latest);
        }
        let deadline = Instant::now() + Duration::from_millis(if interactive { 5000 } else { 100 });
        while Instant::now() < deadline {
            host.pump(Duration::from_millis(20));
            child.assert_attached(&original);
            draw_observed_change(&mut surface);
        }
        println!("surface_probe round {round}: frames={} configurations={}; attached host ownership preserved", surface.frames, surface.configurations);
        drop(surface);
        println!("surface_probe round {round}: surface/queue/device released before child");
        child.assert_attached(&original);
        drop(child);
        assert_eq!(original, host.state(), "host state changed after detach");
        host.pump(Duration::from_millis(30));
        assert_eq!(
            original,
            host.state(),
            "host state changed on post-detach native turn"
        );
        println!("surface_probe round {round}: child detached/released; host preserved");
    }
    drop(instance);
    drop(host);
    println!("surface_probe: three resize/reconfiguration and surface-before-child-before-host teardown cycles passed");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("appkit-surface-probe requires macOS; no native checks ran");
    std::process::exit(1);
}
