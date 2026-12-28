//! What a window tells its input method about the editor it writes in: a
//! password, which the input method must not learn or suggest, or ordinary
//! text. In winit only Wayland takes it.

use mikui_runtime::{AppTree, NodeKind, TextFieldKind};

use super::{NodeId, WgpuApp};

fn is_password_editor(tree: &AppTree, node: NodeId) -> bool {
    matches!(
        tree.get(node).map(|node| &node.kind),
        Some(NodeKind::TextField(field)) if field.kind == TextFieldKind::Password
    )
}

impl WgpuApp {
    /// Say what the editor `node` is. Each time the input method goes on for
    /// it (`turning_on`), and when its kind changes while it is on. Call it
    /// before the input method goes on, so that the two arrive together.
    pub(super) fn tell_ime_purpose(&mut self, node: NodeId, turning_on: bool) {
        let password = self
            .core
            .as_ref()
            .is_some_and(|core| is_password_editor(core.borrow().tree(), node));
        if turning_on || password != self.ime_password {
            self.ime_password = password;
            self.set_window_ime_password(password);
        }
    }

    fn set_window_ime_password(&self, password: bool) {
        #[cfg(winit_shell)]
        if let Some(outbox) = &self.outbox {
            outbox.push(super::effects::Effect::ImePassword(password));
            return;
        }
        #[cfg(winit_shell)]
        if let Some(state) = self.state.as_ref() {
            use winit::window::ImePurpose;
            state.window.set_ime_purpose(if password {
                ImePurpose::Password
            } else {
                ImePurpose::Normal
            });
        }
        #[cfg(not(winit_shell))]
        let _ = password;
    }
}

#[cfg(all(test, winit_shell))]
mod tests {
    use mikui_core::components::{Mikui, TextField, Textarea};
    use mikui_runtime::{NodeKind, TextFieldKind};

    use super::super::effects::Effect;
    use super::{NodeId, WgpuApp};
    use crate::WgpuRendererRegistry;

    /// What the window was told since the last call, in order.
    fn told(app: &WgpuApp) -> Vec<&'static str> {
        let outbox = app.outbox.as_ref().unwrap();
        std::iter::from_fn(|| outbox.pop())
            .filter_map(|effect| match effect {
                Effect::Ime(true) => Some("on"),
                Effect::Ime(false) => Some("off"),
                Effect::ImePassword(true) => Some("password"),
                Effect::ImePassword(false) => Some("normal"),
                _ => None,
            })
            .collect()
    }

    fn turn_to(app: &mut WgpuApp, node: NodeId) {
        app.pending_ime_target = Some(Some(node));
        app.flush_native_text_field_ime();
    }

    #[test]
    fn a_password_is_named_to_the_input_method_before_it_goes_on() {
        let core = Mikui::new()
            .child(TextField::new("name"))
            .child(TextField::new("secret").kind(TextFieldKind::Password))
            .child(Textarea::new("notes"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.outbox = Some(Default::default());
        let [name, secret, notes] = {
            let core = app.core.as_ref().unwrap().borrow();
            let tree = core.tree();
            tree.get(tree.root()).unwrap().children[..]
                .try_into()
                .unwrap()
        };

        turn_to(&mut app, name);
        assert_eq!(told(&app), ["normal", "on"]);
        // The field being left is not renamed while its session is on.
        turn_to(&mut app, secret);
        assert_eq!(told(&app), ["off", "password", "on"]);
        turn_to(&mut app, notes);
        assert_eq!(told(&app), ["off", "normal", "on"]);
    }

    #[test]
    fn a_focused_field_that_changes_kind_tells_the_input_method_once() {
        let core = Mikui::new().child(TextField::new("secret"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.outbox = Some(Default::default());
        let field = {
            let core = app.core.as_ref().unwrap().borrow();
            let tree = core.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        turn_to(&mut app, field);
        told(&app);

        for (kind, expected) in [
            (TextFieldKind::Password, "password"),
            (TextFieldKind::Text, "normal"),
        ] {
            {
                let mut core = app.core.as_ref().unwrap().borrow_mut();
                let node = core.tree_mut().get_mut(field).unwrap();
                let NodeKind::TextField(data) = &mut node.kind else {
                    panic!("a field");
                };
                data.kind = kind;
            }
            app.flush_native_text_field_ime();
            assert_eq!(told(&app), [expected]);
            app.flush_native_text_field_ime();
            assert!(told(&app).is_empty());
        }
    }
}
