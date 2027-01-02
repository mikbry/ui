use mikui_core::{headless::DialogOpenReason, overlay::Side};
use mikui_graphics::{
    components::{button, label},
    drawer::{paint_drawer, WgpuDrawer},
    input_router::{InputRouter, RouteOutcome, WgpuDialogCloseRequest},
    ButtonSize, ButtonState, ButtonVariant, CornerRadii, HitTestEntry, Point, Rect, Scene, WgpuApp,
    WgpuTheme,
};
use mikui_runtime::NodeId;
use winit::{
    event::{DeviceId, ElementState, KeyEvent, MouseButton, WindowEvent},
    keyboard::{Key, ModifiersState, NamedKey, PhysicalKey},
};

const PANEL: u32 = 1;
const OPEN: u32 = 2;
const PREVIEW: u32 = 4;
const CANCEL: u32 = 5;

const DRAWER_TRIGGERS: [(u32, Side, &str); 4] = [
    (OPEN, Side::Bottom, "Bottom"),
    (7, Side::Top, "Top"),
    (8, Side::Left, "Left"),
    (9, Side::Right, "Right"),
];
const DRAWER_CONTROLS: [u32; 2] = [PREVIEW, CANCEL];

pub(super) struct DrawerPreview {
    drawer: Option<WgpuDrawer>,
    hits: Vec<HitTestEntry>,
    page_focus: Option<NodeId>,
    modifiers: ModifiersState,
    drawer_key: Option<(PhysicalKey, NodeId)>,
    previews: usize,
}

fn node(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    use mikui_graphics::Size;
    Rect::new(Point::new(x, y), Size::new(width, height))
}

pub(super) fn viewport(app: &WgpuApp) -> Rect {
    Rect::new(Point::new(0.0, 0.0), app.scene().viewport)
}

fn drawer_hits(viewport: Rect, drawer: Option<WgpuDrawer>, theme: &WgpuTheme) -> Vec<HitTestEntry> {
    let page = DRAWER_TRIGGERS
        .iter()
        .enumerate()
        .map(|(index, (id, _, _))| {
            (
                *id,
                rect(24.0, 68.0 + index as f32 * 46.0, 144.0, 38.0),
                viewport,
            )
        });
    let controls = drawer
        .and_then(|drawer| drawer.body_rect(viewport, theme))
        .into_iter()
        .flat_map(|body| {
            DRAWER_CONTROLS
                .into_iter()
                .enumerate()
                .map(move |(index, id)| {
                    let control = rect(
                        body.origin.x,
                        body.origin.y + index as f32 * 46.0,
                        144.0,
                        38.0,
                    );
                    (id, control, body)
                })
        });
    page.chain(controls)
        .filter(|(_, bounds, clip)| bounds.intersect(*clip) == *bounds)
        .map(|(id, rect, clip)| HitTestEntry {
            node: node(id),
            rect,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(4.0),
            clip_rect: Some(clip),
            rounded_clip: None,
            value_rect: None,
            transform: None,
        })
        .collect()
}

impl DrawerPreview {
    pub(super) fn new() -> Self {
        Self {
            drawer: None,
            hits: Vec::new(),
            page_focus: Some(node(OPEN)),
            modifiers: ModifiersState::empty(),
            drawer_key: None,
            previews: 0,
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.drawer.is_some()
    }

    pub(super) fn route(
        &mut self,
        event: &WindowEvent,
        router: &mut InputRouter,
        viewport: Rect,
        scale: f64,
    ) -> RouteOutcome {
        let modal = router.top_modal().is_some();
        let routed = router.route(
            &mikui_native::winit_events::window_event(event),
            &self.hits,
            scale,
        );
        if let Some((_, dismissed)) = router.take_drawer_dismissed() {
            self.drawer = None;
            self.page_focus = dismissed.refocus();
            self.drawer_key = None;
        } else if let Some(click) = routed.click {
            self.drawer_key = None;
            self.activate(router, viewport, click.node);
        } else {
            match event {
                WindowEvent::KeyboardInput { event, .. } => {
                    self.keyboard(router, viewport, event, modal)
                }
                WindowEvent::ModifiersChanged(modifiers) => {
                    self.modifiers = modifiers.state();
                    if self.modifiers.control_key()
                        || self.modifiers.alt_key()
                        || self.modifiers.super_key()
                    {
                        self.drawer_key = None;
                    }
                }
                WindowEvent::Focused(false) => {
                    self.modifiers = ModifiersState::empty();
                    self.drawer_key = None;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                }
                | WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. } => self.drawer_key = None,
                _ => {}
            }
        }
        routed
    }

    pub(super) fn open_in_smoke(
        &mut self,
        router: &mut InputRouter,
        viewport: Rect,
        scale: f64,
        edge: usize,
    ) {
        let trigger = node(DRAWER_TRIGGERS[edge].0);
        let point = center(
            self.hits
                .iter()
                .find(|hit| hit.node == trigger)
                .unwrap()
                .rect,
        );
        self.move_in_smoke(point, router, viewport, scale);
        for state in [ElementState::Pressed, ElementState::Released] {
            assert!(self
                .press_in_smoke(state, router, viewport, scale)
                .routed
                .is_consumed());
        }
        assert_eq!(router.dialog_focus(&self.hits), Some(node(PREVIEW)));
    }

    #[cfg(feature = "offscreen")]
    pub(super) fn backdrop_sample(edge: usize, width: usize, height: usize) -> usize {
        match DRAWER_TRIGGERS[edge].1 {
            Side::Bottom | Side::Right => 0,
            Side::Top => width * (height - 1),
            Side::Left => width - 1,
        }
    }

    pub(super) fn unmount(&mut self, router: &mut InputRouter) {
        if let Some(life) = router.dialog_generation(node(PANEL)) {
            if let Some(closed) =
                router.close_dialog(&life, WgpuDialogCloseRequest::Unmount, &self.hits)
            {
                self.page_focus = closed.refocus;
            }
        }
        self.drawer = None;
        self.drawer_key = None;
    }

    pub(super) fn close_in_smoke(
        &mut self,
        router: &mut InputRouter,
        viewport: Rect,
        scale: f64,
        edge: usize,
    ) {
        self.drag_in_smoke(router, viewport, scale);
        assert!(self.drawer.is_none());
        assert_eq!(self.page_focus, Some(node(DRAWER_TRIGGERS[edge].0)));
    }

    fn activate(&mut self, router: &mut InputRouter, viewport: Rect, id: NodeId) {
        if let Some(life) = router.dialog_generation(node(PANEL)) {
            router.notify_focus_moved(Some(id));
            match id.index() {
                PREVIEW => self.previews += 1,
                CANCEL => {
                    if let Some(closed) = router.close_dialog(
                        &life,
                        WgpuDialogCloseRequest::CloseControl(id),
                        &self.hits,
                    ) {
                        self.drawer = None;
                        self.page_focus = closed.refocus;
                    }
                }
                _ => {}
            }
            return;
        }
        let Some((_, side, _)) = DRAWER_TRIGGERS
            .iter()
            .find(|(index, _, _)| node(*index) == id)
        else {
            return;
        };
        let config = WgpuDrawer {
            side: *side,
            extent: 220.0,
        };
        let hits = drawer_hits(viewport, Some(config), &WgpuTheme::default());
        if router
            .open_drawer(
                node(PANEL),
                DialogOpenReason::Trigger(id),
                viewport,
                config,
                DRAWER_CONTROLS.map(node).to_vec(),
                &hits,
            )
            .is_some()
        {
            self.drawer = Some(config);
            self.hits = hits;
            self.previews = 0;
        }
    }

    pub(super) fn rebuild(&mut self, router: &mut InputRouter, app: &mut WgpuApp) {
        let viewport = viewport(app);
        let theme = WgpuTheme::default();
        self.hits = drawer_hits(viewport, self.drawer, &theme);
        if self.drawer.is_some()
            && !router.refresh_drawer(
                node(PANEL),
                viewport,
                DRAWER_CONTROLS.map(node).to_vec(),
                &self.hits,
            )
        {
            self.unmount(router);
            self.hits = drawer_hits(viewport, None, &theme);
        }
        let mut scene = Scene::new(viewport.size);
        label(
            &mut scene,
            rect(24.0, 24.0, 320.0, 26.0),
            "Drawer edges",
            theme.title_style(),
        );
        for (id, _, title) in DRAWER_TRIGGERS {
            if let Some(hit) = self.hits.iter().find(|hit| hit.node == node(id)) {
                Self::drawer_button(
                    &mut scene,
                    &theme,
                    hit.rect,
                    title,
                    self.drawer.is_none() && self.page_focus == Some(hit.node),
                );
            }
        }
        if let Some(body) = paint_drawer(router, node(PANEL), &mut scene, "Drawer", &theme) {
            let resting = self.drawer.unwrap().body_rect(viewport, &theme).unwrap();
            let focus = router.dialog_focus(&self.hits);
            scene.push_clip(body.intersect(viewport));
            for hit in self
                .hits
                .iter()
                .filter(|hit| DRAWER_CONTROLS.map(node).contains(&hit.node))
            {
                let mut bounds = hit.rect;
                bounds.origin.x += body.origin.x - resting.origin.x;
                bounds.origin.y += body.origin.y - resting.origin.y;
                let title = match hit.node.index() {
                    PREVIEW => format!("Preview ({})", self.previews),
                    _ => "Close".to_owned(),
                };
                Self::drawer_button(&mut scene, &theme, bounds, &title, focus == Some(hit.node));
            }
            scene.pop_clip();
        }
        app.set_scene(scene);
        app.request_redraw();
    }

    fn drawer_button(
        scene: &mut Scene,
        theme: &WgpuTheme,
        bounds: Rect,
        title: &str,
        focused: bool,
    ) {
        button(
            scene,
            bounds,
            title,
            ButtonVariant::Outline,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            focused,
            theme,
            false,
        );
    }

    fn keyboard(
        &mut self,
        router: &mut InputRouter,
        viewport: Rect,
        event: &KeyEvent,
        modal_at_start: bool,
    ) {
        if self.modifiers.control_key() || self.modifiers.alt_key() || self.modifiers.super_key() {
            self.drawer_key = None;
            return;
        }
        if event.repeat {
            return;
        }
        let focus = if modal_at_start {
            router.dialog_focus(&self.hits)
        } else {
            self.page_focus
                .filter(|id| self.hits.iter().any(|hit| hit.node == *id))
        };
        match (event.state, &event.logical_key) {
            (ElementState::Pressed, Key::Named(NamedKey::Tab)) => {
                self.drawer_key = None;
                if !modal_at_start {
                    let page: Vec<_> = self.hits.iter().map(|hit| hit.node).collect();
                    if !page.is_empty() {
                        let backward = self.modifiers.shift_key();
                        let current = focus.and_then(|id| page.iter().position(|node| *node == id));
                        let index = match (current, backward) {
                            (Some(index), true) => (index + page.len() - 1) % page.len(),
                            (Some(index), false) => (index + 1) % page.len(),
                            (None, true) => page.len() - 1,
                            (None, false) => 0,
                        };
                        self.page_focus = Some(page[index]);
                    }
                }
            }
            (ElementState::Pressed, Key::Named(NamedKey::Enter | NamedKey::Space)) => {
                self.drawer_key = focus.map(|id| (event.physical_key, id));
            }
            (ElementState::Released, _)
                if self
                    .drawer_key
                    .is_some_and(|(key, _)| key == event.physical_key) =>
            {
                let (_, id) = self.drawer_key.take().unwrap();
                if focus == Some(id) {
                    self.activate(router, viewport, id);
                }
            }
            _ => {}
        }
    }

    fn drag_in_smoke(&mut self, router: &mut InputRouter, viewport: Rect, scale: f64) {
        let drawer = self.drawer.expect("Drawer is open");
        let panel = drawer.panel_rect(viewport).unwrap();
        let start = center(drawer.grip_rect(panel));
        let mut end = start;
        match drawer.side {
            Side::Top => end.y -= panel.size.height / 4.0,
            Side::Bottom => end.y += panel.size.height / 4.0,
            Side::Left => end.x -= panel.size.width / 4.0,
            Side::Right => end.x += panel.size.width / 4.0,
        }
        for (point, state) in [
            (start, ElementState::Pressed),
            (end, ElementState::Released),
        ] {
            self.move_in_smoke(point, router, viewport, scale);
            let routed = self.press_in_smoke(state, router, viewport, scale);
            assert!(routed.routed.is_consumed() && routed.click.is_none());
        }
    }

    fn move_in_smoke(
        &mut self,
        point: Point,
        router: &mut InputRouter,
        viewport: Rect,
        scale: f64,
    ) {
        self.route(
            &WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(
                    f64::from(point.x) * scale,
                    f64::from(point.y) * scale,
                ),
            },
            router,
            viewport,
            scale,
        );
    }

    fn press_in_smoke(
        &mut self,
        state: ElementState,
        router: &mut InputRouter,
        viewport: Rect,
        scale: f64,
    ) -> RouteOutcome {
        self.route(
            &WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                button: MouseButton::Left,
                state,
            },
            router,
            viewport,
            scale,
        )
    }
}

fn center(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_graphics::Size;

    #[test]
    fn four_edge_preview_routes_open_and_drag_close_through_the_host() {
        let mut preview = DrawerPreview::new();
        let mut router = InputRouter::new();
        let mut app = WgpuApp::new(Scene::new(Size::new(640.0, 360.0)));
        let viewport = viewport(&app);
        preview.rebuild(&mut router, &mut app);
        for edge in 0..DRAWER_TRIGGERS.len() {
            preview.open_in_smoke(&mut router, viewport, 2.0, edge);
            preview.rebuild(&mut router, &mut app);
            preview.close_in_smoke(&mut router, viewport, 2.0, edge);
            preview.rebuild(&mut router, &mut app);
        }
    }
}
