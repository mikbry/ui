//! Main-thread child lease for the content view owned by AppKitWindow.
use super::{AppKitWindow, Events};
use crate::macos::{
    class, class_addMethod, from_objc_bool, ns_string, objc_allocateClassPair,
    objc_registerClassPair, sel, sel_registerName, send0, send0_rect, send1, to_objc_bool,
    AutoreleasePool, Id, NSRect, ObjcBool, Sel,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::ptr;
use std::rc::{Rc, Weak};
use std::sync::OnceLock;

mod selection;
mod text;

pub use text::{AccessibilityEditor, AccessibilityTextRequest};

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSAccessibilityButtonRole: Id;
    static NSAccessibilityHelpTagRole: Id;
    static NSAccessibilityListRole: Id;
    static NSAccessibilityPopUpButtonRole: Id;
    static NSAccessibilityCheckBoxRole: Id;
    static NSAccessibilityComboBoxRole: Id;
    static NSAccessibilityRadioButtonRole: Id;
    static NSAccessibilityTabGroupRole: Id;
    static NSAccessibilityGroupRole: Id;
    static NSAccessibilityLinkRole: Id;
    static NSAccessibilityMenuBarRole: Id;
    static NSAccessibilityMenuBarItemRole: Id;
    static NSAccessibilityMenuRole: Id;
    static NSAccessibilityMenuItemRole: Id;
    static NSAccessibilityStaticTextRole: Id;
    static NSAccessibilityTextFieldRole: Id;
    static NSAccessibilityTextAreaRole: Id;
    static NSAccessibilitySecureTextFieldSubrole: Id;
    static NSAccessibilityProgressIndicatorRole: Id;
    static NSAccessibilitySliderRole: Id;
    static NSAccessibilityFocusedAttribute: Id;
    static NSAccessibilityValueAttribute: Id;
    static NSAccessibilitySelectedTextAttribute: Id;
    static NSAccessibilitySelectedTextRangeAttribute: Id;
    static NSAccessibilityLayoutChangedNotification: Id;
    static NSAccessibilityValueChangedNotification: Id;
    static NSAccessibilityFocusedUIElementChangedNotification: Id;
    fn NSAccessibilityFrameInView(view: Id, frame: NSRect) -> NSRect;
    fn NSAccessibilityPostNotification(target: Id, notification: Id);
}

extern "C" {
    fn objc_disposeClassPair(class: Id);
    fn objc_msgSendSuper();
    fn pthread_main_np() -> i32;
}

/// Native requests supported by the owned view adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessibilityAction {
    Focus,
    Press,
    /// One step up on a [AccessibilityValue::Thumb].
    Increment,
    /// One step down on a [AccessibilityValue::Thumb].
    Decrement,
}

/// Roles supported by the owned view adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessibilityRole {
    Group,
    StaticText,
    Button,
    Navigation,
    Disclosure { expanded: bool },
    Link { current: bool },
}

impl AccessibilityRole {
    fn is_container(self) -> bool {
        matches!(self, Self::Group | Self::Navigation)
    }
}

/// Typed values for [AccessibilityAttachment::publish_with_values]. Keep
/// [AccessibilityRole] exhaustively matchable by existing host applications.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum AccessibilityValue {
    /// Specializes a [AccessibilityRole::Button]. `None` means mixed.
    Checkbox(Option<bool>),
    /// A button with a persistent pressed value.
    ToggleButton(bool),
    /// A single-selection toggle group item.
    Radio(bool),
    /// Specializes a non-pressable [AccessibilityRole::StaticText] node.
    /// Only committed, single-line plain text belongs here. A password uses
    /// [Self::SecureTextField].
    TextField(String),
    /// A password editor, with the same node rules as [Self::TextField]. It
    /// carries only the character count: AXValue is that many bullets.
    SecureTextField { characters: usize },
    /// A multi-line editor, with the same node rules as [Self::TextField]. Its
    /// committed text may hold line breaks.
    TextArea(String),
    /// Selected category and series values of a named, navigable chart group.
    Chart(String),
    /// Outline level (1–6) of a non-interactive static text node.
    Heading(u8),
    /// A named, read-only static text leaf with a zero minimum.
    Progress { value: f64, max: f64 },
    /// A non-pressable static text leaf published as an AXSlider. The
    /// retained owner supplies the range and handles keyboard adjustments.
    Slider { min: f64, value: f64, max: f64 },
    /// [Self::Slider] for a thumb that takes increment and decrement, with its
    /// orientation and, where the number alone does not say it, a value text.
    Thumb {
        min: f64,
        value: f64,
        max: f64,
        vertical: bool,
        text: Option<String>,
    },
    /// A progress indicator with no numeric attributes.
    IndeterminateProgress,
    /// Specializes a non-pressable [AccessibilityRole::Disclosure]. The
    /// editor reports its expanded state and result feedback through the node.
    Combobox,
    /// [Self::Combobox] with the text the editor holds, which becomes its
    /// AXValue.
    ComboboxText(String),
    /// Specializes a non-pressable [AccessibilityRole::Group] as a popup list
    /// of commands.
    Menu,
    /// Specializes a non-pressable [AccessibilityRole::Group] as a menu bar.
    MenuBar,
    /// Specializes a non-pressable [AccessibilityRole::Group] as a list of
    /// choices.
    ListBox,
    /// Specializes a [AccessibilityRole::Button], or a
    /// [AccessibilityRole::Disclosure] that opens a further menu, as a menu
    /// item. `Some` is the checked state of a checkbox or radio item. An item
    /// directly in a menu bar becomes a menu bar item.
    MenuItem { checked: Option<bool> },
    /// Specializes a [AccessibilityRole::Button] as one choice of a list.
    ListOption { selected: bool },
    /// Specializes a named [AccessibilityRole::Group] that holds tabs.
    TabList,
    /// A tab, which specializes a [AccessibilityRole::Button]. It takes focus
    /// while disabled too.
    Tab { selected: bool },
    /// Specializes a [AccessibilityRole::Disclosure] as a pop-up button that
    /// shows the chosen value.
    PopUpButton { selected: String },
    /// Specializes a non-pressable [AccessibilityRole::StaticText] node as a
    /// tooltip.
    HelpTag,
    /// Specializes a non-pressable [AccessibilityRole::Group] as a dialog.
    Dialog,
    /// [Self::Dialog] for one that asks for an answer.
    AlertDialog,
}

// Keep the public Eq contract even for invalid candidates containing NaN.
// Publication still rejects every non-finite range.
impl Eq for AccessibilityValue {}

impl PartialEq for AccessibilityValue {
    fn eq(&self, other: &Self) -> bool {
        let equal = |a: f64, b: f64| a == b || (a.is_nan() && b.is_nan());
        match (self, other) {
            (Self::Checkbox(a), Self::Checkbox(b)) => a == b,
            (Self::ToggleButton(a), Self::ToggleButton(b)) | (Self::Radio(a), Self::Radio(b)) => {
                a == b
            }
            (Self::TextField(a), Self::TextField(b))
            | (Self::TextArea(a), Self::TextArea(b))
            | (Self::Chart(a), Self::Chart(b)) => a == b,
            (Self::SecureTextField { characters: a }, Self::SecureTextField { characters: b }) => {
                a == b
            }
            (Self::Heading(a), Self::Heading(b)) => a == b,
            (Self::Progress { value: a, max: m }, Self::Progress { value: b, max: n }) => {
                equal(*a, *b) && equal(*m, *n)
            }
            (
                Self::Slider {
                    min: l,
                    value: a,
                    max: m,
                },
                Self::Slider {
                    min: r,
                    value: b,
                    max: n,
                },
            ) => equal(*l, *r) && equal(*a, *b) && equal(*m, *n),
            (
                Self::Thumb {
                    min: l,
                    value: a,
                    max: m,
                    vertical: o,
                    text: t,
                },
                Self::Thumb {
                    min: r,
                    value: b,
                    max: n,
                    vertical: p,
                    text: u,
                },
            ) => equal(*l, *r) && equal(*a, *b) && equal(*m, *n) && o == p && t == u,
            (Self::MenuItem { checked: a }, Self::MenuItem { checked: b }) => a == b,
            (Self::ListOption { selected: a }, Self::ListOption { selected: b }) => a == b,
            (Self::Tab { selected: a }, Self::Tab { selected: b }) => a == b,
            (Self::PopUpButton { selected: a }, Self::PopUpButton { selected: b }) => a == b,
            (Self::ComboboxText(a), Self::ComboboxText(b)) => a == b,
            (Self::IndeterminateProgress, Self::IndeterminateProgress)
            | (Self::Combobox, Self::Combobox)
            | (Self::Menu, Self::Menu)
            | (Self::MenuBar, Self::MenuBar)
            | (Self::ListBox, Self::ListBox)
            | (Self::TabList, Self::TabList)
            | (Self::HelpTag, Self::HelpTag)
            | (Self::Dialog, Self::Dialog)
            | (Self::AlertDialog, Self::AlertDialog) => true,
            _ => false,
        }
    }
}

impl AccessibilityValue {
    fn is_progress(&self) -> bool {
        matches!(self, Self::Progress { .. } | Self::IndeterminateProgress)
    }

    fn compatible_with(&self, node: &AccessibilityNode, bars: &[u64], popup: Option<u64>) -> bool {
        match self {
            Self::Checkbox(_) | Self::ToggleButton(_) | Self::Radio(_) => {
                node.role == AccessibilityRole::Button
            }
            Self::TextField(_) | Self::TextArea(_) | Self::SecureTextField { .. } => {
                node.role == AccessibilityRole::StaticText && !node.pressable
            }
            Self::Chart(readout) => {
                node.role == AccessibilityRole::Group
                    && node.focusable
                    && !node.pressable
                    && node.name.as_deref().is_some_and(|s| !s.trim().is_empty())
                    && !readout.trim().is_empty()
                    && !bars.contains(&node.id)
                    && popup != Some(node.id)
            }
            Self::Heading(level) => {
                node.role == AccessibilityRole::StaticText
                    && !node.focusable
                    && !node.pressable
                    && (1..=6).contains(level)
            }
            Self::Slider { min, value, max }
            | Self::Thumb {
                min, value, max, ..
            } => {
                node.role == AccessibilityRole::StaticText
                    && !node.pressable
                    && !bars.contains(&node.id)
                    && popup != Some(node.id)
                    && min.is_finite()
                    && max.is_finite()
                    && min < max
                    && (*min..=*max).contains(value)
            }
            Self::Progress { value, max }
                if !max.is_finite() || *max <= 0.0 || !(0.0..=*max).contains(value) =>
            {
                false
            }
            Self::Progress { .. } | Self::IndeterminateProgress => {
                node.role == AccessibilityRole::StaticText
                    && !node.focusable
                    && !node.pressable
                    && node.name.as_deref().is_some_and(|s| !s.trim().is_empty())
                    && !bars.contains(&node.id)
                    && popup != Some(node.id)
            }
            Self::Combobox | Self::ComboboxText(_) => {
                matches!(node.role, AccessibilityRole::Disclosure { .. })
                    && !node.pressable
                    && !node.parent.is_some_and(|id| bars.contains(&id))
            }
            Self::Menu | Self::MenuBar | Self::ListBox | Self::Dialog | Self::AlertDialog => {
                node.role == AccessibilityRole::Group && !node.pressable
            }
            Self::MenuItem { .. } => matches!(
                node.role,
                AccessibilityRole::Button | AccessibilityRole::Disclosure { .. }
            ),
            Self::TabList => node.role == AccessibilityRole::Group && !node.pressable,
            Self::ListOption { .. } | Self::Tab { .. } => node.role == AccessibilityRole::Button,
            Self::PopUpButton { .. } => {
                matches!(node.role, AccessibilityRole::Disclosure { .. })
            }
            Self::HelpTag => {
                node.role == AccessibilityRole::StaticText && !node.focusable && !node.pressable
            }
        }
    }

    fn changed_from(&self, previous: &Self) -> bool {
        self != previous
            && (std::mem::discriminant(self) == std::mem::discriminant(previous)
                || (self.is_progress() && previous.is_progress()))
    }
}

type Values = HashMap<u64, AccessibilityValue>;
/// What [AccessibilityAttachment::publish_with_editors] takes beside the nodes
/// and their values. Keys are node IDs.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct AccessibilityExtras {
    /// As in [AccessibilityAttachment::publish_in_paint_order].
    pub paint: HashMap<u64, u32>,
    /// The selected bytes of static texts and headings, as in
    /// [AccessibilityAttachment::publish_with_selection].
    pub selection: HashMap<u64, Range<usize>>,
    /// The text editors among the nodes.
    pub editors: HashMap<u64, AccessibilityEditor>,
}

/// The writes of a client that may wait for the host.
const QUEUE_LIMIT: usize = 64;

type Reviewed = (
    HashMap<Option<u64>, Vec<u64>>,
    HashMap<u64, AccessibilityRole>,
);

/// Whether `child` is the menu that the menu item `parent` opens: the one case
/// of an element other than a container with a child.
fn opens_submenu(values: &Values, parent: u64, role: AccessibilityRole, child: u64) -> bool {
    matches!(role, AccessibilityRole::Disclosure { .. })
        && matches!(
            values.get(&parent),
            Some(AccessibilityValue::MenuItem { .. })
        )
        && matches!(values.get(&child), Some(AccessibilityValue::Menu))
}

/// The rules a candidate must meet as a whole: one node that breaks them
/// leaves the window without any accessibility tree.
fn review_tree(
    nodes: &[AccessibilityNode],
    values: &Values,
    bars: &[u64],
    popup: Option<u64>,
) -> Option<Reviewed> {
    let mut children = HashMap::<Option<u64>, Vec<u64>>::new();
    let mut roles = HashMap::new();
    for node in nodes {
        let [_, _, width, height] = node.bounds;
        if node.id == 0
            || !node.bounds.iter().all(|v| v.is_finite())
            || width <= 0.0
            || height <= 0.0
            || values.get(&node.id).is_some_and(|value| {
                (popup.is_some() && node.parent == popup)
                    || !value.compatible_with(node, bars, popup)
            })
            || node.parent.is_some_and(|id| {
                !roles.get(&id).is_some_and(|role: &AccessibilityRole| {
                    role.is_container() || opens_submenu(values, id, *role, node.id)
                })
            })
            || roles.insert(node.id, node.role).is_some()
        {
            return None;
        }
        children.entry(node.parent).or_default().push(node.id);
    }
    values
        .keys()
        .all(|id| roles.contains_key(id))
        .then_some((children, roles))
}

/// Whether [AccessibilityAttachment::publish_with_values] would accept these
/// nodes and values, without a window. For tests of code that builds them.
#[doc(hidden)]
pub fn accessibility_tree_is_publishable(
    nodes: &[AccessibilityNode],
    values: &HashMap<u64, AccessibilityValue>,
) -> bool {
    review_tree(nodes, values, &[], None).is_some()
}

/// One projected element. IDs are nonzero and local to the attachment.
/// Bounds are `[x, y, width, height]` in top-left content-view points.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessibilityNode {
    pub id: u64,
    pub parent: Option<u64>,
    pub role: AccessibilityRole,
    pub name: Option<String>,
    pub help: Option<String>,
    pub bounds: [f64; 4],
    pub enabled: bool,
    pub focusable: bool,
    pub pressable: bool,
}

/// Additional native roles for elements in one accessibility frame.
#[derive(Default)]
pub struct AccessibilityControls {
    /// Button IDs and their checked values. A missing value means mixed.
    pub checkboxes: HashMap<u64, Option<bool>>,
    /// Non-pressable disclosure IDs for searchable combo box editors.
    pub comboboxes: HashSet<u64>,
}

struct Element(Id);
impl Drop for Element {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, sel("release")) };
    }
}

type Request = (u64, AccessibilityAction);
type Registration = (Weak<Publication>, u64, u64);
thread_local! {
    static ELEMENTS: RefCell<HashMap<Id, Registration>> = RefCell::default();
}

#[derive(Default)]
struct State {
    generation: u64,
    live: bool,
    pending: Option<Request>,
    elements: HashMap<u64, Element>,
    nodes: Vec<AccessibilityNode>,
    announced: Vec<AccessibilityNode>,
    // Layout can be announced before reentry interrupts a batch. Keep the
    // value baseline independent so a retry posts only the undelivered suffix.
    values: Values,
    delivered_values: Values,
    // Each editor's `text_changes` that goes with its delivered value.
    delivered_text_changes: HashMap<u64, u64>,
    geometry: Option<Geometry>,
    announced_geometry: Option<Geometry>,
    focus: Option<u64>,
    announced_focus: Option<u64>,
    needs_restoration: bool,
    // Where each element was painted, if the publisher said. Hit testing
    // takes the last one painted under the point.
    paint: HashMap<u64, u32>,
    selections: selection::Selections,
    editors: HashMap<u64, AccessibilityEditor>,
    // Unlike `pending`, these outlive an invalidation: a client that selects
    // and then types must not lose either write to a new frame.
    requests: Vec<(u64, AccessibilityTextRequest)>,
}

impl State {
    fn note_unpublished_frame(&mut self) {
        self.needs_restoration |=
            !self.live && (!self.announced.is_empty() || self.announced_focus.is_some());
    }

    fn announce_layout(&mut self, values: Values) -> bool {
        let changed = self.needs_restoration
            || self.values != values
            || self.announced != self.nodes
            || self.announced_geometry != self.geometry;
        if changed {
            self.values = values;
            self.announced.clone_from(&self.nodes);
            self.announced_geometry = self.geometry;
        }
        changed
    }

    fn announce_focus(&mut self) -> bool {
        let changed =
            self.announced_focus != self.focus || (self.needs_restoration && self.focus.is_some());
        self.announced_focus = self.focus;
        changed
    }

    fn finish_publication(&mut self, published: bool) {
        if published {
            // Establish initial values and retire omissions only on success.
            self.delivered_values.clone_from(&self.values);
            self.delivered_text_changes = self
                .editors
                .iter()
                .map(|(&id, editor)| (id, editor.text_changes))
                .collect();
            self.selections.delivered();
            self.needs_restoration = false;
        } else {
            self.note_unpublished_frame();
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    view_bounds: NSRect,
    screen_bounds: NSRect,
    backing_scale: f64,
    flipped: bool,
}

impl Geometry {
    fn read(window: &AppKitWindow, view: Id) -> Option<Self> {
        let _pool = AutoreleasePool::new();
        let native_window = window.as_raw().as_ptr();
        unsafe {
            if send0::<Id>(view, sel("window")) != native_window {
                return None;
            }
            let view_bounds = send0_rect(view, sel("bounds"));
            Some(Self {
                view_bounds,
                screen_bounds: NSAccessibilityFrameInView(view, view_bounds),
                backing_scale: send0(native_window, sel("backingScaleFactor")),
                flipped: from_objc_bool(send0(view, sel("isFlipped"))),
            })
        }
    }

    fn screen_frame(self, view: Id, [x, y, width, height]: [f64; 4]) -> NSRect {
        let bounds = self.view_bounds;
        let local = NSRect {
            x: bounds.x + x,
            y: bounds.y
                + if self.flipped {
                    y
                } else {
                    bounds.height - y - height
                },
            width,
            height,
        };
        unsafe { NSAccessibilityFrameInView(view, local) }
    }
}

/// A publication ticket scoped to one attachment and its observed geometry.
pub struct AccessibilityGeneration {
    owner: Weak<Publication>,
    number: u64,
    geometry: Geometry,
}

pub(super) struct Publication {
    view: Id,
    events: Weak<Events>,
    state: RefCell<State>,
    publishing: RefCell<()>,
    original_role: Element,
    original_is_element: ObjcBool,
    detached: std::cell::Cell<bool>,
}

impl Publication {
    pub(super) fn invalidate_between_frames(&self) {
        // A native event may arrive during a frame turn that already cleared
        // the graph. That turn records any gap if it ends without publishing.
        let was_live = self.state.borrow().live;
        self.invalidate();
        if was_live {
            self.state.borrow_mut().note_unpublished_frame();
        }
    }

    fn invalidate(&self) {
        let _pool = AutoreleasePool::new();
        let mut state = self.state.borrow_mut();
        state.generation = state.generation.saturating_add(1);
        state.pending = None;
        if !std::mem::take(&mut state.live) {
            return;
        }
        // Fence the registrations before changing any native query values.
        ELEMENTS.with(|entries| {
            let mut entries = entries.borrow_mut();
            for object in state.elements.values() {
                entries.remove(&object.0);
            }
        });
        unsafe {
            send1::<_, ()>(
                self.view,
                sel("setAccessibilityChildren:"),
                ptr::null_mut::<()>(),
            )
        };
        let State {
            elements,
            selections,
            ..
        } = &mut *state;
        selections.reset(elements);
        for element in elements.values() {
            unsafe { clear(element.0) };
        }
    }

    pub(super) fn detach(&self) {
        if self.detached.replace(true) {
            return;
        }
        let _pool = AutoreleasePool::new();
        self.invalidate();
        self.state.take();
        unsafe {
            send1::<_, ()>(
                self.view,
                sel("setAccessibilityRole:"),
                self.original_role.0,
            );
            send1::<_, ()>(
                self.view,
                sel("setAccessibilityElement:"),
                self.original_is_element,
            );
        }
    }
}

fn with_element(object: Id, f: impl FnOnce(&Publication, &mut State, u64) -> bool) -> bool {
    if unsafe { pthread_main_np() } == 0 {
        return false;
    }
    ELEMENTS
        .try_with(|entries| {
            let Some((weak, id, generation)) = entries
                .try_borrow()
                .ok()
                .and_then(|entries| entries.get(&object).cloned())
            else {
                return false;
            };
            let Some(owner) = weak.upgrade() else {
                return false;
            };
            let Ok(mut state) = owner.state.try_borrow_mut() else {
                return false;
            };
            state.live && state.generation == generation && f(&owner, &mut state, id)
        })
        .unwrap_or(false)
}

/// Whether an element takes focus while disabled.
fn keeps_focus(values: &Values, id: u64) -> bool {
    matches!(values.get(&id), Some(AccessibilityValue::Tab { .. }))
}

fn supports(state: &State, id: u64, action: AccessibilityAction) -> bool {
    state
        .nodes
        .iter()
        .find(|node| node.id == id)
        .is_some_and(|node| {
            (node.enabled || action == AccessibilityAction::Focus && keeps_focus(&state.values, id))
                && match action {
                    AccessibilityAction::Focus => node.focusable,
                    AccessibilityAction::Press => node.pressable,
                    AccessibilityAction::Increment | AccessibilityAction::Decrement => matches!(
                        state.values.get(&id),
                        Some(AccessibilityValue::Thumb { .. })
                    ),
                }
        })
}

fn enqueue(object: Id, action: AccessibilityAction) -> bool {
    with_element(object, |owner, state, id| {
        let Some(events) = owner.events.upgrade() else {
            return false;
        };
        if events.closed.get() || state.pending.is_some() || !supports(state, id, action) {
            return false;
        }
        state.pending = Some((id, action));
        events.redraw.set(true);
        true
    })
}

unsafe extern "C" fn press(object: Id, _: Sel) -> ObjcBool {
    to_objc_bool(enqueue(object, AccessibilityAction::Press))
}
unsafe extern "C" fn increment(object: Id, _: Sel) -> ObjcBool {
    to_objc_bool(enqueue(object, AccessibilityAction::Increment))
}
unsafe extern "C" fn decrement(object: Id, _: Sel) -> ObjcBool {
    to_objc_bool(enqueue(object, AccessibilityAction::Decrement))
}
unsafe extern "C" fn set_focused(object: Id, _: Sel, focused: ObjcBool) {
    if from_objc_bool(focused) {
        enqueue(object, AccessibilityAction::Focus);
    }
}
unsafe extern "C" fn is_focused(object: Id, _: Sel) -> ObjcBool {
    to_objc_bool(with_element(object, |_, state, id| state.focus == Some(id)))
}
// AppKit can report AXFocused as writable on a press-only element even
// when isAccessibilitySelectorAllowed: rejects setAccessibilityFocused:.
// The owner handles a focus request and the writes of a text editor.
unsafe extern "C" fn settable(object: Id, _: Sel, attribute: Id) -> ObjcBool {
    let is = |name: Id| from_objc_bool(send1(attribute, sel("isEqualToString:"), name));
    let text = if is(NSAccessibilityValueAttribute) || is(NSAccessibilitySelectedTextAttribute) {
        Some(true)
    } else if is(NSAccessibilitySelectedTextRangeAttribute) {
        Some(false)
    } else if is(NSAccessibilityFocusedAttribute) {
        None
    } else {
        return to_objc_bool(false);
    };
    to_objc_bool(with_element(object, |_, state, id| match text {
        Some(text) => text::may_write(state, id, text),
        None => supports(state, id, AccessibilityAction::Focus),
    }))
}
unsafe extern "C" fn allowed(object: Id, _: Sel, selector: Sel) -> ObjcBool {
    if let Some(text) = text::written_by(selector) {
        return to_objc_bool(with_element(object, |_, state, id| {
            text::may_write(state, id, text)
        }));
    }
    let action = if selector == sel_registerName(c"setAccessibilityFocused:".as_ptr()) {
        AccessibilityAction::Focus
    } else if selector == sel_registerName(c"accessibilityPerformPress".as_ptr()) {
        AccessibilityAction::Press
    } else if selector == sel_registerName(c"accessibilityPerformIncrement".as_ptr()) {
        AccessibilityAction::Increment
    } else if selector == sel_registerName(c"accessibilityPerformDecrement".as_ptr()) {
        AccessibilityAction::Decrement
    } else if [
        c"setAccessibilityMinValue:",
        c"setAccessibilityMaxValue:",
        c"setAccessibilitySelectedTextRanges:",
        c"setAccessibilityVisibleCharacterRange:",
        c"setAccessibilityNumberOfCharacters:",
    ]
    .iter()
    .any(|name| selector == sel_registerName(name.as_ptr()))
    {
        // Only publication writes cached values. Even an ordinary button or
        // static label inherits these setters from NSAccessibilityElement.
        return to_objc_bool(false);
    } else {
        return to_objc_bool(true);
    };
    to_objc_bool(with_element(object, |_, state, id| {
        supports(state, id, action)
    }))
}

/// An `NSPoint` in screen coordinates.
#[repr(C)]
#[derive(Clone, Copy)]
struct HitPoint {
    x: f64,
    y: f64,
}

/// Where an element was painted, if its publication said.
fn painted_at(object: Id) -> Option<u32> {
    ELEMENTS
        .try_with(|entries| {
            let (owner, id, _) = entries.try_borrow().ok()?.get(&object).cloned()?;
            let owner = owner.upgrade()?;
            let state = owner.state.try_borrow().ok()?;
            state.paint.get(&id).copied()
        })
        .ok()
        .flatten()
}

/// Of the published elements under `point` below `parent`, keep in `best` the one
/// painted last. Where the publication did not say, that is the one in the most
/// popups and, of those, the last in order. A parent's frame does not bound its
/// children: a submenu lies outside the item that opens it.
unsafe fn find_hit(parent: Id, point: HitPoint, popups: usize, best: &mut Option<(usize, Id)>) {
    let children: Id = send0(parent, sel("accessibilityChildren"));
    if children.is_null() {
        return;
    }
    for index in 0..send0::<usize>(children, sel("count")) {
        let child: Id = send1(children, sel("objectAtIndex:"), index);
        // Anything else, such as a native editor, is left to AppKit.
        if !from_objc_bool(send1(child, sel("isKindOfClass:"), element_class())) {
            continue;
        }
        let role: Id = send0(child, sel("accessibilityRole"));
        let popup = [
            NSAccessibilityMenuRole,
            NSAccessibilityListRole,
            NSAccessibilityHelpTagRole,
        ]
        .into_iter()
        .any(|popup| from_objc_bool(send1(role, sel("isEqualToString:"), popup)));
        let popups = popups + usize::from(popup);
        let rank = painted_at(child).map_or(popups, |at| at as usize);
        let frame = send0_rect(child, sel("accessibilityFrame"));
        if (frame.x..frame.x + frame.width).contains(&point.x)
            && (frame.y..frame.y + frame.height).contains(&point.y)
            && best.is_none_or(|(above, _)| rank >= above)
        {
            *best = Some((rank, child));
        }
        find_hit(child, point, popups, best);
    }
}

/// `accessibilityHitTest:` of an owned window's content view. NSView asks no
/// further than its direct children.
unsafe extern "C" fn view_hit_test(view: Id, selector: Sel, point: HitPoint) -> Id {
    let mut best = None;
    find_hit(view, point, 0, &mut best);
    if let Some((_, element)) = best {
        return element;
    }
    #[repr(C)]
    struct Super {
        receiver: Id,
        class: Id,
    }
    let parent = Super {
        receiver: view,
        class: class("NSView"),
    };
    let send: unsafe extern "C" fn(*const Super, Sel, HitPoint) -> Id =
        std::mem::transmute(objc_msgSendSuper as *const ());
    send(&parent, selector, point)
}

/// The class of an owned window's content view.
pub(super) fn content_view_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| unsafe {
        let cls = objc_allocateClassPair(class("NSView"), c"MikuiOwnedContentView".as_ptr(), 0);
        assert!(!cls.is_null(), "could not allocate MikuiOwnedContentView");
        assert!(from_objc_bool(class_addMethod(
            cls,
            sel("accessibilityHitTest:"),
            view_hit_test as *const _,
            c"@32@0:8{CGPoint=dd}16".as_ptr(),
        )));
        objc_registerClassPair(cls);
        cls as usize
    }) as Id
}

fn element_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| unsafe {
        let cls = objc_allocateClassPair(
            class("NSAccessibilityElement"),
            c"MikuiOwnedAccessibilityElement".as_ptr(),
            0,
        );
        if cls.is_null() {
            return 0;
        }
        // Exact BOOL and setter encodings match the AppKit host pilot.
        #[cfg(target_arch = "aarch64")]
        let (get, set, allow) = (c"B16@0:8", c"v20@0:8B16", c"B24@0:8:16");
        #[cfg(target_arch = "x86_64")]
        let (get, set, allow) = (c"c16@0:8", c"v20@0:8c16", c"c24@0:8:16");
        #[cfg(target_arch = "aarch64")]
        let attribute = c"B24@0:8@16";
        #[cfg(target_arch = "x86_64")]
        let attribute = c"c24@0:8@16";
        for (selector, imp, encoding) in [
            ("accessibilityPerformPress", press as *const _, get),
            ("accessibilityPerformIncrement", increment as *const _, get),
            ("accessibilityPerformDecrement", decrement as *const _, get),
            ("setAccessibilityFocused:", set_focused as *const _, set),
            ("isAccessibilityFocused", is_focused as *const _, get),
            (
                "accessibilityIsAttributeSettable:",
                settable as *const _,
                attribute,
            ),
            (
                "isAccessibilitySelectorAllowed:",
                allowed as *const _,
                allow,
            ),
        ]
        .into_iter()
        .chain(text::methods())
        {
            if !from_objc_bool(class_addMethod(cls, sel(selector), imp, encoding.as_ptr())) {
                objc_disposeClassPair(cls);
                return 0;
            }
        }
        objc_registerClassPair(cls);
        cls as usize
    }) as Id
}

unsafe fn set_children(parent: Id, children: impl Iterator<Item = Id>) {
    let array: Id = send0(class("NSMutableArray"), sel("array"));
    for object in children {
        send1::<_, ()>(array, sel("addObject:"), object);
    }
    send1::<_, ()>(parent, sel("setAccessibilityChildren:"), array);
}

unsafe fn clear(object: Id) {
    for selector in [
        "setAccessibilityChildren:",
        "setAccessibilityParent:",
        "setAccessibilityLabel:",
        "setAccessibilityValue:",
        "setAccessibilityMinValue:",
        "setAccessibilityMaxValue:",
        "setAccessibilityHelp:",
        "setAccessibilityRole:",
        "setAccessibilitySubrole:",
    ] {
        send1::<_, ()>(object, sel(selector), ptr::null_mut::<()>());
    }
    send1::<_, ()>(object, sel("setAccessibilityNumberOfCharacters:"), 0_isize);
    send1::<_, ()>(object, sel("setAccessibilityElement:"), to_objc_bool(false));
    send1::<_, ()>(object, sel("setAccessibilityEnabled:"), to_objc_bool(false));
    send1::<_, ()>(
        object,
        sel("setAccessibilityExpanded:"),
        to_objc_bool(false),
    );
    send1::<_, ()>(
        object,
        sel("setAccessibilitySelected:"),
        to_objc_bool(false),
    );
    send1::<_, ()>(
        object,
        sel("setAccessibilityFrame:"),
        NSRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
    );
}

/// Exclusive, main-thread accessibility lease for an owned window's content
/// view. Dropping it clears children and retires retained native elements.
pub struct AccessibilityAttachment<'window> {
    window: &'window AppKitWindow,
    publication: Rc<Publication>,
}

impl<'window> AccessibilityAttachment<'window> {
    /// Lease the view if the window is open and its accessibility children
    /// are unclaimed. The host must leave this view's AX properties to the
    /// lease while it is active.
    pub fn attach(window: &'window AppKitWindow) -> Option<Self> {
        if window.is_closed() || window.events.accessibility.borrow().upgrade().is_some() {
            return None;
        }
        let _pool = AutoreleasePool::new();
        let view = window.content_view().as_raw().as_ptr();
        unsafe {
            let children: Id = send0(view, sel("accessibilityChildren"));
            if send0::<usize>(children, sel("count")) != 0 || element_class().is_null() {
                return None;
            }
            let role: Id = send0(view, sel("accessibilityRole"));
            let original_role = Element(send0(role, sel("retain")));
            let original_is_element = send0(view, sel("isAccessibilityElement"));
            let publication = Rc::new(Publication {
                view,
                events: Rc::downgrade(&window.events),
                state: RefCell::default(),
                publishing: RefCell::default(),
                original_role,
                original_is_element,
                detached: std::cell::Cell::new(false),
            });
            *window.events.accessibility.borrow_mut() = Rc::downgrade(&publication);
            send1::<_, ()>(view, sel("setAccessibilityRole:"), NSAccessibilityGroupRole);
            send1::<_, ()>(view, sel("setAccessibilityElement:"), to_objc_bool(true));
            Some(Self {
                window,
                publication,
            })
        }
    }

    /// Clear cached native values and queued actions at the start of a frame.
    /// If this frame cannot publish, call [Self::note_unpublished_frame].
    pub fn invalidate(&self) {
        self.publication.invalidate();
    }

    /// Clear the publication for a host change outside a frame turn.
    pub fn invalidate_between_frames(&self) {
        self.publication.invalidate_between_frames();
    }

    /// Record a frame turn that ended with the attachment empty. The next
    /// publication must announce any restored children and focus, even when
    /// they match the values announced before the gap.
    pub fn note_unpublished_frame(&self) {
        self.publication.state.borrow_mut().note_unpublished_frame();
    }

    /// Ticket for the current unclosed window and geometry generation.
    pub fn generation(&self) -> Option<AccessibilityGeneration> {
        let number = self.publication.state.borrow().generation;
        if self.window.is_closed() || number == u64::MAX {
            return None;
        }
        Some(AccessibilityGeneration {
            owner: Rc::downgrade(&self.publication),
            number,
            geometry: Geometry::read(self.window, self.publication.view)?,
        })
    }

    fn is_current(&self, ticket: &AccessibilityGeneration) -> bool {
        !self.window.is_closed()
            && ticket.owner.ptr_eq(&Rc::downgrade(&self.publication))
            && Some(ticket.geometry) == Geometry::read(self.window, self.publication.view)
            && self.publication.state.borrow().generation == ticket.number
    }

    fn review(&self, ticket: &AccessibilityGeneration) -> bool {
        let current = self.is_current(ticket);
        if !current && self.publication.state.borrow().generation == ticket.number {
            self.invalidate_between_frames();
            self.window.request_redraw();
        }
        current
    }

    /// Take one queued action on the owner thread. Revalidate it against
    /// current application routes before invalidating and executing it.
    pub fn take_action(&self) -> Option<(u64, AccessibilityAction)> {
        let (pending, published_geometry, number) = {
            let mut state = self.publication.state.borrow_mut();
            (state.pending.take()?, state.geometry, state.generation)
        };
        let ticket = AccessibilityGeneration {
            owner: Rc::downgrade(&self.publication),
            number,
            geometry: published_geometry?,
        };
        self.review(&ticket).then_some(pending)
    }

    /// Publish a complete preorder tree after the host presents its frame.
    /// A changed generation, invalid tree, or failed allocation leaves
    /// an invalidated attachment empty.
    pub fn publish(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
    ) -> bool {
        self.publish_with_values(ticket, nodes, focus, HashMap::new())
    }

    /// Publish as in [Self::publish], treating the specified [AccessibilityRole::Button]
    /// nodes as native checkboxes. Keys are node IDs and `None` means mixed.
    /// Unknown IDs and non-button roles reject the whole candidate.
    pub fn publish_with_checkboxes(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        checkboxes: HashMap<u64, Option<bool>>,
    ) -> bool {
        self.publish_with_controls(ticket, nodes, focus, checkboxes, &[], None)
    }

    /// Publish with native menu roles for the indicated group IDs. Direct
    /// disclosure children of a bar and button children of its floating menu
    /// keep the same state and request checks as ordinary controls.
    pub fn publish_with_menus(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        bars: &[u64],
        popup: Option<u64>,
    ) -> bool {
        self.publish_with_controls(ticket, nodes, focus, HashMap::new(), bars, popup)
    }

    /// Publish checkbox values and menu roles in a single frame transaction.
    /// A popup command cannot also be a checkbox.
    pub fn publish_with_controls(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        checkboxes: HashMap<u64, Option<bool>>,
        bars: &[u64],
        popup: Option<u64>,
    ) -> bool {
        self.publish_with_roles(
            ticket,
            nodes,
            focus,
            AccessibilityControls {
                checkboxes,
                ..Default::default()
            },
            bars,
            popup,
        )
    }

    /// Publish menu, checkbox and combo box roles together. Combo box editors
    /// expose their disclosure's expanded state and cannot also be menu triggers.
    pub fn publish_with_roles(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        controls: AccessibilityControls,
        bars: &[u64],
        popup: Option<u64>,
    ) -> bool {
        let mut values: Values = controls
            .checkboxes
            .into_iter()
            .map(|(id, checked)| (id, AccessibilityValue::Checkbox(checked)))
            .collect();
        for id in controls.comboboxes {
            if values.insert(id, AccessibilityValue::Combobox).is_some() {
                return false;
            }
        }
        self.publish_with_values_and_menus(ticket, nodes, focus, values, bars, popup)
    }

    /// Publish a complete tree with [AccessibilityValue] specializations by
    /// node ID. Unknown IDs, incompatible roles and pressable editors reject
    /// the entire candidate. Text fields use their node name as the AX label.
    pub fn publish_with_values(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: HashMap<u64, AccessibilityValue>,
    ) -> bool {
        self.publish_with_values_and_menus(ticket, nodes, focus, values, &[], None)
    }

    /// Publish typed values and native menu roles in one transaction.
    /// Popup commands cannot also carry a control value.
    pub fn publish_with_values_and_menus(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: HashMap<u64, AccessibilityValue>,
        bars: &[u64],
        popup: Option<u64>,
    ) -> bool {
        self.publish_ordered(
            ticket,
            nodes,
            focus,
            values,
            (bars, popup),
            Default::default(),
        )
    }

    /// [Self::publish_with_values], with where each element was painted: of
    /// two elements under a point, the one with the higher number is on top.
    /// Numbers may repeat, and then the later or inner element is on top.
    /// Without this, menus, lists and help tags are taken to be above the rest.
    pub fn publish_in_paint_order(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: HashMap<u64, AccessibilityValue>,
        paint: HashMap<u64, u32>,
    ) -> bool {
        self.publish_ordered(
            ticket,
            nodes,
            focus,
            values,
            (&[], None),
            AccessibilityExtras {
                paint,
                ..Default::default()
            },
        )
    }

    /// [Self::publish_in_paint_order], with the selected part of static texts
    /// and headings. A range is in bytes of the node's name; an empty one says
    /// that nothing of this text is selected, and a node without one answers
    /// as AppKit's elements do. A range that does not fit its node is left out.
    /// `NSAccessibilitySelectedTextChangedNotification` is posted for each
    /// element whose selected part changed.
    pub fn publish_with_selection(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: HashMap<u64, AccessibilityValue>,
        paint: HashMap<u64, u32>,
        selection: HashMap<u64, Range<usize>>,
    ) -> bool {
        self.publish_ordered(
            ticket,
            nodes,
            focus,
            values,
            (&[], None),
            AccessibilityExtras {
                paint,
                selection,
                ..Default::default()
            },
        )
    }

    /// [Self::publish_with_selection], with the text editors among the nodes.
    /// Each gives its selection or caret, the selected text and the number of
    /// characters, and records the writes of a client that its
    /// [AccessibilityEditor] allows: see [Self::take_text_requests].
    pub fn publish_with_editors(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: HashMap<u64, AccessibilityValue>,
        extras: AccessibilityExtras,
    ) -> bool {
        self.publish_ordered(ticket, nodes, focus, values, (&[], None), extras)
    }

    fn publish_ordered(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: Values,
        (bars, popup): (&[u64], Option<u64>),
        extras: AccessibilityExtras,
    ) -> bool {
        // Notification callbacks can invalidate or detach this candidate.
        // Keep its element transaction exclusive until that reentry is reviewed.
        let Ok(_publishing) = self.publication.publishing.try_borrow_mut() else {
            return false;
        };
        let published = self.publish_candidate(ticket, nodes, focus, values, (bars, popup), extras);
        let mut state = self.publication.state.borrow_mut();
        state.finish_publication(published);
        published
    }

    fn publish_candidate(
        &self,
        ticket: AccessibilityGeneration,
        nodes: Vec<AccessibilityNode>,
        focus: Option<u64>,
        values: Values,
        (bars, popup): (&[u64], Option<u64>),
        extras: AccessibilityExtras,
    ) -> bool {
        let AccessibilityExtras {
            paint,
            selection,
            mut editors,
        } = extras;
        if !self.is_current(&ticket) {
            return false;
        }
        let _pool = AutoreleasePool::new();
        let view = self.publication.view;
        let mut state = self.publication.state.borrow_mut();
        if state.live {
            return false;
        }
        let Some((children, roles)) = review_tree(&nodes, &values, bars, popup) else {
            return false;
        };
        // Stage new objects before touching the native child lists.
        let mut new_elements = HashMap::new();
        for node in nodes
            .iter()
            .filter(|node| !state.elements.contains_key(&node.id))
        {
            let object: Id = unsafe { send0(element_class(), sel("new")) };
            if object.is_null() {
                return false;
            }
            new_elements.insert(node.id, Element(object));
        }
        let new_ids: Vec<_> = new_elements.keys().copied().collect();
        state.elements.extend(new_elements);
        let focus = focus.filter(|id| {
            nodes.iter().any(|node| {
                node.id == *id && node.focusable && (node.enabled || keeps_focus(&values, *id))
            })
        });
        for node in &nodes {
            let object = state.elements[&node.id].0;
            unsafe {
                let value = values.get(&node.id);
                let role = match node.role {
                    AccessibilityRole::Disclosure { .. } | AccessibilityRole::Button
                        if matches!(value, Some(AccessibilityValue::MenuItem { .. })) =>
                    {
                        if node.parent.is_some_and(|id| {
                            matches!(values.get(&id), Some(AccessibilityValue::MenuBar))
                        }) {
                            NSAccessibilityMenuBarItemRole
                        } else {
                            NSAccessibilityMenuItemRole
                        }
                    }
                    AccessibilityRole::Group if matches!(value, Some(AccessibilityValue::Menu)) => {
                        NSAccessibilityMenuRole
                    }
                    AccessibilityRole::Group
                        if matches!(value, Some(AccessibilityValue::MenuBar)) =>
                    {
                        NSAccessibilityMenuBarRole
                    }
                    AccessibilityRole::Group
                        if matches!(value, Some(AccessibilityValue::ListBox)) =>
                    {
                        NSAccessibilityListRole
                    }
                    AccessibilityRole::Group
                        if matches!(value, Some(AccessibilityValue::TabList)) =>
                    {
                        NSAccessibilityTabGroupRole
                    }
                    AccessibilityRole::Button
                        if matches!(value, Some(AccessibilityValue::Tab { .. })) =>
                    {
                        NSAccessibilityRadioButtonRole
                    }
                    AccessibilityRole::Button
                        if matches!(value, Some(AccessibilityValue::ListOption { .. })) =>
                    {
                        NSAccessibilityStaticTextRole
                    }
                    AccessibilityRole::Disclosure { .. }
                        if matches!(value, Some(AccessibilityValue::PopUpButton { .. })) =>
                    {
                        NSAccessibilityPopUpButtonRole
                    }
                    AccessibilityRole::StaticText
                        if matches!(value, Some(AccessibilityValue::HelpTag)) =>
                    {
                        NSAccessibilityHelpTagRole
                    }
                    AccessibilityRole::Group if bars.contains(&node.id) => {
                        NSAccessibilityMenuBarRole
                    }
                    AccessibilityRole::Group if popup == Some(node.id) => NSAccessibilityMenuRole,
                    AccessibilityRole::Disclosure { .. }
                        if node.parent.is_some_and(|id| bars.contains(&id)) =>
                    {
                        NSAccessibilityMenuBarItemRole
                    }
                    AccessibilityRole::Button if popup.is_some() && node.parent == popup => {
                        NSAccessibilityMenuItemRole
                    }
                    AccessibilityRole::Group | AccessibilityRole::Navigation => {
                        NSAccessibilityGroupRole
                    }
                    AccessibilityRole::StaticText
                        if matches!(value, Some(AccessibilityValue::Heading(_))) =>
                    {
                        ns_string("AXHeading")
                    }
                    AccessibilityRole::StaticText
                        if value.is_some_and(AccessibilityValue::is_progress) =>
                    {
                        NSAccessibilityProgressIndicatorRole
                    }
                    AccessibilityRole::StaticText
                        if matches!(
                            value,
                            Some(
                                AccessibilityValue::TextField(_)
                                    | AccessibilityValue::SecureTextField { .. }
                            )
                        ) =>
                    {
                        NSAccessibilityTextFieldRole
                    }
                    AccessibilityRole::StaticText
                        if matches!(value, Some(AccessibilityValue::TextArea(_))) =>
                    {
                        NSAccessibilityTextAreaRole
                    }
                    AccessibilityRole::StaticText
                        if matches!(
                            value,
                            Some(
                                AccessibilityValue::Slider { .. }
                                    | AccessibilityValue::Thumb { .. }
                            )
                        ) =>
                    {
                        NSAccessibilitySliderRole
                    }
                    AccessibilityRole::StaticText => NSAccessibilityStaticTextRole,
                    AccessibilityRole::Button
                        if matches!(value, Some(AccessibilityValue::Radio(_))) =>
                    {
                        NSAccessibilityRadioButtonRole
                    }
                    AccessibilityRole::Button
                        if matches!(value, Some(AccessibilityValue::Checkbox(_))) =>
                    {
                        NSAccessibilityCheckBoxRole
                    }
                    AccessibilityRole::Disclosure { .. } if value.is_some() => {
                        NSAccessibilityComboBoxRole
                    }
                    AccessibilityRole::Button | AccessibilityRole::Disclosure { .. } => {
                        NSAccessibilityButtonRole
                    }
                    AccessibilityRole::Link { .. } => NSAccessibilityLinkRole,
                };
                send1::<_, ()>(object, sel("setAccessibilityRole:"), role);
                let ax_value = match value {
                    Some(
                        AccessibilityValue::TextField(text)
                        | AccessibilityValue::TextArea(text)
                        | AccessibilityValue::Chart(text),
                    ) => Some(ns_string(text)),
                    Some(AccessibilityValue::SecureTextField { characters }) => {
                        Some(ns_string(&"•".repeat(*characters)))
                    }
                    // AX uses numeric 0/1/2 for off/on/mixed.
                    Some(AccessibilityValue::Checkbox(checked)) => Some(send1::<_, Id>(
                        class("NSNumber"),
                        sel("numberWithInt:"),
                        checked.map_or(2, i32::from),
                    )),
                    Some(
                        AccessibilityValue::ToggleButton(pressed)
                        | AccessibilityValue::Radio(pressed)
                        | AccessibilityValue::Tab { selected: pressed },
                    ) => Some(send1(
                        class("NSNumber"),
                        sel("numberWithInt:"),
                        i32::from(*pressed),
                    )),
                    Some(AccessibilityValue::Heading(level)) => Some(send1(
                        class("NSNumber"),
                        sel("numberWithInt:"),
                        i32::from(*level),
                    )),
                    // AX has no setter for a menu mark on this element: the
                    // value carries it, as on a checkbox.
                    Some(AccessibilityValue::MenuItem {
                        checked: Some(checked),
                    }) => Some(send1(
                        class("NSNumber"),
                        sel("numberWithInt:"),
                        i32::from(*checked),
                    )),
                    Some(AccessibilityValue::PopUpButton { selected }) => Some(ns_string(selected)),
                    Some(AccessibilityValue::ComboboxText(text)) => Some(ns_string(text)),
                    Some(
                        AccessibilityValue::Combobox
                        | AccessibilityValue::Menu
                        | AccessibilityValue::MenuBar
                        | AccessibilityValue::ListBox
                        | AccessibilityValue::TabList
                        | AccessibilityValue::MenuItem { checked: None }
                        | AccessibilityValue::ListOption { .. }
                        | AccessibilityValue::HelpTag
                        | AccessibilityValue::Dialog
                        | AccessibilityValue::AlertDialog
                        | AccessibilityValue::Slider { .. }
                        | AccessibilityValue::Thumb { .. }
                        | AccessibilityValue::Progress { .. }
                        | AccessibilityValue::IndeterminateProgress,
                    )
                    | None => None,
                };
                if let Some(value) = ax_value {
                    send1::<_, ()>(object, sel("setAccessibilityValue:"), value);
                } else if matches!(value, Some(AccessibilityValue::Combobox)) {
                    // An editor that stops saying its text keeps none.
                    send1::<_, ()>(object, sel("setAccessibilityValue:"), ptr::null_mut::<()>());
                }
                // AppKit has no alert dialog subrole of its own: this is the
                // one a web browser publishes, which VoiceOver reads as one.
                let subrole = match value {
                    Some(AccessibilityValue::Dialog) => Some("AXDialog"),
                    Some(AccessibilityValue::AlertDialog) => Some("AXApplicationAlertDialog"),
                    Some(AccessibilityValue::Tab { .. }) => Some("AXTabButton"),
                    _ => None,
                };
                if let Some(subrole) = subrole {
                    send1::<_, ()>(object, sel("setAccessibilitySubrole:"), ns_string(subrole));
                }
                let range = match value {
                    Some(AccessibilityValue::Progress { value, max }) => Some((0., *value, *max)),
                    Some(
                        AccessibilityValue::Slider { min, value, max }
                        | AccessibilityValue::Thumb {
                            min, value, max, ..
                        },
                    ) => Some((*min, *value, *max)),
                    _ => None,
                };
                if let Some((min, value, max)) = range {
                    for (setter, number) in [
                        ("setAccessibilityMinValue:", min),
                        ("setAccessibilityMaxValue:", max),
                        ("setAccessibilityValue:", value),
                    ] {
                        let number: Id = send1(class("NSNumber"), sel("numberWithDouble:"), number);
                        send1::<_, ()>(object, sel(setter), number);
                    }
                }
                if let Some(AccessibilityValue::Thumb { vertical, text, .. }) = value {
                    // NSAccessibilityOrientation: 1 is vertical, 2 horizontal.
                    let orientation: isize = if *vertical { 1 } else { 2 };
                    send1::<_, ()>(object, sel("setAccessibilityOrientation:"), orientation);
                    if let Some(text) = text {
                        let text = ns_string(text);
                        send1::<_, ()>(object, sel("setAccessibilityValueDescription:"), text);
                    }
                }
                if node.role == AccessibilityRole::Navigation {
                    send1::<_, ()>(
                        object,
                        sel("setAccessibilitySubrole:"),
                        ns_string("AXLandmarkNavigation"),
                    );
                }
                if matches!(value, Some(AccessibilityValue::SecureTextField { .. })) {
                    send1::<_, ()>(
                        object,
                        sel("setAccessibilitySubrole:"),
                        NSAccessibilitySecureTextFieldSubrole,
                    );
                }
                if let AccessibilityRole::Disclosure { expanded } = node.role {
                    send1::<_, ()>(
                        object,
                        sel("setAccessibilityExpanded:"),
                        to_objc_bool(expanded),
                    );
                }
                if let AccessibilityRole::Link { current } = node.role {
                    send1::<_, ()>(
                        object,
                        sel("setAccessibilitySelected:"),
                        to_objc_bool(current),
                    );
                }
                if let Some(AccessibilityValue::ListOption { selected }) = value {
                    send1::<_, ()>(
                        object,
                        sel("setAccessibilitySelected:"),
                        to_objc_bool(*selected),
                    );
                }
                if let Some(name) = &node.name {
                    let text =
                        value.is_none() || matches!(value, Some(AccessibilityValue::HelpTag));
                    let selector = if node.role == AccessibilityRole::StaticText && text {
                        "setAccessibilityValue:"
                    } else {
                        "setAccessibilityLabel:"
                    };
                    send1::<_, ()>(object, sel(selector), ns_string(name));
                }
                if let Some(help) = &node.help {
                    send1::<_, ()>(object, sel("setAccessibilityHelp:"), ns_string(help));
                }
                let parent = node.parent.map_or(view, |id| state.elements[&id].0);
                send1::<_, ()>(object, sel("setAccessibilityParent:"), parent);
                send1::<_, ()>(
                    object,
                    sel("setAccessibilityFrame:"),
                    ticket.geometry.screen_frame(view, node.bounds),
                );
                send1::<_, ()>(
                    object,
                    sel("setAccessibilityEnabled:"),
                    to_objc_bool(node.enabled),
                );
                send1::<_, ()>(object, sel("setAccessibilityElement:"), to_objc_bool(true));
                set_children(
                    object,
                    children
                        .get(&Some(node.id))
                        .iter()
                        .flat_map(|ids| ids.iter())
                        .map(|id| state.elements[id].0),
                );
            }
        }
        unsafe {
            set_children(
                view,
                children
                    .get(&None)
                    .iter()
                    .flat_map(|ids| ids.iter())
                    .map(|id| state.elements[id].0),
            );
        }
        {
            let State {
                elements,
                selections,
                ..
            } = &mut *state;
            editors.retain(|id, _| values.get(id).is_some_and(AccessibilityValue::is_editor));
            selections.apply(&nodes, &values, &selection, &editors, elements);
        }
        ELEMENTS.with(|entries| {
            let mut entries = entries.borrow_mut();
            let owner = Rc::downgrade(&self.publication);
            for &id in roles.keys() {
                let element = &state.elements[&id];
                entries.insert(element.0, (owner.clone(), id, ticket.number));
            }
        });
        state.live = true;
        state.nodes = nodes;
        // With their elements, before any post: a callback may hit test.
        state.paint = paint;
        state.editors = editors;
        state.focus = focus;
        state.geometry = Some(ticket.geometry);
        let changed_values: Vec<_> = state
            .nodes
            .iter()
            .filter_map(|node| {
                let value = values.get(&node.id)?;
                let previous = state.delivered_values.get(&node.id)?;
                // A password before and after: the count of a field that was
                // only shown or hidden is not one of its text.
                let secure = |value| matches!(value, &AccessibilityValue::SecureTextField { .. });
                let replaced = secure(previous)
                    && secure(value)
                    && state.editors.get(&node.id).is_some_and(|editor| {
                        state
                            .delivered_text_changes
                            .get(&node.id)
                            .is_some_and(|&delivered| delivered != editor.text_changes)
                    });
                (value.changed_from(previous) || replaced).then(|| (node.id, value.clone()))
            })
            .collect();
        let layout_changed = state.announce_layout(values);
        let reselected = state.selections.changed(&state.nodes, &new_ids);
        drop(state);
        if layout_changed {
            unsafe {
                NSAccessibilityPostNotification(view, NSAccessibilityLayoutChangedNotification)
            };
        }
        let mut current = self.review(&ticket);
        for (id, value) in changed_values {
            if !current {
                break;
            }
            let target = {
                let mut state = self.publication.state.borrow_mut();
                let target = Element(unsafe { send0(state.elements[&id].0, sel("retain")) });
                // Count this call even if its own observer invalidates the ticket.
                state.delivered_values.insert(id, value);
                if let Some(count) = state.editors.get(&id).map(|editor| editor.text_changes) {
                    state.delivered_text_changes.insert(id, count);
                }
                target
            };
            unsafe {
                NSAccessibilityPostNotification(target.0, NSAccessibilityValueChangedNotification)
            };
            current = self.review(&ticket);
        }
        for id in reselected {
            if !current {
                break;
            }
            let target = {
                let mut state = self.publication.state.borrow_mut();
                let target = Element(unsafe { send0(state.elements[&id].0, sel("retain")) });
                state.selections.announced(id);
                target
            };
            unsafe { selection::post_changed(target.0) };
            current = self.review(&ticket);
        }
        if current {
            let focus_notification = {
                let mut state = self.publication.state.borrow_mut();
                state.announce_focus().then(|| {
                    let target = focus.map_or(view, |id| state.elements[&id].0);
                    Element(unsafe { send0(target, sel("retain")) })
                })
            };
            if let Some(target) = focus_notification {
                unsafe {
                    NSAccessibilityPostNotification(
                        target.0,
                        NSAccessibilityFocusedUIElementChangedNotification,
                    )
                };
            }
        }
        let published = current && self.review(&ticket);
        {
            let mut state = self.publication.state.borrow_mut();
            if published {
                state.elements.retain(|id, _| roles.contains_key(id));
            } else {
                // Preserve the last successful objects so an aborted omission
                // cannot retire them. Candidate-only objects stay detached.
                for id in new_ids {
                    state.elements.remove(&id);
                }
            }
        }
        published
    }
}

impl Drop for AccessibilityAttachment<'_> {
    fn drop(&mut self) {
        self.publication.detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_changes_require_the_same_control_kind() {
        use AccessibilityValue::{
            Checkbox, Heading, IndeterminateProgress, Progress, Radio, SecureTextField, TextField,
            ToggleButton,
        };
        assert_eq!(Heading(2), Heading(2));
        assert!(Heading(3).changed_from(&Heading(2)));
        assert!(!Heading(2).changed_from(&IndeterminateProgress));
        let empty = TextField(String::new());
        let filled = TextField("é".into());
        assert!(filled.changed_from(&empty));
        assert!(empty.changed_from(&filled));
        assert!(!filled.changed_from(&filled));
        let secure = |characters| SecureTextField { characters };
        assert_eq!(secure(1), secure(1));
        assert!(secure(2).changed_from(&secure(1)));
        assert!(!secure(1).changed_from(&filled));
        assert!(!filled.changed_from(&secure(1)));
        assert!(!filled.changed_from(&Checkbox(None)));
        assert!(!Checkbox(Some(true)).changed_from(&filled));
        for control in [ToggleButton, Radio] {
            assert_eq!(control(true), control(true));
            assert!(!control(false).changed_from(&control(false)));
            assert!(control(true).changed_from(&control(false)));
        }
        assert_ne!(ToggleButton(true), Radio(true));
        assert!(!ToggleButton(true).changed_from(&Radio(false)));
        let progress = Progress {
            value: 0.0,
            max: 1.0,
        };
        assert!(!progress.changed_from(&filled));
        assert!(!filled.changed_from(&IndeterminateProgress));
        assert!(!IndeterminateProgress.changed_from(&Checkbox(None)));
        assert!(progress.changed_from(&IndeterminateProgress));
        assert!(IndeterminateProgress.changed_from(&progress));
        let invalid = Progress {
            value: f64::NAN,
            max: 1.0,
        };
        assert_eq!(invalid, invalid.clone());
    }

    #[test]
    fn unchanged_layout_and_focus_are_announced_once_after_an_empty_turn() {
        let mut state = State {
            nodes: vec![AccessibilityNode {
                id: 1,
                parent: None,
                role: AccessibilityRole::Button,
                name: Some("Button".to_owned()),
                help: None,
                bounds: [20.0, 30.0, 100.0, 40.0],
                enabled: true,
                focusable: true,
                pressable: true,
            }],
            live: true,
            focus: Some(1),
            ..State::default()
        };
        assert!(state.announce_layout(HashMap::new()));
        assert!(state.announce_focus());
        state.finish_publication(true);

        // A temporary invalidation within a successful turn still deduplicates.
        state.live = false;
        state.live = true;
        assert!(!state.announce_layout(HashMap::new()));
        assert!(!state.announce_focus());
        state.finish_publication(true);

        // A failed native publish and a skipped presentation can both leave
        // the attachment empty until a later turn.
        state.live = false;
        state.finish_publication(false);
        state.note_unpublished_frame();
        state.live = true;
        assert!(state.announce_layout(HashMap::new()));
        assert!(state.announce_focus());
        state.finish_publication(true);
        assert!(!state.announce_layout(HashMap::new()));
        assert!(!state.announce_focus());
    }
}
