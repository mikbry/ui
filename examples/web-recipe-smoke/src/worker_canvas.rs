//! Opt-in consumer-owned WebGPU ingress. No shared canvas mount/input changes.
use super::worker_ingress_model::{decode, project, Inbox};
use mikui_core::components::{Button, Mikui, Text, View};
use mikui_graphics::{
    walk_app_tree, EmbeddedColorSpace, EmbeddedRenderer, HitTestEntry, PointerState, Primitive,
    Size, WalkOptions, WgpuRendererRegistry, WgpuTheme,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};

struct Mount {
    inbox: Inbox,
    tree: AppTree,
    title: NodeId,
    canvas: web_sys::HtmlCanvasElement,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: EmbeddedRenderer,
    registry: WgpuRendererRegistry,
    text: mikui_text::BitmapTextSystem,
    hits: Vec<HitTestEntry>,
    pointer: PointerState,
    clicks: Rc<RefCell<u32>>,
    applied: u32,
    draws: u32,
    scene_title: String,
    adapter: String,
    drawing: bool,
}

impl Mount {
    fn draw(&mut self) -> Result<(), JsValue> {
        let output = walk_app_tree(
            &self.tree,
            &self.registry,
            &WalkOptions {
                viewport: Size::new(480.0, 144.0),
                theme: WgpuTheme::default(),
                text_system: &self.text,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: self.renderer.color_space().into(),
            },
        )
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            other => return Err(format!("canvas acquisition failed: {other:?}").into()),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("worker ingress clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        self.renderer.render_into(
            &self.device,
            &self.queue,
            &mut encoder,
            &view,
            (self.config.width, self.config.height),
            &output.scene,
            &self.text,
        );
        self.queue.submit(Some(encoder.finish()));
        self.queue.present(frame);
        // Observe the scene that was actually submitted, independently of
        // the tree. Never acknowledge before a successful surface acquisition.
        self.scene_title = output
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content.starts_with("Worker:") => Some(t.content.clone()),
                _ => None,
            })
            .ok_or("missing scene title")?;
        self.hits = output.hit_tests;
        self.draws += 1;
        self.tree.clear_dirty();
        self.drawing = false;
        Ok(())
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.inbox.close();
        self.pointer.cancel();
        let children = self.tree.get(self.tree.root()).unwrap().children.clone();
        for child in children {
            self.tree.remove_node(child);
        }
        self.device.destroy();
        self.canvas.remove();
    }
}

thread_local! {
    static MOUNTS: RefCell<HashMap<u32, Mount>> = RefCell::new(HashMap::new());
    static NEXT: RefCell<u32> = const { RefCell::new(0) };
}

#[wasm_bindgen]
pub async fn worker_canvas_mount(host_id: &str) -> Result<u32, JsValue> {
    let id = NEXT.with(|slot| {
        let mut next = slot.borrow_mut();
        *next = next.checked_add(1).ok_or("session numbers exhausted")?;
        Ok::<_, JsValue>(*next)
    })?;
    let document = web_sys::window().unwrap().document().unwrap();
    let host = document
        .get_element_by_id(host_id)
        .ok_or("missing canvas host")?;
    let canvas: web_sys::HtmlCanvasElement = document.create_element("canvas")?.dyn_into()?;
    canvas.set_width(480);
    canvas.set_height(144);
    canvas.set_attribute("aria-label", "Worker progress and Record action")?;
    // Fixed-size recipe: no resize/input/focus listeners in the shared mount.
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::BROWSER_WEBGPU,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    let adapter_info = format!("{:?}", adapter.get_info());
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("worker ingress mount"),
            ..Default::default()
        })
        .await
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    let config = surface
        .get_default_config(&adapter, 480, 144)
        .ok_or("missing surface config")?;
    surface.configure(&device, &config);
    let color_space = if config.format.is_srgb() {
        EmbeddedColorSpace::Linear
    } else {
        EmbeddedColorSpace::EncodedUnorm
    };
    let renderer = EmbeddedRenderer::new(&device, config.format, color_space);
    let clicks = Rc::new(RefCell::new(0));
    let counter = clicks.clone();
    let (tree, _) = Mikui::new()
        .child(
            View::new()
                .class("p-6 gap-4")
                .child(Text::new("Worker: idle"))
                .child(Button::new("Record action").on_press(move || *counter.borrow_mut() += 1)),
        )
        .into_parts();
    let view = tree.get(tree.root()).unwrap().children[0];
    let title = tree.get(view).unwrap().children[0];
    let mut mount = Mount {
        inbox: Inbox::default(),
        tree,
        title,
        canvas: canvas.clone(),
        surface,
        device,
        queue,
        config,
        renderer,
        registry: WgpuRendererRegistry::with_defaults(),
        text: mikui_text::BitmapTextSystem::new(),
        hits: vec![],
        pointer: PointerState::new(),
        clicks,
        applied: 0,
        draws: 0,
        scene_title: String::new(),
        adapter: adapter_info,
        drawing: false,
    };
    mount.draw()?;
    host.append_child(&canvas)?;
    MOUNTS.with(|mounts| mounts.borrow_mut().insert(id, mount));
    Ok(id)
}

#[wasm_bindgen]
pub fn worker_canvas_receive(id: u32, payload: &str) -> Result<bool, JsValue> {
    let batch = decode(payload).map_err(JsValue::from_str)?;
    MOUNTS.with(|mounts| {
        let mut mounts = mounts.borrow_mut();
        let mount = mounts.get_mut(&id).ok_or("ingress closed")?;
        let mut wake = false;
        for snapshot in batch {
            wake |= mount.inbox.publish(snapshot).map_err(JsValue::from_str)?;
        }
        Ok(wake)
    })
}

/// The mount's frame callback takes/re-arms before projection. A separate
/// draw step lets the browser test hold a drain across real Worker delivery;
/// ordinary delivery calls both steps in the same scheduled callback.
#[wasm_bindgen]
pub fn worker_canvas_take(id: u32) -> Result<(), JsValue> {
    MOUNTS.with(|mounts| {
        let mut mounts = mounts.borrow_mut();
        let mount = mounts.get_mut(&id).ok_or("ingress closed")?;
        if mount.drawing {
            return Err("draw already in flight".into());
        }
        let snapshot = mount.inbox.take().ok_or("empty drain")?;
        project(&mut mount.tree, mount.title, snapshot).map_err(JsValue::from_str)?;
        mount.applied += 1;
        mount.drawing = true;
        Ok(())
    })
}

#[wasm_bindgen]
pub fn worker_canvas_draw(id: u32) -> Result<(), JsValue> {
    MOUNTS.with(|mounts| {
        let mut mounts = mounts.borrow_mut();
        let mount = mounts.get_mut(&id).ok_or("ingress closed")?;
        if !mount.drawing {
            return Err("no drain in flight".into());
        }
        mount.draw()
    })
}

#[wasm_bindgen]
pub fn worker_canvas_pointer(id: u32, down: bool, x: f32, y: f32) -> Result<(), JsValue> {
    MOUNTS.with(|mounts| {
        let mut mounts = mounts.borrow_mut();
        let mount = mounts.get_mut(&id).ok_or("ingress closed")?;
        let point = mikui_graphics::Point::new(x, y);
        if down {
            mount.pointer.on_press(&mount.hits, point);
        } else if let Some(action) = mount
            .pointer
            .on_release(&mount.hits, point)
            .and_then(|hit| hit.action)
        {
            let _ = mount.tree.fire_action(action);
        }
        Ok(())
    })
}

#[wasm_bindgen]
pub fn worker_canvas_state(id: u32) -> Result<String, JsValue> {
    MOUNTS.with(|mounts| {
        let mounts = mounts.borrow();
        let mount = mounts.get(&id).ok_or("ingress closed")?;
        let title = mount
            .tree
            .get(mount.title)
            .and_then(|node| match &node.kind {
                NodeKind::Text(text) => Some(text.content.as_str()),
                _ => None,
            });
        let texts: Vec<_> = mount
            .tree
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Text(text) => Some(text.content.as_str()),
                _ => None,
            })
            .collect();
        let hit = mount.hits.first().ok_or("missing button hit")?;
        let action = hit.action.ok_or("missing button action")?;
        Ok(
            serde_json::json!({"title":title, "sceneTitle":mount.scene_title, "texts":texts,
            "pending":mount.inbox.pending.is_some(), "highWater":mount.inbox.high_water,
            "applied":mount.applied, "draws":mount.draws, "drawing":mount.drawing,
            "dirty":mount.tree.is_dirty(), "clicks":*mount.clicks.borrow(),
            "action":[action.index(),action.generation()], "adapter":mount.adapter,
            "hit":{"x":hit.rect.origin.x,"y":hit.rect.origin.y,
                "width":hit.rect.size.width,"height":hit.rect.size.height}})
            .to_string(),
        )
    })
}

/// Fixture-only stale-generation injection: remove and recycle the title
/// while retaining the original handle in the projector.
#[wasm_bindgen]
pub fn worker_canvas_recycle_title(id: u32) -> Result<(), JsValue> {
    MOUNTS.with(|mounts| {
        let mut mounts = mounts.borrow_mut();
        let mount = mounts.get_mut(&id).ok_or("ingress closed")?;
        let parent = mount
            .tree
            .get(mount.title)
            .ok_or("missing title")?
            .parent
            .unwrap();
        mount.tree.remove_node(mount.title);
        let replacement = mount
            .tree
            .push_text(parent, "replacement", mikui_runtime::TextVariant::Body, "")
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        if replacement.index() != mount.title.index()
            || replacement.generation() == mount.title.generation()
        {
            return Err("expected recycled node generation".into());
        }
        Ok(())
    })
}

#[wasm_bindgen]
pub fn worker_canvas_dispose(id: u32) {
    MOUNTS.with(|mounts| mounts.borrow_mut().remove(&id));
}

/// Fixture-only ownership observation; no global renderer/store API.
#[wasm_bindgen]
pub fn worker_canvas_mount_count() -> usize {
    MOUNTS.with(|mounts| mounts.borrow().len())
}
