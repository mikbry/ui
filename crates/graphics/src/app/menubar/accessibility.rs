//! The portable tree has one node and one Tab stop per Menubar. Its native
//! children follow the retained model and the visible rows of the painted popup.
use super::{menubar, paint, MenubarFocus, MenubarSelection, Rect, WgpuApp};
use crate::walker::WalkSnapshot;
use mikui_a11y::native::{NativeNodeId, NativeSnapshot};
use mikui_native::appkit::{AccessibilityAction, AccessibilityNode, AccessibilityRole};
use mikui_runtime::{ActionId, AppTree, LocalAction, NodeId, RuntimeCtx};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;

// NativeProjection allocates source IDs upwards. Reserve the upper half for
// virtual children and fail publication on exhaustion of either namespace.
pub(in crate::app) fn is_part(id: u64) -> bool {
    id >= 1 << 63
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Part {
    bar: u64,
    source: NodeId,
    target: MenubarFocus,
    enabled: bool,
    action: Option<ActionId>,
}

pub(in crate::app) struct Projection {
    pub(in crate::app) bars: Vec<u64>,
    pub(in crate::app) popup: Option<u64>,
    props: HashMap<u64, Value>,
    parts: HashMap<u64, Part>,
    next: u64,
}

impl Projection {
    // Match only the last successful publication, including the source's
    // incarnation and configuration. Omitted children never reclaim an ID.
    fn id(&mut self, previous: Option<&Self>, part: Part) -> Option<u64> {
        let retained = previous.and_then(|old| old.parts.iter().find(|(_, other)| **other == part));
        let id = if let Some((&id, _)) = retained {
            id
        } else {
            if !is_part(self.next) {
                return None;
            }
            let id = self.next;
            self.next -= 1;
            id
        };
        self.parts.insert(id, part);
        Some(id)
    }

    pub(in crate::app) fn project(
        app: &WgpuApp,
        walk: &WalkSnapshot,
        snapshot: &NativeSnapshot,
        previous: Option<&Self>,
        nodes: &mut Vec<AccessibilityNode>,
        focus: &mut Option<u64>,
    ) -> Option<Self> {
        if snapshot.iter().any(|node| is_part(node.id.value())) {
            return None;
        }
        let mut projection = Self {
            bars: vec![],
            popup: None,
            props: HashMap::new(),
            parts: HashMap::new(),
            next: previous.map_or(u64::MAX, |old| old.next),
        };
        if walk.frames.menubar_transforms.is_empty() {
            return Some(projection);
        }
        let core = app.core()?.borrow();
        let tree = core.tree();
        let metrics = paint::Metrics {
            theme: &app.theme,
            text_system: app.text_system.as_ref(),
            font: app.text_field_font_id(),
        };
        let bounds = |r: Rect| {
            [r.origin.x, r.origin.y, r.size.width, r.size.height]
                .map(|v| f64::from(v) * f64::from(app.ui_scale()))
        };
        let mut floating = Vec::new();
        for mut node in std::mem::take(nodes) {
            let source = snapshot.get(NativeNodeId::from_raw(node.id))?.source?;
            let Some(transform) = walk.frames.menubar_transforms.get(&source) else {
                nodes.push(node);
                continue;
            };
            let Some(hit) = app.hit_tests.iter().find(|hit| hit.node == source) else {
                continue;
            };
            if app.has_open_alert_dialog() {
                continue;
            }
            let props = paint::props(tree, source)?;
            let model = menubar::model(props);
            let bar = node.id;
            let clip = walk.frames.get(source).ok()?;
            let active = (walk.focused_node == Some(source))
                .then(|| {
                    app.menubars
                        .focus(Some(source))
                        .or_else(|| model.focus_target())
                })
                .flatten();
            let popup = app.menubars.popup.as_ref().filter(|p| p.node == source);
            node.name = props["label"].as_str().map(str::to_owned);
            let previous = previous.filter(|old| old.props.get(&bar) == Some(props));
            projection.props.insert(bar, props.clone());
            projection.bars.push(bar);
            nodes.push(node);
            for (index, (menu, rect)) in model
                .menus()
                .iter()
                .zip(metrics.triggers(&model, hit.rect))
                .enumerate()
            {
                let rect = transform.transform_rect_bounds(rect).intersect(clip);
                if !super::trigger_visible(hit, rect) {
                    continue;
                }
                let target = MenubarFocus::Trigger(index);
                let enabled = !menu.is_disabled();
                let id = projection.id(
                    previous,
                    Part {
                        bar,
                        source,
                        target,
                        enabled,
                        action: None,
                    },
                )?;
                let expanded = popup.is_some_and(|p| p.menu == index);
                // Empty or disabled-only visible pages retain a focus anchor.
                if active == Some(target) || expanded {
                    *focus = Some(id);
                }
                nodes.push(AccessibilityNode {
                    id,
                    parent: Some(bar),
                    role: AccessibilityRole::Disclosure { expanded },
                    name: Some(menu.label().to_owned()),
                    help: None,
                    bounds: bounds(rect),
                    enabled,
                    focusable: enabled,
                    pressable: enabled,
                });
            }
            // The popup is a view-level sibling, just as it is painted after
            // the drawer and all scroll clips. Only a published bar can own it.
            let Some(popup) = popup else { continue };
            let menu = &model.menus()[popup.menu];
            let parent = projection.id(
                previous,
                Part {
                    bar,
                    source,
                    target: MenubarFocus::Popup(popup.menu),
                    enabled: false,
                    action: None,
                },
            )?;
            projection.popup = Some(parent);
            floating.push(AccessibilityNode {
                id: parent,
                parent: None,
                role: AccessibilityRole::Group,
                name: Some(menu.label().to_owned()),
                help: None,
                bounds: bounds(popup.rect),
                enabled: true,
                focusable: false,
                pressable: false,
            });
            for row in 0..popup.count {
                let selection = MenubarSelection {
                    menu: popup.menu,
                    item: popup.first + row,
                };
                let item = &menu.items()[selection.item];
                let target = MenubarFocus::Item(selection);
                let enabled = !item.is_disabled();
                let action = menubar::action(tree, source, selection)
                    .filter(|&id| enabled && tree.actions().get(id).is_some());
                let id = projection.id(
                    previous,
                    Part {
                        bar,
                        source,
                        target,
                        enabled,
                        action,
                    },
                )?;
                if active == Some(target) {
                    *focus = Some(id);
                }
                floating.push(AccessibilityNode {
                    id,
                    parent: Some(parent),
                    role: AccessibilityRole::Button,
                    name: Some(item.label().to_owned()),
                    help: None,
                    bounds: bounds(popup.row_rect(row)),
                    enabled,
                    focusable: enabled,
                    pressable: action.is_some(),
                });
            }
        }
        nodes.extend(floating);
        Some(projection)
    }

    pub(in crate::app) fn resolve(
        &self,
        app: &WgpuApp,
        tree: &AppTree,
        id: u64,
        action: AccessibilityAction,
    ) -> Option<Request> {
        let &part = self.parts.get(&id)?;
        let source = part.source;
        if !part.enabled
            || !app.focus_order().contains(&source)
            || paint::props(tree, source)? != self.props.get(&part.bar)?
        {
            return None;
        }
        let press = action == AccessibilityAction::Press;
        let mut handler = None;
        if let MenubarFocus::Item(selection) = part.target {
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
                if Some(current) != part.action {
                    return None;
                }
                handler = Some(tree.actions().get(current)?.clone());
            }
        }
        Some(Request {
            part,
            press,
            handler,
        })
    }
}

pub(in crate::app) struct Request {
    part: Part,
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
        let source = self.part.source;
        {
            let mut app = app.borrow_mut();
            let Some(core) = app.core().cloned() else {
                return false;
            };
            let core = core.borrow();
            let Some(model) = app.menubars.model(core.tree(), source) else {
                return false;
            };
            let accepted = match self.part.target {
                MenubarFocus::Trigger(menu) if self.press => model.press_trigger(menu),
                MenubarFocus::Trigger(menu) => {
                    model.focus_trigger(menu);
                    model.focus_target() == Some(self.part.target)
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
