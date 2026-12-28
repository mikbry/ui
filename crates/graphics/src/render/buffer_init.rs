//! Buffers that start with their contents, made without a panic on a lost
//! device. On the web none is mapped at creation: `createBuffer` would throw
//! and wgpu unwraps it, in the middle of a frame (#1409). Elsewhere a buffer of
//! a lost device has no mapped range, which wgpu's own helper unwraps.

use wgpu::util::BufferInitDescriptor;

/// [`wgpu::util::DeviceExt::create_buffer_init`] that cannot panic.
pub(crate) trait BufferInit {
    fn create_buffer_init(&self, desc: &BufferInitDescriptor<'_>) -> wgpu::Buffer;
}

impl BufferInit for wgpu::Device {
    #[cfg(not(target_arch = "wasm32"))]
    fn create_buffer_init(&self, desc: &BufferInitDescriptor<'_>) -> wgpu::Buffer {
        #[cfg(test)]
        loss_point::pass();
        // As wgpu's helper does it, padding included.
        let align = wgpu::COPY_BUFFER_ALIGNMENT;
        let size = (desc.contents.len() as u64).div_ceil(align) * align;
        let buffer = self.create_buffer(&wgpu::BufferDescriptor {
            label: desc.label,
            size,
            usage: desc.usage,
            mapped_at_creation: size != 0,
        });
        if size != 0 {
            // No range means a lost device. Nothing is drawn with the buffer,
            // and unmapping it would be a validation error.
            if let Ok(mut mapped) = buffer.get_mapped_range_mut(..) {
                mapped
                    .slice(..desc.contents.len())
                    .copy_from_slice(desc.contents);
                drop(mapped);
                buffer.unmap();
            }
        }
        buffer
    }

    #[cfg(target_arch = "wasm32")]
    fn create_buffer_init(&self, desc: &BufferInitDescriptor<'_>) -> wgpu::Buffer {
        // WebGL maps in memory, which cannot throw.
        let Some(device) = self.as_webgpu() else {
            return wgpu::util::DeviceExt::create_buffer_init(self, desc);
        };
        // Sized and padded as wgpu's helper does, which writes need too.
        let align = wgpu::COPY_BUFFER_ALIGNMENT;
        let size = (desc.contents.len() as u64).div_ceil(align) * align;
        let buffer = self.create_buffer(&wgpu::BufferDescriptor {
            label: desc.label,
            size,
            usage: desc.usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut contents = std::borrow::Cow::Borrowed(desc.contents);
        if contents.len() as u64 != size {
            contents.to_mut().resize(size as usize, 0);
        }
        if let Some(target) = buffer.as_webgpu() {
            // A write that fails means a lost device: there is nothing to draw on.
            let _ = device
                .queue()
                .write_buffer_with_f64_and_u8_slice(target, 0.0, &contents);
        }
        buffer
    }
}

/// Whether `device` is lost, found without polling it, which is fatal on some
/// lost devices: a lost device maps no buffer.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn device_is_lost(device: &wgpu::Device) -> bool {
    let probe = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mikui-graphics device probe"),
        size: wgpu::COPY_BUFFER_ALIGNMENT,
        usage: wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: true,
    });
    let mapped = probe.get_mapped_range_mut(..).is_ok();
    if mapped {
        probe.unmap();
    }
    !mapped
}

/// Lets a test act just before one of the buffers of a frame is made.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) mod loss_point {
    use std::cell::{Cell, RefCell};

    type Action = Box<dyn FnOnce()>;

    thread_local! {
        static PASSED: Cell<usize> = const { Cell::new(0) };
        static ARMED: RefCell<Option<(usize, Action)>> = const { RefCell::new(None) };
    }

    /// Run `action` before the buffer `count` from now, the first being 1.
    #[cfg_attr(not(feature = "gpu-tests"), allow(dead_code))]
    pub(crate) fn arm(count: usize, action: impl FnOnce() + 'static) {
        let at = passed() + count;
        ARMED.with(|armed| *armed.borrow_mut() = Some((at, Box::new(action))));
    }

    /// Buffers made on this thread so far.
    pub(crate) fn passed() -> usize {
        PASSED.get()
    }

    pub(super) fn pass() {
        PASSED.set(passed() + 1);
        let due = ARMED.with(|armed| armed.borrow_mut().take_if(|(at, _)| *at == PASSED.get()));
        if let Some((_, action)) = due {
            action();
        }
    }
}
