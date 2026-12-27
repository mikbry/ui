//! Buffers that start with their contents. On the web none is mapped at
//! creation: on a lost device `createBuffer` then throws and wgpu unwraps it,
//! in the middle of a frame (#1409).

use wgpu::util::BufferInitDescriptor;

/// [`wgpu::util::DeviceExt::create_buffer_init`] that cannot panic on the web.
pub(crate) trait BufferInit {
    fn create_buffer_init(&self, desc: &BufferInitDescriptor<'_>) -> wgpu::Buffer;
}

impl BufferInit for wgpu::Device {
    #[cfg(not(target_arch = "wasm32"))]
    fn create_buffer_init(&self, desc: &BufferInitDescriptor<'_>) -> wgpu::Buffer {
        wgpu::util::DeviceExt::create_buffer_init(self, desc)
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
