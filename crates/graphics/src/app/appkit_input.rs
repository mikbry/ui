//! Native text ownership for the opt-in retained AppKit host.
use super::preedit::{area_state, write_area};
use super::WgpuApp;
use crate::appkit::{field, input_error, selection, text_caret, visible_edit};
use crate::input_router::appkit::AppKitInputRouter;
use crate::platform::{KeyCode, PhysicalKey};
use crate::walker::Composing;
use mikui_core::error::MikuiError;
use mikui_native::appkit::{
    AppKitInput, AppKitInputSession, AppKitInputSnapshot, AppKitTextCaret, AppKitTextInputError,
    AppKitTextState, AppKitWindow,
};
use mikui_runtime::{AppTree, NodeId};
use std::collections::HashSet;
use std::ops::Range;
use std::sync::Weak;

/// A native session refuses an insert past 64 KiB, so none is opened close to
/// that: a longer text is typed by its keys, without an input method.
const SESSION_TEXT_LIMIT: usize = 60 * 1024;

/// The text and selection of a `TextField` or textarea, as its native document
/// has them.
fn document(tree: &AppTree, node: NodeId) -> Option<(String, Range<usize>)> {
    if let Some((text, caret, anchor)) = area_state(tree, node) {
        let anchor = anchor.unwrap_or(caret);
        return Some((text, caret.min(anchor)..caret.max(anchor)));
    }
    let edit = field(tree, node)?;
    Some((edit.text().to_owned(), selection(&edit)))
}

/// A textarea's committed native text, which ends its composition.
fn commit_area(tree: &mut AppTree, node: NodeId, state: &AppKitTextState, composed: bool) {
    let selection = &state.selection;
    // The text and selection of the start again are a cancel, which also
    // restores which way the selection ran.
    let cancelled = composed
        && tree
            .text_composition_start(node)
            .is_some_and(|(text, caret, anchor)| {
                let anchor = anchor.unwrap_or(caret);
                text == state.text && *selection == (caret.min(anchor)..caret.max(anchor))
            });
    if cancelled {
        tree.cancel_text_composition(node);
        return;
    }
    write_area(
        tree,
        node,
        (&state.text, selection.end, Some(selection.start)),
    );
    if composed {
        tree.end_text_composition(node);
    }
}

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
    /// retained editors that have no native text session (OTP's slots,
    /// Command, and a text too long for one), as `event.text` does in the
    /// winit shell.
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
            .input_editor_target()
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
                    // printable text, including Space and repeated characters,
                    // unless the field's text is too long for it.
                    let typed = text.filter(|_| {
                        self.appkit_long_field == self.text_field_ime_target().map(|t| t.0)
                    });
                    self.apply_focused_text_field_key(key, typed);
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
                    // A textarea's session types its characters, so the keys
                    // here only edit.
                    let text = text.filter(|_| {
                        self.appkit_session_editor.is_none()
                            || self.appkit_session_editor != self.input_editor_target().map(|t| t.0)
                    });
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
    /// The native document has marked text.
    marked: bool,
    /// The native document is not what the tree shows: it takes no more
    /// edits until `sync` has written it again.
    stale: bool,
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
        if self.stale {
            return false;
        }
        app.input_editor_target().is_some_and(|(node, revision)| {
            node == self.node
                    // Marked text survives a change of the field's look, but
                    // not the end of its composition.
                    && if self.marked {
                        app.preedit_holds(node)
                    } else {
                        revision == self.revision
                    }
        }) && app
            .core()
            .is_some_and(|core| self.tree.ptr_eq(&core.borrow().tree().identity()))
    }

    fn apply(&mut self, app: &mut WgpuApp, state: &AppKitTextState) -> bool {
        if !self.current(app) {
            return false;
        }
        let core = app.core().expect("checked editor").clone();
        let area = app.is_textarea(self.node);
        if let Some(marked) = state.marked.as_ref().filter(|marked| !marked.is_empty()) {
            if app.preedit.is_some() && !app.preedit_holds(self.node) {
                app.drop_preedit();
            }
            if area {
                let selection = &state.selection;
                {
                    let mut core = core.borrow_mut();
                    let tree = core.tree_mut();
                    tree.begin_text_composition(self.node);
                    write_area(
                        tree,
                        self.node,
                        (&state.text, selection.end, Some(selection.start)),
                    );
                }
                app.show_area_preedit(Composing {
                    node: self.node,
                    range: (marked.start, marked.end),
                    selection: Some((selection.start, selection.end)),
                    show_caret: true,
                });
            } else {
                let previous = app.preedit.take();
                app.show_preedit(self.node, previous, visible_edit(state), true);
            }
            self.marked = true;
        } else {
            let preedit = app.preedit.take();
            self.marked = false;
            if area {
                let composed = preedit.is_some();
                commit_area(core.borrow_mut().tree_mut(), self.node, state, composed);
            } else {
                let edit = visible_edit(state);
                core.borrow_mut().tree_mut().edit_text_field(
                    self.node,
                    edit.text(),
                    edit.caret(),
                    edit.anchor(),
                );
                if let Some(preedit) = preedit {
                    app.end_composition(&preedit);
                }
            }
            {
                let core = core.borrow();
                let tree = core.tree();
                // The end can show a held text or selection, and a read-only
                // editor refuses a text: the native document has neither.
                // Queued replacements are of what it has, so they are dropped,
                // and `sync` starts again from the tree.
                if document(tree, self.node).is_none_or(|(shown, selected)| {
                    shown == state.text && selected == state.selection
                }) {
                    self.revision = tree.subtree_revision(self.node).expect("live editor");
                } else {
                    self.stale = true;
                }
            }
            app.restart_caret_blink();
            // After the revision: a handler that changes the field retires
            // this editor.
            app.fire_action_reports();
        }
        true
    }
}

/// Pairs the retained tree's focused editor with one native input session.
/// The host still dispatches each original event through AppKit exactly once.
pub struct AppKitRetainedInput<'window> {
    router: AppKitInputRouter<'window>,
    editor: Option<Editor>,
    /// The editor that is left without a session, as its text is too long.
    too_long: Option<NodeId>,
}

impl<'window> AppKitRetainedInput<'window> {
    pub fn new(window: &'window AppKitWindow) -> Self {
        Self {
            router: AppKitInputRouter::new(window),
            editor: None,
            too_long: None,
        }
    }

    pub fn session(&self) -> &AppKitInputSession<'window> {
        self.router.session()
    }

    pub fn focus_lost(&mut self) {
        self.editor = None;
        self.too_long = None;
        self.router.focus_lost();
    }

    pub fn focus_gained(&mut self) {
        self.router.focus_gained();
    }

    /// Whether there is an editor and the app has not moved on from it.
    pub(crate) fn is_current(&self, app: &WgpuApp) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.current(app))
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
                    app.drop_preedit();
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
        app.appkit_session_editor = self.editor.as_ref().map(|editor| editor.node);
        app.appkit_long_field = self.too_long;
        app.apply_appkit_input(self.session(), Some(snapshot));
    }

    fn blur(&mut self) {
        self.editor = None;
        self.too_long = None;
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
                app.drop_preedit();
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
            .input_editor_target()
            .filter(|_| self.session().is_active())
        else {
            self.blur();
            return Ok(());
        };
        let Some(hit) = app.hit_tests.iter().find(|hit| hit.node == node) else {
            self.blur();
            return Ok(());
        };
        let area = app.is_textarea(node);
        let (tree, (text, selected)) = {
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            (
                tree.identity(),
                document(tree, node).expect("a focused editor"),
            )
        };
        let preview = app.preedit.as_ref().filter(|_| app.preedit_holds(node));
        if preview.is_none() && text.len() > SESSION_TEXT_LIMIT {
            self.blur();
            self.too_long = Some(node);
            return Ok(());
        }
        let zoom = f64::from(app.ui_scale);
        let caret = if area {
            // The caret that was painted, or the editor when it is off screen.
            let rect = app.caret_rect.unwrap_or(hit.rect);
            let points = |v: f32| f64::from(v) * zoom;
            AppKitTextCaret {
                position: [points(rect.origin.x), points(rect.origin.y)],
                size: [zoom, points(rect.size.height.max(1.0))],
            }
        } else {
            let edit;
            let visible = match preview {
                Some(preview) => &preview.state,
                None => {
                    edit = field(app.core().unwrap().borrow().tree(), node).unwrap();
                    &edit
                }
            };
            let width = app.scene.viewport.width;
            let mut style = app.theme.input_for_viewport(true, width);
            let mut ratio = None;
            if let Some(core) = app.core() {
                let core = core.borrow();
                if let Some(editor) = core.tree().get(node) {
                    style =
                        crate::walker::input_group::editor_style(core.tree(), editor, width, style);
                    ratio = app.registry.as_ref().and_then(|registry| {
                        crate::walker::input_group::set_height_ratio(
                            core.tree(),
                            editor,
                            registry.device_pixel_ratio,
                        )
                    });
                }
            }
            text_caret(
                hit.rect,
                &style,
                app.text_system.as_ref(),
                app.text_field_font_id(),
                visible,
                zoom,
                ratio,
            )
        };
        if let Some((editor, session)) = self.editor.as_mut().zip(self.router.text_input()) {
            if editor.node == node && editor.tree.ptr_eq(&tree) {
                if preview.is_some() {
                    return session.set_caret(caret).map_err(input_error);
                }
                match session.update(session.version(), &text, selected.clone()) {
                    Ok(_) => {
                        editor.revision = revision;
                        editor.marked = false;
                        editor.stale = false;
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
            .focus_text_input(node, &text, selected, caret)
            .map_err(input_error)?;
        self.editor = Some(Editor {
            tree,
            node,
            revision,
            marked: false,
            stale: false,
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
                marked: false,
                stale: false,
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
            marked: false,
            stale: false,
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

    /// A focused field with a change handler, and its native editor.
    fn marked_fixture() -> (WgpuApp, Editor, Rc<RefCell<Vec<String>>>) {
        marked_fixture_with("Rocket")
    }

    fn marked_fixture_with(start: &str) -> (WgpuApp, Editor, Rc<RefCell<Vec<String>>>) {
        let seen: Rc<RefCell<Vec<String>>> = Default::default();
        let log = seen.clone();
        let core = Mikui::new()
            .child(TextField::new(start).on_change(move |text| log.borrow_mut().push(text)));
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
                marked: false,
                stale: false,
                held: HashSet::new(),
            },
            seen,
        )
    }

    fn marked(text: &str, start: usize) -> AppKitTextState {
        AppKitTextState {
            marked: Some(start..text.len()),
            ..document(text)
        }
    }

    fn tree<R>(app: &WgpuApp, run: impl FnOnce(&mut mikui_runtime::AppTree) -> R) -> R {
        run(app.core().unwrap().borrow_mut().tree_mut())
    }

    fn program(app: &WgpuApp, node: NodeId, text: &str) {
        tree(app, |tree| {
            tree.set_text_field_value(node, text, text.len(), None)
        });
    }

    #[test]
    fn a_write_taken_back_during_marked_text_leaves_no_trace() {
        for (last, reports) in [("Rocket", vec![]), ("", vec![String::new()])] {
            let (mut app, mut editor, seen) = marked_fixture();
            let node = editor.node;
            assert!(editor.apply(&mut app, &marked("Rocket東京", 6)));
            assert!(tree(&app, |tree| tree.is_composing(node)));
            assert_eq!(value(&app, node), "Rocket");
            program(&app, node, "");
            tree(&app, |tree| tree.withdraw_held_text(node));
            assert!(editor.apply(&mut app, &document(last)));
            assert_eq!(value(&app, node), last);
            assert_eq!(*seen.borrow(), reports);
            assert!(!tree(&app, |tree| tree.is_composing(node)));
        }
    }

    #[test]
    fn a_confirm_commits_what_is_shown_over_a_marked_range() {
        // Start, what the native document shows, its marked range and caret.
        for (start, shown, range, caret) in [
            ("Rocket", "R東ket", 1..4, 4),
            ("Rocket", "R東京et", 1..7, 4),
            ("שלום", "שに", 2..5, 5),
        ] {
            for confirm in [true, false] {
                let (mut app, mut editor, seen) = marked_fixture_with(start);
                let node = editor.node;
                let state = AppKitTextState {
                    text: shown.into(),
                    marked: Some(range.clone()),
                    selection: caret..caret,
                };
                assert!(editor.apply(&mut app, &state));
                assert_eq!(value(&app, node), start);
                assert!(tree(&app, |tree| if confirm {
                    tree.confirm_text_composition(node)
                } else {
                    tree.cancel_text_composition(node)
                }));
                app.rebuild_scene_from_tree();
                let (text, at) = tree(&app, |tree| match &tree.get(node).unwrap().kind {
                    mikui_runtime::NodeKind::TextField(field) => (field.value.clone(), field.caret),
                    _ => panic!("an editor"),
                });
                if confirm {
                    assert_eq!((text.as_str(), at), (shown, caret));
                    assert_eq!(*seen.borrow(), [shown]);
                } else {
                    assert_eq!((text.as_str(), at), (start, start.len()));
                    assert!(seen.borrow().is_empty());
                }
            }
        }
    }

    #[test]
    fn a_change_of_look_keeps_the_native_editor_composing() {
        let (mut app, mut editor, seen) = marked_fixture();
        let node = editor.node;
        assert!(editor.apply(&mut app, &marked("Rocket東", 6)));
        tree(&app, |tree| {
            tree.set_text_field_presentation(node, "Another", false)
        });
        app.rebuild_scene_from_tree();
        assert!(editor.apply(&mut app, &marked("Rocket東京", 6)));
        assert!(editor.apply(&mut app, &document("Rocket東京")));
        assert_eq!(*seen.borrow(), ["Rocket東京"]);
        assert!(editor.current(&app));
    }

    #[test]
    fn a_held_text_shown_at_the_end_retires_the_native_document() {
        let (mut app, mut editor, seen) = marked_fixture();
        let node = editor.node;
        assert!(editor.apply(&mut app, &marked("Rocket東京", 6)));
        program(&app, node, "Tokyo");
        assert!(editor.apply(&mut app, &document("Rocket")));
        assert_eq!(value(&app, node), "Tokyo");
        assert!(!editor.apply(&mut app, &document("Rocket!")));
        assert_eq!(value(&app, node), "Tokyo");
        assert!(seen.borrow().is_empty());
    }

    #[test]
    fn a_confirmed_or_cancelled_composition_rejects_the_late_commit() {
        for confirm in [true, false] {
            for rebuilt in [true, false] {
                let (mut app, mut editor, seen) = marked_fixture();
                let node = editor.node;
                assert!(editor.apply(&mut app, &marked("Rocket東京", 6)));
                tree(&app, |tree| {
                    if confirm {
                        tree.confirm_text_composition(node)
                    } else {
                        tree.cancel_text_composition(node)
                    }
                });
                if rebuilt {
                    app.rebuild_scene_from_tree();
                    let reports: &[&str] = if confirm { &["Rocket東京"] } else { &[] };
                    assert_eq!(*seen.borrow(), reports);
                    assert!(app.preedit.is_none());
                }
                assert!(!editor.apply(&mut app, &document("Rocketlate")));
                let expected = if confirm { "Rocket東京" } else { "Rocket" };
                assert_eq!(value(&app, node), expected);
            }
        }
    }

    #[test]
    fn disabled_or_removed_during_marked_text_ends_the_composition() {
        for removed in [false, true] {
            let (mut app, mut editor, seen) = marked_fixture();
            let node = editor.node;
            assert!(editor.apply(&mut app, &marked("Rocket東京", 6)));
            program(&app, node, "Tokyo");
            tree(&app, |tree| {
                if removed {
                    tree.remove_node(node);
                } else {
                    tree.set_text_field_presentation(node, "", true);
                }
            });
            app.rebuild_scene_from_tree();
            assert!(app.preedit.is_none());
            assert!(!tree(&app, |tree| tree.is_composing(node)));
            assert!(!editor.apply(&mut app, &document("Rocket東京")));
            if !removed {
                // `value` reads enabled fields only.
                let shown = tree(&app, |tree| match &tree.get(node).unwrap().kind {
                    mikui_runtime::NodeKind::TextField(field) => field.value.clone(),
                    _ => panic!("an editor"),
                });
                assert_eq!(shown, "Tokyo");
            }
            assert!(seen.borrow().is_empty());
        }
    }

    #[test]
    fn read_only_counts_only_from_the_start_of_the_composition() {
        for before in [true, false] {
            let (mut app, mut editor, seen) = marked_fixture();
            let node = editor.node;
            let read_only = |app: &WgpuApp| {
                tree(app, |tree| tree.set_class(node, "readonly").unwrap());
            };
            if before {
                read_only(&app);
                app.rebuild_scene_from_tree();
                editor.revision = app.text_field_ime_target().unwrap().1;
            }
            assert!(editor.apply(&mut app, &marked("Rocket東京", 6)));
            assert_eq!(tree(&app, |tree| tree.is_composing(node)), !before);
            // What no composition took is not shown, here or in an update.
            assert!(editor.apply(&mut app, &marked("Rocket東京!", 6)));
            let shown = app.preedit.as_ref().unwrap().state.text().to_owned();
            let expected = if before { "Rocket" } else { "Rocket東京!" };
            assert_eq!(shown, expected);
            if !before {
                read_only(&app);
                app.rebuild_scene_from_tree();
            }
            assert!(editor.apply(&mut app, &document("Rocket東京")));
            let (text, reports): (_, &[&str]) = if before {
                ("Rocket", &[])
            } else {
                ("Rocket東京", &["Rocket東京"])
            };
            assert_eq!(value(&app, node), text);
            assert_eq!(*seen.borrow(), reports);
        }
    }

    #[test]
    fn marked_text_is_apart_in_each_field_and_window() {
        let (mut app, mut editor, _) = fixture();
        let (mut other, mut other_editor, _) = fixture();
        let node = editor.node;
        assert!(editor.apply(&mut app, &marked("שלום", 0)));
        assert!(other_editor.apply(&mut other, &marked("مرحبا", 0)));
        program(&app, node, "Avocado");
        assert!(tree(&app, |tree| tree.held_text(node).is_some()));
        // The Combobox holds no query of its own between frames.
        tree(&app, |tree| tree.withdraw_held_text(node));
        for _ in 0..3 {
            app.rebuild_scene_from_tree();
        }
        assert!(tree(&app, |tree| tree.held_text(node).is_none()));
        assert!(editor.apply(&mut app, &document("שלום")));
        assert_eq!(value(&app, node), "שלום");
        assert!(tree(&other, |tree| tree.is_composing(other_editor.node)));

        // Focus moves on: the next field composes on its own.
        app.rebuild_scene_from_tree();
        app.appkit_key(KeyCode::Tab.into(), true, false, false);
        app.rebuild_scene_from_tree();
        let (next, revision) = app.text_field_ime_target().unwrap();
        assert_ne!(next, node);
        let mut editor = Editor {
            node: next,
            revision,
            tree: editor.tree.clone(),
            marked: false,
            stale: false,
            held: HashSet::new(),
        };
        assert!(editor.apply(&mut app, &marked("Nextに", 4)));
        assert!(tree(&app, |tree| tree.is_composing(next)
            && !tree.is_composing(node)));
    }

    #[test]
    fn left_moves_forward_through_a_right_to_left_field() {
        use mikui_core::components::View;

        let core = Mikui::new().child(
            View::new()
                .direction(mikui_runtime::Direction::Rtl)
                .child(TextField::new("abc")),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(480, 320, 1.);
        app.rebuild_scene_from_tree();
        let node = tree(&app, |tree| {
            let id = tree
                .nodes()
                .find(|n| matches!(n.kind, mikui_runtime::NodeKind::TextField(_)))
                .unwrap()
                .id;
            tree.focus_text_field(id);
            tree.edit_text_field(id, "abc", 1, None);
            id
        });
        let caret = |app: &WgpuApp| {
            tree(app, |tree| match &tree.get(node).unwrap().kind {
                mikui_runtime::NodeKind::TextField(f) => (f.caret, f.anchor),
                _ => unreachable!(),
            })
        };
        app.appkit_key(KeyCode::ArrowLeft.into(), true, false, false);
        assert_eq!(caret(&app), (2, None));
        app.appkit_key(KeyCode::ArrowRight.into(), true, false, true);
        assert_eq!(caret(&app), (1, Some(2)), "Shift+Right");
        // "abc" runs left to right: its left end is the lower offset.
        app.appkit_key(KeyCode::ArrowLeft.into(), true, false, false);
        assert_eq!(caret(&app), (1, None));
        app.appkit_key(KeyCode::ArrowRight.into(), true, false, false);
        assert_eq!(caret(&app), (0, None));
    }

    #[test]
    fn a_one_time_code_waits_for_marked_text_to_end() {
        use mikui_core::components::view_input::EditorProjection;
        use mikui_core::components::{input_otp::InputOtp, ViewUpdate};

        let seen: Rc<RefCell<Vec<String>>> = Default::default();
        let log = seen.clone();
        let core = Mikui::new().child(
            InputOtp::new(4)
                .value("12")
                .display_slots()
                .on_change(move |code| log.borrow_mut().push(code.to_owned())),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(480, 320, 1.);
        app.rebuild_scene_from_tree();
        let (root, node) = tree(&app, |tree| {
            let root = tree.get(tree.root()).unwrap().children[0];
            let editor = tree.binding::<EditorProjection>(root).unwrap().editor;
            tree.focus_text_field(editor);
            (root, editor)
        });
        let refresh = |app: &WgpuApp| {
            tree(app, |tree| ViewUpdate::refresh(tree, root));
            if let Some(notify) = tree(app, |tree| EditorProjection::take_notification(tree, root))
            {
                notify();
            }
        };
        refresh(&app);
        app.rebuild_scene_from_tree();
        let (_, revision) = app.text_field_ime_target().unwrap();
        let mut editor = Editor {
            node,
            revision,
            tree: app.core().unwrap().borrow().tree().identity(),
            marked: false,
            stale: false,
            held: HashSet::new(),
        };
        assert!(editor.apply(&mut app, &marked("123", 2)));
        refresh(&app);
        assert!(seen.borrow().is_empty());
        assert!(editor.apply(&mut app, &document("123")));
        refresh(&app);
        assert_eq!(*seen.borrow(), ["123"]);
    }

    /// A textarea between two lines, focused with its caret after `head`, and
    /// the native editor of it.
    struct Area {
        app: WgpuApp,
        editor: Editor,
        seen: Rc<RefCell<Vec<String>>>,
    }

    fn area(head: &str, tail: &str) -> Area {
        use mikui_core::components::Textarea;

        let seen: Rc<RefCell<Vec<String>>> = Default::default();
        let log = seen.clone();
        let core = Mikui::new().child(
            Textarea::new(format!("{head}{tail}"))
                .on_change(move |text| log.borrow_mut().push(text)),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(480, 320, 1.);
        app.rebuild_scene_from_tree();
        app.appkit_key(KeyCode::Tab.into(), true, false, false);
        app.appkit_key(KeyCode::Tab.into(), false, false, false);
        app.rebuild_scene_from_tree();
        let node = tree(&app, |tree| tree.focused_text_field().unwrap());
        tree(&app, |tree| {
            mikui_core::components::textarea::edit(tree, node, |state| {
                *state = mikui_core::headless::TextareaEditState::from_parts(
                    state.text(),
                    head.len(),
                    None,
                );
            })
        });
        app.rebuild_scene_from_tree();
        let (_, revision) = app.input_editor_target().unwrap();
        let editor = Editor {
            tree: app.core().unwrap().borrow().tree().identity(),
            node,
            revision,
            marked: false,
            stale: false,
            held: HashSet::new(),
        };
        Area { app, editor, seen }
    }

    impl Area {
        fn shown(&self) -> (String, usize, Option<usize>) {
            crate::app::preedit::area_state(
                self.app.core().unwrap().borrow().tree(),
                self.editor.node,
            )
            .unwrap()
        }

        fn text(&self) -> String {
            self.shown().0
        }

        /// What `sync` gives the native document.
        fn document(&self) -> AppKitTextState {
            let (text, caret, anchor) = self.shown();
            let anchor = anchor.unwrap_or(caret);
            AppKitTextState {
                text,
                selection: caret.min(anchor)..caret.max(anchor),
                marked: None,
            }
        }

        fn apply(&mut self, state: &AppKitTextState) {
            assert!(self.editor.apply(&mut self.app, state), "{state:?}");
        }

        fn key(&mut self, code: KeyCode, repeat: bool, shift: bool) {
            self.app.appkit_key(code.into(), true, repeat, shift);
            self.app.rebuild_scene_from_tree();
            self.editor.revision = self.app.input_editor_target().unwrap().1;
        }
    }

    /// The native document after it puts `text` in place of `range`.
    fn put(
        base: &AppKitTextState,
        range: &std::ops::Range<usize>,
        text: &str,
        cursor: usize,
        marked: bool,
    ) -> AppKitTextState {
        let mut shown = base.text.clone();
        shown.replace_range(range.clone(), text);
        AppKitTextState {
            text: shown,
            selection: range.start + cursor..range.start + cursor,
            marked: marked.then_some(range.start..range.start + text.len()),
        }
    }

    #[test]
    fn the_shared_text_input_cases_hold_in_a_textarea_by_native_edits() {
        use mikui_core::text_input_cases::{cases, Step};

        for case in cases() {
            let wrap = |text: &str| format!("0\n{text}\nz");
            let mut area = area(&format!("0\n{}", case.start), "\nz");
            let mut texts = Vec::new();
            // The document from before the marked text.
            let mut before: Option<AppKitTextState> = None;
            for step in &case.steps {
                match step {
                    Step::Compose { text, cursor } => {
                        let base = before.get_or_insert_with(|| area.document()).clone();
                        area.apply(&put(&base, &base.selection, text, *cursor, true));
                    }
                    Step::Commit(text) => {
                        let base = before.take().unwrap_or_else(|| area.document());
                        area.apply(&put(&base, &base.selection, text, text.len(), false));
                    }
                    Step::Cancel => area.apply(&before.take().unwrap()),
                    Step::Key(name) => {
                        let code = match name.as_str() {
                            "Backspace" => KeyCode::Backspace,
                            "Delete" => KeyCode::Delete,
                            "ArrowLeft" => KeyCode::ArrowLeft,
                            "ArrowRight" => KeyCode::ArrowRight,
                            _ => panic!("unknown key {name}"),
                        };
                        area.key(code, false, false);
                    }
                }
                texts.push(area.text());
            }
            let expected: Vec<_> = case.texts.iter().map(|text| wrap(text)).collect();
            assert_eq!(texts, expected, "{}", case.name);
            let expected: Vec<_> = case.reports.iter().map(|text| wrap(text)).collect();
            assert_eq!(*area.seen.borrow(), expected, "{}", case.name);
            assert!(!tree(&area.app, |tree| tree.is_composing(area.editor.node)));
        }
    }

    #[test]
    fn a_confirming_return_adds_no_line_to_a_textarea() {
        let mut area = area("a\n", "\nz");
        let base = area.document();
        area.apply(&put(&base, &base.selection, "東京", 6, true));
        area.app
            .appkit_key(KeyCode::Enter.into(), true, false, false);
        assert_eq!(area.text(), "a\n東京\nz");
        area.apply(&put(&base, &base.selection, "東京", 6, false));
        // The same press, held: the editor never got it.
        area.app
            .appkit_key(KeyCode::Enter.into(), true, true, false);
        assert_eq!(area.text(), "a\n東京\nz");
        area.app
            .appkit_key(KeyCode::Enter.into(), false, false, false);
        area.app.rebuild_scene_from_tree();
        area.key(KeyCode::Enter, false, false);
        area.key(KeyCode::Enter, true, false);
        assert_eq!(area.text(), "a\n東京\n\n\nz");
    }

    #[test]
    fn a_native_cancel_restores_a_textareas_selection_and_its_direction() {
        let mut area = area("a\nbc", "\nz");
        area.key(KeyCode::ArrowLeft, false, true);
        area.key(KeyCode::ArrowLeft, false, true);
        assert_eq!(area.shown(), ("a\nbc\nz".into(), 2, Some(4)));
        let base = area.document();
        area.apply(&put(&base, &base.selection, "東京", 6, true));
        assert_eq!(area.text(), "a\n東京\nz");
        area.apply(&base);
        assert_eq!(area.shown(), ("a\nbc\nz".into(), 2, Some(4)));
        assert!(!tree(&area.app, |tree| tree.is_composing(area.editor.node)));
        assert!(area.app.preedit.is_none() && area.seen.borrow().is_empty());
    }

    #[test]
    fn a_native_session_types_each_character_of_a_textarea_once() {
        let mut area = area("a\n", "");
        let node = area.editor.node;
        area.app.appkit_session_editor = Some(node);
        for character in (' '..='~').map(String::from) {
            let code = if character == " " {
                KeyCode::Space
            } else {
                KeyCode::KeyQ
            };
            area.app
                .appkit_key_text(code.into(), true, false, false, Some(&character));
            area.app
                .appkit_key_text(code.into(), false, false, false, None);
        }
        assert_eq!(area.text(), "a\n", "the session alone types");
    }

    #[test]
    fn leaving_a_composing_textarea_by_the_appkit_host_cancels_it() {
        type Leave = fn(&mut Area);
        let cases: [Leave; 4] = [
            |area| {
                area.app.handle_text_field_focus_click(None);
            },
            |area| {
                let outside = crate::types::Point::new(470.0, 310.0);
                area.app
                    .handle_mouse_press(outside, std::time::Instant::now());
            },
            |area| {
                let other = self::area("x", "").app;
                let other = other.core().unwrap();
                let core = area.app.core().unwrap().clone();
                std::mem::swap(core.borrow_mut().tree_mut(), other.borrow_mut().tree_mut());
                area.app.bind_interaction();
                std::mem::swap(core.borrow_mut().tree_mut(), other.borrow_mut().tree_mut());
                area.app.bind_interaction();
            },
            |area| {
                let node = area.editor.node;
                tree(&area.app, |tree| {
                    tree.remove_node(node);
                });
            },
        ];
        for (index, leave) in cases.into_iter().enumerate() {
            let mut area = area("a\nb", "\nz");
            let node = area.editor.node;
            let base = area.document();
            let marked = put(&base, &base.selection, "東京", 6, true);
            area.apply(&marked);
            leave(&mut area);
            area.app.rebuild_scene_from_tree();
            assert!(area.app.preedit.is_none(), "{index}");
            assert!(!tree(&area.app, |tree| tree.is_composing(node)), "{index}");
            if index < 3 {
                assert_eq!(area.text(), "a\nb\nz", "{index}");
            }
            assert!(area.seen.borrow().is_empty(), "{index}");
            assert!(!area.editor.apply(&mut area.app, &marked), "{index}");
        }
    }

    #[test]
    fn a_program_ends_a_textareas_native_composition() {
        for confirm in [true, false] {
            let mut area = area("a\n", "\nz");
            let node = area.editor.node;
            let base = area.document();
            area.apply(&put(&base, &base.selection, "東京", 6, true));
            tree(&area.app, |tree| {
                if confirm {
                    tree.confirm_text_composition(node)
                } else {
                    tree.cancel_text_composition(node)
                }
            });
            assert!(!area
                .editor
                .apply(&mut area.app, &put(&base, &base.selection, "x", 1, false)));
            area.app.rebuild_scene_from_tree();
            assert!(area.app.preedit.is_none());
            let expected = if confirm { "a\n東京\nz" } else { "a\n\nz" };
            assert_eq!(area.text(), expected);
        }
    }

    #[test]
    fn a_read_only_textarea_refuses_native_edits_and_retires_the_document() {
        let mut area = area("a\n", "b");
        let node = area.editor.node;
        tree(&area.app, |tree| tree.set_class(node, "readonly").unwrap());
        area.app.rebuild_scene_from_tree();
        area.editor.revision = area.app.input_editor_target().unwrap().1;
        let base = area.document();

        // Marked text opens no composition.
        area.apply(&put(&base, &base.selection, "東京", 6, true));
        assert!(!tree(&area.app, |tree| tree.is_composing(node)));
        assert_eq!(area.text(), "a\nb");
        area.app.rebuild_scene_from_tree();
        // Its commit, and a plain insertion, are refused: the native document
        // then holds text that the tree has not, so it takes nothing more.
        area.apply(&put(&base, &base.selection, "x", 1, false));
        assert!(!area
            .editor
            .apply(&mut area.app, &put(&base, &base.selection, "xy", 2, false)));
        assert_eq!(area.text(), "a\nb");
        area.app.drop_preedit();
        for code in [KeyCode::Enter, KeyCode::Backspace] {
            area.app.appkit_key(code.into(), true, false, false);
            area.app.appkit_key(code.into(), false, false, false);
        }
        assert_eq!(area.text(), "a\nb");
        assert!(area.seen.borrow().is_empty());

        // A new document moves the caret.
        area.app.rebuild_scene_from_tree();
        let mut area = Area {
            editor: Editor {
                tree: area.editor.tree.clone(),
                node,
                revision: area.app.input_editor_target().unwrap().1,
                marked: false,
                stale: false,
                held: HashSet::new(),
            },
            ..area
        };
        let mut moved = area.document();
        moved.selection = 0..0;
        area.apply(&moved);
        assert_eq!(area.shown(), ("a\nb".into(), 0, None));
    }

    #[test]
    fn a_selection_held_over_a_cancel_retires_the_native_document() {
        use mikui_core::text_access::{edit_text, TextAccess};
        let held = TextAccess::SetSelection {
            anchor: 0,
            caret: 1,
        };

        let mut area = area("a\n", "b");
        let node = area.editor.node;
        let base = area.document();
        area.apply(&put(&base, &base.selection, "東京", 6, true));
        tree(&area.app, |tree| edit_text(tree, node, held).unwrap());
        area.apply(&base);
        assert_eq!(area.shown(), ("a\nb".into(), 1, Some(0)));
        // Queued behind the cancel, over the old range.
        let queued = put(&base, &base.selection, "x", 1, false);
        assert!(!area.editor.apply(&mut area.app, &queued));
        assert_eq!(area.shown(), ("a\nb".into(), 1, Some(0)));

        let (mut app, mut editor, seen) = marked_fixture();
        let node = editor.node;
        assert!(editor.apply(&mut app, &marked("Rocket東京", 6)));
        tree(&app, |tree| edit_text(tree, node, held).unwrap());
        assert!(editor.apply(&mut app, &document("Rocket")));
        assert!(!editor.apply(&mut app, &document("Rocketx")));
        assert_eq!(value(&app, node), "Rocket");
        assert!(seen.borrow().is_empty());
    }

    #[test]
    fn queued_typing_arrives_whole_also_over_a_backward_selection() {
        let mut area = area("a\nbc", "");
        area.key(KeyCode::ArrowLeft, false, true);
        area.key(KeyCode::ArrowLeft, false, true);
        assert_eq!(area.shown(), ("a\nbc".into(), 2, Some(4)));
        let mut shown = area.document();
        area.apply(&shown);
        for text in ["x", "y", "z"] {
            shown = put(&shown, &shown.selection, text, 1, false);
            area.apply(&shown);
        }
        assert_eq!(area.text(), "a\nxyz");

        let (mut app, mut editor, _) = marked_fixture();
        let node = editor.node;
        tree(&app, |tree| {
            tree.edit_text_field(node, "Rocket", 0, Some(6))
        });
        app.rebuild_scene_from_tree();
        editor.revision = app.text_field_ime_target().unwrap().1;
        for text in ["x", "xy", "xyz"] {
            assert!(editor.apply(&mut app, &document(text)));
        }
        assert_eq!(value(&app, node), "xyz");
    }

    #[test]
    fn a_held_text_shown_at_a_textareas_end_retires_the_native_document() {
        use mikui_core::text_access::{edit_text, TextAccess};

        let mut area = area("a\n", "b");
        let node = area.editor.node;
        let base = area.document();
        area.apply(&put(&base, &base.selection, "東京", 6, true));
        tree(&area.app, |tree| {
            edit_text(tree, node, TextAccess::SetValue("tool")).unwrap()
        });
        area.apply(&base);
        assert_eq!(area.text(), "tool");
        assert!(!area.editor.apply(&mut area.app, &base));
        assert_eq!(*area.seen.borrow(), ["tool"]);
    }
}
