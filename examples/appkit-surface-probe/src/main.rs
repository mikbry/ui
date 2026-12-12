//! Standalone #676 surface-lifetime proof. No shared renderer integration.
#[cfg(target_os = "macos")]
mod appkit;

#[cfg(target_os = "macos")]
mod gpu {
    use super::appkit::{Child, MainThread, Size};
    use raw_window_handle::{
        AppKitDisplayHandle, AppKitWindowHandle, RawDisplayHandle, RawWindowHandle,
    };
    use std::marker::PhantomData;

    // Both the surface lifetime and thread confinement follow the child
    // lease. Never manufacture a static surface or mark native objects Send.
    pub struct SurfaceLease<'a> {
        surface: wgpu::Surface<'a>,
        _main: PhantomData<&'a MainThread>,
    }
    impl<'a> SurfaceLease<'a> {
        pub fn attach(instance: &wgpu::Instance, child: &'a Child<'_, '_>) -> Self {
            // SAFETY: Child owns a +1 NSView attached to a borrowed Host.
            // This return lifetime prevents child/host teardown while the
            // surface exists. PhantomData keeps all surface use/drop on the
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
            Self {
                surface,
                _main: PhantomData,
            }
        }
    }

    pub fn frame<'a>(
        instance: &wgpu::Instance,
        child: &'a Child<'_, '_>,
        round: usize,
        require_retina: bool,
    ) -> SurfaceLease<'a> {
        let lease = SurfaceLease::attach(instance, child);
        let metrics = child.metrics();
        assert!(metrics.scale.is_finite() && metrics.scale >= 1.0);
        for (logical, physical) in [
            (metrics.logical.width, metrics.backing.width),
            (metrics.logical.height, metrics.backing.height),
        ] {
            assert!(logical.is_finite() && logical > 0.0);
            assert!((physical - logical * metrics.scale).abs() < 0.01);
            assert!(physical >= 1.0 && physical <= u32::MAX as f64);
            assert!((physical - physical.round()).abs() < 0.01);
        }
        println!("surface_probe measured: {metrics:?}");
        if require_retina {
            assert!(metrics.scale > 1.0, "Retina backing required");
        }
        let width = metrics.backing.width.round() as u32;
        let height = metrics.backing.height.round() as u32;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&lease.surface),
            ..Default::default()
        }))
        .expect("Metal adapter");
        let info = adapter.get_info();
        assert_eq!(info.backend, wgpu::Backend::Metal);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("Metal device");
        let config = lease
            .surface
            .get_default_config(&adapter, width, height)
            .expect("surface config");
        lease.surface.configure(&device, &config);
        let expected = Size {
            width: width as f64,
            height: height as f64,
        };
        assert_eq!(child.layer_metrics(), (expected, metrics.scale));
        let frame = match lease.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            other => panic!("first drawable unavailable: {other:?}"),
        };
        assert_eq!(
            frame.texture.size(),
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1
            }
        );
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            // Three attach cycles use distinct clear colors for visual
            // confirmation. Exactly one submission/present per attachment.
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
            ][round];
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("AppKit first frame"),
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
        let submission = queue.submit([encoder.finish()]);
        queue.present(frame);
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .expect("GPU completion");
        assert_eq!(
            metrics,
            child.metrics(),
            "metrics changed during first frame"
        );
        assert_eq!(child.layer_metrics(), (expected, metrics.scale));
        println!("surface_probe round {round}: arch={} adapter={:?} metrics={metrics:?} drawable={width}x{height} layer={:?} submitted=1 presented=1 GPU-complete", std::env::consts::ARCH, info.name, child.layer_metrics());
        drop(view);
        drop(queue);
        drop(device);
        lease
    }
}

#[cfg(target_os = "macos")]
fn main() {
    use appkit::{Child, Host, MainThread, Pool};
    use std::time::Duration;
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert!(
        args.iter().all(|arg| matches!(
            arg.as_str(),
            "--interactive" | "--smoke" | "--require-retina"
        )),
        "use --interactive or --smoke, optionally --require-retina"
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
    for round in 0..3 {
        let _turn = Pool::new(&main);
        let child = Child::attach(&host);
        host.pump(Duration::from_millis(100));
        let surface = gpu::frame(&instance, &child, round, require_retina);
        host.pump(Duration::from_millis(if interactive { 5000 } else { 100 }));
        drop(surface); // release presentation resources before detaching the view
        drop(child);
        assert_eq!(original, host.state(), "host state changed after detach");
        host.pump(Duration::from_millis(30));
        println!("surface_probe round {round}: surface released; child detached; host preserved");
    }
    drop(instance);
    drop(host);
    println!("surface_probe: three surface-before-view-before-window teardown cycles passed");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("appkit-surface-probe requires macOS; no surface checks ran");
    std::process::exit(1);
}
