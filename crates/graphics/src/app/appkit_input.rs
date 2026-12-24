//! Native text ownership for the opt-in retained AppKit host.
use super::{TextFieldPreedit, WgpuApp};
use crate::appkit::{field, input_error, selection, text_caret, visible_edit};
use crate::input_router::appkit::AppKitInputRouter;
use crate::platform::{KeyCode, PhysicalKey};
use mikui_core::error::MikuiError;
use mikui_native::appkit::{
    AppKitInput, AppKitInputSession, AppKitInputSnapshot, AppKitTextInputError, AppKitTextState,
    AppKitWindow,
};
use mikui_runtime::NodeId;
use std::collections::HashSet;
use std::sync::Weak;

impl WgpuApp {
    // Return the Slider that consumed this adjustment, even at an endpoint.
    pub(super) fn appkit_key_event(
        &mut self,
        snapshot: &AppKitInputSnapshot,
        code: u16,
        pressed: bool,
        repeat: bool,
    ) -> Option<NodeId> {
        let modifiers = snapshot.modifiers();
        if pressed && modifiers.command() {
            return None;
        }
        // Control and Option combinations belong to the native input context.
        const CONTROL_OR_OPTION: usize = (1 << 18) | (1 << 19);
        // Option can type characters (international layouts); keep those.
        if pressed && modifiers.bits() & CONTROL_OR_OPTION != 0 && snapshot.text().is_none() {
            return None;
        }
        self.appkit_key_text(
            crate::platform::physical_key_from_mac_code(code),
            pressed,
            repeat,
            modifiers.shift(),
            snapshot.text(),
        )
    }

    /// Retire the held-key bookkeeping of every owner for a release that
    /// never reached [`Self::appkit_key`] (an editor took it).
    pub(super) fn release_held_key(&mut self, key: PhysicalKey) {
        self.bind_interaction();
        use crate::platform::{ElementState, Key, NamedKey};
        self.appkit_key_owner.remove(&key);
        let _ = self.route_overlay_key(key, false, false, false);
        let _ = self.resizable_key(
            key,
            &Key::Named(NamedKey::Escape),
            ElementState::Released,
            false,
        );
    }

    #[cfg(test)]
    pub(super) fn appkit_key(
        &mut self,
        key: PhysicalKey,
        pressed: bool,
        repeat: bool,
        shift: bool,
    ) {
        let _ = self.appkit_key_text(key, pressed, repeat, shift, None);
    }

    /// A key edge with the characters it produced. Printable text reaches the
    /// retained editors that have no native text session (Textarea, OTP,
    /// Command), as `event.text` does in the winit shell.
    pub(super) fn appkit_key_text(
        &mut self,
        key: PhysicalKey,
        pressed: bool,
        repeat: bool,
        shift: bool,
        text: Option<&str>,
    ) -> Option<NodeId> {
        if pressed && key != PhysicalKey::Code(KeyCode::Escape) {
            self.note_focus_input(None);
        }
        // A focused divider takes arrows, Home and End, and Escape cancels a
        // drag in flight, ahead of the overlay router as in the winit shell.
        {
            use crate::platform::{ElementState, Key, NamedKey};
            if pressed && key == PhysicalKey::Code(KeyCode::Escape) {
                self.cancel_resizable_drag();
            }
            let logical = match key {
                PhysicalKey::Code(KeyCode::ArrowLeft) => Some(NamedKey::ArrowLeft),
                PhysicalKey::Code(KeyCode::ArrowRight) => Some(NamedKey::ArrowRight),
                PhysicalKey::Code(KeyCode::ArrowUp) => Some(NamedKey::ArrowUp),
                PhysicalKey::Code(KeyCode::ArrowDown) => Some(NamedKey::ArrowDown),
                PhysicalKey::Code(KeyCode::Home) => Some(NamedKey::Home),
                PhysicalKey::Code(KeyCode::End) => Some(NamedKey::End),
                _ => None,
            };
            let state = if pressed {
                ElementState::Pressed
            } else {
                ElementState::Released
            };
            if let Some(named) = logical.filter(|_| !shift && !(pressed && self.preedit.is_some()))
            {
                if self.resizable_key(key, &Key::Named(named), state, repeat) {
                    return None;
                }
            } else if !pressed
                && self.resizable_key(key, &Key::Named(NamedKey::Escape), state, false)
            {
                return None;
            }
        }
        if !pressed {
            self.appkit_key_owner.remove(&key);
            // A released Escape still belongs to the popup that consumed it.
            if self.route_overlay_key(key, false, false, false).is_none() {
                self.route_activation_key(key, false, false, false);
            }
            return None;
        }
        // AppKit interprets keys against a marked range before the host
        // drains the resulting edits. A commit must not also select a row.
        if self.preedit.is_some() {
            return None;
        }
        // A held key belongs to the control it started on. Moving focus while
        // it is down must not let the repeat edit the new control.
        let owner = self
            .text_field_ime_target()
            .map(|(node, _)| node)
            .or(self.interaction.focused_node);
        if repeat {
            // A repeat needs the press that started it, on the same control
            // (or on no control, for page-level keys such as scrolling).
            if self.appkit_key_owner.get(&key) != Some(&owner) {
                return None;
            }
        } else {
            self.appkit_key_owner.insert(key, owner);
        }
        // Popups, Toasts and the drawer take Escape and menubar keys before
        // ordinary focus handling, as in the winit shell.
        if self.route_overlay_key(key, true, repeat, false).is_some() {
            return None;
        }
        if self.route_anchored_key(key, text, repeat) {
            return None;
        }
        // The enabled F6 theme toggle, ahead of control keys as in winit.
        if self.theme_toggle_enabled && key == PhysicalKey::Code(KeyCode::F6) {
            if !repeat {
                self.toggle_theme();
                self.request_redraw();
            }
            return None;
        }
        match key {
            PhysicalKey::Code(KeyCode::Tab) => {
                if !repeat {
                    self.apply_tab_press(shift);
                }
            }
            PhysicalKey::Code(KeyCode::Escape) => {
                if !repeat {
                    self.apply_escape_press();
                }
            }
            _ if self.text_field_ime_target().is_some() => {
                let previous = std::mem::replace(&mut self.shift_held, shift);
                if !self.combobox_key(key, repeat, false) {
                    // Only editing commands here. NSTextInputClient owns all
                    // printable text, including Space and repeated characters.
                    self.apply_focused_text_field_key(key, None);
                }
                self.shift_held = previous;
            }
            _ if self.apply_chart_key(key) => {}
            _ => {
                if self.apply_slider_key(key) {
                    return self.interaction.focused_node;
                }
                if !self.navigate_toggle_group(key)
                    && self
                        .route_activation_key(key, true, repeat, false)
                        .is_none()
                {
                    // The same focused-control order as the winit shell, minus
                    // the text-field and combobox paths handled above.
                    let previous = std::mem::replace(&mut self.shift_held, shift);
                    let _ = self.apply_focused_input_otp_key(key, text)
                        || self.apply_focused_command_key(key, text, repeat)
                        || self.apply_focused_context_menu_key(key, repeat)
                        || self.apply_focused_alert_dialog_key(key)
                        || self.apply_navigation_key(key)
                        || self.apply_focused_disclosure_key(key, repeat)
                        || self.apply_focused_textarea_key(key, text)
                        || self.apply_focused_view_input_key(key, repeat)
                        || self.apply_custom_control_key_down(key, repeat)
                        || self.apply_key_to_scroll_area(key);
                    self.shift_held = previous;
                }
            }
        }
        None
    }
}

struct Editor {
    tree: Weak<()>,
    node: NodeId,
    revision: u64,
    held: HashSet<u16>,
}

impl Editor {
    // AppKit still owns the tail of a text press after a receiver change.
    // The local set distinguishes our repeats from a retired editor's.
    fn command(&mut self, code: u16, pressed: bool, repeat: bool, text_continuation: bool) -> bool {
        if !pressed {
            self.held.remove(&code);
            return false;
        }
        if repeat {
            return text_continuation && self.held.contains(&code);
        }
        self.held.insert(code);
        true
    }

    fn current(&self, app: &WgpuApp) -> bool {
        app.text_field_ime_target() == Some((self.node, self.revision))
            && app
                .core()
                .is_some_and(|core| self.tree.ptr_eq(&core.borrow().tree().identity()))
    }

    fn apply(&mut self, app: &mut WgpuApp, state: &AppKitTextState) -> bool {
        if !self.current(app) {
            return false;
        }
        let edit = visible_edit(state);
        if state
            .marked
            .as_ref()
            .is_some_and(|marked| !marked.is_empty())
        {
            app.preedit = Some(TextFieldPreedit {
                node: self.node,
                revision: self.revision,
                state: edit,
                show_caret: true,
                visible: true,
            });
        } else {
            app.preedit = None;
            let mut core = app.core().expect("checked editor").borrow_mut();
            let tree = core.tree_mut();
            tree.edit_text_field(self.node, edit.text(), edit.caret(), edit.anchor());
            self.revision = tree.subtree_revision(self.node).expect("live editor");
            drop(core);
            app.restart_caret_blink();
            // After the revision: a handler that changes the field retires
            // this editor.
            app.fire_action_reports();
        }
        true
    }
}

/// Pairs the retained tree's single-line editor with one native input session.
/// The host still dispatches each original event through AppKit exactly once.
pub struct AppKitRetainedInput<'window> {
    router: AppKitInputRouter<'window>,
    editor: Option<Editor>,
}

impl<'window> AppKitRetainedInput<'window> {
    pub fn new(window: &'window AppKitWindow) -> Self {
        Self {
            router: AppKitInputRouter::new(window),
            editor: None,
        }
    }

    pub fn session(&self) -> &AppKitInputSession<'window> {
        self.router.session()
    }

    pub fn focus_lost(&mut self) {
        self.editor = None;
        self.router.focus_lost();
    }

    pub fn focus_gained(&mut self) {
        self.router.focus_gained();
    }

    pub fn has_edits(&self) -> bool {
        self.router.pending_text_edit().is_some()
    }

    /// Apply a captured snapshot after native dispatch, before draining its
    /// edits. Only the editor that received a press may repeat its command.
    pub fn apply(&mut self, app: &mut WgpuApp, snapshot: Option<&AppKitInputSnapshot>) {
        let Some(snapshot) = snapshot else {
            self.blur();
            app.apply_appkit_input(self.session(), None);
            return;
        };
        if !self.session().accepts(snapshot) {
            return;
        }
        if let AppKitInput::Key {
            code,
            pressed,
            repeat,
        } = snapshot.input()
        {
            // An editor may swallow the release, but the app's overlay router
            // still owns the matching press (Escape stays latched otherwise).
            let release = |app: &mut WgpuApp| {
                if !pressed {
                    app.release_held_key(crate::platform::physical_key_from_mac_code(code));
                }
            };
            if let Some(editor) = &mut self.editor {
                // A simultaneous AX focus request can retire the original
                // target between event capture and this frame.
                if !editor.current(app) || self.router.text_input().is_none() {
                    self.blur();
                    release(app);
                    return;
                }
                // A native edit takes precedence over a physical command.
                if !editor.command(code, pressed, repeat, snapshot.is_text_key_continuation())
                    || self.has_edits()
                {
                    release(app);
                    return;
                }
            } else if snapshot.is_text_key_continuation() {
                release(app);
                return;
            }
        }
        app.apply_appkit_input(self.session(), Some(snapshot));
    }

    fn blur(&mut self) {
        self.editor = None;
        self.router.blur_text_input();
    }

    /// Drain the active generation in callback order. A change to the focused
    /// document invalidates undelivered replacements, even for the same ID.
    pub fn drain_edits(&mut self, app: &mut WgpuApp) -> Result<(), MikuiError> {
        while let Some(routed) = self.router.pending_text_edit() {
            if !self.editor.as_mut().is_some_and(|editor| {
                editor.node == routed.node && editor.apply(app, &routed.edit.state)
            }) {
                self.blur();
                break;
            }
            if !self.router.acknowledge_text_edit(routed.edit.version) {
                return Err(MikuiError::generic("AppKit edit lost its focus generation"));
            }
        }
        Ok(())
    }

    /// Synchronize focus, selection and candidate position after the retained
    /// walk, before the next native dispatch.
    pub(super) fn sync(&mut self, app: &WgpuApp) -> Result<(), MikuiError> {
        let Some((node, revision)) = app
            .text_field_ime_target()
            .filter(|_| self.session().is_active())
        else {
            self.blur();
            return Ok(());
        };
        let Some(hit) = app.hit_tests.iter().find(|hit| hit.node == node) else {
            self.blur();
            return Ok(());
        };
        let (tree, edit) = {
            let core = app.core().unwrap().borrow();
            (core.tree().identity(), field(core.tree(), node).unwrap())
        };
        let preview = app
            .preedit
            .as_ref()
            .filter(|p| p.node == node && p.revision == revision);
        let visible = preview.map_or(&edit, |p| &p.state);
        let style = app.theme.input_for_viewport(true, app.scene.viewport.width);
        let caret = text_caret(
            hit.rect,
            &style,
            app.text_system.as_ref(),
            app.text_field_font_id(),
            visible,
            f64::from(app.ui_scale),
        );
        if let Some((editor, session)) = self.editor.as_mut().zip(self.router.text_input()) {
            if editor.node == node && editor.tree.ptr_eq(&tree) {
                if preview.is_some() {
                    return session.set_caret(caret).map_err(input_error);
                }
                match session.update(session.version(), edit.text(), selection(&edit)) {
                    Ok(_) => {
                        editor.revision = revision;
                        return session.set_caret(caret).map_err(input_error);
                    }
                    // A pointer press or tree change cancelled the preview.
                    // Retire its receiver before accepting another commit.
                    Err(AppKitTextInputError::Composing) => {}
                    Err(error) => return Err(input_error(error)),
                }
            }
        }
        self.blur();
        self.router
            .focus_text_input(node, edit.text(), selection(&edit), caret)
            .map_err(input_error)?;
        self.editor = Some(Editor {
            tree,
            node,
            revision,
            held: HashSet::new(),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WgpuRendererRegistry;
    use mikui_core::components::{Combobox, Mikui, TextField};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn toggle_navigation_skips_disabled_items_and_cancels_the_held_press() {
        use mikui_core::components::{ToggleGroup, ToggleGroupItem};

        let hits = Rc::new(RefCell::new(Vec::new()));
        let log = hits.clone();
        let core = Mikui::new().child(
            ToggleGroup::multiple("Formatting")
                .item(ToggleGroupItem::new("Bold").pressed(true))
                .item(ToggleGroupItem::new("Italic").disabled(true))
                .item(ToggleGroupItem::new("Underline"))
                .on_change(move |i, pressed| log.borrow_mut().push((i, pressed))),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let [first, last] = app.focus_order()[..] else {
            panic!()
        };
        app.appkit_key(KeyCode::Tab.into(), true, false, false);
        assert_eq!(app.focused_node(), Some(first));
        app.appkit_key(KeyCode::Space.into(), true, false, false);
        app.appkit_key(KeyCode::ArrowRight.into(), true, false, false);
        app.appkit_key(KeyCode::Space.into(), false, false, false);
        assert_eq!(app.focused_node(), Some(last));
        assert!(hits.borrow().is_empty());
        for key in [KeyCode::Home, KeyCode::End, KeyCode::Enter] {
            app.appkit_key(key.into(), true, false, false);
            app.appkit_key(key.into(), false, false, false);
        }
        assert_eq!(*hits.borrow(), [(2, true)]);
    }

    fn fixture() -> (WgpuApp, Editor, Rc<RefCell<Vec<usize>>>) {
        let hits = Rc::new(RefCell::new(Vec::new()));
        let log = hits.clone();
        let core = Mikui::new()
            .child(
                Combobox::new("Fruit")
                    .item("Apple")
                    .item_disabled("Apricot")
                    .item("Avocado")
                    .item("桃")
                    .on_select(move |i| log.borrow_mut().push(i)),
            )
            .child(TextField::new("Next"))
            .child(TextField::new("Last"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(480, 320, 1.);
        app.rebuild_scene_from_tree();
        app.appkit_key(KeyCode::Tab.into(), true, false, false);
        app.rebuild_scene_from_tree();
        let (node, revision) = app.text_field_ime_target().unwrap();
        let tree = app.core().unwrap().borrow().tree().identity();
        (
            app,
            Editor {
                tree,
                node,
                revision,
                held: HashSet::new(),
            },
            hits,
        )
    }

    fn document(text: &str) -> AppKitTextState {
        AppKitTextState {
            text: text.into(),
            selection: text.len()..text.len(),
            marked: None,
        }
    }

    fn value(app: &WgpuApp, node: NodeId) -> String {
        field(app.core().unwrap().borrow().tree(), node)
            .unwrap()
            .text()
            .into()
    }

    #[test]
    fn only_the_original_editor_can_repeat_a_held_command() {
        let (_, mut first, _) = fixture();
        let (_, mut next, _) = fixture();
        assert!(first.command(125, true, false, false));
        assert!(!first.command(125, true, true, false));
        assert!(first.command(125, true, true, true));
        assert!(!next.command(125, true, true, true));
        assert!(!first.command(125, false, false, true));
        assert!(!first.command(125, true, true, true));
    }

    #[test]
    fn repeat_moves_the_highlight_but_never_confirms_or_reopens() {
        let (mut app, mut editor, hits) = fixture();
        assert!(editor.apply(&mut app, &document("a")));
        app.rebuild_scene_from_tree();
        for (code, pressed, repeat) in [
            (KeyCode::ArrowDown, true, false),
            (KeyCode::ArrowDown, true, true),
            (KeyCode::ArrowDown, false, false),
            (KeyCode::ArrowUp, true, false),
            (KeyCode::Enter, true, true),
            (KeyCode::Enter, false, false),
        ] {
            app.appkit_key(code.into(), pressed, repeat, false);
            app.rebuild_scene_from_tree();
        }
        assert!(hits.borrow().is_empty());
        for (pressed, repeat) in [(true, false), (true, true), (false, false)] {
            app.appkit_key(KeyCode::NumpadEnter.into(), pressed, repeat, false);
            app.rebuild_scene_from_tree();
        }
        assert_eq!(*hits.borrow(), [2]);
        assert_eq!(value(&app, editor.node), "Avocado");
        assert!(app.comboboxes.overlay.is_empty());
        assert!(app.key_pressed_button.is_none());
    }

    #[test]
    fn marked_text_stays_local_until_commit_and_cannot_activate_a_row() {
        let (mut app, mut editor, hits) = fixture();
        let mut preview = document("桃");
        preview.marked = Some(0..preview.text.len());
        assert!(editor.apply(&mut app, &preview));
        app.rebuild_scene_from_tree();
        assert!(app.preedit.is_some());
        assert_eq!(value(&app, editor.node), "");
        assert!(app.comboboxes.overlay.is_empty());
        for code in [KeyCode::ArrowDown, KeyCode::Enter, KeyCode::Escape] {
            app.appkit_key(code.into(), true, false, false);
        }
        assert!(hits.borrow().is_empty());
        assert!(editor.apply(&mut app, &document("桃")));
        app.rebuild_scene_from_tree();
        assert!(app.preedit.is_none());
        assert_eq!(value(&app, editor.node), "桃");
        assert!(!app.comboboxes.overlay.is_empty());
        app.appkit_key(KeyCode::Enter.into(), true, false, false);
        assert_eq!(*hits.borrow(), [3]);
    }

    #[test]
    fn a_native_edit_reports_committed_text_and_a_handler_write_retires_the_editor() {
        let holder: Rc<RefCell<std::rc::Weak<RefCell<Mikui>>>> = Default::default();
        let seen: Rc<RefCell<Vec<String>>> = Default::default();
        let (app_handle, log) = (holder.clone(), seen.clone());
        let core = Mikui::new().child(TextField::new("").on_change(move |text| {
            if text == "桃!" {
                let core = app_handle.borrow().upgrade().unwrap();
                let mut core = core.borrow_mut();
                let tree = core.tree_mut();
                let field = tree.get(tree.root()).unwrap().children[0];
                tree.set_text_field_value(field, "rewritten", 0, None);
            }
            log.borrow_mut().push(text);
        }));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        *holder.borrow_mut() = Rc::downgrade(app.core().unwrap());
        app.set_surface_size(480, 320, 1.);
        app.rebuild_scene_from_tree();
        app.appkit_key(KeyCode::Tab.into(), true, false, false);
        app.rebuild_scene_from_tree();
        let (node, revision) = app.text_field_ime_target().unwrap();
        let mut editor = Editor {
            tree: app.core().unwrap().borrow().tree().identity(),
            node,
            revision,
            held: HashSet::new(),
        };

        let mut preview = document("桃");
        preview.marked = Some(0..preview.text.len());
        assert!(editor.apply(&mut app, &preview));
        assert!(seen.borrow().is_empty());
        assert!(editor.apply(&mut app, &document("桃")));
        assert!(editor.apply(&mut app, &document("桃!")));
        assert_eq!(*seen.borrow(), ["桃", "桃!"]);
        assert!(!editor.apply(&mut app, &document("late")));
        assert_eq!(value(&app, node), "rewritten");
    }

    #[test]
    fn editing_selection_and_tab_reject_stale_native_replacements() {
        let (mut app, mut editor, _) = fixture();
        let (mut other, _, _) = fixture();
        assert!(!editor.apply(&mut other, &document("wrong tree")));
        assert!(editor.apply(&mut app, &document("é x")));
        app.rebuild_scene_from_tree();
        app.appkit_key(KeyCode::Space.into(), true, false, false);
        assert_eq!(value(&app, editor.node), "é x");
        app.appkit_key(KeyCode::ArrowLeft.into(), true, false, true);
        app.appkit_key(KeyCode::Backspace.into(), true, false, false);
        assert_eq!(value(&app, editor.node), "é ");
        assert!(!editor.apply(&mut app, &document("stale selection")));
        app.rebuild_scene_from_tree();
        app.appkit_key(KeyCode::Escape.into(), true, false, false);
        assert_eq!(app.focused_node(), Some(editor.node));
        assert!(app.comboboxes.overlay.is_empty());
        editor.revision = app.text_field_ime_target().unwrap().1;
        app.appkit_key(KeyCode::Tab.into(), true, false, true);
        app.rebuild_scene_from_tree();
        let after = app.focused_node().unwrap();
        assert_ne!(after, editor.node);
        assert!(!editor.apply(&mut app, &document("stale focus")));
        assert_eq!(value(&app, after), "Last");
        app.appkit_key(KeyCode::Tab.into(), true, true, false);
        assert_eq!(app.focused_node(), Some(after));
    }
    #[test]
    fn native_keys_reach_a_focused_scroll_area_and_custom_control() {
        use mikui_core::components::{ScrollArea, Toggle};
        let core = Mikui::new().child(
            ScrollArea::windowed(80, std::num::NonZeroU32::new(32).unwrap(), |index| {
                Toggle::new().label(format!("Row {index}"))
            })
            .class("h-24"),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        let area = app.focused_node().unwrap();
        let before = app.scroll_offsets.get(&area).copied().unwrap_or(0.0);
        app.appkit_key(KeyCode::PageDown.into(), true, false, false);
        app.rebuild_scene_from_tree();
        let after = app.scroll_offsets.get(&area).copied().unwrap_or(0.0);
        assert!(after > before, "PageDown scrolled {before} -> {after}");
    }

    #[test]
    fn appkit_empty_marked_range_releases_tab() {
        let next = {
            let (mut app, _, _) = fixture();
            assert!(app.apply_tab_press(false));
            app.focused_node().unwrap()
        };
        for marked in [false, true] {
            let (mut app, mut editor, _) = fixture();
            let mut doc = document("桃");
            doc.marked = Some(0..doc.text.len());
            assert!(editor.apply(&mut app, &doc));
            let mut empty = document("");
            if marked {
                empty.marked = Some(0..0);
            }
            assert!(editor.apply(&mut app, &empty));
            assert!(app.preedit.is_none(), "preedit cleared, marked={marked}");
            assert_eq!(value(&app, editor.node), "", "marked={marked}");
            app.rebuild_scene_from_tree();
            app.appkit_key(KeyCode::Tab.into(), true, false, false);
            assert_eq!(
                app.focused_node(),
                Some(next),
                "Tab after clearing preedit, marked={marked}"
            );
        }
    }

    #[test]
    fn appkit_non_empty_composition_keeps_tab_inside() {
        let (mut app, mut editor, _) = fixture();
        let mut doc = document("桃");
        doc.marked = Some(0..doc.text.len());
        assert!(editor.apply(&mut app, &doc));
        app.rebuild_scene_from_tree();
        app.appkit_key(KeyCode::Tab.into(), true, false, false);
        assert_eq!(app.focused_node(), Some(editor.node));
        assert!(app.preedit.is_some());
        assert_eq!(value(&app, editor.node), "");
    }
}
