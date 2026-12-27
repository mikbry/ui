//! Buffers that start with their contents. On the web none is mapped at
//! creation: on a lost device `createBuffer` then throws and wgpu unwraps it,
//! in the middle of a frame (#1409).

/// A buffer of `size` bytes that holds each of `parts` at its offset. Offsets
/// and lengths are multiples of [`wgpu::COPY_BUFFER_ALIGNMENT`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn create_buffer_with(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
    parts: &[(usize, &[u8])],
) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: true,
    });
    {
        let mut mapped = buffer.get_mapped_range_mut(..).expect("mapped at creation");
        for &(offset, bytes) in parts {
            mapped
                .slice(offset..offset + bytes.len())
                .copy_from_slice(bytes);
        }
    }
    buffer.unmap();
    buffer
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn create_buffer_with(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
    parts: &[(usize, &[u8])],
) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if let (Some(device), Some(target)) = (device.as_webgpu(), buffer.as_webgpu()) {
        let queue = device.queue();
        for &(offset, bytes) in parts {
            // A write that fails means a lost device: there is nothing to draw on.
            let _ = queue.write_buffer_with_f64_and_u8_slice(target, offset as f64, bytes);
        }
    }
    buffer
}

/// [`wgpu::util::DeviceExt::create_buffer_init`] that cannot panic on the web.
pub(crate) trait BufferInit {
    fn create_buffer_init(&self, desc: &wgpu::util::BufferInitDescriptor<'_>) -> wgpu::Buffer;
}

impl BufferInit for wgpu::Device {
    #[cfg(not(target_arch = "wasm32"))]
    fn create_buffer_init(&self, desc: &wgpu::util::BufferInitDescriptor<'_>) -> wgpu::Buffer {
        wgpu::util::DeviceExt::create_buffer_init(self, desc)
    }

    #[cfg(target_arch = "wasm32")]
    fn create_buffer_init(&self, desc: &wgpu::util::BufferInitDescriptor<'_>) -> wgpu::Buffer {
        // Sized and padded as wgpu's helper does, which writes need too.
        let align = wgpu::COPY_BUFFER_ALIGNMENT;
        let size = (desc.contents.len() as u64).div_ceil(align) * align;
        let mut contents = desc.contents.to_vec();
        contents.resize(size as usize, 0);
        create_buffer_with(
            self,
            desc.label.unwrap_or_default(),
            size,
            desc.usage,
            &[(0, &contents)],
        )
    }
}
