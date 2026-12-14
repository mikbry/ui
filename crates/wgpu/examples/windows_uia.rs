//! Retained WGPU UIA fixture. Run with --features windows-accessibility.
//! Tab / Shift+Tab move focus. Space, Enter and UIA Invoke share handlers.
#[cfg(not(target_os = "windows"))]
fn main() {}

#[cfg(target_os = "windows")]
fn main() {
    winit::event_loop::EventLoop::new()
        .unwrap()
        .run_app(&mut fixture::Host::default())
        .unwrap();
}

#[cfg(target_os = "windows")]
mod fixture {
    use mikui_core::components::Mikui;
    use mikui_runtime::{ActionId, ButtonVariant, NodeId, TextVariant};
    use mikui_wgpu::{
        app::WindowsAccessibility,
        render::{RenderOutcome, Renderer},
        WgpuApp, WgpuRendererRegistry,
    };
    use std::{cell::Cell, rc::Rc};
    use winit::{
        application::ApplicationHandler,
        dpi::LogicalSize,
        event::WindowEvent,
        event_loop::ActiveEventLoop,
        window::{Window, WindowId},
    };

    #[derive(Default)]
    pub struct Host(Option<Fixture>);

    struct Fixture {
        owner: WindowsAccessibility,
        renderer: Renderer,
        count: Rc<Cell<u32>>,
        visible: Rc<Cell<bool>>,
        increment: Rc<Cell<ActionId>>,
        button: NodeId,
        status: NodeId,
    }

    impl Fixture {
        fn new(events: &ActiveEventLoop) -> Self {
            let window = events
                .create_window(
                    Window::default_attributes()
                        .with_title("Mikui UI Automation")
                        .with_inner_size(LogicalSize::new(480, 320))
                        .with_visible(false),
                )
                .unwrap();
            let mut core = Mikui::new();
            let tree = core.tree_mut();
            let group = tree.push_view(tree.root(), "w-80 h-60 gap-2").unwrap();
            let count = Rc::new(Cell::new(0u32));
            let counter = count.clone();
            let increment = tree.actions_mut().register_local(move |_| {
                counter.set(counter.get().saturating_add(1));
            });
            let counter = count.clone();
            let double = tree.actions_mut().register_local(move |_| {
                counter.set(counter.get().saturating_add(2));
            });
            let binding = Rc::new(Cell::new(increment));
            let current = binding.clone();
            let rebind = tree.actions_mut().register_local(move |_| {
                current.set(if current.get() == increment {
                    double
                } else {
                    increment
                });
            });
            let visible = Rc::new(Cell::new(true));
            let show = visible.clone();
            let toggle = tree
                .actions_mut()
                .register_local(move |_| show.set(!show.get()));
            let button = tree
                .push_button(
                    group,
                    "Increment",
                    ButtonVariant::Primary,
                    "",
                    Some(increment),
                )
                .unwrap();
            tree.push_button(
                group,
                "Toggle counter",
                ButtonVariant::Secondary,
                "",
                Some(toggle),
            )
            .unwrap();
            tree.push_button_with_disabled(
                group,
                "Unavailable",
                ButtonVariant::Secondary,
                "",
                Some(increment),
                true,
            )
            .unwrap();
            tree.push_button(
                group,
                "Rebind increment",
                ButtonVariant::Secondary,
                "",
                Some(rebind),
            )
            .unwrap();
            let status = tree
                .push_text(group, "Count 0", TextVariant::Body, "")
                .unwrap();
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.set_ui_scale(1.25);
            let owner = WindowsAccessibility::attach(window, app)
                .unwrap()
                .with_live_region(status);
            let renderer =
                pollster::block_on(Renderer::new(owner.window().clone(), false)).unwrap();
            owner.window().set_visible(true);
            owner.window().request_redraw();
            Self {
                owner,
                renderer,
                count,
                visible,
                increment: binding,
                button,
                status,
            }
        }

        fn draw(&mut self) {
            let window = self.owner.window().clone();
            let size = window.inner_size();
            if size.width == 0 || size.height == 0 {
                return;
            }
            if self.renderer.size() != (size.width, size.height) {
                self.renderer.resize(size.width, size.height);
            }
            let published = self.owner.redraw(
                |app| {
                    let mut core = app.core().unwrap().borrow_mut();
                    let tree = core.tree_mut();
                    tree.set_button_props(
                        self.button,
                        "Increment",
                        ButtonVariant::Primary,
                        Some(self.increment.get()),
                    );
                    tree.set_class(self.button, if self.visible.get() { "" } else { "hidden" })
                        .unwrap();
                    tree.set_text(self.status, &format!("Count {}", self.count.get()));
                },
                |app| {
                    window.pre_present_notify();
                    let result = self
                        .renderer
                        .render(app.scene(), app.text_system().as_ref())
                        .unwrap();
                    if result == RenderOutcome::NeedsReconfigure {
                        self.renderer.resize(size.width, size.height);
                    }
                    result == RenderOutcome::Drawn
                },
            );
            if !published {
                window.request_redraw();
            }
        }
    }

    impl ApplicationHandler for Host {
        fn resumed(&mut self, events: &ActiveEventLoop) {
            self.0.get_or_insert_with(|| Fixture::new(events));
        }

        fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            let Some(fixture) = &mut self.0 else { return };
            if fixture.owner.window().id() != id {
                return;
            }
            match event {
                WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                    self.0 = None;
                    events.exit();
                }
                WindowEvent::RedrawRequested => fixture.draw(),
                _ => fixture.owner.window_event(&event),
            }
        }
    }
}
