//! Resolve and run a request for a part of a `Menubar::menu` bar. The shared
//! tree holds the parts; see `app/overlay_accessibility.rs`.
use super::{menubar, paint, MenubarFocus, WgpuApp};
use mikui_runtime::{AppTree, LocalAction, NodeId, RuntimeCtx};
use std::cell::RefCell;
use std::collections::HashSet;

/// The open popup of the published frame.
#[cfg(all(test, target_os = "macos", feature = "appkit-host"))]
pub(in crate::app) struct Projection {
    pub(in crate::app) popup: Option<u64>,
}

pub(in crate::app) fn resolve(
    app: &WgpuApp,
    tree: &AppTree,
    focus_routes: &HashSet<NodeId>,
    source: NodeId,
    target: MenubarFocus,
    press: bool,
) -> Option<Request> {
    if !focus_routes.contains(&source) || paint::props(tree, source).is_none() {
        return None;
    }
    let mut handler = None;
    if let MenubarFocus::Item(selection) = target {
        let popup = app.menubars.popup.as_ref()?;
        if app.interaction.focused_node != Some(source)
            || popup.node != source
            || popup.menu != selection.menu
            || !(popup.first..popup.first + popup.count).contains(&selection.item)
        {
            return None;
        }
        if press {
            let current = menubar::action(tree, source, selection)?;
            handler = Some(tree.actions().get(current)?.clone());
        }
    }
    Some(Request {
        source,
        target,
        press,
        handler,
    })
}

pub(in crate::app) struct Request {
    source: NodeId,
    target: MenubarFocus,
    press: bool,
    handler: Option<LocalAction>,
}

impl Request {
    pub(in crate::app) fn apply(self, app: &RefCell<WgpuApp>) -> bool {
        let handler = match &self.handler {
            Some(handler) => match handler.try_borrow_mut() {
                Ok(handler) => Some(handler),
                Err(_) => return false,
            },
            None => None,
        };
        let source = self.source;
        {
            let mut app = app.borrow_mut();
            let Some(core) = app.core().cloned() else {
                return false;
            };
            let core = core.borrow();
            let Some(model) = app.menubars.model(core.tree(), source) else {
                return false;
            };
            let accepted = match self.target {
                MenubarFocus::Trigger(menu) if self.press => model.press_trigger(menu),
                MenubarFocus::Trigger(menu) => {
                    model.focus_trigger(menu);
                    model.focus_target() == Some(self.target)
                }
                MenubarFocus::Item(item) if self.press => model.press_item(item).is_some(),
                MenubarFocus::Item(item) => model.focus_item(item),
                MenubarFocus::Popup(_) => false,
            };
            if !accepted {
                return false;
            }
            drop(core);
            app.cancel_pending_gestures();
            app.menubars.cancel_press();
            app.close_open_context_menus_elsewhere(Some(source));
            app.blur_focused_text_field();
            app.set_focused_node(Some(source));
            app.invalidate_focus_paint();
        }
        if let Some(mut handler) = handler {
            let mut ctx = RuntimeCtx::default();
            handler(&mut ctx);
            drop(handler);
            app.borrow_mut().finish_local_action(ctx);
        }
        true
    }
}
