//! Narrow retained DOM updates for ordinary [`crate::Mikui::mount`] owners.
//!
//! This slice of #296 patches plain leaf Text content/classes, permutes
//! mounted siblings, inserts and removes supported children, and updates native
//! Button, Checkbox and TextField state explicitly. It does not
//! subscribe to arbitrary tree mutations or acknowledge the whole tree's dirty
//! bit. Worker delivery (#272), themes (#204), and custom component projections
//! (#597) keep their contracts.

use crate::render::scroll_area::children_holder;
use crate::render::{ComboboxProjection, Composer, NativeCheckbox, NativeEditor, NativeTextField};
use crate::toast::{ToastViewport, WebToastStack, WebToastViewport};
use mikui_core::components::{
    combobox,
    slider::{self, SliderPart},
    view_input::{BlockText, EditorProjection, Passive, ViewEvent, ViewInput},
    ViewUpdate,
};
use mikui_runtime::reconcile::reconcile_node;
use mikui_runtime::tree::Retired;
use mikui_runtime::view_geometry::{ContentInsets, ElementAttributes, ViewGeometry};
use mikui_runtime::{diff_keyed, AppTree, DiffOp, FieldSlot, NodeId, NodeKind};
use mikui_style::element::{CornerRadius, LineClamp};
use std::cell::{OnceCell, Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::{Rc, Weak};
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use web_sys::{Element, HtmlButtonElement, HtmlInputElement, Node, ShadowRoot};

#[derive(Default)]
pub(crate) struct DomTargets {
    text: HashMap<NodeId, Element>,
    nodes: HashMap<NodeId, Element>,
    buttons: HashSet<NodeId>,
    text_fields: HashMap<NodeId, Rc<NativeTextField>>,
    /// Projected controls, by each id that a caller can have. Their listeners
    /// own them.
    composers: HashMap<NodeId, Weak<dyn Composer>>,
    checkboxes: HashMap<NodeId, CheckboxTarget>,
    checkbox_owner: Option<CheckboxOwner>,
    toasts: HashMap<NodeId, Weak<OnceCell<WebToastStack>>>,
    comboboxes: HashMap<NodeId, Weak<ComboboxProjection>>,
}

// Filled when the initial render becomes a mount. Listeners hold a weak
// reference, so they cannot keep the mount or its target map alive.
#[derive(Clone, Default)]
pub(crate) struct CheckboxOwner(Rc<OnceCell<Weak<DomBindings>>>);

struct CheckboxTarget {
    input: HtmlInputElement,
    node: mikui_runtime::Node,
    native: Rc<NativeCheckbox>,
}

pub(crate) const CHECKBOX_STATE: [&str; 3] = ["checked", "indeterminate", "disabled"];

fn same_fixed_checkbox_props(left: &serde_json::Value, right: &serde_json::Value) -> bool {
    let (Some(left), Some(right)) = (left.as_object(), right.as_object()) else {
        return false;
    };
    let fixed = |key: &str| !CHECKBOX_STATE.contains(&key);
    left.iter()
        .filter(|(key, _)| fixed(key))
        .all(|(key, value)| right.get(key) == Some(value))
        && right
            .keys()
            .filter(|key| fixed(key))
            .all(|key| left.contains_key(key))
}

pub(crate) fn record_checkbox(
    owner: &Rc<RefCell<AppTree>>,
    tree: &AppTree,
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    input: &HtmlInputElement,
) -> Result<Option<CheckboxOwner>, JsValue> {
    DOM_TARGETS.with_borrow_mut(|targets| {
        let Some(capture) = targets
            .as_mut()
            .filter(|capture| Rc::ptr_eq(&capture.owner, owner))
        else {
            return Ok(None);
        };
        let Some(binding) = capture.targets.checkbox_owner.clone() else {
            return Ok(None);
        };
        if !node.children.is_empty()
            || !props.is_object()
            || mikui_runtime::custom_has_explicit_access_hint(props)
            || check_native_control_ancestry(tree, node.id).is_err()
        {
            return Ok(None);
        }
        capture.targets.checkboxes.insert(
            node.id,
            CheckboxTarget {
                input: input.clone(),
                node: node.clone(),
                native: Rc::new(NativeCheckbox::new(input)?),
            },
        );
        Ok(Some(binding))
    })
}

fn check_native_control_ancestry(tree: &AppTree, target: NodeId) -> Result<(), DomUpdateError> {
    let mut current = tree
        .get(target)
        .ok_or(DomUpdateError::MissingNode(target))?
        .parent;
    while let Some(id) = current {
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        // Most Custom siblings can project into following Views. Checkboxes
        // and Toast viewports only manage their own elements.
        // An ordinary scroll viewport keeps one DOM child per tree child.
        // Windowed collections recycle rows and own their bindings separately.
        let stable_parent = matches!(
            &node.kind,
            NodeKind::Root
                | NodeKind::View(mikui_runtime::ViewProps {
                    aspect_ratio: None,
                    ..
                })
        ) || matches!(&node.kind, NodeKind::ScrollArea(_))
            && tree.windowed_rows(id).is_none();
        if !stable_parent
            || node.children.iter().any(|child| {
                matches!(tree.get(*child).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, .. })
                        if type_name != "checkbox" && type_name != ToastViewport::TYPE_NAME)
            })
        {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        current = node.parent;
    }
    Ok(())
}

impl CheckboxOwner {
    pub(crate) fn native_binding(
        &self,
        tree: &AppTree,
        id: NodeId,
        input: &HtmlInputElement,
    ) -> Option<Rc<NativeCheckbox>> {
        let (bound, native) = self
            .0
            .get()?
            .upgrade()?
            .check_checkbox_binding(tree, id)
            .ok()?;
        (bound == *input).then_some(native)
    }
}

struct Capture {
    owner: Rc<RefCell<AppTree>>,
    retain_controls: bool,
    targets: DomTargets,
}

thread_local! {
    // Synchronous render instrumentation only; action dispatch never consults
    // this capture. Nested mounts restore the outer capture on exit.
    static DOM_TARGETS: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

pub(crate) fn record_plain_text(
    owner: &Rc<RefCell<AppTree>>,
    tree: &AppTree,
    id: NodeId,
    element: &Element,
) {
    if tree.get(id).is_some_and(|node| node.children.is_empty())
        && tree.rich_text(id).is_none()
        && tree
            .presentation::<mikui_style::element::PreformattedText>(id)
            .is_none()
    {
        DOM_TARGETS.with_borrow_mut(|targets| {
            if let Some(capture) = targets {
                if Rc::ptr_eq(&capture.owner, owner) {
                    capture.targets.text.insert(id, element.clone());
                }
            }
        });
    }
}

/// Bind the actual result of creation, never a later positional DOM lookup.
pub(crate) fn record_node(owner: &Rc<RefCell<AppTree>>, id: NodeId, element: &Element) {
    DOM_TARGETS.with_borrow_mut(|targets| {
        if let Some(capture) = targets {
            if Rc::ptr_eq(&capture.owner, owner) {
                capture.targets.nodes.insert(id, element.clone());
            }
        }
    });
}

pub(crate) fn record_combobox(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    projection: &Rc<ComboboxProjection>,
) {
    DOM_TARGETS.with_borrow_mut(|targets| {
        if let Some(capture) = targets {
            if Rc::ptr_eq(&capture.owner, owner) {
                let projection = Rc::downgrade(projection);
                capture.targets.comboboxes.insert(id, projection);
            }
        }
    });
}

pub(crate) fn record_composer(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    composer: &Rc<dyn Composer>,
) {
    DOM_TARGETS.with_borrow_mut(|targets| {
        if let Some(capture) = targets
            .as_mut()
            .filter(|capture| capture.retain_controls && Rc::ptr_eq(&capture.owner, owner))
        {
            let composer = Rc::downgrade(composer);
            capture.targets.composers.insert(id, composer);
        }
    });
}

pub(crate) fn record_toast(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Option<Rc<OnceCell<WebToastStack>>> {
    DOM_TARGETS.with_borrow_mut(|targets| {
        let capture = targets
            .as_mut()
            .filter(|capture| capture.retain_controls && Rc::ptr_eq(&capture.owner, owner))?;
        let slot = Rc::new(OnceCell::new());
        capture.targets.toasts.insert(id, Rc::downgrade(&slot));
        Some(slot)
    })
}

pub(crate) fn record_button(
    owner: &Rc<RefCell<AppTree>>,
    tree: &AppTree,
    node: &mikui_runtime::Node,
) -> bool {
    record_native_leaf(owner, tree, node, |targets| {
        targets.buttons.insert(node.id);
    })
}

pub(crate) fn record_text_field(
    owner: &Rc<RefCell<AppTree>>,
    tree: &AppTree,
    node: &mikui_runtime::Node,
    native: &Rc<NativeTextField>,
) -> bool {
    record_native_leaf(owner, tree, node, |targets| {
        targets.text_fields.insert(node.id, Rc::clone(native));
    })
}

fn record_native_leaf(
    owner: &Rc<RefCell<AppTree>>,
    tree: &AppTree,
    node: &mikui_runtime::Node,
    record: impl FnOnce(&mut DomTargets),
) -> bool {
    DOM_TARGETS.with_borrow_mut(|capture| {
        capture.as_mut().is_some_and(|capture| {
            if !capture.retain_controls
                || !Rc::ptr_eq(&capture.owner, owner)
                || !node.children.is_empty()
                || check_native_control_ancestry(tree, node.id).is_err()
            {
                return false;
            }
            record(&mut capture.targets);
            true
        })
    })
}

pub(crate) fn capture_targets<T>(
    owner: &Rc<RefCell<AppTree>>,
    retain_controls: bool,
    render: impl FnOnce() -> T,
) -> (T, DomTargets) {
    struct Restore(Option<Capture>);
    impl Drop for Restore {
        fn drop(&mut self) {
            DOM_TARGETS.with(|targets| targets.replace(self.0.take()));
        }
    }
    let _restore = Restore(DOM_TARGETS.with(|targets| {
        targets.replace(Some(Capture {
            owner: owner.clone(),
            retain_controls,
            targets: DomTargets {
                checkbox_owner: retain_controls.then(CheckboxOwner::default),
                ..DomTargets::default()
            },
        }))
    }));
    let result = render();
    let targets = DOM_TARGETS
        .with(|targets| targets.take())
        .map(|capture| capture.targets)
        .unwrap_or_default();
    (result, targets)
}

/// The supported same-parent permutation level. Neither level inserts,
/// removes, reparents, or reconciles arbitrary props.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomReorderLevel {
    /// All children of the mount's runtime root (the mount wrapper).
    Root,
    /// All children of an ordinary View, including retained View subtrees.
    View,
}

/// A retained-operation error. Preflight validation failures occur before writes.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DomUpdateError {
    #[error("mounted tree is already borrowed")]
    Busy,
    #[error("stale or missing node: {0:?}")]
    MissingNode(NodeId),
    #[error("unsupported DOM update scope: {0:?}")]
    UnsupportedScope(NodeId),
    #[error("class update cannot change renderer-owned hidden visibility")]
    UnsupportedVisibility,
    #[error(
        "Checkbox update may change only boolean checked, indeterminate and disabled properties"
    )]
    UnsupportedCheckboxProps,
    #[error("invalid class: {0}")]
    InvalidClass(String),
    #[error("invalid child keys or sibling coverage")]
    InvalidKeys,
    #[error("insertion supports only ordinary Views, plain Text, Button and TextField (at most 256 nodes and 32 levels)")]
    UnsupportedInsertion,
    #[error("removed Button shares an action with a surviving Button: {0:?}")]
    SharedAction(mikui_runtime::ActionId),
    #[error("DOM binding is detached, replaced, or out of order: {0:?}")]
    StaleBinding(NodeId),
    #[error("browser lacks state-preserving Element.moveBefore")]
    MoveBeforeUnavailable,
    #[error("DOM operation failed: {0:?}")]
    Dom(JsValue),
}

impl From<DomUpdateError> for JsValue {
    fn from(error: DomUpdateError) -> Self {
        JsValue::from_str(&error.to_string())
    }
}

/// Stable application-key association for a complete mounted sibling list.
/// Keys are local to this handle and cannot be rebound after removal.
/// The borrowed mount owns every element and listener; dropping this key
/// association does not dispose children.
pub struct DomKeyedChildren<'a, K> {
    mount: &'a DomMount,
    parent: NodeId,
    bindings: HashMap<K, NodeId>,
}

impl<K: Eq + Hash + Clone> DomKeyedChildren<'_, K> {
    /// Insert a fresh key before a surviving key, or append with `None`.
    /// Removed keys remain reserved. Failures never add a key association.
    pub fn insert(
        &mut self,
        key: K,
        before: Option<&K>,
        child: impl mikui_core::components::Component + 'static,
    ) -> Result<NodeId, DomUpdateError> {
        if self.bindings.contains_key(&key) {
            return Err(DomUpdateError::InvalidKeys);
        }
        let before = before
            .map(|key| {
                self.bindings
                    .get(key)
                    .copied()
                    .ok_or(DomUpdateError::InvalidKeys)
            })
            .transpose()?;
        let bound = self.bindings.values().copied().collect();
        let id = self
            .mount
            .insert_child_checked(self.parent, before, child, Some(&bound))?;
        self.bindings.insert(key, id);
        Ok(id)
    }

    /// Remove one bound child and its descendants. A removed key stays stale;
    /// it cannot be rebound, and removing it again returns `MissingNode`.
    pub fn remove(&self, key: &K) -> Result<(), DomUpdateError> {
        let id = self.bindings.get(key).ok_or(DomUpdateError::InvalidKeys)?;
        self.mount.remove_child(self.parent, *id)
    }

    /// Permute the bound keys, retaining each key's actual DOM subtree.
    pub fn reorder(&self, keys: &[K]) -> Result<bool, DomUpdateError> {
        let order: Result<Vec<_>, _> = keys
            .iter()
            .map(|key| {
                self.bindings
                    .get(key)
                    .copied()
                    .ok_or(DomUpdateError::InvalidKeys)
            })
            .collect();
        self.mount.reorder_children(self.parent, &order?)
    }
}

/// A mounted ordinary DOM tree, returned by [`crate::Mikui::mount`].
///
/// Dropping this owner removes its wrapper and disposes its render listeners
/// and subscriptions. Keep it alive while the UI is in use. [`crate::Mikui::run`]
/// retains the existing page-lifetime mounting behavior.
#[must_use = "Keep the mount owner alive while its DOM is in use"]
pub struct DomMount {
    owner: Rc<RefCell<AppTree>>,
    dom: Rc<DomBindings>,
    dispose_on_drop: bool,
}

struct DomBindings {
    wrapper: Element,
    surface: Element,
    document: web_sys::Document,
    targets: RefCell<DomTargets>,
}

impl DomMount {
    pub(crate) fn new(
        owner: Rc<RefCell<AppTree>>,
        wrapper: Element,
        mut targets: DomTargets,
        surface: Element,
    ) -> Self {
        let checkbox_owner = targets.checkbox_owner.take();
        let dom = Rc::new(DomBindings {
            document: surface
                .owner_document()
                .expect("mount surface has a document"),
            surface,
            wrapper,
            targets: RefCell::new(targets),
        });
        if let Some(binding) = checkbox_owner {
            let _ = binding.0.set(Rc::downgrade(&dom));
        }
        Self {
            owner,
            dom,
            dispose_on_drop: true,
        }
    }

    /// The wrapper belonging to this mount alone.
    pub fn root(&self) -> &Element {
        &self.dom.wrapper
    }

    /// Read the mounted tree, including generational IDs for update targets.
    pub fn tree(&self) -> Ref<'_, AppTree> {
        self.owner.borrow()
    }

    /// Start the bounded host for a rendered [`ToastViewport`] once. Supply a
    /// connected, focusable control outside the viewport for focus recovery.
    /// The mount owns the rows, announcer and timeout. Clone the returned
    /// handle to share it with host callbacks. Dropping or replacing the mount
    /// invalidates all handles, even if a new tree reuses the same node ID.
    pub fn bind_toast_viewport(
        &self,
        id: NodeId,
        focus_return: web_sys::HtmlElement,
    ) -> Result<WebToastViewport, JsValue> {
        let tree = self.tree();
        self.dom.check_surface(tree.root())?;
        let placement = ToastViewport::placement(&tree, id)
            .ok_or_else(|| JsValue::from_str("Expected a live ToastViewport"))?;
        let targets = self.dom.targets.borrow();
        let slot = targets
            .toasts
            .get(&id)
            .and_then(Weak::upgrade)
            .ok_or(DomUpdateError::StaleBinding(id))?;
        let parent = targets
            .nodes
            .get(&id)
            .filter(|el| self.root().contains(Some(el)))
            .ok_or(DomUpdateError::StaleBinding(id))?;
        if !focus_return.is_connected()
            || focus_return.owner_document() != parent.owner_document()
            || parent.contains(Some(&focus_return))
        {
            return Err(JsValue::from_str(
                "Expected a connected external Toast return control",
            ));
        }
        WebToastViewport::bind(&slot, parent, placement, focus_return)
    }

    /// Set or clear an ordinary View's local direction without remounting
    /// its descendants. Supports the same ordinary ancestry as text edits.
    pub fn set_direction(
        &self,
        id: NodeId,
        direction: Option<mikui_runtime::Direction>,
    ) -> Result<bool, DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let NodeKind::View(view) = &node.kind else {
            return Err(DomUpdateError::UnsupportedScope(id));
        };
        if view.aspect_ratio.is_some() {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        self.check_property_path(&tree, id)?;
        let targets = self.dom.targets.borrow();
        let element = targets
            .nodes
            .get(&id)
            .ok_or(DomUpdateError::StaleBinding(id))?;
        if element.get_attribute("dir").as_deref()
            != tree.local_direction(id).map(|dir| dir.as_str())
        {
            return Err(DomUpdateError::StaleBinding(id));
        }
        write_attributes(element, &[("dir", direction.map(|dir| dir.as_str()))])?;
        let changed = tree.set_direction(id, direction);
        drop(targets);
        drop(tree);
        crate::render::refresh_selects(&self.owner);
        Ok(changed)
    }

    /// Change plain leaf Text content in the tree and its existing DOM element.
    ///
    /// Returns `false` for equal content. Missing/stale IDs, other node kinds,
    /// rich text, Text with children, and detached targets return an error
    /// before mutating the tree. Unrelated elements and their listeners are
    /// retained. This explicit update does not clear unrelated pending dirty
    /// state or rebuild custom component projections.
    pub fn set_text(&self, id: NodeId, content: &str) -> Result<bool, JsValue> {
        let targets = self.dom.targets.borrow();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| JsValue::from(DomUpdateError::Busy))?;
        let node = tree
            .get(id)
            .ok_or_else(|| JsValue::from_str("Text update target is stale or missing"))?;
        let NodeKind::Text(text) = &node.kind else {
            return Err(JsValue::from_str(
                "Only plain leaf Text updates are supported",
            ));
        };
        if !node.children.is_empty() || tree.rich_text(id).is_some() {
            return Err(JsValue::from_str(
                "Only plain leaf Text updates are supported",
            ));
        }
        let element = targets
            .text
            .get(&id)
            .filter(|element| {
                self.dom.wrapper.is_connected() && self.dom.wrapper.contains(Some(element))
            })
            .ok_or_else(|| JsValue::from_str("Text update target is no longer mounted"))?;
        self.dom.check_surface(tree.root())?;
        check_unprojected(&tree, id)?;
        check_plain_payload(element, &text.content, id)?;
        let changed = tree.set_text(id, content);
        if changed {
            element.set_text_content(Some(content));
        }
        Ok(changed)
    }

    /// Replace the raw CSS class of ordinary plain leaf Text in place.
    ///
    /// Uses the normal renderer mapping and runtime style resolution. Empty
    /// class removes the attribute. Equal values are DOM/revision quiet, but
    /// still validate bindings. Only ordinary Root/View ancestry is supported;
    /// rich Text, component-owned contexts and changes to the `hidden` token
    /// (which also owns a visibility attribute) are rejected before writes.
    /// Text nodes, selection, listeners, other attributes and siblings survive.
    /// A failed DOM write leaves runtime state unchanged. Pending dirtiness is
    /// never acknowledged. Release any `tree()` guard before calling.
    pub fn set_text_class(&self, id: NodeId, class: &str) -> Result<bool, DomUpdateError> {
        let targets = self.dom.targets.borrow();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let NodeKind::Text(text) = &node.kind else {
            return Err(DomUpdateError::UnsupportedScope(id));
        };
        if !node.children.is_empty() || tree.rich_text(id).is_some() {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        check_unprojected(&tree, id)?;
        if crate::render::class_has_token(node.class.raw(), "hidden")
            != crate::render::class_has_token(class, "hidden")
        {
            return Err(DomUpdateError::UnsupportedVisibility);
        }
        let element = targets
            .text
            .get(&id)
            .ok_or(DomUpdateError::StaleBinding(id))?;
        check_plain_payload(element, &text.content, id)?;
        self.check_property_path(&tree, id)?;
        if node.class.raw() == class {
            return Ok(false);
        }
        // Resolve before touching the DOM; set_class uses the same parser.
        mikui_runtime::StyleClass::from_str(class)
            .parse()
            .map_err(|error| DomUpdateError::InvalidClass(error.to_string()))?;
        write_attributes(
            element,
            &[("class", crate::render::plain_class_attribute(class))],
        )?;
        tree.set_class(id, class)
            .map_err(|error| DomUpdateError::InvalidClass(error.to_string()))
    }

    /// Change the label and disabled state of a mounted leaf Button in place.
    ///
    /// Supports the original native binding under the Root, ordinary Views and
    /// non-windowed ScrollAreas.
    /// Equal state still validates the binding and returns `false` without
    /// writing the DOM or advancing revisions. The Button keeps its variant,
    /// class, and action. Focus stays on an enabled Button across label changes.
    /// Disabling follows native focus behavior. Release any `tree()` read guard
    /// before calling.
    pub fn set_button_state(
        &self,
        id: NodeId,
        label: &str,
        disabled: bool,
    ) -> Result<bool, DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let NodeKind::Button(props) = &node.kind else {
            return Err(DomUpdateError::UnsupportedScope(id));
        };
        if !node.children.is_empty()
            || props
                .details
                .as_ref()
                .is_some_and(|d| d.has_start() || d.has_end() || d.href.is_some())
        {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        let button = self.dom.check_button_binding(&tree, id, props)?;
        let label_changed = props.label != label;
        let disabled_changed = props.disabled != disabled;
        if !label_changed && !disabled_changed {
            return Ok(false);
        }

        let mut next = node.clone();
        let NodeKind::Button(props) = &mut next.kind else {
            unreachable!("validated Button binding");
        };
        props.label = label.to_owned();
        props.disabled = disabled;
        let semantics = mikui_runtime::access_semantics(&next);
        let projected = mikui_a11y::aria_attributes_for_semantics(&semantics).attribute_pairs();
        let attributes = ["aria-label", "aria-disabled", "tabindex", "disabled"];
        let writes = attributes.map(|name| {
            let value = if name == "disabled" {
                disabled.then_some("")
            } else {
                projected
                    .iter()
                    .find(|(attribute, _)| *attribute == name)
                    .map(|(_, value)| value.as_str())
            };
            (name, value)
        });
        let was_focused = self.dom.document.active_element().as_ref() == Some(button.as_ref());
        let field_events = crate::render::TextFieldEventGuard::new(&self.owner);
        // Write the native disabled state last: it can synchronously blur the
        // Button, and the rest of the DOM mutation must already be valid.
        if let Err(error) = write_attributes(&button, &writes) {
            if was_focused && self.dom.document.active_element().as_ref() != Some(button.as_ref()) {
                let _ = button.focus();
            }
            return Err(error);
        }
        if label_changed {
            button.set_text_content(Some(label));
        }
        let changed = tree.set_button_state(id, label, disabled);
        field_events.commit(&mut tree);
        drop(tree);
        crate::render::fire_action_reports(&self.owner);
        Ok(changed)
    }

    /// Change the value, placeholder and disabled state of a mounted leaf TextField.
    ///
    /// An enclosing disabled Field or FieldSet keeps the input disabled.
    /// Newlines are removed from the value. Value changes keep the native
    /// selection offsets clamped to the replacement text, preserving direction
    /// for noncollapsed selections.
    /// An offset inside a surrogate pair advances to the end of that pair.
    /// Equal state validates the original binding without writing. Placeholder
    /// and disabled changes alone leave the native value and selection in place.
    /// Retained updates and edit listeners share the native input operations
    /// captured at render, bypassing instance and later prototype overrides.
    /// Disabling releases native focus, and re-enabling keeps the original
    /// editing listeners. Ancestors may be the Root, ordinary Views and
    /// non-windowed ScrollAreas.
    /// Attribute writes are verified before the tree commits.
    /// A rejected write restores identifiable focus when possible, including
    /// through the field's shadow ancestry and other accessible roots. If
    /// focus moves during recovery, the tree reflects the final native focus.
    /// A projected editor must be edited through its own input, so it
    /// rejects ordinary leaf writes before changing its native value.
    /// The browser owns active composition. While the field composes, a new
    /// value is held by the tree, also when it equals the text on screen, and
    /// only the placeholder and disabled state are written now (see
    /// [`AppTree::begin_text_composition`]). Call
    /// [`confirm_text_composition`](Self::confirm_text_composition) or
    /// [`cancel_text_composition`](Self::cancel_text_composition) first to
    /// write at once.
    /// Release any `tree()` read guard before calling.
    pub fn set_text_field_state(
        &self,
        id: NodeId,
        value: &str,
        placeholder: &str,
        disabled: bool,
    ) -> Result<bool, DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let NodeKind::TextField(props) = &node.kind else {
            return Err(DomUpdateError::UnsupportedScope(id));
        };
        check_unprojected(&tree, id)?;
        let (input, native) = self.dom.check_text_field_binding(&tree, id, props)?;
        let normalized;
        let value = if value.contains(['\r', '\n']) {
            normalized = mikui_runtime::TextFieldProps::new(value).value;
            normalized.as_str()
        } else {
            value
        };
        let value_changed = props.value != value;
        let placeholder_changed = props.placeholder != placeholder;
        let disabled = disabled || tree.inherits_disabled(id);
        let disabled_changed = props.disabled != disabled;
        let composing = tree.is_composing(id);
        if !composing && !value_changed && !placeholder_changed && !disabled_changed {
            return Ok(false);
        }

        let old_value = native.read_value(&input).map_err(DomUpdateError::Dom)?;
        let replace_value = !composing && value_changed && old_value != value;
        let selection = native.read_selection(&input).map_err(DomUpdateError::Dom)?;
        let replacement = replace_value.then(|| selection.clamped_to(value));
        let expected_value = if replace_value { value } else { &old_value };
        let shadow_roots = shadow_ancestry(&input);
        let active = active_element(&self.dom.document, &shadow_roots);
        let focus_target = active
            .as_ref()
            .filter(|element| can_restore_focus(element, &shadow_roots));
        // Write disabled last because it may synchronously dispatch blur.
        // Entries without a requested write must retain their exact prior value.
        let attributes = [
            (
                "placeholder",
                placeholder_changed.then_some(Some(placeholder)),
            ),
            (
                "aria-disabled",
                disabled_changed.then_some(disabled.then_some("true")),
            ),
            (
                "tabindex",
                disabled_changed.then_some(Some(if disabled { "-1" } else { "0" })),
            ),
            (
                "disabled",
                disabled_changed.then_some(disabled.then_some("")),
            ),
        ]
        .into_iter()
        .map(|(name, requested)| Ok((name, requested, native.read_attribute(&input, name)?)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(DomUpdateError::Dom)?;
        let field_events = crate::render::TextFieldEventGuard::new(&self.owner);

        let result = (|| {
            if let Some(replacement) = &replacement {
                native.write_value(&input, value)?;
                native.write_selection(&input, replacement)?;
            }
            for (name, requested, previous) in &attributes {
                if let Some(expected) =
                    requested.filter(|expected| *expected != previous.as_deref())
                {
                    native.write_attribute(&input, name, expected)?;
                }
            }
            if disabled_changed
                && disabled
                && active_element(&self.dom.document, &shadow_roots).as_ref()
                    == Some(input.as_ref())
            {
                native.blur(&input)?;
            }
            // Native writes may dispatch synchronous events. Verify the final
            // state even if the operations themselves reported success.
            for (name, requested, previous) in &attributes {
                if native.read_attribute(&input, name)?.as_deref()
                    != requested.unwrap_or(previous.as_deref())
                {
                    return Err(JsValue::from_str(&format!(
                        "TextField {name} write rejected"
                    )));
                }
            }
            let final_value = native.read_value(&input)?;
            let final_selection = native.read_selection(&input)?;
            if final_value != expected_value {
                return Err(JsValue::from_str("TextField value write rejected"));
            }
            if !final_selection.matches(replacement.as_ref().unwrap_or(&selection)) {
                return Err(JsValue::from_str("TextField selection write rejected"));
            }
            Ok((final_value, final_selection))
        })()
        .map_err(DomUpdateError::Dom);
        let (shown, final_selection) = result.inspect_err(|_| {
            // Roll back while the event guard is still active, even if an
            // attribute method or selection operation failed after a write.
            let restore_properties = || {
                // Restore disabled first, since setting it can dispatch blur.
                for (name, _, value) in attributes.iter().rev() {
                    native.restore_attribute(&input, name, value.as_deref());
                }
                if native.read_value(&input).as_ref() != Ok(&old_value) {
                    let _ = native.restore_value(&input, &old_value);
                }
                if !native
                    .read_selection(&input)
                    .is_ok_and(|current| current.matches(&selection))
                {
                    let _ = native.restore_selection(&input, &selection);
                }
            };
            restore_properties();
            restore_active_element(
                &native,
                &self.dom.document,
                &shadow_roots,
                active.as_ref(),
                focus_target,
                &input,
            );
            // A focus handler can edit the input and blur it again. Repair
            // its edits before retrying focus, and preserve any redirect to
            // another control (including inside an unrelated shadow root).
            restore_properties();
            let document = &self.dom.document;
            if let Some(target) = focus_target.filter(|target| target.is_connected()) {
                if focus_is_unclaimed(document, &shadow_roots) {
                    let _ = native.focus(target);
                    restore_properties();
                }
            }
            // Drop the queued events on rejection. Only the final focus can
            // update the tree, even if another field briefly gained focus or
            // emitted an edit during the failed write.
            let final_focus = active_element(document, &shadow_roots);
            self.dom
                .reconcile_text_field_focus(&mut tree, final_focus.as_ref());
        })?;

        // A synchronous blur/selection event may have queued an edit. Use
        // the final native value and selection for this target in one touch.
        // Held before the queued events, which may end the composition. Their
        // values are then what the user typed, so they stay.
        let (value, final_selection) = if composing {
            (value, final_selection.clamped_to(value))
        } else {
            (shown.as_str(), final_selection)
        };
        let (caret, anchor) = final_selection.byte_offsets(value);
        let changed = tree.set_text_field_state(id, value, caret, anchor, placeholder, disabled);
        if !composing {
            field_events.discard_value(id);
        }
        field_events.commit(&mut tree);
        if disabled_changed && disabled && tree.focused_text_field() == Some(id) {
            tree.blur_text_field();
        }
        drop(tree);
        crate::render::fire_action_reports(&self.owner);
        Ok(changed)
    }

    /// End the composition of a mounted TextField, Textarea, one-time code or
    /// Combobox now and keep the composing text, as
    /// [`AppTree::confirm_text_composition`] does, and show the result in the
    /// native element. Returns `false` when the node is not composing. Pass the
    /// control's node; a one-time code with projected slots also takes the node
    /// of its editor.
    ///
    /// The browser's own composition ends too, so that its later updates cannot
    /// replace what a program writes next: a focused element loses focus and
    /// gets it back, unless a `blur` handler moved it elsewhere. A call from
    /// that handler changes nothing: it returns `false`, or
    /// [`DomUpdateError::Busy`] where the tree holds the composition. Release
    /// any `tree()` read guard before calling.
    ///
    /// An error from the browser on the way is returned with the composition
    /// already closed.
    pub fn confirm_text_composition(&self, id: NodeId) -> Result<bool, DomUpdateError> {
        self.close_composition(id, true)
    }

    /// As [`confirm_text_composition`](Self::confirm_text_composition), but
    /// drop the composing text, as [`AppTree::cancel_text_composition`] does.
    pub fn cancel_text_composition(&self, id: NodeId) -> Result<bool, DomUpdateError> {
        self.close_composition(id, false)
    }

    /// Whether a mounted control composes. It takes the ids of
    /// [`confirm_text_composition`](Self::confirm_text_composition), and also
    /// answers for controls whose composition [`AppTree::is_composing`] cannot
    /// see: those that the mount rendered itself, not rows built later by a
    /// windowed collection. `false` while the tree is borrowed for a write,
    /// and once a close of the control has begun.
    pub fn is_composing(&self, id: NodeId) -> bool {
        match self.composer(id) {
            Some(composer) => composer.is_composing(),
            None => self
                .owner
                .try_borrow()
                .is_ok_and(|tree| tree.is_composing(id)),
        }
    }

    fn composer(&self, id: NodeId) -> Option<Rc<dyn Composer>> {
        let targets = self.dom.targets.borrow();
        targets.composers.get(&id).and_then(Weak::upgrade)
    }

    fn close_composition(&self, id: NodeId, confirm: bool) -> Result<bool, DomUpdateError> {
        let tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        if let Some(composer) = self.composer(id) {
            drop(tree);
            return composer.close(confirm).map_err(DomUpdateError::Dom);
        }
        let editor = {
            let targets = self.dom.targets.borrow();
            let element = targets.nodes.get(&id);
            match &node.kind {
                NodeKind::TextField(_) => {
                    check_unprojected(&tree, id)?;
                    let native = targets
                        .text_fields
                        .get(&id)
                        .ok_or(DomUpdateError::UnsupportedScope(id))?;
                    let input = element.ok_or(DomUpdateError::StaleBinding(id))?;
                    NativeEditor::Input(input.clone().unchecked_into(), Rc::clone(native))
                }
                NodeKind::Custom { type_name, .. } if type_name == "textarea" => {
                    let area = element
                        .and_then(|element| element.dyn_ref::<web_sys::HtmlTextAreaElement>())
                        .ok_or(DomUpdateError::StaleBinding(id))?;
                    NativeEditor::Area(area.clone())
                }
                // A disabled one has no listeners, so nothing composes.
                NodeKind::Custom { type_name, props }
                    if (type_name == "input_otp"
                        || type_name == mikui_core::components::combobox::TYPE_NAME)
                        && props["disabled"] == true =>
                {
                    return Ok(false);
                }
                _ => return Err(DomUpdateError::UnsupportedScope(id)),
            }
        };
        close_tree_composition(&self.owner, tree, id, &editor, confirm).map_err(DomUpdateError::Dom)
    }

    /// Reconcile one mounted leaf Checkbox's checked, mixed and disabled state.
    ///
    /// Pass its complete Custom props object (e.g. cloned from `tree()`). Only
    /// boolean `checked`, `indeterminate` and `disabled` may differ. The HTML
    /// id, actions, extra props, class and shape retain their original contract.
    /// Ancestors may be the Root, ordinary Views and non-windowed ScrollAreas.
    /// Custom siblings other than Checkbox and ToastViewport are treated as
    /// potential projections.
    /// Original bindings validate even for equal state.
    ///
    /// An enclosing disabled Field or FieldSet keeps the input disabled.
    /// Host updates preserve the native input and label association and do not
    /// dispatch change callbacks. Disabling a focused input follows native
    /// focus behavior. Runtime revisions commit after successful DOM writes.
    /// Equal state is quiet. Pending dirtiness and epoch are never acknowledged.
    /// Release any `tree()` read guard before calling.
    pub fn set_checkbox_props(
        &self,
        id: NodeId,
        props: &serde_json::Value,
    ) -> Result<bool, DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let (input, native) = self.dom.check_checkbox_binding(&tree, id)?;
        let NodeKind::Custom { props: old, .. } = &tree.get(id).unwrap().kind else {
            unreachable!()
        };
        if CHECKBOX_STATE
            .iter()
            .any(|key| !props.get(key).is_some_and(serde_json::Value::is_boolean))
            || !same_fixed_checkbox_props(props, old)
        {
            return Err(DomUpdateError::UnsupportedCheckboxProps);
        }
        let mut effective;
        let props = if tree.inherits_disabled(id) && props["disabled"] == false {
            effective = props.clone();
            effective["disabled"] = true.into();
            &effective
        } else {
            props
        };
        if props == old {
            return Ok(false);
        }
        let field_events = crate::render::TextFieldEventGuard::new(&self.owner);
        native
            .apply_checkbox_props(&input, props)
            .inspect_err(|_| {
                if field_events.has_events() {
                    // A disabled setter can move focus before rejecting the
                    // write. Keep final native focus without replaying edits.
                    let roots = shadow_ancestry(&input);
                    let active = active_element(&self.dom.document, &roots);
                    self.dom
                        .reconcile_text_field_focus(&mut tree, active.as_ref());
                }
            })
            .map_err(DomUpdateError::Dom)?;
        let changed = tree.set_custom_props(id, props);
        field_events.commit(&mut tree);
        drop(tree);
        crate::render::fire_action_reports(&self.owner);
        Ok(changed)
    }

    /// Run the view of one mounted [`Combobox`] again: `next` is what it
    /// returns now. The page runs no views by itself.
    ///
    /// The tree is compared as a view run compares it, so the typed text, the
    /// choice and an open list stay, and the handlers are those of `next`. The
    /// input stays in place with its focus and selection. Options that differ
    /// are replaced, so a press that began on an old one chooses nothing. A
    /// disabled or hidden Combobox closes its list. A composition goes on, and
    /// a cancel gives back its start with each choice on the same option. A
    /// change between the plain, nova and popup appearances moves the input; a
    /// browser without `Element.moveBefore` then loses its focus, which ends a
    /// composition and closes the list. A change to or from the popup
    /// appearance also replaces its button.
    /// Release any `tree()` guard before calling.
    ///
    /// [`Combobox`]: mikui_core::components::Combobox
    pub fn update_combobox(
        &self,
        id: NodeId,
        next: mikui_core::components::Combobox,
    ) -> Result<(), DomUpdateError> {
        let spare = mikui_core::components::Mikui::new()
            .child(next)
            .into_parts()
            .0;
        let spare_node = spare.get(spare.root()).unwrap().children[0];
        // Declared before the borrow, so that old handlers are dropped after it.
        let mut retired = Retired::default();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let projection = (self.dom.targets.borrow().comboboxes.get(&id))
            .and_then(Weak::upgrade)
            .filter(|projection| self.root().contains(Some(projection.root())))
            .ok_or(DomUpdateError::StaleBinding(id))?;
        let old = combobox::options(&tree, id).ok_or(DomUpdateError::UnsupportedScope(id))?;
        projection.before_run(&tree);
        reconcile_node(&mut tree, id, spare, spare_node, &mut retired)
            .map_err(|_| DomUpdateError::UnsupportedScope(id))?;
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let NodeKind::Custom { props, .. } = &node.kind else {
            return Err(DomUpdateError::UnsupportedScope(id));
        };
        let mut snapshot =
            combobox::Snapshot::from_props(props).ok_or(DomUpdateError::UnsupportedScope(id))?;
        let hidden = projection.is_hidden(&tree);
        if snapshot.model.is_open() && (snapshot.disabled || hidden) {
            // Disabled nodes reject all interactions, including Dismiss.
            let mut closed = props.clone();
            closed["open"] = false.into();
            tree.set_custom_props(id, &closed);
            snapshot.model.close();
        }
        projection.follow_run(&old, &tree);
        let class = tree.get(id).map_or("", |node| node.class.raw()).to_owned();
        drop(tree);
        projection
            .update(&self.dom.document, &snapshot, &class)
            .map_err(DomUpdateError::Dom)?;
        let tree = self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?;
        crate::render::project_common(&tree, id, projection.root()).map_err(DomUpdateError::Dom)?;
        drop(tree);
        crate::render::fire_action_reports(&self.owner);
        Ok(())
    }

    /// Set the value of one thumb of a mounted `Slider`, `RangeSlider` or
    /// `ControlledProgress`, as [`slider::set_value`] does, and show it.
    /// `thumb` is one of [`slider::read`]'s. Release any `tree()` guard before
    /// calling.
    ///
    /// [`slider::set_value`]: mikui_core::components::slider::set_value
    /// [`slider::read`]: mikui_core::components::slider::read
    pub fn set_slider_value(&self, thumb: NodeId, value: f32) -> Result<(), DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        self.dom.check_surface(tree.root())?;
        let owner = slider_owner(&tree, thumb).ok_or(DomUpdateError::UnsupportedScope(thumb))?;
        // A disabled one stays as it is. A value that snaps to the present one
        // is only set: the event would take it as a step.
        if slider::snaps_to_present(&tree, thumb, value) {
            slider::set_value(&mut tree, thumb, value);
        } else {
            ViewInput::dispatch(&mut tree, owner, ViewEvent::Value(thumb, value), 0.);
        }
        drop(tree);
        self.sync_view(owner)
    }

    /// Run the view of a mounted `Tabs` again. What a user chose and typed is
    /// kept, as the tree keeps it, and so is the focus. `id` is the node the
    /// component lowered to. A trigger or panel whose content changed is made
    /// anew, and a custom renderer in it must be built in. Release any
    /// `tree()` guard before calling.
    pub fn update_tabs(
        &self,
        id: NodeId,
        next: mikui_core::components::Tabs,
    ) -> Result<(), DomUpdateError> {
        use crate::render::tabs;
        use mikui_core::components::tabs::{part, TabsPart};
        let spare = mikui_core::components::Mikui::new()
            .child(next)
            .into_parts()
            .0;
        let spare_node = spare.get(spare.root()).unwrap().children[0];
        // Declared before the borrow, so that old handlers are dropped after it.
        let mut retired = Retired::default();
        let subtree = |tree: &AppTree| {
            let mut found = HashSet::new();
            let mut pending = vec![id];
            while let Some(id) = pending.pop() {
                if let Some(node) = tree.get(id) {
                    found.insert(id);
                    pending.extend(&node.children);
                }
            }
            found
        };
        let element = self.dom.targets.borrow().nodes.get(&id).cloned();
        let element = element
            .filter(|element| self.root().contains(Some(element)))
            .ok_or(DomUpdateError::StaleBinding(id))?;
        let (shown, old) = {
            let mut tree = self
                .owner
                .try_borrow_mut()
                .map_err(|_| DomUpdateError::Busy)?;
            self.dom.check_surface(tree.root())?;
            if part(&tree, id) != Some(TabsPart::Root) {
                return Err(DomUpdateError::UnsupportedScope(id));
            }
            let shown =
                tabs::shown(&tree, id, &element).ok_or(DomUpdateError::UnsupportedScope(id))?;
            let old = subtree(&tree);
            reconcile_node(&mut tree, id, spare, spare_node, &mut retired)
                .map_err(|_| DomUpdateError::UnsupportedScope(id))?;
            (shown, old)
        };
        let stale = tabs::stale(
            &*self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?,
            id,
            &element,
            &shown,
        );
        for element in &stale {
            element.remove();
            crate::render::dispose_windowed_collections(element);
        }
        let tree = self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?;
        let (followed, made) = capture_targets(&self.owner, true, || {
            tabs::follow(&tree, id, &element, &self.owner, &shown)
        });
        followed.map_err(DomUpdateError::Dom)?;
        let kept = subtree(&tree);
        let mut targets = self.dom.targets.borrow_mut();
        for id in old.difference(&kept) {
            targets.nodes.remove(id);
            targets.text.remove(id);
            targets.buttons.remove(id);
            targets.text_fields.remove(id);
            targets.composers.remove(id);
            targets.checkboxes.remove(id);
            targets.toasts.remove(id);
            targets.comboboxes.remove(id);
        }
        targets.nodes.extend(made.nodes);
        targets.text.extend(made.text);
        targets.buttons.extend(made.buttons);
        targets.text_fields.extend(made.text_fields);
        targets.composers.extend(made.composers);
        targets.checkboxes.extend(made.checkboxes);
        targets.toasts.extend(made.toasts);
        targets.comboboxes.extend(made.comboboxes);
        drop(targets);
        // A new checkbox finds this mount through its owner.
        if let Some(binding) = made.checkbox_owner {
            let _ = binding.0.set(Rc::downgrade(&self.dom));
        }
        drop(tree);
        crate::render::refresh_selects(&self.owner);
        Ok(())
    }

    /// Run the view of a mounted `Slider` or `RangeSlider` again. What a user
    /// did is kept, as are the focus and a drag in progress. `id` is the node
    /// the component lowered to. Nothing but its thumbs can be added or
    /// removed, and one inside a `Field` is not supported. Release any
    /// `tree()` guard before calling.
    pub fn update_slider(
        &self,
        id: NodeId,
        next: impl mikui_core::components::Component + 'static,
    ) -> Result<(), DomUpdateError> {
        let spare = mikui_core::components::Mikui::new()
            .child(next)
            .into_parts()
            .0;
        let spare_node = spare.get(spare.root()).unwrap().children[0];
        // Declared before the borrow, so that old handlers are dropped after it.
        let mut retired = Retired::default();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        self.dom.check_surface(tree.root())?;
        let same = slider_owner(&tree, id) == Some(id)
            && slider_shape(&tree, id) == slider_shape(&spare, spare_node);
        if !same {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        reconcile_node(&mut tree, id, spare, spare_node, &mut retired)
            .map_err(|_| DomUpdateError::UnsupportedScope(id))?;
        drop(tree);
        self.sync_view(id)?;
        // The view's own texts and names, which its input does not write.
        let tree = self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?;
        let element = self.dom.targets.borrow().nodes.get(&id).cloned();
        let mut pending: Vec<_> = element.map(|element| (id, element)).into_iter().collect();
        while let Some((id, element)) = pending.pop() {
            let Some(node) = tree.get(id) else { continue };
            crate::render::project_common(&tree, id, &element).map_err(DomUpdateError::Dom)?;
            if let NodeKind::Text(text) = &node.kind {
                if element.text_content().as_deref() != Some(&text.content) {
                    element.set_text_content(Some(&text.content));
                }
            }
            let children = element.children();
            for (index, &child) in node.children.iter().enumerate() {
                pending.extend(children.item(index as u32).map(|element| (child, element)));
            }
        }
        Ok(())
    }

    fn sync_view(&self, owner: NodeId) -> Result<(), DomUpdateError> {
        let element = self.dom.targets.borrow().nodes.get(&owner).cloned();
        let element = element.ok_or(DomUpdateError::StaleBinding(owner))?;
        let event = web_sys::Event::new(crate::render::SYNC).map_err(DomUpdateError::Dom)?;
        element
            .dispatch_event(&event)
            .map_err(DomUpdateError::Dom)?;
        Ok(())
    }

    /// Change [`Select::align_item_with_trigger`] of one mounted Select, which
    /// keeps its choice. The next time its list opens it is placed accordingly.
    /// Returns `false` for an equal value. Release any `tree()` guard before
    /// calling.
    ///
    /// [`Select::align_item_with_trigger`]: mikui_core::components::Select::align_item_with_trigger
    pub fn set_select_align_item(&self, id: NodeId, align: bool) -> Result<bool, DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        self.dom.check_surface(tree.root())?;
        mikui_core::components::select::set_align_item_with_trigger(&mut tree, id, align)
            .ok_or(DomUpdateError::UnsupportedScope(id))
    }

    fn check_property_path(&self, tree: &AppTree, target: NodeId) -> Result<(), DomUpdateError> {
        self.dom.check_surface(tree.root())?;
        let targets = self.dom.targets.borrow();
        let mut current = Some(target);
        while let Some(id) = current {
            let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
            if id != target
                && !matches!(
                    &node.kind,
                    NodeKind::Root
                        | NodeKind::View(mikui_runtime::ViewProps {
                            aspect_ratio: None,
                            ..
                        })
                )
            {
                return Err(DomUpdateError::UnsupportedScope(id));
            }
            // Custom siblings can manage a following content View's hidden
            // state, ARIA and events. Do not patch inside those projections.
            if node.children.iter().any(|child| {
                matches!(
                    tree.get(*child).map(|node| &node.kind),
                    Some(NodeKind::Custom { .. })
                )
            }) {
                return Err(DomUpdateError::UnsupportedScope(id));
            }
            let element = targets
                .nodes
                .get(&id)
                .filter(|element| {
                    self.dom.wrapper.is_connected() && self.dom.wrapper.contains(Some(element))
                })
                .ok_or(DomUpdateError::StaleBinding(id))?;
            if node
                .parent
                .is_some_and(|parent| !is_child(element, &targets, parent))
            {
                return Err(DomUpdateError::StaleBinding(id));
            }
            if id != target {
                self.dom.check_child_bindings(tree, id, element)?;
            }
            current = node.parent;
        }
        Ok(())
    }

    /// Insert one newly built ordinary subtree before a direct child, or
    /// append with `None`. Uses the normal component lowering and DOM builder.
    ///
    /// The closed set is ordinary View, plain leaf Text (including Label),
    /// leaf Button and leaf TextField, up to 256 nodes and 32 levels. Form
    /// scopes and components with retained view projections belong to the
    /// initial mount. Other shapes return `UnsupportedInsertion`.
    /// Parent/anchor generations, the
    /// original mount surface and all live scope bindings validate first.
    /// No surviving element moves. Failed construction/attachment leaves the
    /// tree, keys, targets, registrations and listener ownership unchanged.
    /// Host scripts that themselves mutate existing DOM are outside rollback.
    /// Release any `tree()` read guard before calling.
    pub fn insert_child(
        &self,
        parent: NodeId,
        before: Option<NodeId>,
        child: impl mikui_core::components::Component + 'static,
    ) -> Result<NodeId, DomUpdateError> {
        self.insert_child_checked(parent, before, child, None)
    }

    fn insert_child_checked(
        &self,
        parent: NodeId,
        before: Option<NodeId>,
        child: impl mikui_core::components::Component + 'static,
        bound: Option<&HashSet<NodeId>>,
    ) -> Result<NodeId, DomUpdateError> {
        // Lower before borrowing the live owner. Unknown nested builders and
        // rejected payload destructors may call application code on drop.
        let mut source = AppTree::new();
        let source_root = source.root();
        let source_id = mikui_core::components::LoweringRegistry::with_defaults()
            .lower_boxed(Box::new(child), &mut source, source_root)
            .map_err(|_| DomUpdateError::UnsupportedInsertion)?;
        check_insertion(&source, source_id)?;
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        self.preflight(&tree, parent)?;
        if bound.is_some_and(|bound| {
            tree.get(parent)
                .unwrap()
                .children
                .iter()
                .any(|id| !bound.contains(id))
        }) {
            return Err(DomUpdateError::InvalidKeys);
        }
        if let Some(before) = before {
            let anchor = tree
                .get(before)
                .ok_or(DomUpdateError::MissingNode(before))?;
            if anchor.parent != Some(parent) {
                return Err(DomUpdateError::InvalidKeys);
            }
        }
        let parent_element = children_holder(&self.dom.targets.borrow().nodes[&parent]);
        let anchor = before.map(|id| self.dom.targets.borrow().nodes[&id].clone());
        let selection = SelectionEndpoints::capture(&parent_element)?;
        let field_events = crate::render::TextFieldEventGuard::new(&self.owner);
        let mut rendered = None;
        let mut new_targets = DomTargets::default();
        let (result, retired) = tree.edit_nodes(|draft| {
            let id = copy_insertion(&source, source_id, draft, parent, None);
            if let Some(before) = before {
                let mut order = draft.get(parent).unwrap().children.clone();
                order.pop();
                let at = order.iter().position(|id| *id == before).unwrap();
                order.insert(at, id);
                draft.reorder_children(parent, &order);
            }
            let (element, targets) = capture_targets(&self.owner, true, || {
                crate::render::render_ordinary_child(draft, id, &self.dom.document, &self.owner)
            });
            let element = element.map_err(DomUpdateError::Dom)?;
            rendered = Some(element.clone());
            parent_element
                .insert_before(&element, anchor.as_ref().map(AsRef::as_ref))
                .map_err(DomUpdateError::Dom)?;
            // Host code can synchronously focus/edit fields during native
            // attachment. Restoring an older document Selection would also
            // overwrite Chrome's newer native input selection/direction.
            if let Some(selection) = selection.filter(|_| !field_events.has_events()) {
                selection.restore()?;
            }
            new_targets = targets;
            Ok(id)
        });
        if result.is_ok() {
            let mut targets = self.dom.targets.borrow_mut();
            targets.nodes.extend(new_targets.nodes);
            targets.text.extend(new_targets.text);
            targets.buttons.extend(new_targets.buttons);
            targets.text_fields.extend(new_targets.text_fields);
            field_events.commit(&mut tree);
        } else {
            // End the event queue before releasing the mutation guard, so
            // failed IDs can never target later reuse of an allocation slot.
            drop(field_events);
            if let Some(element) = &rendered {
                element.remove();
            }
        }
        drop(tree);
        if result.is_err() {
            if let Some(element) = rendered {
                crate::render::dispose_windowed_collections(&element);
            }
        }
        // Retired actions and source builders can own reentrant destructors.
        drop(retired);
        drop(source);
        if result.is_ok() {
            crate::render::fire_action_reports(&self.owner);
        }
        result
    }

    /// Remove one direct child and its supported ordinary subtree.
    ///
    /// Checks the same Root/View scope and exact bindings as reorder, before
    /// any writes. Missing IDs, non-children and unsupported subtrees reject
    /// atomically. An action shared with a surviving Button also rejects:
    /// runtime removal unregisters each removed Button's action.
    /// Surviving nodes, native state and listeners stay in place. Removed
    /// descendants lose their registrations, listeners and target bindings.
    /// Pending dirtiness and the processing epoch are never acknowledged.
    pub fn remove_child(&self, parent: NodeId, child: NodeId) -> Result<(), DomUpdateError> {
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        tree.get(parent)
            .ok_or(DomUpdateError::MissingNode(parent))?;
        let node = tree.get(child).ok_or(DomUpdateError::MissingNode(child))?;
        if node.parent != Some(parent) {
            return Err(DomUpdateError::InvalidKeys);
        }
        self.preflight(&tree, parent)?;
        let mut removed = HashSet::new();
        let mut pending = vec![child];
        let mut actions = HashSet::new();
        while let Some(id) = pending.pop() {
            removed.insert(id);
            let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
            pending.extend_from_slice(&node.children);
            let targets = self.dom.targets.borrow();
            let element = &targets.nodes[&id];
            match &node.kind {
                NodeKind::Text(text) => check_plain_payload(element, &text.content, id)?,
                NodeKind::Button(props) => {
                    check_plain_payload(element, &props.label, id)?;
                    actions.extend(props.on_press);
                }
                NodeKind::TextField(_) if element.child_nodes().length() != 0 => {
                    return Err(DomUpdateError::StaleBinding(id));
                }
                _ => {}
            }
        }
        for node in tree.nodes().filter(|node| !removed.contains(&node.id)) {
            if let NodeKind::Button(props) = &node.kind {
                if let Some(action) = props.on_press.filter(|action| actions.contains(action)) {
                    return Err(DomUpdateError::SharedAction(action));
                }
            }
        }
        // Keep application payload destructors out of the tree borrow. The
        // active dispatch already holds its own clone when removing itself.
        let field_actions = removed.iter().filter_map(|&id| tree.text_change_action(id));
        let keep_actions: Vec<_> = actions
            .iter()
            .copied()
            .chain(field_actions)
            .filter_map(|id| tree.actions().get(id).cloned())
            .collect();
        let element = self.dom.targets.borrow().nodes[&child].clone();
        let parent_element = children_holder(&self.dom.targets.borrow().nodes[&parent]);
        // Controls keep association lists such as aria-describedby by element
        // id. Capture the retiring ids and the nearest Field before removal.
        let retiring = element_ids(&element)?;
        let field = parent_element
            .closest("[data-slot=field]")
            .map_err(DomUpdateError::Dom)?;
        let field_events = crate::render::TextFieldEventGuard::new(&self.owner);
        parent_element
            .remove_child(&element)
            .map_err(DomUpdateError::Dom)?;
        tree.remove_node(child);
        field_events.commit(&mut tree);
        let mut targets = self.dom.targets.borrow_mut();
        for id in removed {
            targets.nodes.remove(&id);
            targets.text.remove(&id);
            targets.buttons.remove(&id);
            targets.text_fields.remove(&id);
            targets.composers.remove(&id);
        }
        drop(targets);
        drop(tree);
        crate::render::dispose_windowed_collections(&element);
        drop(keep_actions);
        // The tree and bindings are settled. Drop references to ids that left
        // the document while keeping help and other surviving references.
        let cleanup = match field {
            Some(field) => drop_retired_references(&field, &retiring),
            None => Ok(()),
        };
        crate::render::fire_action_reports(&self.owner);
        cleanup
    }

    /// Replace a mounted Field's validation messages in place, or clear them
    /// with an empty list. Returns `false` when nothing changed.
    ///
    /// The tree changes through [`mikui_core::components::field::set_field_errors`],
    /// the path native and Console apps call on their own tree. This adds the
    /// DOM projection: the alert and message elements, the label colour, and
    /// `aria-invalid`, `data-invalid` and `aria-describedby` on the control,
    /// which keeps its element, focus, selection and listeners. Ids that
    /// callers or other components added to `aria-describedby` are kept.
    ///
    /// Supports a Field whose ancestors are ordinary Views and whose control
    /// is a TextField, Checkbox, Textarea, Select, RadioGroup or Slider. Bindings are
    /// checked before any write. Release any `tree()` guard before calling.
    pub fn set_field_errors(
        &self,
        field: NodeId,
        errors: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<bool, DomUpdateError> {
        use mikui_core::components::field::{field_part, set_field_errors};
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        let content = match tree.field_slot(field) {
            Some(FieldSlot::Field { .. }) => field_part(&tree, field, FieldSlot::Content),
            _ => None,
        }
        .ok_or(DomUpdateError::UnsupportedScope(field))?;
        let error = field_part(&tree, field, FieldSlot::Error);
        self.dom.check_field_path(&tree, content, error)?;
        let (field_element, content_element, error_element) = {
            let targets = self.dom.targets.borrow();
            let get = |id: NodeId| {
                targets
                    .nodes
                    .get(&id)
                    .cloned()
                    .ok_or(DomUpdateError::StaleBinding(id))
            };
            (get(field)?, get(content)?, error.map(get).transpose()?)
        };

        // Everything fallible happens inside the staged edit: rendering, the
        // DOM writes (with an undo log) and the attribute sync. A failure
        // restores the DOM and discards the draft, so the tree and the target
        // bindings never run ahead of the document and an identical retry
        // starts from the original state.
        let (result, retired) = tree.edit_nodes(|draft| {
            let Some(update) = set_field_errors(draft, field, errors)
                .map_err(|_| DomUpdateError::UnsupportedScope(field))?
            else {
                return Ok(None);
            };
            let mut rendered = Vec::new();
            let mut new_targets = DomTargets::default();
            for root in &update.attached {
                let (element, targets) = capture_targets(&self.owner, true, || {
                    crate::render::render_ordinary_child(
                        draft,
                        *root,
                        &self.dom.document,
                        &self.owner,
                    )
                });
                rendered.push(element.map_err(DomUpdateError::Dom)?);
                new_targets.nodes.extend(targets.nodes);
                new_targets.text.extend(targets.text);
                new_targets.buttons.extend(targets.buttons);
                new_targets.text_fields.extend(targets.text_fields);
            }
            let parent = match update.attached_to {
                Some(parent) if parent == content => Some(&content_element),
                Some(_) => error_element.as_ref(),
                None => None,
            };
            let mut writes = FieldWrites::default();
            let targets = self.dom.targets.borrow();
            match write_field_update(
                &targets,
                draft,
                &update,
                &field_element,
                parent,
                &rendered,
                &mut writes,
            ) {
                Ok(removed) => Ok(Some((update, new_targets, removed))),
                Err(error) => {
                    writes.undo();
                    Err(error)
                }
            }
        });
        let (update, new_targets, removed) = match result {
            Ok(Some(done)) => done,
            other => {
                drop(tree);
                drop(retired);
                return other.map(|_| false);
            }
        };
        {
            let mut targets = self.dom.targets.borrow_mut();
            for id in &update.removed {
                targets.nodes.remove(id);
                targets.text.remove(id);
                targets.buttons.remove(id);
                targets.text_fields.remove(id);
            }
            targets.nodes.extend(new_targets.nodes);
            targets.text.extend(new_targets.text);
            targets.buttons.extend(new_targets.buttons);
            targets.text_fields.extend(new_targets.text_fields);
        }
        // The control can stand beside the content.
        let slider = slider_owner(&tree, update.control);
        drop(tree);
        drop(retired);
        for element in &removed {
            crate::render::dispose_windowed_collections(element);
        }
        // Each thumb of a Slider has an input, which its view writes.
        if let Some(owner) = slider {
            self.sync_view(owner)?;
        }
        crate::render::refresh_selects(&self.owner);
        Ok(true)
    }

    /// Identify the supported same-parent level after checking the entire
    /// scope and its creation-time DOM bindings. Only ordinary Views, plain
    /// leaf Text, leaf Button and leaf TextField subtrees are supported.
    pub fn reorder_level(&self, parent: NodeId) -> Result<DomReorderLevel, DomUpdateError> {
        let tree = self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?;
        self.preflight(&tree, parent)
    }

    /// Bind application keys once to every current child. Duplicate keys,
    /// duplicate IDs, missing children and foreign IDs are rejected.
    pub fn keyed_children<K: Eq + Hash + Clone>(
        &self,
        parent: NodeId,
        keys: &[(K, NodeId)],
    ) -> Result<DomKeyedChildren<'_, K>, DomUpdateError> {
        let tree = self.owner.try_borrow().map_err(|_| DomUpdateError::Busy)?;
        self.preflight(&tree, parent)?;
        let order: Vec<_> = keys.iter().map(|(_, id)| *id).collect();
        validate_order(&tree, parent, &order)?;
        let bindings: HashMap<_, _> = keys.iter().cloned().collect();
        if bindings.len() != keys.len() {
            return Err(DomUpdateError::InvalidKeys);
        }
        Ok(DomKeyedChildren {
            mount: self,
            parent,
            bindings,
        })
    }

    /// Permute all current children using their full generational IDs as keys.
    /// Use `keyed_children` to associate application keys once. Preflights
    /// every ID, supported subtree and exact DOM binding before any change.
    /// Equal order returns false without DOM writes or revision changes.
    /// Requires native state-preserving `Element.moveBefore`; there is no
    /// remove/reinsert fallback. Pending dirtiness is never acknowledged.
    pub fn reorder_children(
        &self,
        parent: NodeId,
        order: &[NodeId],
    ) -> Result<bool, DomUpdateError> {
        let targets = self.dom.targets.borrow();
        let mut tree = self
            .owner
            .try_borrow_mut()
            .map_err(|_| DomUpdateError::Busy)?;
        validate_order(&tree, parent, order)?;
        self.preflight(&tree, parent)?;
        let current = &tree
            .get(parent)
            .ok_or(DomUpdateError::MissingNode(parent))?
            .children;
        let old: Vec<_> = current.iter().map(|id| (*id, *id)).collect();
        let ops = diff_keyed(&old, order, |_, _| false);
        if ops.is_empty() {
            return Ok(false);
        }
        let element = &targets.nodes[&parent];
        let mover = js_sys::Reflect::get(element, &JsValue::from_str("moveBefore"))
            .map_err(DomUpdateError::Dom)?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| DomUpdateError::MoveBeforeUnavailable)?;
        let selection = SelectionEndpoints::capture(element)?;
        // The diff's LIS leaves a stable backbone. Apply moved nodes from
        // right to left, referencing the next final child (already placed).
        let null = JsValue::NULL;
        for op in ops.iter().rev() {
            if let DiffOp::Move { node, at, .. } = op {
                let before = order
                    .get(at + 1)
                    .map(|id| targets.nodes[id].as_ref())
                    .unwrap_or(&null);
                mover
                    .call2(element, &targets.nodes[node], before)
                    .map_err(DomUpdateError::Dom)?;
            }
        }
        let changed = tree.reorder_children(parent, order);
        if let Some(selection) = selection {
            selection.restore()?;
        }
        Ok(changed)
    }

    fn preflight(&self, tree: &AppTree, parent: NodeId) -> Result<DomReorderLevel, DomUpdateError> {
        self.dom.check_surface(tree.root())?;
        check_unprojected(tree, parent)?;
        // Only structural edits to the wrapper itself can break its single-child contract.
        if tree
            .presentation::<mikui_runtime::view_geometry::FollowChildVisibility>(parent)
            .is_some()
        {
            return Err(DomUpdateError::UnsupportedScope(parent));
        }
        let targets = self.dom.targets.borrow();
        let node = tree
            .get(parent)
            .ok_or(DomUpdateError::MissingNode(parent))?;
        let level = match &node.kind {
            NodeKind::Root => DomReorderLevel::Root,
            NodeKind::View(props) if props.aspect_ratio.is_none() => DomReorderLevel::View,
            _ => return Err(DomUpdateError::UnsupportedScope(parent)),
        };
        // A View projected by a component (or beside a component's trigger)
        // is not an ordinary independent list. Reject its ancestor context.
        let mut ancestor = node.parent;
        while let Some(id) = ancestor {
            let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
            if !matches!(
                &node.kind,
                NodeKind::Root
                    | NodeKind::View(mikui_runtime::ViewProps {
                        aspect_ratio: None,
                        ..
                    })
            ) || node.children.iter().any(|id| {
                matches!(
                    tree.get(*id).map(|n| &n.kind),
                    Some(NodeKind::Custom { .. })
                )
            }) {
                return Err(DomUpdateError::UnsupportedScope(id));
            }
            let element = targets
                .nodes
                .get(&id)
                .ok_or(DomUpdateError::StaleBinding(id))?;
            let descendant = targets
                .nodes
                .get(&parent)
                .ok_or(DomUpdateError::StaleBinding(parent))?;
            if node
                .parent
                .is_some_and(|parent| !is_child(element, &targets, parent))
                || !self.dom.wrapper.contains(Some(element))
                || !element.contains(Some(descendant))
            {
                return Err(DomUpdateError::StaleBinding(id));
            }
            self.dom.check_child_bindings(tree, id, element)?;
            ancestor = node.parent;
        }
        self.check_subtree(tree, parent)?;
        Ok(level)
    }

    fn check_subtree(&self, tree: &AppTree, id: NodeId) -> Result<(), DomUpdateError> {
        let targets = self.dom.targets.borrow();
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let supported = match &node.kind {
            NodeKind::Root => id == tree.root(),
            NodeKind::View(props) => props.aspect_ratio.is_none(),
            NodeKind::Text(_) => node.children.is_empty() && tree.rich_text(id).is_none(),
            NodeKind::Button(_) | NodeKind::TextField(_) => node.children.is_empty(),
            _ => false,
        };
        if !supported {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        let element = targets
            .nodes
            .get(&id)
            .filter(|element| {
                self.dom.wrapper.is_connected() && self.dom.wrapper.contains(Some(element))
            })
            .ok_or(DomUpdateError::StaleBinding(id))?;
        if let Some(parent) = node.parent {
            if !is_child(element, &targets, parent) {
                return Err(DomUpdateError::StaleBinding(id));
            }
        }
        // Check full childNodes, including injected text/comments. Leaf text
        // payload is renderer-owned; containers must match bindings exactly.
        if matches!(node.kind, NodeKind::Root | NodeKind::View(_)) {
            self.dom.check_child_bindings(tree, id, element)?;
            for child in &node.children {
                self.check_subtree(tree, *child)?;
            }
        } else {
            match &node.kind {
                NodeKind::Text(text) => check_plain_payload(element, &text.content, id)?,
                NodeKind::Button(props) => check_plain_payload(element, &props.label, id)?,
                NodeKind::TextField(_) if element.child_nodes().length() != 0 => {
                    return Err(DomUpdateError::StaleBinding(id));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub(crate) fn persist(mut self) {
        // render_tree's ordinary render scope owns the wrapper/listeners for
        // run() callers, just as before the retained handle was introduced.
        self.dispose_on_drop = false;
    }
}

impl Drop for DomMount {
    fn drop(&mut self) {
        if self.dispose_on_drop {
            crate::render::dispose_windowed_collections(&self.dom.wrapper);
            self.dom.wrapper.remove();
            // A blur handler may have mounted inside the departing wrapper.
            crate::render::dispose_windowed_collections(&self.dom.wrapper);
        }
    }
}

impl DomBindings {
    fn check_surface(&self, root: NodeId) -> Result<(), DomUpdateError> {
        if !self.surface.is_connected()
            || self.wrapper.parent_element().as_ref() != Some(&self.surface)
            || self.wrapper.owner_document().as_ref() != Some(&self.document)
        {
            return Err(DomUpdateError::StaleBinding(root));
        }
        Ok(())
    }

    fn check_button_binding(
        &self,
        tree: &AppTree,
        id: NodeId,
        props: &mikui_runtime::ButtonProps,
    ) -> Result<HtmlButtonElement, DomUpdateError> {
        let targets = self.targets.borrow();
        if !targets.buttons.contains(&id) || !tree.get(id).unwrap().children.is_empty() {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        let button = targets
            .nodes
            .get(&id)
            .and_then(|element| element.dyn_ref::<HtmlButtonElement>())
            .filter(|button| {
                button.type_() == crate::render::button_type(tree, id)
                    && button.disabled() == props.disabled
            })
            .ok_or(DomUpdateError::StaleBinding(id))?;
        check_plain_payload(button, &props.label, id)?;
        self.check_native_control_path(tree, id)?;
        Ok(button.clone())
    }

    fn check_checkbox_binding(
        &self,
        tree: &AppTree,
        id: NodeId,
    ) -> Result<(HtmlInputElement, Rc<NativeCheckbox>), DomUpdateError> {
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let targets = self
            .targets
            .try_borrow()
            .map_err(|_| DomUpdateError::Busy)?;
        let target = targets
            .checkboxes
            .get(&id)
            .ok_or(DomUpdateError::UnsupportedScope(id))?;
        if !matches!((&target.node.kind, &node.kind),
            (NodeKind::Custom { props: original, .. }, NodeKind::Custom { type_name, props })
            if type_name == "checkbox" && same_fixed_checkbox_props(original, props))
            || !node.children.is_empty()
            || node.class != target.node.class
            || node.transform != target.node.transform
        {
            return Err(DomUpdateError::UnsupportedScope(id));
        }
        if targets.nodes.get(&id) != Some(target.input.as_ref())
            || target.input.type_() != "checkbox"
            || target.input.child_nodes().length() != 0
        {
            return Err(DomUpdateError::StaleBinding(id));
        }
        self.check_native_control_path(tree, id)?;
        Ok((target.input.clone(), Rc::clone(&target.native)))
    }

    fn reconcile_text_field_focus(&self, tree: &mut AppTree, active: Option<&Element>) {
        let targets = self.targets.borrow();
        let focused = active.and_then(|element| {
            targets.nodes.iter().find_map(|(&id, target)| {
                (target == element
                    && tree
                        .get(id)
                        .is_some_and(|node| matches!(node.kind, NodeKind::TextField(_))))
                .then_some(id)
            })
        });
        if let Some(id) = focused {
            tree.focus_text_field(id);
        } else {
            tree.blur_text_field();
        }
    }

    fn check_text_field_binding(
        &self,
        tree: &AppTree,
        id: NodeId,
        props: &mikui_runtime::TextFieldProps,
    ) -> Result<(HtmlInputElement, Rc<NativeTextField>), DomUpdateError> {
        let targets = self.targets.borrow();
        let native = targets
            .text_fields
            .get(&id)
            .filter(|_| tree.get(id).unwrap().children.is_empty())
            .ok_or(DomUpdateError::UnsupportedScope(id))?;
        let input = targets
            .nodes
            .get(&id)
            .map(|element| element.unchecked_ref::<HtmlInputElement>())
            .ok_or(DomUpdateError::StaleBinding(id))?;
        let valid = || {
            Ok(native.is_text(input)?
                && native.read_attribute(input, "disabled")?.is_some() == props.disabled
                && native
                    .read_attribute(input, "placeholder")?
                    .unwrap_or_default()
                    == props.placeholder
                && input.child_nodes().length() == 0)
        };
        if !valid().map_err(DomUpdateError::Dom)? {
            return Err(DomUpdateError::StaleBinding(id));
        }
        self.check_native_control_path(tree, id)?;
        Ok((input.clone(), Rc::clone(native)))
    }

    /// Bindings from a Field's Content to the root. Unlike the generic scope
    /// rules, the Field's own control types may sit beside the messages: none
    /// of them manages a following sibling.
    fn check_field_path(
        &self,
        tree: &AppTree,
        content: NodeId,
        error: Option<NodeId>,
    ) -> Result<(), DomUpdateError> {
        self.check_surface(tree.root())?;
        let targets = self.targets.borrow();
        let mut current = content;
        loop {
            let node = tree
                .get(current)
                .ok_or(DomUpdateError::MissingNode(current))?;
            let ordinary = matches!(
                &node.kind,
                NodeKind::Root
                    | NodeKind::View(mikui_runtime::ViewProps {
                        aspect_ratio: None,
                        ..
                    })
            );
            let controls_only = node.children.iter().all(|child| {
                // Lowered field controls each have one registered DOM root,
                // even when a native control is inside a wrapper.
                tree.field_slot(*child) == Some(FieldSlot::Control)
                    || !matches!(
                        tree.get(*child).map(|node| &node.kind),
                        Some(NodeKind::Custom { type_name, .. })
                            if !matches!(
                                type_name.as_str(),
                                "checkbox" | "radio_group" | "select" | "textarea"
                            ) && type_name != ToastViewport::TYPE_NAME
                    )
            });
            if !ordinary || !controls_only {
                return Err(DomUpdateError::UnsupportedScope(current));
            }
            let element = targets
                .nodes
                .get(&current)
                .ok_or(DomUpdateError::StaleBinding(current))?;
            self.check_child_bindings(tree, current, element)?;
            let Some(parent) = node.parent else {
                if current != tree.root() || *element != self.wrapper {
                    return Err(DomUpdateError::StaleBinding(current));
                }
                break;
            };
            if !is_child(element, &targets, parent) {
                return Err(DomUpdateError::StaleBinding(current));
            }
            current = parent;
        }
        if let Some(error) = error {
            let element = targets
                .nodes
                .get(&error)
                .ok_or(DomUpdateError::StaleBinding(error))?;
            self.check_child_bindings(tree, error, element)?;
        }
        Ok(())
    }

    fn check_native_control_path(&self, tree: &AppTree, id: NodeId) -> Result<(), DomUpdateError> {
        self.check_surface(tree.root())?;
        check_native_control_ancestry(tree, id)?;
        let targets = self.targets.borrow();
        let mut current = id;
        loop {
            let element = targets
                .nodes
                .get(&current)
                .ok_or(DomUpdateError::StaleBinding(current))?;
            if current != id {
                self.check_child_bindings(tree, current, element)?;
            }
            let Some(parent) = tree.get(current).unwrap().parent else {
                if current != tree.root() || *element != self.wrapper {
                    return Err(DomUpdateError::StaleBinding(current));
                }
                break;
            };
            if !is_child(element, &targets, parent) {
                return Err(DomUpdateError::StaleBinding(current));
            }
            current = parent;
        }
        Ok(())
    }

    fn check_child_bindings(
        &self,
        tree: &AppTree,
        id: NodeId,
        element: &Element,
    ) -> Result<(), DomUpdateError> {
        let targets = self.targets.borrow();
        let node = tree.get(id).ok_or(DomUpdateError::MissingNode(id))?;
        let children = children_holder(element).child_nodes();
        if children.length() as usize != node.children.len() {
            return Err(DomUpdateError::StaleBinding(id));
        }
        for (at, child) in node.children.iter().enumerate() {
            let bound = targets
                .nodes
                .get(child)
                .ok_or(DomUpdateError::StaleBinding(*child))?;
            if children.item(at as u32).as_ref() != Some(bound.as_ref()) {
                return Err(DomUpdateError::StaleBinding(*child));
            }
        }
        Ok(())
    }
}

/// DOM writes made for one Field update. Undone in reverse order if a later
/// write fails, so the document matches the discarded tree draft again.
#[derive(Default)]
struct FieldWrites {
    removed: Vec<(Element, Option<Node>, Option<Node>)>,
    appended: Vec<Element>,
    attributes: Vec<(Element, &'static str, Option<String>)>,
}

impl FieldWrites {
    fn detach(&mut self, element: &Element) {
        self.removed.push((
            element.clone(),
            element.parent_node(),
            element.next_sibling(),
        ));
        element.remove();
    }

    fn remember(&mut self, element: &Element, name: &'static str) {
        self.attributes
            .push((element.clone(), name, element.get_attribute(name)));
    }

    fn undo(self) {
        for (element, name, value) in self.attributes.into_iter().rev() {
            let _ = match value {
                Some(value) => element.set_attribute(name, &value),
                None => element.remove_attribute(name),
            };
        }
        for element in self.appended.iter().rev() {
            element.remove();
        }
        for (element, parent, next) in self.removed.into_iter().rev() {
            if let Some(parent) = parent {
                let _ = parent.insert_before(&element, next.as_ref());
            }
        }
    }
}

/// Apply one Field validation update to the document: retire old message
/// elements, attach the new ones, then rewrite the control relations and the
/// label colour. Returns the retired elements. Every write is logged.
fn write_field_update(
    targets: &DomTargets,
    tree: &AppTree,
    update: &mikui_core::components::field::FieldValidationUpdate,
    field: &Element,
    parent: Option<&Element>,
    rendered: &[Element],
    writes: &mut FieldWrites,
) -> Result<Vec<Element>, DomUpdateError> {
    let removed: Vec<Element> = update
        .removed_roots
        .iter()
        .filter_map(|id| targets.nodes.get(id).cloned())
        .collect();
    for element in &removed {
        writes.detach(element);
    }
    if let Some(parent) = parent {
        for element in rendered {
            parent.append_child(element).map_err(DomUpdateError::Dom)?;
            writes.appended.push(element.clone());
        }
    }
    let control = field
        .query_selector("[data-slot=field-control],[data-field-control]")
        .map_err(DomUpdateError::Dom)?;
    let label = field
        .query_selector("[data-slot=field-label]")
        .map_err(DomUpdateError::Dom)?;
    writes.remember(field, "data-invalid");
    if let Some(control) = &control {
        writes.remember(control, "aria-invalid");
        writes.remember(control, "aria-describedby");
    }
    if let Some(label) = &label {
        writes.remember(label, "class");
    }
    crate::render::sync_field_messages(field, update.invalid).map_err(DomUpdateError::Dom)?;
    if let Some(label) = label {
        let class = update
            .label
            .and_then(|id| tree.get(id))
            .map(|node| node.class.raw().to_owned())
            .unwrap_or_default();
        write_attributes(
            &label,
            &[("class", crate::render::plain_class_attribute(&class))],
        )?;
    }
    Ok(removed)
}

/// Non-empty ids on an element and its descendants.
fn element_ids(element: &Element) -> Result<Vec<String>, DomUpdateError> {
    let mut ids = Vec::new();
    if !element.id().is_empty() {
        ids.push(element.id());
    }
    let tagged = element
        .query_selector_all("[id]")
        .map_err(DomUpdateError::Dom)?;
    for at in 0..tagged.length() {
        if let Some(node) = tagged.get(at) {
            if let Ok(tagged) = node.dyn_into::<Element>() {
                ids.push(tagged.id());
            }
        }
    }
    Ok(ids)
}

/// Remove retired ids from every `aria-describedby` inside `scope`. Surviving
/// ids keep their order. A list that becomes empty drops the attribute.
fn drop_retired_references(scope: &Element, retired: &[String]) -> Result<(), DomUpdateError> {
    if retired.is_empty() {
        return Ok(());
    }
    let referrers = scope
        .query_selector_all("[aria-describedby]")
        .map_err(DomUpdateError::Dom)?;
    for at in 0..referrers.length() {
        let Some(Ok(referrer)) = referrers.get(at).map(|node| node.dyn_into::<Element>()) else {
            continue;
        };
        let current = referrer
            .get_attribute("aria-describedby")
            .unwrap_or_default();
        let kept: Vec<_> = current
            .split_whitespace()
            .filter(|token| !retired.iter().any(|id| id == token))
            .collect();
        if kept.len() == current.split_whitespace().count() {
            continue;
        }
        if kept.is_empty() {
            referrer
                .remove_attribute("aria-describedby")
                .map_err(DomUpdateError::Dom)?;
        } else {
            referrer
                .set_attribute("aria-describedby", &kept.join(" "))
                .map_err(DomUpdateError::Dom)?;
        }
    }
    Ok(())
}

/// The node whose input drives the slider that `id` is, owns or is a thumb of.
fn slider_owner(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    let root = slider::root_of(tree, id)?;
    std::iter::successors(Some(root), |&at| tree.get(at)?.parent).find(|&at| {
        tree.binding::<ViewInput>(at)
            .and_then(|input| input.drag_surface)
            .and_then(|surface| slider::root_of_control(tree, surface))
            == Some(root)
    })
}

/// The kinds of a subtree, without the thumbs of its sliders. A Field's parts
/// differ from a fresh component's.
fn slider_shape(tree: &AppTree, id: NodeId) -> Vec<(u8, bool, usize)> {
    let mut shape = Vec::new();
    let mut pending = vec![id];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else { continue };
        let kind = match node.kind {
            NodeKind::View(_) => 0,
            NodeKind::Text(_) => 1,
            _ => 2,
        };
        let children: Vec<_> = node
            .children
            .iter()
            .filter(|&&child| slider::part(tree, child) != Some(SliderPart::Thumb))
            .collect();
        shape.push((kind, tree.field_slot(id).is_some(), children.len()));
        pending.extend(children);
    }
    shape
}

// Projected editors and container links own their child text and its semantics.
// Ordinary leaf and list writes cannot update either half independently.
fn check_unprojected(tree: &AppTree, id: NodeId) -> Result<(), DomUpdateError> {
    let mut current = Some(id);
    while let Some(node) = current {
        if tree.binding::<EditorProjection>(node).is_some()
            || tree
                .binding::<mikui_core::headless::button::PressAction>(node)
                .is_some()
            || tree
                .binding::<mikui_core::headless::link::Link>(node)
                .is_some()
        {
            return Err(DomUpdateError::UnsupportedScope(node));
        }
        current = tree.get(node).and_then(|n| n.parent);
    }
    Ok(())
}

fn check_insertion(tree: &AppTree, root: NodeId) -> Result<(), DomUpdateError> {
    use mikui_core::headless::form::{self, Role};
    let mut pending = vec![(root, 1)];
    let mut count = 0;
    while let Some((id, depth)) = pending.pop() {
        count += 1;
        let node = tree.get(id).ok_or(DomUpdateError::UnsupportedInsertion)?;
        let supported = match &node.kind {
            NodeKind::View(props) => props.aspect_ratio.is_none(),
            NodeKind::Text(_) => node.children.is_empty() && tree.rich_text(id).is_none(),
            NodeKind::Button(_) | NodeKind::TextField(_) => node.children.is_empty(),
            _ => false,
        };
        if !supported
            // A staged copy cannot transfer live overlay routes or their timers.
            || mikui_core::components::overlay::parts(tree, id).is_some()
            || tree.binding::<EditorProjection>(id).is_some()
            || tree.binding::<ViewInput>(id).is_some()
            || tree.binding::<ViewUpdate>(id).is_some()
            || tree.binding::<mikui_core::components::view_input::DelayedTick>(id).is_some()
            // These payloads retain a relationship that the new tree must bind.
            || tree.presentation::<mikui_runtime::view_geometry::InlineEndContent>(id).is_some()
            // One placed along its parent is no overlay.
            || (tree.presentation::<mikui_runtime::view_geometry::OutOfFlow>(id).is_some()
                && tree.presentation::<mikui_runtime::view_geometry::Along>(id).is_none())
            || tree.binding::<mikui_core::headless::button::PressAction>(id).is_some()
            || tree
                .binding::<mikui_core::headless::link::Link>(id)
                .is_some()
            || matches!(form::role(tree, id), Some(Role::Scope(_)))
            || count > 256
            || depth > 32
        {
            return Err(DomUpdateError::UnsupportedInsertion);
        }
        pending.extend(node.children.iter().map(|id| (*id, depth + 1)));
    }
    if tree.len() != count + 1 || tree.get(tree.root()).unwrap().children != [root] {
        return Err(DomUpdateError::UnsupportedInsertion);
    }
    Ok(())
}

// Copy a validated builder result into staged live allocation slots. Actions
// keep the exact local callback object but receive this owner's ActionIds.
fn copy_insertion(
    source: &AppTree,
    id: NodeId,
    target: &mut AppTree,
    parent: NodeId,
    mut automatic_field: Option<NodeId>,
) -> NodeId {
    use mikui_core::headless::form::{self, Role};
    use mikui_runtime::view_geometry::DisabledScope;
    let node = source.get(id).expect("validated insertion");
    let new_id = target.push_view_unchecked(parent, node.class.clone());
    // Local direction lives in the arena, not in the cloned node. Copy it
    // while the slot is still a View, so inserted scopes keep their override.
    if let Some(direction) = source.local_direction(id) {
        target.set_direction(new_id, Some(direction));
    }
    let mut copied = node.clone();
    copied.id = new_id;
    copied.parent = Some(parent);
    copied.children.clear();
    // The copy holds the drawn transform. Its parts are kept off the node.
    copied.transform = source.animated_transform(id).expect("validated insertion");
    // The staging tree starts at slot zero for every insertion. Rebind
    // generated label/control pairs to the destination allocation.
    if let Some(part) = source.field_slot(id) {
        target.set_field_slot(new_id, part);
        if let FieldSlot::Field { automatic_id, .. } = part {
            automatic_field = automatic_id.then_some(new_id);
        }
        if let Some(field) = automatic_field {
            use mikui_core::components::field::field_id;
            match (&mut copied.kind, part) {
                (NodeKind::Text(label), FieldSlot::Label) => label.for_id = Some(field_id(field)),
                (NodeKind::TextField(input), FieldSlot::Control) => {
                    input.id = Some(field_id(field))
                }
                _ => {}
            }
        }
    }
    if let NodeKind::TextField(input) = &mut copied.kind {
        input.disabled |= target.inherits_disabled(new_id);
        // The direct accessible name contains no element references. ARIA
        // relations need their own owner-aware rebinding, like Field slots.
        if let Some(name) = mikui_runtime::explicit_accessible_name(source, id) {
            target.set_presentation(
                new_id,
                ElementAttributes(vec![("aria-label", name.to_owned())]),
            );
        }
    }
    if let NodeKind::Button(props) = &mut copied.kind {
        props.disabled |= target.inherits_disabled(new_id);
        props.on_press = props.on_press.map(|id| {
            target.actions_mut().register_local_action(
                source
                    .actions()
                    .get(id)
                    .expect("lowered local action")
                    .clone(),
            )
        });
    }
    *target.get_mut(new_id).expect("fresh insertion") = copied;
    let declared = source.declared_transform(id).expect("validated insertion");
    target.declare_transform(new_id, declared);
    if let Some(action) = source.text_change_action(id) {
        let handler = source.actions().get(action).expect("lowered local action");
        let action = target.actions_mut().register_local_action(handler.clone());
        target.set_text_change_action(new_id, action);
    }
    copy_insertion_presentation(source, id, target, new_id);
    if matches!(&node.kind, NodeKind::View(_)) && source.presentation::<DisabledScope>(id).is_some()
    {
        target.set_presentation(new_id, DisabledScope);
    }
    if matches!(&node.kind, NodeKind::Button(_)) {
        if form::role(source, id) == Some(Role::Submit) {
            target.set_binding(new_id, Role::Submit);
        }
        mikui_core::components::element_command::rebind_button_command(source, id, target, new_id);
    }
    for child in &node.children {
        copy_insertion(source, *child, target, new_id, automatic_field);
    }
    new_id
}

// These presentation values contain no node identities or handler state.
// In particular, keep passive DOM structure without importing an ARIA
// relationship or focus behavior from the temporary owner.
fn copy_insertion_presentation(source: &AppTree, id: NodeId, target: &mut AppTree, new_id: NodeId) {
    fn copy<T: Clone + PartialEq + 'static>(
        source: &AppTree,
        id: NodeId,
        target: &mut AppTree,
        new_id: NodeId,
    ) {
        if let Some(value) = source.presentation::<T>(id) {
            target.set_presentation(new_id, value.clone());
        }
    }

    use mikui_runtime::view_geometry::{
        AlignStart, CenterInline, ContentWidth, CornerAdornment, EdgeOverlay, EqualActions,
        EqualShare, FitContent, FollowChildVisibility, Frameless, HorizontalScrollbar, InlineLimit,
        InlinePadding, JustifyEnd, LayeredBox, ResponsiveRow, ReverseRow, ShownAt, Square,
        TextContentHeight, Unbordered, WideSquare,
    };
    use mikui_style::element::{
        BalancedText, DashedBorder, ExpandedFill, FallbackWidth, Foreground, HoverFill,
        HoverForeground, HoverUnderline, InlineRadii, IntrinsicWidth, Outline, PaintMotion,
        Paragraph, PreformattedText, SectionSpacing, Shimmer, Surface, Underline,
    };
    copy::<FollowChildVisibility>(source, id, target, new_id);
    copy::<mikui_runtime::view_geometry::Along>(source, id, target, new_id);
    copy::<mikui_runtime::view_geometry::OnTop>(source, id, target, new_id);
    copy::<ViewGeometry>(source, id, target, new_id);
    copy::<ShownAt>(source, id, target, new_id);
    copy::<ContentInsets>(source, id, target, new_id);
    copy::<FitContent>(source, id, target, new_id);
    copy::<InlinePadding>(source, id, target, new_id);
    copy::<ReverseRow>(source, id, target, new_id);
    copy::<JustifyEnd>(source, id, target, new_id);
    copy::<CenterInline>(source, id, target, new_id);
    copy::<EdgeOverlay>(source, id, target, new_id);
    copy::<AlignStart>(source, id, target, new_id);
    copy::<mikui_style::element::Scrim>(source, id, target, new_id);
    copy::<mikui_style::modal::ModalFrame>(source, id, target, new_id);
    copy::<EqualActions>(source, id, target, new_id);
    copy::<LayeredBox>(source, id, target, new_id);
    copy::<InlineLimit>(source, id, target, new_id);
    copy::<CornerAdornment>(source, id, target, new_id);
    copy::<Square>(source, id, target, new_id);
    copy::<WideSquare>(source, id, target, new_id);
    copy::<EqualShare>(source, id, target, new_id);
    copy::<ContentWidth>(source, id, target, new_id);
    copy::<Frameless>(source, id, target, new_id);
    copy::<HorizontalScrollbar>(source, id, target, new_id);
    copy::<Unbordered>(source, id, target, new_id);
    copy::<ResponsiveRow>(source, id, target, new_id);
    copy::<TextContentHeight>(source, id, target, new_id);
    copy::<CornerRadius>(source, id, target, new_id);
    copy::<DashedBorder>(source, id, target, new_id);
    copy::<InlineRadii>(source, id, target, new_id);
    copy::<Surface>(source, id, target, new_id);
    copy::<Foreground>(source, id, target, new_id);
    copy::<Outline>(source, id, target, new_id);
    copy::<IntrinsicWidth>(source, id, target, new_id);
    copy::<FallbackWidth>(source, id, target, new_id);
    copy::<LineClamp>(source, id, target, new_id);
    copy::<Paragraph>(source, id, target, new_id);
    copy::<BalancedText>(source, id, target, new_id);
    copy::<PreformattedText>(source, id, target, new_id);
    copy::<Underline>(source, id, target, new_id);
    copy::<PaintMotion>(source, id, target, new_id);
    copy::<Shimmer>(source, id, target, new_id);
    copy::<HoverForeground>(source, id, target, new_id);
    copy::<HoverFill>(source, id, target, new_id);
    copy::<mikui_style::element::HoverRing>(source, id, target, new_id);
    copy::<mikui_style::element::ActionHover>(source, id, target, new_id);
    copy::<HoverUnderline>(source, id, target, new_id);
    copy::<ExpandedFill>(source, id, target, new_id);
    copy::<mikui_style::element::SectionInset>(source, id, target, new_id);
    copy::<mikui_style::element::SectionBlockInset>(source, id, target, new_id);
    copy::<SectionSpacing>(source, id, target, new_id);
    copy::<mikui_style::avatar::GroupRecipe>(source, id, target, new_id);
    copy::<mikui_style::accordion::AccordionRecipe>(source, id, target, new_id);
    copy::<mikui_core::components::view::Structure>(source, id, target, new_id);
    copy::<mikui_core::components::view_input::PointerTransparent>(source, id, target, new_id);
    copy::<mikui_core::components::view_input::PreservePointerFocus>(source, id, target, new_id);
    copy::<mikui_core::components::view_input::InlineElement>(source, id, target, new_id);
    copy::<BlockText>(source, id, target, new_id);
    let semantics = source
        .presentation::<mikui_runtime::AccessSemantics>(id)
        .filter(|semantics| !semantics.focusable && semantics.actions.is_empty());
    if let Some(semantics) = semantics {
        target.set_presentation(new_id, semantics.clone());
    }
    if source.presentation::<Passive>(id).is_some() {
        target.set_presentation(new_id, Passive);
        if let Some(attributes) = source.presentation::<ElementAttributes>(id) {
            // Passive elements bypass generated ARIA, so keep authored roles
            // that agree with the transferable semantics.
            let semantic_role = semantics
                .and_then(|semantics| mikui_a11y::aria_attributes_for_semantics(semantics).role);
            let attributes = attributes
                .0
                .iter()
                .filter(|(name, value)| match *name {
                    "data-slot" | "data-size" | "data-variant" | "aria-label" | "aria-hidden" => {
                        true
                    }
                    "role" => {
                        semantic_role == Some(value.as_str())
                            || matches!(
                                value.as_str(),
                                "list" | "listitem" | "separator" | "presentation" | "img"
                            )
                    }
                    "aria-disabled" | "aria-valuemin" | "aria-valuemax" | "aria-valuenow"
                    | "aria-valuetext" => semantic_role.is_some(),
                    _ => false,
                })
                .cloned()
                .collect();
            target.set_presentation(new_id, ElementAttributes(attributes));
        }
    } else if let Some(NodeKind::Button(_)) = source.get(id).map(|node| &node.kind) {
        let invalid = source
            .presentation::<ElementAttributes>(id)
            .and_then(|all| all.0.iter().find(|(name, _)| *name == "aria-invalid"));
        if let Some(invalid) = invalid {
            target.set_presentation(new_id, ElementAttributes(vec![invalid.clone()]));
        }
    }
}

fn is_child(element: &Element, targets: &DomTargets, parent: NodeId) -> bool {
    element.parent_element() == targets.nodes.get(&parent).map(children_holder)
}

// A plain payload has either no child (empty content) or one Text node.
// Never accept injected markup/comments as an ordinary leaf.
fn check_plain_payload(element: &Element, content: &str, id: NodeId) -> Result<(), DomUpdateError> {
    let children = element.child_nodes();
    if children.length() > 1
        || children.item(0).is_some_and(|child| {
            child.node_type() != web_sys::Node::TEXT_NODE
                || child.node_value().as_deref() != Some(content)
        })
        || (children.length() == 0 && !content.is_empty())
    {
        return Err(DomUpdateError::StaleBinding(id));
    }
    Ok(())
}

fn write_attributes(
    element: &Element,
    writes: &[(&str, Option<&str>)],
) -> Result<(), DomUpdateError> {
    let old: Vec<_> = writes
        .iter()
        .map(|(name, _)| element.get_attribute(name))
        .collect();
    for (index, &(name, value)) in writes.iter().enumerate() {
        if old[index].as_deref() == value {
            continue;
        }
        let result = match value {
            Some(value) => element.set_attribute(name, value),
            None => element.remove_attribute(name),
        };
        if let Err(error) = result {
            // A host override can throw after a write. Use the namespaced
            // browser methods to restore the previous attributes.
            for ((name, _), previous) in writes[..=index].iter().zip(&old).rev() {
                restore_attribute(element, name, previous.as_deref());
            }
            return Err(DomUpdateError::Dom(error));
        }
    }
    Ok(())
}

fn restore_attribute(element: &Element, name: &str, value: Option<&str>) {
    if element.get_attribute(name).as_deref() != value {
        let _ = match value {
            Some(value) => element.set_attribute_ns(None, name, value),
            None => element.remove_attribute_ns(None, name),
        };
    }
}

/// Close the composition that the tree holds for `id`, end the browser's own,
/// and show the result in `editor`.
pub(crate) fn close_tree_composition(
    owner: &Rc<RefCell<AppTree>>,
    mut tree: std::cell::RefMut<'_, AppTree>,
    id: NodeId,
    editor: &NativeEditor,
    confirm: bool,
) -> Result<bool, JsValue> {
    let closed = if confirm {
        tree.confirm_text_composition(id)
    } else {
        tree.cancel_text_composition(id)
    };
    if !closed {
        return Ok(false);
    }
    // Before the handlers, which may write at once. What the browser puts in
    // the element on the way is not the user's edit.
    let field_events = crate::render::TextFieldEventGuard::new(owner);
    let element = editor.element();
    let focused = focused_element(element).as_ref() == Some(element);
    let ended = if focused {
        editor.end_native_composition()
    } else {
        Ok(())
    };
    let shown = ended.and(editor.show(&tree, id));
    field_events.discard_value(id);
    field_events.commit(&mut tree);
    drop(tree);
    crate::render::fire_action_reports(owner);
    shown.map(|()| true)
}

/// Whether focus is on nothing, so that taking it back steals it from no one.
pub(crate) fn focus_is_free(element: &Element) -> bool {
    element.is_connected()
        && element
            .owner_document()
            .is_some_and(|document| focus_is_unclaimed(&document, &shadow_ancestry(element)))
}

fn focus_is_unclaimed(document: &web_sys::Document, shadow_roots: &[ShadowRoot]) -> bool {
    active_element(document, shadow_roots).is_none_or(|current| {
        document.body().is_some_and(|body| current == *body)
            && !current.matches(":focus").unwrap_or(false)
    })
}

/// Resolve focus through open roots and any closed roots enclosing this mount.
pub(crate) fn focused_element(element: &Element) -> Option<Element> {
    let document = element.owner_document()?;
    if !element.is_connected() {
        return document.active_element();
    }
    active_element(&document, &shadow_ancestry(element))
}

fn shadow_ancestry(element: &Element) -> Vec<ShadowRoot> {
    let mut roots = Vec::new();
    let mut root = element.get_root_node();
    // The field's validated path is connected. A fragment root on that path
    // is a ShadowRoot, including closed roots and roots from another realm.
    while root.node_type() == Node::DOCUMENT_FRAGMENT_NODE {
        let shadow: ShadowRoot = root.unchecked_into();
        root = shadow.host().get_root_node();
        roots.push(shadow);
    }
    roots
}

fn active_element(document: &web_sys::Document, shadow_roots: &[ShadowRoot]) -> Option<Element> {
    let mut active = document.active_element()?;
    while let Some(inner) =
        accessible_shadow_root(&active, shadow_roots).and_then(|root| root.active_element())
    {
        active = inner;
    }
    Some(active)
}

fn accessible_shadow_root(host: &Element, shadow_roots: &[ShadowRoot]) -> Option<ShadowRoot> {
    shadow_roots
        .iter()
        .find(|root| root.host() == *host)
        .cloned()
        .or_else(|| host.shadow_root())
}

fn can_restore_focus(element: &Element, shadow_roots: &[ShadowRoot]) -> bool {
    if accessible_shadow_root(element, shadow_roots).is_some() {
        return true;
    }
    // :focus also matches hosts with delegatesFocus. Without the root, a
    // shadow-capable element may represent private focus, and focusing the
    // host can move it to a different child. See DOM's valid shadow host names.
    const SHADOW_HOST_NAMES: &[&str] = &[
        "article",
        "aside",
        "blockquote",
        "body",
        "div",
        "footer",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "main",
        "nav",
        "p",
        "section",
        "span",
    ];
    let name = element.local_name();
    !(element.namespace_uri().as_deref() == Some("http://www.w3.org/1999/xhtml")
        && (name.contains('-') || SHADOW_HOST_NAMES.contains(&name.as_str())))
}

fn restore_active_element(
    native: &NativeTextField,
    document: &web_sys::Document,
    shadow_roots: &[ShadowRoot],
    previous: Option<&Element>,
    focus_target: Option<&Element>,
    input: &HtmlInputElement,
) {
    let active = active_element(document, shadow_roots);
    if active.as_ref() == previous {
        return;
    }
    if let Some(target) = focus_target.filter(|element| element.is_connected()) {
        let _ = native.focus(target);
    } else if active.as_ref() == Some(input.as_ref()) {
        // The prior focus is opaque or gone. Release transient focus on the
        // protected input without moving focus in unrelated roots.
        let _ = native.blur(input);
    }
}

fn validate_order(tree: &AppTree, parent: NodeId, order: &[NodeId]) -> Result<(), DomUpdateError> {
    let node = tree
        .get(parent)
        .ok_or(DomUpdateError::MissingNode(parent))?;
    for id in order {
        tree.get(*id).ok_or(DomUpdateError::MissingNode(*id))?;
    }
    let keys: HashSet<_> = order.iter().copied().collect();
    if order.len() != node.children.len()
        || keys.len() != order.len()
        || !node.children.iter().all(|id| keys.contains(id))
    {
        return Err(DomUpdateError::InvalidKeys);
    }
    Ok(())
}

// Atomic DOM moves preserve input state, but Chrome still adjusts document
// Selection ranges as though the moved node were removed. Keep endpoint
// objects/UTF-16 offsets and direction, rather than a live Range (which the
// browser adjusts too). Do not touch selection outside the reordered scope.
struct SelectionEndpoints {
    selection: web_sys::Selection,
    anchor: web_sys::Node,
    anchor_offset: u32,
    focus: web_sys::Node,
    focus_offset: u32,
}

impl SelectionEndpoints {
    fn capture(parent: &Element) -> Result<Option<Self>, DomUpdateError> {
        let Some(document) = parent.owner_document() else {
            return Ok(None);
        };
        let Some(selection) = document.get_selection().map_err(DomUpdateError::Dom)? else {
            return Ok(None);
        };
        let (Some(anchor), Some(focus)) = (selection.anchor_node(), selection.focus_node()) else {
            return Ok(None);
        };
        if !parent.contains(Some(&anchor)) && !parent.contains(Some(&focus)) {
            return Ok(None);
        }
        Ok(Some(Self {
            anchor_offset: selection.anchor_offset(),
            focus_offset: selection.focus_offset(),
            selection,
            anchor,
            focus,
        }))
    }

    fn restore(self) -> Result<(), DomUpdateError> {
        if self.selection.anchor_node().as_ref() != Some(&self.anchor)
            || self.selection.focus_node().as_ref() != Some(&self.focus)
            || self.selection.anchor_offset() != self.anchor_offset
            || self.selection.focus_offset() != self.focus_offset
        {
            self.selection
                .set_base_and_extent(
                    &self.anchor,
                    self.anchor_offset,
                    &self.focus,
                    self.focus_offset,
                )
                .map_err(DomUpdateError::Dom)?;
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod insertion_presentation_tests {
    use super::*;
    use mikui_runtime::{
        view_geometry::{FitContent, InlineEndContent, InlinePadding, ReverseRow, ShownAt},
        TextVariant,
    };
    use mikui_style::element::{
        ActionHover, BalancedText, DashedBorder, ExpandedFill, FallbackWidth, HoverFill, HoverRing,
        HoverUnderline, IntrinsicWidth, Outline, Paint, PreformattedText, TextRow, TextRun,
        Underline,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn insertion_keeps_a_dialog_panels_backdrop_and_frame() {
        use mikui_style::{element::Scrim, modal::ModalFrame};
        let mut source = AppTree::new();
        let panel = source.push_view(source.root(), "flex").unwrap();
        source.set_presentation(panel, Scrim::MODAL);
        source.set_presentation(panel, mikui_style::modal::DIALOG.frame);
        let mut target = AppTree::new();
        let copy = target.push_view(target.root(), "flex").unwrap();
        copy_insertion_presentation(&source, panel, &mut target, copy);
        assert_eq!(target.presentation::<Scrim>(copy), Some(&Scrim::MODAL));
        assert_eq!(
            target.presentation::<ModalFrame>(copy),
            Some(&mikui_style::modal::FRAME)
        );
    }

    #[wasm_bindgen_test]
    fn insertion_keeps_what_a_component_declares_apart() {
        let mut source = AppTree::new();
        let root = source.root();
        let label = mikui_core::components::LoweringRegistry::with_defaults()
            .lower_boxed(
                Box::new(mikui_core::components::Label::new("Name").disabled(true)),
                &mut source,
                root,
            )
            .unwrap();
        let mut target = AppTree::new();
        let parent = target.root();
        let inserted = copy_insertion(&source, label, &mut target, parent, None);
        let dimmed = mikui_style::field::field().disabled_opacity;
        let drawn = |tree: &AppTree| tree.get(inserted).unwrap().transform.opacity;
        assert_eq!(drawn(&target), dimmed);
        // A host's write comes on top, and its default leaves the dimming.
        target.set_opacity(inserted, 0.5);
        assert_eq!(drawn(&target), dimmed * 0.5);
        target.set_opacity(inserted, 1.0);
        assert_eq!(drawn(&target), dimmed);
    }

    #[wasm_bindgen_test]
    fn insertion_matches_initial_render_with_preformatted_text_and_element_styles() {
        let mut source = AppTree::new();
        let view = source.push_view(source.root(), "flex").unwrap();
        let text = source
            .push_text(view, "a  b", TextVariant::Body, "")
            .unwrap();
        source.set_presentation(view, ViewGeometry::default());
        let shown = ShownAt {
            from: 768.,
            narrow: true,
            wide: true,
        };
        source.set_presentation(view, shown);
        source.set_presentation(
            view,
            FitContent {
                max_percent: 75,
                inline_end: true,
            },
        );
        source.set_presentation(view, InlinePadding { start: 5, end: 9 });
        source.set_presentation(view, ReverseRow);
        source.set_presentation(
            view,
            DashedBorder {
                color: Paint::Primary,
                width: 1.,
                radius: 5.,
            },
        );
        source.set_presentation(view, HoverFill(Paint::Muted));
        let ring = HoverRing(Outline {
            color: Paint::Primary,
            width: 3.,
        });
        let actions = ActionHover {
            foreground: Paint::MutedForeground,
            hover_foreground: Paint::Foreground,
            hover_fill: Paint::Muted,
            rest_opacity: 0.5,
        };
        source.set_presentation(view, ring);
        source.set_presentation(view, actions);
        source.set_presentation(view, HoverUnderline(Underline::offset(4.)));
        source.set_presentation(view, ExpandedFill(Paint::Primary));
        source.set_presentation(
            view,
            Outline {
                color: Paint::Primary,
                width: 2.,
            },
        );
        source.set_presentation(view, IntrinsicWidth(123));
        source.set_presentation(text, BalancedText::BELOW_MD);
        source.set_presentation(view, FallbackWidth(150));
        source.set_presentation(
            text,
            PreformattedText {
                rows: vec![TextRow {
                    runs: vec![TextRun {
                        text: "a  b".into(),
                        color: Paint::Primary,
                    }],
                    gutter: vec![],
                    fill: None,
                    label: None,
                }],
                row_part: Some("example-line"),
                font_size: 14.,
                line_height: 20.,
                cell: 8.,
                padding: 5.,
                padding_top: 3.,
                padding_bottom: 7.,
                gutter: 0.,
                wrap: false,
                max_height: Some(40.),
                vertical_scroll: true,
            },
        );
        check_insertion(&source, view).unwrap();
        let source = Rc::new(RefCell::new(source));
        let mut target = AppTree::new();
        let parent = target.root();
        target.push_view(parent, "").unwrap();
        let inserted = copy_insertion(&source.borrow(), view, &mut target, parent, None);
        assert_ne!(inserted, view);
        assert_eq!(
            target.presentation::<FallbackWidth>(inserted),
            Some(&FallbackWidth(150))
        );
        assert_eq!(
            target.presentation::<HoverUnderline>(inserted),
            Some(&HoverUnderline(Underline::offset(4.)))
        );
        assert_eq!(target.presentation::<ShownAt>(inserted), Some(&shown));
        assert_eq!(
            target.presentation::<HoverFill>(inserted),
            Some(&HoverFill(Paint::Muted))
        );
        assert_eq!(
            target.presentation::<ExpandedFill>(inserted),
            Some(&ExpandedFill(Paint::Primary))
        );
        let balanced = target.get(inserted).unwrap().children[0];
        assert_eq!(
            target.presentation::<BalancedText>(balanced),
            Some(&BalancedText::BELOW_MD)
        );
        assert!(target.presentation::<DashedBorder>(inserted).is_some());
        assert_eq!(target.presentation::<HoverRing>(inserted), Some(&ring));
        assert_eq!(target.presentation::<ActionHover>(inserted), Some(&actions));
        // The copy checks run under Node too. Compare actual elements in Chrome.
        if web_sys::window().is_none() {
            return;
        }
        let target = Rc::new(RefCell::new(target));
        let document = crate::utils::document();
        let baseline =
            crate::render::render_ordinary_child(&source.borrow(), view, &document, &source)
                .unwrap();
        let copy =
            crate::render::render_ordinary_child(&target.borrow(), inserted, &document, &target)
                .unwrap();
        assert_eq!(copy.get_attribute("style"), baseline.get_attribute("style"));
        assert!(copy.has_attribute("data-mikui-hover-ring"));
        assert!(copy.has_attribute("data-mikui-hover-fill"));
        let style = copy.unchecked_ref::<web_sys::HtmlElement>().style();
        assert_eq!(
            style.get_property_value("flex-direction").unwrap(),
            "row-reverse"
        );
        assert_eq!(
            style.get_property_value("padding-inline").unwrap(),
            "5px 9px"
        );
        let baseline = baseline.first_element_child().unwrap();
        let block = copy.first_element_child().unwrap();
        assert_eq!(block.tag_name(), "PRE");
        assert_ne!(block.id(), baseline.id());
        assert_eq!(
            block.get_attribute("style"),
            baseline.get_attribute("style")
        );
        assert_eq!(
            block
                .query_selector("[data-slot=example-line]")
                .unwrap()
                .unwrap()
                .text_content()
                .as_deref(),
            Some("a  b")
        );
        crate::render::dispose_windowed_collections(&copy);
        crate::render::dispose_windowed_collections(&baseline.parent_element().unwrap());
    }

    #[wasm_bindgen_test]
    fn insertion_rejects_an_inline_adornment_with_a_source_node_identity() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        let child = tree
            .push_text(view, "Adornment", TextVariant::Body, "")
            .unwrap();
        tree.set_presentation(
            view,
            InlineEndContent {
                child,
                gap: 1,
                padding: 0,
                border: 0,
                padding_reduction: 0,
            },
        );
        assert!(matches!(
            check_insertion(&tree, view),
            Err(DomUpdateError::UnsupportedInsertion)
        ));
    }
}
