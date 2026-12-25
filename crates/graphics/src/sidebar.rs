//! Retained responsive navigation for the native WGPU app.

use mikui_core::components::{Button, Component, LowerToTree, LoweringRegistry, ScrollArea, Text};
use mikui_core::headless::{ButtonVariant, SidebarSide, TextVariant};
#[cfg(native_shell)]
use mikui_core::headless::{Sidebar, SidebarMode};
use mikui_core::origin::Origin;
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};

pub(crate) const PANEL: &str = "wgpu_sidebar_panel";
#[cfg(native_shell)]
pub(crate) const BREAKPOINT: f32 = 768.0;
const DESKTOP_PANEL: &str = "flex flex-col w-64 shrink-0 border bg-card p-3 gap-3";
#[cfg(native_shell)]
const MOBILE_PANEL: &str = "flex flex-col bg-card p-3 gap-3";
const MOBILE_WIDTH: f32 = 288.0;

/// One window-level Sidebar with retained navigation and main content.
/// Install it with `Mikui::with_sidebar` or lower it as the sole Sidebar
/// directly under the AppTree root. Window width is measured in logical pixels.
/// When lowering directly, release the tree borrow before dropping the
/// sidebar so failed children can safely release their callbacks.
pub struct WgpuSidebar {
    label: String,
    side: SidebarSide,
    default_open: bool,
    retired: mikui_runtime::tree::Retired,
    navigation: Option<Box<dyn Component>>,
    content: Option<Box<dyn Component>>,
    origin: Origin,
}

impl WgpuSidebar {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(
        label: impl Into<String>,
        navigation: impl Component + 'static,
        content: impl Component + 'static,
    ) -> Self {
        Self {
            origin: Origin::caller(),
            label: label.into(),
            side: SidebarSide::Left,
            default_open: true,
            retired: Default::default(),
            navigation: Some(Box::new(navigation)),
            content: Some(Box::new(content)),
        }
    }

    pub fn side(mut self, side: SidebarSide) -> Self {
        self.side = side;
        self
    }

    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }
}

impl Component for WgpuSidebar {}

impl LowerToTree for WgpuSidebar {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let scope = tree.push_view(parent, "flex flex-1")?;
        if self.side == SidebarSide::Left {
            self.lower_panel(tree, scope, registry)?;
        }
        let main = tree.push_view(scope, "flex flex-col flex-1")?;
        let toolbar = tree.push_view(main, "shrink-0 p-3")?;
        sidebar_button("Toggle sidebar").lower_to_tree(tree, toolbar, registry)?;
        if let Some(content) = self.content.as_deref_mut() {
            let tree = &mut *self.retired.scope(tree);
            registry.lower(content, tree, main)?;
            tree.retire(self.content.take());
        }
        if self.side == SidebarSide::Right {
            self.lower_panel(tree, scope, registry)?;
        }
        Ok(scope)
    }
}

impl WgpuSidebar {
    fn lower_panel(
        &mut self,
        tree: &mut AppTree,
        scope: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        let panel = tree.push_custom(
            scope,
            PANEL,
            panel_props(self.side, self.default_open, false),
            if self.default_open {
                DESKTOP_PANEL
            } else {
                "hidden"
            },
        )?;
        let header = tree.push_view(panel, "flex flex-col gap-2 shrink-0")?;
        Text::new(std::mem::take(&mut self.label))
            .variant(TextVariant::Heading3)
            .lower_to_tree(tree, header, registry)?;
        sidebar_button("Close sidebar")
            .class("hidden")
            .lower_to_tree(tree, header, registry)?;
        let scroll = ScrollArea::new()
            .class("flex-1")
            .lower_to_tree(tree, panel, registry)?;
        if let Some(navigation) = self.navigation.as_deref_mut() {
            let tree = &mut *self.retired.scope(tree);
            registry.lower(navigation, tree, scroll)?;
            tree.retire(self.navigation.take());
        }
        Ok(())
    }
}

fn sidebar_button(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(|| {})
}

fn panel_props(side: SidebarSide, default_open: bool, mobile: bool) -> Value {
    json!({ "right": side == SidebarSide::Right, "default_open": default_open, "mobile": mobile })
}

pub(crate) fn is_mobile(type_name: &str, props: &Value) -> bool {
    type_name == PANEL && props["mobile"].as_bool() == Some(true)
}

fn panel_children(tree: &AppTree) -> impl Iterator<Item = &mikui_runtime::Node> {
    tree.get(tree.root())
        .into_iter()
        .flat_map(|root| &root.children)
        .filter_map(|&scope| tree.get(scope))
        .flat_map(|scope| &scope.children)
        .filter_map(|&panel| tree.get(panel))
}

pub(crate) fn overlay(
    tree: &AppTree,
    viewport: mikui_layout::Size,
) -> Option<(NodeId, mikui_layout::Rect)> {
    let (panel, props) = panel_children(tree).find_map(|node| match &node.kind {
        NodeKind::Custom { type_name, props } if is_mobile(type_name, props) => {
            Some((node.id, props))
        }
        _ => None,
    })?;
    let width = viewport.width.min(MOBILE_WIDTH);
    let x = if props["right"].as_bool() == Some(true) {
        viewport.width - width
    } else {
        0.0
    };
    Some((
        panel,
        mikui_layout::Rect::new(
            mikui_layout::Point::new(x, 0.0),
            mikui_layout::Size::new(width, viewport.height),
        ),
    ))
}

#[cfg(native_shell)]
pub(crate) struct MountedSidebar {
    tree: std::sync::Weak<()>,
    pub scope: NodeId,
    pub panel: NodeId,
    pub trigger: NodeId,
    pub close: NodeId,
    model: Sidebar,
    default_open: bool,
    suspended: bool,
}

#[cfg(native_shell)]
impl MountedSidebar {
    pub fn find(tree: &AppTree) -> Option<Self> {
        let (panel, props) = panel_children(tree).find_map(|node| match &node.kind {
            NodeKind::Custom { type_name, props } if type_name == PANEL => Some((node, props)),
            _ => None,
        })?;
        let scope = tree.get(panel.parent?)?;
        let main = tree.get(*scope.children.iter().find(|&&id| id != panel.id)?)?;
        let toolbar = tree.get(*main.children.first()?)?;
        let header = tree.get(*panel.children.first()?)?;
        let default_open = props["default_open"].as_bool().unwrap_or(true);
        let side = if props["right"].as_bool() == Some(true) {
            SidebarSide::Right
        } else {
            SidebarSide::Left
        };
        Some(Self {
            tree: tree.identity(),
            scope: scope.id,
            panel: panel.id,
            trigger: *toolbar.children.first()?,
            close: *header.children.get(1)?,
            model: Sidebar::new().side(side).default_open(default_open),
            default_open,
            suspended: false,
        })
    }

    pub fn is_live(&self, tree: &AppTree) -> bool {
        self.tree.ptr_eq(&tree.identity()) && tree.get(self.panel).is_some()
    }

    pub fn owns_button(&self, node: NodeId) -> bool {
        node == self.trigger || (self.is_modal() && node == self.close)
    }

    pub fn is_modal(&self) -> bool {
        self.model.mode() == SidebarMode::Mobile && self.model.is_open() && !self.suspended
    }

    /// Whether the panel is a drawer over the content, open or not.
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub fn is_mobile(&self) -> bool {
        self.model.mode() == SidebarMode::Mobile
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    pub fn toggle(&mut self) {
        self.model.set_open(!self.model.is_open());
    }

    pub fn update_mode(&mut self, width: f32) -> bool {
        self.model.set_mode(if width < BREAKPOINT {
            SidebarMode::Mobile
        } else {
            SidebarMode::Desktop
        })
    }

    pub fn sync_suspension(&mut self, tree: &AppTree) -> bool {
        // An in-flow AlertDialog outside the panel needs its own layout
        // and hit targets. Keep the remembered mobile open state so the
        // drawer can return once the dialog closes.
        let suspended = self.model.mode() == SidebarMode::Mobile
            && self.model.is_open()
            && mikui_core::components::alert_dialog::open_trigger_ids(tree)
                .into_iter()
                .any(|trigger| !contains(tree, self.panel, trigger));
        let changed = self.suspended != suspended;
        self.suspended = suspended;
        changed
    }

    pub fn project(&self, tree: &mut AppTree) {
        let panel_class = match (self.is_open() && !self.suspended, self.is_modal()) {
            (false, _) => "hidden",
            (true, false) => DESKTOP_PANEL,
            (true, true) => MOBILE_PANEL,
        };
        let close_class = if self.is_modal() { "" } else { "hidden" };
        tree.set_class(self.panel, panel_class)
            .expect("Sidebar panel class");
        tree.set_class(self.close, close_class)
            .expect("Sidebar close class");
        tree.set_custom_props(
            self.panel,
            &panel_props(self.model.panel_side(), self.default_open, self.is_modal()),
        );
        let label = if self.is_open() {
            "Hide sidebar"
        } else {
            "Show sidebar"
        };
        tree.set_button_label(self.trigger, label);
    }
}

#[cfg(native_shell)]
pub(crate) fn contains(tree: &AppTree, ancestor: NodeId, mut id: NodeId) -> bool {
    while let Some(node) = tree.get(id) {
        if id == ancestor {
            return true;
        }
        let Some(parent) = node.parent else { break };
        id = parent;
    }
    false
}
