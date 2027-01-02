//! The loss of the application's device, with offscreen windows. Times are
//! passed in, so nothing here waits.

use std::sync::{Arc, Weak};
use std::time::Duration;

use super::buffer_init::loss_point;
use super::device_loss::{Kept, Present, Scale};
use super::limit_cap::small_gpu;
use super::shared_state_tests::{fonts, objects, texture, Fonts, Window};
use super::small_gpu_tests::assert_small;
use super::*;
use crate::types::Color;

const SURFACE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SIZE: (u32, u32) = (256, 192);

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn instance(application: &ApplicationRenderer) -> &wgpu::Instance {
    application.instance(|| {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        wgpu::Instance::new(descriptor)
    })
}

fn open(application: &ApplicationRenderer, now: Duration) -> Arc<Present> {
    application
        .open(now, instance(application), None)
        .unwrap()
        .expect("a device")
}

/// An offscreen window that drops and rebuilds its part as a window renderer
/// does.
struct Owner {
    bound: Option<(Window, Arc<Present>)>,
    kept: Kept,
    transparent: bool,
}

impl Owner {
    fn new(transparent: bool, fonts: &Fonts) -> Self {
        let mut kept = Kept::new(SIZE, Scale::any(), transparent);
        kept.clear_color = Some(if transparent {
            Color::rgba(0.2, 0.1, 0.3, 0.5)
        } else {
            Color::rgb(0.3, 0.2, 0.1)
        });
        #[cfg(feature = "slug")]
        {
            kept.fonts[0] = Some(fonts.face);
            kept.hinting = HintingMode::Full;
        }
        #[cfg(not(feature = "slug"))]
        let _ = fonts;
        Self {
            bound: None,
            kept,
            transparent,
        }
    }

    /// The window's part on the application's present device.
    fn window(
        &mut self,
        application: &ApplicationRenderer,
        now: Duration,
        fonts: &Fonts,
    ) -> Option<&mut Window> {
        if self
            .bound
            .as_ref()
            .is_some_and(|(_, present)| present.cell.is_lost())
        {
            self.bound = None;
        }
        if self.bound.is_none() {
            let present = application.recover(now, None)?;
            let mut window = Window::new(&present.gpu, SURFACE, self.transparent, SIZE, fonts);
            self.kept.apply(&mut window.frame);
            self.bound = Some((window, present));
        }
        self.bound.as_mut().map(|(window, _)| window)
    }

    fn draw(&mut self, application: &ApplicationRenderer, now: Duration, fonts: &Fonts) -> Vec<u8> {
        self.window(application, now, fonts)
            .expect("a device to draw on")
            .draw(fonts)
    }

    fn present(&self) -> &Arc<Present> {
        &self.bound.as_ref().expect("a bound window").1
    }
}

/// A frame as far as its submission, on a device that may go while it is made.
fn submit(window: &mut Window, fonts: &Fonts) {
    let (commands, _target) = window.encode(fonts);
    window.frame.queue.submit([commands]);
}

#[test]
fn the_first_window_device_and_the_next_ask_for_what_the_adapter_offers() {
    let _cap = small_gpu();
    let application = ApplicationRenderer::default();
    let first = open(&application, ms(0));
    assert_small(&first.gpu.device.limits());

    application.__debug_lose_device();
    let next = application.recover(ms(1_000), None).expect("a new device");
    assert!(!Arc::ptr_eq(&first, &next));
    assert_small(&next.gpu.device.limits());
}

#[test]
fn a_loss_at_any_buffer_of_a_frame_or_in_a_resize_does_not_panic() {
    let application = ApplicationRenderer::default();
    let fonts = fonts();
    open(&application, ms(0));
    let mut owner = Owner::new(false, &fonts);
    // Devices that lived 30 s, so that the attempts do not run out.
    let mut now = ms(0);
    let window = owner.window(&application, now, &fonts).unwrap();
    let before = loss_point::passed();
    submit(window, &fonts);
    let buffers = loss_point::passed() - before;
    assert!(buffers >= 4, "the scene makes {buffers} buffers");

    for at in [1, buffers.div_ceil(2), buffers] {
        now += ms(40_000);
        application.__debug_lose_device();
        application.observe(now);
        // A new window part, so that the same buffers are made.
        owner.bound = None;
        let window = owner.window(&application, now, &fonts).unwrap();
        let loser = application.clone();
        loss_point::arm(at, move || loser.__debug_lose_device());
        submit(window, &fonts);
        // What a window renderer looks at before it answers `Drawn`.
        assert!(owner.present().cell.is_lost(), "no loss at buffer {at}");
    }

    now += ms(40_000);
    application.observe(now);
    let window = owner.window(&application, now, &fonts).unwrap();
    application.__debug_lose_device();
    window.frame.resize(SIZE.0 * 2, SIZE.1 * 2);
    submit(window, &fonts);
    assert!(owner.present().cell.is_lost());
}

#[cfg(feature = "slug")]
#[test]
fn the_text_smoothing_is_kept_over_a_lost_device() {
    let application = ApplicationRenderer::default();
    let fonts = fonts();
    open(&application, ms(0));
    let mut owner = Owner::new(false, &fonts);
    assert_eq!(owner.kept.smoothing, None, "never set");
    owner.kept.smoothing = Some(crate::TextSmoothing::Auto);
    owner.draw(&application, ms(0), &fonts);
    let old = owner.present().clone();

    application.__debug_lose_device();
    application.observe(ms(1_000));
    let window = owner.window(&application, ms(1_000), &fonts).unwrap();
    assert_eq!(
        window.frame.text_smoothing,
        Some(crate::TextSmoothing::Auto)
    );
    assert!(!Arc::ptr_eq(&old, owner.present()));
}

#[test]
fn a_destroyed_device_is_found_without_being_polled() {
    let application = ApplicationRenderer::default();
    let present = open(&application, ms(0));
    let device = &present.gpu.device;
    assert!(!buffer_init::device_is_lost(device));
    device.destroy();
    assert!(!present.cell.is_lost(), "nothing has said so yet");
    assert!(buffer_init::device_is_lost(device));
}

#[test]
fn every_window_draws_the_same_on_the_one_new_device() {
    let application = ApplicationRenderer::default();
    let fonts = fonts();
    open(&application, ms(0));
    let mut busy = Owner::new(false, &fonts);
    let mut idle = Owner::new(true, &fonts);
    let first = busy.draw(&application, ms(0), &fonts);
    let second = idle.draw(&application, ms(0), &fonts);
    let old = busy.present().clone();

    application.__debug_lose_device();
    application.observe(ms(1_000));
    assert!(first == busy.draw(&application, ms(1_000), &fonts));
    let new = busy.present().clone();
    assert!(!Arc::ptr_eq(&old, &new));
    assert!(second == idle.draw(&application, ms(60_000), &fonts));
    assert!(Arc::ptr_eq(idle.present(), &new), "a second new device");
}

#[test]
fn twenty_losses_keep_no_old_device_and_add_no_object() {
    let application = ApplicationRenderer::default();
    let fonts = fonts();
    open(&application, ms(0));
    let mut owner = Owner::new(false, &fonts);
    let mut now = ms(0);
    owner.draw(&application, now, &fonts);
    let first = objects(&owner.present().gpu.device);
    let mut old: Vec<Weak<Present>> = Vec::new();
    for loss in 0..20 {
        old.push(Arc::downgrade(owner.present()));
        now += ms(40_000);
        application.__debug_lose_device();
        application.observe(now);
        owner.draw(&application, now, &fonts);
        assert!(old.iter().all(|old| old.upgrade().is_none()), "loss {loss}");
        assert_eq!(objects(&owner.present().gpu.device), first, "loss {loss}");
    }
}

#[test]
fn refused_devices_are_asked_for_five_times_then_reported_once() {
    let application = ApplicationRenderer::default();
    open(&application, ms(0));
    application.__debug_refuse_devices(true);
    application.__debug_lose_device();
    let lost_at = ms(1_000);
    application.observe(lost_at);
    let never = Weak::new();

    let mut attempts = Vec::new();
    let mut due = application.due();
    let mut lost_window_opened = false;
    for tick in 0..100 {
        let now = lost_at + ms(tick * 100);
        // Just before the time: nothing is asked for.
        if due.is_some_and(|due| due > now) {
            assert!(application.recover(due.unwrap() - ms(1), None).is_none());
            assert_eq!(application.due(), due);
        }
        assert!(application.recover(now, None).is_none());
        if application.due() != due {
            attempts.push((now - lost_at).as_millis());
            due = application.due();
        }
        assert_eq!(application.redraw_at(now, &never).is_some(), due.is_some());
        // A window that opens between attempts waits for them.
        if tick == 1 {
            let opened = application.open(now, instance(&application), None);
            lost_window_opened = matches!(opened, Ok(None));
        }
    }
    assert!(lost_window_opened);
    assert_eq!(attempts, [0, 500, 1500, 3500, 7500]);
    assert!(application.take_device_failure().is_some());
    assert!(application.take_device_failure().is_none());
    assert!(application.redraw_at(ms(60_000), &never).is_none());

    // After the last attempt a window asks once more and fails.
    let opened = application.open(ms(60_000), instance(&application), None);
    assert!(opened.is_err());
    assert!(application.take_device_failure().is_none());
    application.__debug_refuse_devices(false);
    let opened = application.open(ms(61_000), instance(&application), None);
    assert!(opened.unwrap().is_some());
}

#[test]
fn a_host_texture_handle_is_not_given_out_again() {
    let application = ApplicationRenderer::default();
    let old = open(&application, ms(0));
    let register = |present: &Present| {
        let view = texture(
            &present.gpu.device,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            (4, 4),
            wgpu::TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        present
            .gpu
            .image_textures
            .register_host_texture(&present.gpu.device, &view)
    };
    let first = register(&old);
    application.__debug_lose_device();
    let lost = application.unused_texture_handle();
    let new = application.recover(ms(1_000), None).expect("a new device");
    let second = register(&new);
    assert!(first < lost && lost < second);
    let resolve = |handle| {
        new.gpu.image_textures.resolve(
            &new.gpu.device,
            &new.gpu.queue,
            &crate::types::ImageSource::Host(handle),
        )
    };
    assert!(resolve(first).is_none() && resolve(lost).is_none());
    assert!(resolve(second).is_some());
}
