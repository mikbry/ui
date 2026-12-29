//! The common part of the shell, with a host that needs no window system.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use mikui_core::application::Window;
use mikui_core::components::Text;

use super::*;

/// A host that shares its app, as one driven by system callbacks does.
struct SharedHost(Rc<RefCell<WgpuApp>>);

impl ShellHost for SharedHost {
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        run(&mut self.0.borrow_mut())
    }
    fn start(&mut self, _: WindowId) -> Result<(), MikuiError> {
        Ok(())
    }
    fn event(&mut self, _: WindowId, _: &PlatformEvent, _: &mut bool) -> Result<(), MikuiError> {
        Ok(())
    }
    fn waiting(&mut self) -> Option<Duration> {
        None
    }
    fn close(&mut self) {}
    fn fail(&mut self, _: MikuiError) {}
}

#[test]
fn a_shared_app_is_free_on_loan_and_a_panic_there_gives_the_tree_back() {
    let core = mikui_core::components::Mikui::new();
    let app = crate::high_level::Mikui::from_core(core)
        .expect("a host")
        .into_app();
    let mut shell = Shell::with_host(SharedHost(Rc::new(RefCell::new(app))));
    let checked = Rc::new(Cell::new(false));
    let done = Rc::clone(&checked);
    Application::new()
        .window(Window::new().child(Text::new("hello")))
        .run_on(&mut TestPlatform::new(), move |mut context| {
            if *context.event != PlatformEvent::Started {
                return;
            }
            let id = context.shared.window_ids()[0];
            let window = context.windows.get_mut(id).expect("open");
            let tree = window.tree.identity();
            let focused = window.tree.root();
            window.interaction.focused_node = Some(focused);
            let result = catch_unwind(AssertUnwindSafe(|| {
                shell.lend(window, |host| {
                    let app = host.0.borrow_mut();
                    let lent = app.core.as_ref().expect("core").borrow();
                    assert!(lent.tree().identity().ptr_eq(&tree), "lent");
                    assert_eq!(app.interaction.focused_node, Some(focused));
                    panic!("with the app borrowed");
                });
            }));
            let panic = result.expect_err("panicked");
            assert_eq!(
                panic.downcast_ref::<&str>(),
                Some(&"with the app borrowed"),
                "the loan itself went through"
            );
            assert!(window.tree.identity().ptr_eq(&tree));
            assert_eq!(window.interaction.focused_node, Some(focused));
            done.set(true);
        })
        .expect("run");
    assert!(checked.get());
}
