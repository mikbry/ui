//! UIA for the roles emitted by mapping. Every COM entry resolves its own
//! provider under the same lock that retires the window, including requests
//! for the fragment root itself. A successful Weak upgrade alone proves nothing.
//!
//! A pattern is offered only where the element has its state, and each of its
//! methods checks that again: a client can keep a pattern, or ask any element
//! for its interface. The text of an editor is served by [`text`]. What a
//! request does is decided in
//! [`elements`](crate::app::retained_accessibility::elements).
#![allow(non_snake_case, non_upper_case_globals)]

use super::{mapping, Admissions, Providers};
use crate::app::retained_accessibility::elements::{
    self, Choice, Choices, EditorText, Heard, Refusal, Request,
};
use accesskit::{Action, ActionRequest, Live, Point, Role, Toggled, TreeId, TreeUpdate};
use accesskit_consumer::{Node, NodeId, Tree};
use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;
use std::ptr;
use std::sync::{Arc, OnceLock, RwLock, Weak};
use windows::core::{
    implement, ComObject, Error, IUnknown, IUnknownImpl, Interface, Result, BOOL, BSTR, HRESULT,
    PCWSTR,
};
use windows::Win32::{
    Foundation::{E_ACCESSDENIED, E_OUTOFMEMORY, HWND, POINT},
    Graphics::Gdi::ClientToScreen,
    System::{
        Com::SAFEARRAY,
        Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
        Variant::{
            VARENUM, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_ARRAY, VT_I4, VT_UNKNOWN,
        },
    },
    UI::Accessibility::*,
};

mod events;
mod nullable;
mod text;
use events::Changes;
pub(super) use events::Events;

type ActionHandler = dyn Fn(&Arc<Admissions>, ActionRequest) + Send + Sync;

pub(super) struct Context {
    live: RwLock<Option<WindowTree>>,
    actions: Box<ActionHandler>,
    writer: OnceLock<Box<text::WriteHandler>>,
}

struct WindowTree {
    handle: isize,
    tree: Tree,
    generation: Option<Arc<Admissions>>,
    providers: HashMap<NodeId, ComObject<Provider>>,
    /// Paint ranks of the published frame, by AccessKit ID.
    paint: HashMap<u64, u32>,
    /// What each Select and Combobox of that frame has chosen, by AccessKit ID.
    choices: Choices<u64>,
    /// The triggers of that frame whose press neither opens nor closes them.
    press_apart: HashSet<u64>,
    /// What each text editor of that frame holds, by AccessKit ID.
    editors: HashMap<u64, EditorText>,
    /// What events were raised for, of the last presented frame.
    heard: Heard<NodeId>,
    /// The editors of the last presented frame, likewise.
    heard_editors: HashMap<u64, EditorText>,
}

impl Context {
    pub(super) fn new(
        hwnd: HWND,
        actions: impl Fn(&Arc<Admissions>, ActionRequest) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new_cyclic(|context| {
            let tree = Tree::new(mapping::empty(), false);
            let root = tree.state().root_id();
            Self {
                live: RwLock::new(Some(WindowTree {
                    handle: hwnd.0 as isize,
                    tree,
                    generation: None,
                    providers: HashMap::from([(root, Provider::new(context.clone(), root))]),
                    paint: HashMap::new(),
                    choices: Choices::default(),
                    press_apart: HashSet::new(),
                    editors: HashMap::new(),
                    heard: Heard::default(),
                    heard_editors: HashMap::new(),
                })),
                actions: Box::new(actions),
                writer: OnceLock::new(),
            }
        })
    }

    pub(super) fn retire(&self) {
        // Drain any ongoing HWND accesses before forwarding WM_NCDESTROY.
        // A provider already holding an Arc but still waiting to read sees None.
        self.live.write().unwrap_or_else(|e| e.into_inner()).take();
    }

    pub(super) fn root(&self) -> Option<IRawElementProviderSimple> {
        let guard = self.live.read().ok()?;
        let live = guard.as_ref()?;
        Some(
            live.providers
                .get(&live.tree.state().root_id())?
                .to_interface::<nullable::Simple>()
                .0,
        )
    }

    pub(super) fn update(
        self: &Arc<Self>,
        update: TreeUpdate,
        providers: Option<&Providers>,
    ) -> Events {
        self.change(providers.is_some(), |tree, changes, generation, frame| {
            let (paint, choices, press_apart, editors) = frame;
            *generation = providers.map(|p| p.admissions.clone());
            *choices = providers.map_or_else(Choices::default, |p| {
                p.details.choices.under(|id| p.ids.get(&id).copied())
            });
            *press_apart = providers.map_or_else(HashSet::new, |p| {
                let apart = p.details.press_apart.iter();
                apart.filter_map(|id| p.ids.get(id).copied()).collect()
            });
            *paint = providers.map_or_else(HashMap::new, |p| {
                let painted = p.details.paint.iter();
                painted
                    .filter_map(|(id, &rank)| Some((*p.ids.get(id)?, rank)))
                    .collect()
            });
            *editors = providers.map_or_else(HashMap::new, |p| {
                let held = p.details.editors.iter();
                held.filter_map(|(id, text)| Some((*p.ids.get(id)?, text.clone())))
                    .collect()
            });
            tree.update_and_process_changes(update, changes);
        })
    }

    pub(super) fn focus(self: &Arc<Self>, focused: bool) -> Events {
        self.change(false, |tree, changes, _, _| {
            tree.update_host_focus_state_and_process_changes(focused, changes)
        })
    }

    /// `presented` says the tree after `apply` is that of a presented frame.
    fn change(
        self: &Arc<Self>,
        presented: bool,
        apply: impl FnOnce(
            &mut Tree,
            &mut Changes,
            &mut Option<Arc<Admissions>>,
            (
                &mut HashMap<u64, u32>,
                &mut Choices<u64>,
                &mut HashSet<u64>,
                &mut HashMap<u64, EditorText>,
            ),
        ),
    ) -> Events {
        let mut guard = self.live.write().unwrap_or_else(|e| e.into_inner());
        let Some(live) = guard.as_mut() else {
            return Events::default();
        };
        let mut changes = Changes::new(Arc::downgrade(self), &mut live.providers);
        apply(
            &mut live.tree,
            &mut changes,
            &mut live.generation,
            (
                &mut live.paint,
                &mut live.choices,
                &mut live.press_apart,
                &mut live.editors,
            ),
        );
        if presented {
            changes.editor_changes(live.tree.state(), &live.editors, &live.heard_editors);
            live.heard_editors.clone_from(&live.editors);
        }
        let heard = presented.then_some(&mut live.heard);
        changes.finish(live.tree.state(), &live.choices, heard)
    }
}

impl WindowTree {
    fn hwnd(&self) -> HWND {
        HWND(self.handle as _)
    }

    fn origin(&self) -> Result<Point> {
        let mut point = POINT::default();
        // SAFETY: the provider holds the live read guard through conversion.
        // A failed conversion is never treated as screen origin (0, 0).
        if !unsafe { ClientToScreen(self.hwnd(), &mut point) }.as_bool() {
            return Err(unavailable());
        }
        Ok(Point::new(point.x.into(), point.y.into()))
    }

    fn fragment(&self, node: Option<Node>) -> Result<IRawElementProviderFragment> {
        let node = node.ok_or_else(Error::empty)?;
        Ok(self
            .providers
            .get(&node.id())
            .ok_or_else(unavailable)?
            .to_interface::<nullable::Fragment>()
            .0)
    }
}

fn unavailable() -> Error {
    HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32).into()
}

#[implement(
    nullable::Text,
    nullable::Simple,
    nullable::Fragment,
    nullable::FragmentRoot,
    nullable::SelectionItem,
    IInvokeProvider,
    IRangeValueProvider,
    IExpandCollapseProvider,
    IToggleProvider,
    ISelectionProvider,
    IValueProvider
)]
struct Provider {
    context: Weak<Context>,
    id: NodeId,
}

impl Provider {
    fn new(context: Weak<Context>, id: NodeId) -> ComObject<Self> {
        ComObject::new(Self { context, id })
    }

    fn resolve<T>(&self, f: impl FnOnce(&WindowTree, Node) -> Result<T>) -> Result<T> {
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        let guard = context.live.read().map_err(|_| unavailable())?;
        let live = guard.as_ref().ok_or_else(unavailable)?;
        // An empty frame can be followed by a retry with the same ID.
        let current = live.providers.get(&self.id).ok_or_else(unavailable)?;
        if !ptr::eq(self, current.get()) {
            return Err(unavailable());
        }
        let node = live
            .tree
            .state()
            .node_by_id(self.id)
            .ok_or_else(unavailable)?;
        f(live, node)
    }

    fn resolve_action(&self, action: Action) -> Result<(Arc<Admissions>, ActionRequest)> {
        self.resolve(|live, node| {
            // A disabled tab is still a focus stop.
            let inert =
                node.is_disabled() && !(action == Action::Focus && node.role() == Role::Tab);
            if inert || !node.data().supports_action(action) {
                return Err(HRESULT(UIA_E_ELEMENTNOTENABLED as i32).into());
            }
            self.request(live, action)
        })
    }

    fn request(
        &self,
        live: &WindowTree,
        action: Action,
    ) -> Result<(Arc<Admissions>, ActionRequest)> {
        let (target_node, target_tree) = live
            .tree
            .state()
            .locate_node(self.id)
            .ok_or_else(unavailable)?;
        let generation = live.generation.clone().ok_or_else(unavailable)?;
        Ok((
            generation,
            ActionRequest {
                action,
                target_node,
                target_tree,
                data: None,
            },
        ))
    }

    fn action(&self, action: Action) -> Result<()> {
        let request = self.resolve_action(action)?;
        self.send(request)
    }

    fn send(&self, (generation, request): (Arc<Admissions>, ActionRequest)) -> Result<()> {
        // Release the tree read lock before taking the inbox lock. Admission
        // and the asynchronous wake are serialized with invalidation and close.
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        (context.actions)(&generation, request);
        Ok(())
    }

    /// Run a request of a pattern, as `decide` says for the live element.
    /// `None` when the element no longer has the pattern.
    fn perform(&self, decide: impl FnOnce(&WindowTree, &Node) -> Option<Request>) -> Result<()> {
        let press =
            self.resolve(
                |live, node| match decide(live, &node).ok_or_else(unavailable)? {
                    Request::Nothing => Ok(None),
                    Request::Press => self.request(live, Action::Click).map(Some),
                    Request::Refuse(refusal) => Err(refused(refusal)),
                },
            )?;
        press.map_or(Ok(()), |request| self.send(request))
    }

    /// A property of a pattern, while the element has it.
    fn read<T>(&self, of: impl FnOnce(&Node) -> Option<T>) -> Result<T> {
        self.resolve(|_, node| of(&node).ok_or_else(unavailable))
    }
}

fn refused(refusal: Refusal) -> Error {
    let code = match refusal {
        Refusal::NotEnabled => UIA_E_ELEMENTNOTENABLED,
        Refusal::NotSupported => UIA_E_NOTSUPPORTED,
        Refusal::Invalid => UIA_E_INVALIDOPERATION,
    };
    HRESULT(code as i32).into()
}

fn toggle_state(node: &Node<'_>) -> Option<ToggleState> {
    if node.role() != Role::MenuItemCheckBox {
        return None;
    }
    node.data().toggled().map(|on| match on {
        Toggled::False => ToggleState_Off,
        Toggled::True => ToggleState_On,
        Toggled::Mixed => ToggleState_Indeterminate,
    })
}

/// Whether an option or a radio row is chosen, not merely highlighted.
fn chosen(node: &Node<'_>) -> Option<bool> {
    match node.role() {
        Role::ListBoxOption | Role::Tab => node.data().is_selected(),
        Role::MenuItemRadio => node.data().toggled().map(|on| on == Toggled::True),
        _ => None,
    }
}

/// Whether it is one of a list that can hold several choices.
fn one_of_several(node: &Node<'_>) -> bool {
    node.parent()
        .is_some_and(|parent| parent.data().is_multiselectable())
}

fn choice(choices: &Choices<u64>, node: &Node<'_>) -> Option<Choice> {
    let selected = chosen(node)?;
    // An option of a list: what its control holds, published or not. A radio
    // row has no known group, so the rows beside it answer.
    let others = choices.others(node.locate().0 .0).unwrap_or_else(|| {
        node.parent().is_some_and(|parent| {
            parent.children().any(|other| {
                other.id() != node.id()
                    && other.role() == node.role()
                    && chosen(&other) == Some(true)
            })
        })
    });
    Some(Choice {
        disabled: node.is_disabled(),
        press: node.data().supports_action(Action::Click),
        selected,
        multiple: one_of_several(node),
        others,
    })
}

fn expanded_state(node: &Node<'_>) -> Option<ExpandCollapseState> {
    node.data().is_expanded().map(|open| {
        if open {
            ExpandCollapseState_Expanded
        } else {
            ExpandCollapseState_Collapsed
        }
    })
}

fn expand(press_apart: &HashSet<u64>, node: &Node<'_>, want: bool) -> Option<Request> {
    let data = node.data();
    let open = data.is_expanded()?;
    let press = data.supports_action(Action::Click) && !press_apart.contains(&node.locate().0 .0);
    let stays_open = open && !data.supports_action(Action::Collapse);
    Some(elements::expand(
        node.is_disabled(),
        press,
        open,
        stays_open,
        want,
    ))
}

/// A text editor: the mapping gives no other element this action.
fn is_editor(node: &Node<'_>) -> bool {
    node.data().supports_action(Action::SetTextSelection)
}

/// The choice of a Select. The text of an editor is kept beside the tree.
fn text_value<'a>(node: &Node<'a>) -> Option<&'a str> {
    if node.role() != Role::ComboBox || is_editor(node) {
        return None;
    }
    node.data().value()
}

fn is_list(node: &Node<'_>) -> bool {
    matches!(node.role(), Role::ListBox | Role::TabList)
}

fn is_dialog(node: &Node<'_>) -> bool {
    matches!(node.role(), Role::Dialog | Role::AlertDialog)
}

/// Each pattern the element has, with the property that says so.
fn patterns(node: &Node<'_>) -> [(UIA_PATTERN_ID, UIA_PROPERTY_ID, bool); 9] {
    [
        (
            UIA_InvokePatternId,
            UIA_IsInvokePatternAvailablePropertyId,
            node.data().supports_action(Action::Click),
        ),
        (
            UIA_RangeValuePatternId,
            UIA_IsRangeValuePatternAvailablePropertyId,
            progress_range(node).is_some(),
        ),
        (
            UIA_ExpandCollapsePatternId,
            UIA_IsExpandCollapsePatternAvailablePropertyId,
            node.data().is_expanded().is_some(),
        ),
        (
            UIA_TogglePatternId,
            UIA_IsTogglePatternAvailablePropertyId,
            toggle_state(node).is_some(),
        ),
        (
            UIA_SelectionItemPatternId,
            UIA_IsSelectionItemPatternAvailablePropertyId,
            chosen(node).is_some(),
        ),
        (
            UIA_SelectionPatternId,
            UIA_IsSelectionPatternAvailablePropertyId,
            is_list(node),
        ),
        (
            UIA_ValuePatternId,
            UIA_IsValuePatternAvailablePropertyId,
            text_value(node).is_some() || is_editor(node),
        ),
        (
            UIA_TextPatternId,
            UIA_IsTextPatternAvailablePropertyId,
            is_editor(node),
        ),
        (
            UIA_TextPattern2Id,
            UIA_IsTextPattern2AvailablePropertyId,
            is_editor(node),
        ),
    ]
}

fn control_type(role: Role) -> UIA_CONTROLTYPE_ID {
    match role {
        Role::Window | Role::Dialog | Role::AlertDialog => UIA_WindowControlTypeId,
        Role::Button => UIA_ButtonControlTypeId,
        Role::Link => UIA_HyperlinkControlTypeId,
        Role::Image => UIA_ImageControlTypeId,
        Role::ProgressIndicator => UIA_ProgressBarControlTypeId,
        Role::Label | Role::Heading | Role::Alert => UIA_TextControlTypeId,
        Role::Status => UIA_StatusBarControlTypeId,
        Role::Menu => UIA_MenuControlTypeId,
        Role::MenuBar => UIA_MenuBarControlTypeId,
        Role::MenuItem => UIA_MenuItemControlTypeId,
        Role::MenuItemCheckBox => UIA_CheckBoxControlTypeId,
        Role::MenuItemRadio => UIA_RadioButtonControlTypeId,
        Role::ListBox => UIA_ListControlTypeId,
        Role::ListBoxOption => UIA_ListItemControlTypeId,
        Role::TabList => UIA_TabControlTypeId,
        Role::Tab => UIA_TabItemControlTypeId,
        Role::TabPanel => UIA_PaneControlTypeId,
        Role::ComboBox => UIA_ComboBoxControlTypeId,
        // For several lines too.
        Role::TextInput | Role::PasswordInput => UIA_EditControlTypeId,
        Role::Tooltip => UIA_ToolTipControlTypeId,
        _ => UIA_GroupControlTypeId,
    }
}

const RELATIONS: [UIA_PROPERTY_ID; 3] = [
    UIA_ControllerForPropertyId,
    UIA_DescribedByPropertyId,
    UIA_LabeledByPropertyId,
];

fn related_ids<'a>(node: &Node<'a>, property: UIA_PROPERTY_ID) -> &'a [accesskit::NodeId] {
    match property {
        UIA_ControllerForPropertyId => node.data().controls(),
        UIA_DescribedByPropertyId => node.data().described_by(),
        _ => node.data().labelled_by(),
    }
}

/// An array of interfaces, which adds its own reference to each.
fn unknowns(items: &[IUnknown]) -> Result<*mut SAFEARRAY> {
    // SAFETY: one VT_UNKNOWN slot per item, written in bounds. For this type
    // the interface pointer itself is passed, not its address.
    unsafe {
        let array = SafeArrayCreateVector(VT_UNKNOWN, 0, items.len() as u32);
        if array.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        for (i, item) in items.iter().enumerate() {
            if let Err(error) = SafeArrayPutElement(array, &(i as i32), item.as_raw()) {
                let _ = SafeArrayDestroy(array);
                return Err(error);
            }
        }
        Ok(array)
    }
}

impl WindowTree {
    fn unknown(&self, id: NodeId) -> Option<IUnknown> {
        let provider = self.providers.get(&id)?;
        provider.to_interface::<nullable::Simple>().0.cast().ok()
    }

    /// A relation as UIA takes it, naming live providers only.
    fn relation(&self, node: &Node, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let state = self.tree.state();
        let related: Vec<_> = related_ids(node, property)
            .iter()
            .filter_map(|&id| state.node_by_tree_local_id(id, TreeId::ROOT))
            .filter_map(|other| self.unknown(other.id()))
            .collect();
        relation_value(property, &related)
    }
}

/// LabeledBy is one element, the other relations are arrays.
fn relation_value(property: UIA_PROPERTY_ID, related: &[IUnknown]) -> Result<VARIANT> {
    let Some(first) = related.first() else {
        return Ok(VARIANT::default());
    };
    if property == UIA_LabeledByPropertyId {
        return Ok(first.clone().into());
    }
    let parray = unknowns(related)?;
    // The variant owns the array and clears it when dropped.
    Ok(VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                vt: VARENUM(VT_ARRAY.0 | VT_UNKNOWN.0),
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { parray },
            }),
        },
    })
}

struct ProgressRange {
    value: f64,
    min: f64,
    max: f64,
}

fn progress_range(node: &Node) -> Option<ProgressRange> {
    let data = node.data();
    if !matches!(node.role(), Role::ProgressIndicator | Role::Slider) {
        return None;
    }
    Some(ProgressRange {
        value: data.numeric_value()?,
        min: data.min_numeric_value()?,
        max: data.max_numeric_value()?,
    })
}

fn name<'a>(node: &Node<'a>) -> Option<&'a str> {
    if node.role() == Role::Label {
        node.data().value()
    } else {
        node.data().label()
    }
}

fn live_setting(node: &Node<'_>) -> Live {
    node.data().live().unwrap_or(Live::Off)
}

fn string(value: Option<&str>) -> VARIANT {
    value.map(VARIANT::from).unwrap_or_default()
}

fn heading_level(node: &Node<'_>) -> UIA_HEADINGLEVEL_ID {
    match node.level() {
        Some(1) => HeadingLevel1,
        Some(2) => HeadingLevel2,
        Some(3) => HeadingLevel3,
        Some(4) => HeadingLevel4,
        Some(5) => HeadingLevel5,
        Some(6) => HeadingLevel6,
        Some(7) => HeadingLevel7,
        Some(8) => HeadingLevel8,
        Some(9) => HeadingLevel9,
        _ => HeadingLevel_None,
    }
}

impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        self.resolve(|_, _| Ok(ProviderOptions_ServerSideProvider))
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.resolve(|_, node| {
            if !patterns(&node)
                .iter()
                .any(|&(id, _, has)| has && id == pattern)
            {
                return Err(Error::empty());
            }
            match pattern {
                UIA_InvokePatternId => self.to_interface::<IInvokeProvider>().cast(),
                UIA_RangeValuePatternId => self.to_interface::<IRangeValueProvider>().cast(),
                UIA_ExpandCollapsePatternId => {
                    self.to_interface::<IExpandCollapseProvider>().cast()
                }
                UIA_TogglePatternId => self.to_interface::<IToggleProvider>().cast(),
                UIA_SelectionItemPatternId => {
                    self.to_interface::<nullable::SelectionItem>().0.cast()
                }
                UIA_SelectionPatternId => self.to_interface::<ISelectionProvider>().cast(),
                UIA_ValuePatternId => self.to_interface::<IValueProvider>().cast(),
                UIA_TextPatternId | UIA_TextPattern2Id => {
                    self.to_interface::<nullable::Text>().0.cast()
                }
                _ => Err(Error::empty()),
            }
        })
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.resolve(|live, node| {
            if let Some(&(.., has)) = patterns(&node).iter().find(|&&(_, id, _)| id == property) {
                return Ok(has.into());
            }
            if RELATIONS.contains(&property) {
                return live.relation(&node, property);
            }
            if let Some(value) = live
                .editor(&node)
                .and_then(|editor| text::property(editor, property))
            {
                return Ok(value);
            }
            Ok(match property {
                UIA_ControlTypePropertyId => control_type(node.role()).0.into(),
                UIA_IsDialogPropertyId => is_dialog(&node).into(),
                UIA_LandmarkTypePropertyId if node.role() == Role::Navigation => {
                    UIA_NavigationLandmarkTypeId.0.into()
                }
                UIA_ExpandCollapseExpandCollapseStatePropertyId => expanded_state(&node)
                    .map(|state| state.0.into())
                    .unwrap_or_default(),
                UIA_ToggleToggleStatePropertyId => toggle_state(&node)
                    .map(|state| state.0.into())
                    .unwrap_or_default(),
                UIA_SelectionItemIsSelectedPropertyId => {
                    chosen(&node).map(VARIANT::from).unwrap_or_default()
                }
                UIA_SelectionCanSelectMultiplePropertyId if is_list(&node) => {
                    node.data().is_multiselectable().into()
                }
                UIA_SelectionIsSelectionRequiredPropertyId if is_list(&node) => {
                    node.data().is_required().into()
                }
                UIA_ValueValuePropertyId => string(text_value(&node)),
                UIA_ValueIsReadOnlyPropertyId if text_value(&node).is_some() => true.into(),
                UIA_HeadingLevelPropertyId if node.role() == Role::Heading => {
                    heading_level(&node).0.into()
                }
                // Leave the window name to the HWND host provider.
                UIA_NamePropertyId => string(name(&node)),
                UIA_RangeValueValuePropertyId => progress_range(&node)
                    .map(|r| r.value.into())
                    .unwrap_or_default(),
                UIA_RangeValueMinimumPropertyId => progress_range(&node)
                    .map(|r| r.min.into())
                    .unwrap_or_default(),
                UIA_RangeValueMaximumPropertyId => progress_range(&node)
                    .map(|r| r.max.into())
                    .unwrap_or_default(),
                UIA_RangeValueIsReadOnlyPropertyId if progress_range(&node).is_some() => {
                    true.into()
                }
                UIA_FullDescriptionPropertyId => string(node.data().description()),
                UIA_IsContentElementPropertyId | UIA_IsControlElementPropertyId => true.into(),
                UIA_IsEnabledPropertyId => (!node.is_disabled()).into(),
                UIA_IsKeyboardFocusablePropertyId => {
                    node.data().supports_action(Action::Focus).into()
                }
                UIA_HasKeyboardFocusPropertyId => node.is_focused().into(),
                // Its own, not that of what holds it: the buttons of a toast
                // are not announced.
                UIA_LiveSettingPropertyId => match live_setting(&node) {
                    Live::Off => Off,
                    Live::Polite => Polite,
                    Live::Assertive => Assertive,
                }
                .0
                .into(),
                UIA_NativeWindowHandlePropertyId if node.is_root() => (live.handle as i32).into(),
                _ => VARIANT::default(),
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.resolve(|live, node| {
            if !node.is_root() {
                return Err(Error::empty());
            }
            // SAFETY: retirement cannot pass the read guard until this returns.
            unsafe { UiaHostProviderFromHwnd(live.hwnd()) }
        })
    }
}

impl IRawElementProviderFragment_Impl for Provider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.resolve(|live, node| {
            live.fragment(match direction {
                NavigateDirection_Parent => node.parent(),
                NavigateDirection_NextSibling => node.following_siblings().next(),
                NavigateDirection_PreviousSibling => node.preceding_siblings().next(),
                NavigateDirection_FirstChild => node.children().next(),
                NavigateDirection_LastChild => node.children().next_back(),
                _ => None,
            })
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.resolve(|_, node| {
            if node.is_root() {
                return Ok(ptr::null_mut());
            }
            let id = u128::from(node.id());
            let parts = [
                UiaAppendRuntimeId as i32,
                (id >> 96) as i32,
                (id >> 64) as i32,
                (id >> 32) as i32,
                id as i32,
            ];
            // SAFETY: allocate one VT_I4 per part, write in bounds and
            // transfer ownership to UIA only on success.
            unsafe {
                let array = SafeArrayCreateVector(VT_I4, 0, parts.len() as u32);
                if array.is_null() {
                    return Err(E_OUTOFMEMORY.into());
                }
                for (i, part) in parts.iter().enumerate() {
                    if let Err(error) =
                        SafeArrayPutElement(array, &(i as i32), ptr::from_ref(part).cast())
                    {
                        let _ = SafeArrayDestroy(array);
                        return Err(error);
                    }
                }
                Ok(array)
            }
        })
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.resolve(|live, node| {
            let rect = node.bounding_box().ok_or_else(unavailable)?;
            let origin = live.origin()?;
            Ok(UiaRect {
                left: rect.x0 + origin.x,
                top: rect.y0 + origin.y,
                width: rect.width(),
                height: rect.height(),
            })
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.resolve(|_, _| Ok(ptr::null_mut()))
    }

    fn SetFocus(&self) -> Result<()> {
        self.action(Action::Focus)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.resolve(|live, _| {
            let root = live.tree.state().root_id();
            Ok(live
                .providers
                .get(&root)
                .ok_or_else(unavailable)?
                .to_interface::<nullable::FragmentRoot>()
                .0)
        })
    }
}

impl IRawElementProviderFragmentRoot_Impl for Provider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        self.resolve(|live, node| {
            if !node.is_root() {
                return Err(unavailable());
            }
            let origin = live.origin()?;
            let point = Point::new(x - origin.x, y - origin.y);
            let mut elements = Vec::new();
            let mut pending: Vec<_> = node.children().rev().collect();
            while let Some(element) = pending.pop() {
                pending.extend(element.children().rev());
                if let Some(rect) = element.bounding_box() {
                    let rank = live.paint.get(&element.locate().0 .0);
                    let edges = [rect.x0, rect.y0, rect.x1, rect.y1];
                    elements.push((element, edges, rank.copied().unwrap_or(0)));
                }
            }
            // Outside every element the window itself is there, inside it.
            let found = elements::topmost(elements, point.x, point.y).or_else(|| {
                let rect = node.bounding_box()?;
                rect.contains(point).then_some(node)
            });
            live.fragment(found)
        })
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        self.resolve(|live, node| {
            if !node.is_root() {
                return Err(unavailable());
            }
            live.fragment(live.tree.state().focus().filter(|n| !n.is_root()))
        })
    }
}

impl IInvokeProvider_Impl for Provider_Impl {
    fn Invoke(&self) -> Result<()> {
        self.action(Action::Click)
    }
}

// A client can retain the pattern after a change to indeterminate or even
// query its interface directly. Resolve the current role and range on every call.
impl Provider {
    fn range(&self) -> Result<ProgressRange> {
        self.resolve(|_, node| progress_range(&node).ok_or_else(unavailable))
    }
}

impl IRangeValueProvider_Impl for Provider_Impl {
    fn SetValue(&self, _: f64) -> Result<()> {
        self.range()?;
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn Value(&self) -> Result<f64> {
        Ok(self.range()?.value)
    }

    fn Minimum(&self) -> Result<f64> {
        Ok(self.range()?.min)
    }

    fn Maximum(&self) -> Result<f64> {
        Ok(self.range()?.max)
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.range()?;
        Ok(true.into())
    }

    fn LargeChange(&self) -> Result<f64> {
        self.range()?;
        Ok(f64::NAN)
    }

    fn SmallChange(&self) -> Result<f64> {
        self.range()?;
        Ok(f64::NAN)
    }
}

impl IExpandCollapseProvider_Impl for Provider_Impl {
    fn Expand(&self) -> Result<()> {
        self.perform(|live, node| expand(&live.press_apart, node, true))
    }

    fn Collapse(&self) -> Result<()> {
        self.perform(|live, node| expand(&live.press_apart, node, false))
    }

    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        self.read(expanded_state)
    }
}

impl IToggleProvider_Impl for Provider_Impl {
    fn Toggle(&self) -> Result<()> {
        self.perform(|_, node| {
            toggle_state(node)?;
            let press = node.data().supports_action(Action::Click);
            Some(elements::toggle(node.is_disabled(), press))
        })
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.read(toggle_state)
    }
}

impl ISelectionItemProvider_Impl for Provider_Impl {
    fn Select(&self) -> Result<()> {
        self.perform(|live, node| choice(&live.choices, node).map(elements::select_only))
    }

    fn AddToSelection(&self) -> Result<()> {
        self.perform(|live, node| choice(&live.choices, node).map(elements::add_to_selection))
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.perform(|live, node| choice(&live.choices, node).map(elements::remove_from_selection))
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.read(chosen).map(BOOL::from)
    }

    /// The list of an option. A radio row has none: a menu can hold several
    /// groups, which are not known here.
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.resolve(|live, node| {
            chosen(&node).ok_or_else(unavailable)?;
            // The list may hold the option through a group.
            let list = std::iter::successors(node.parent(), |node| node.parent())
                .find(is_list)
                .ok_or_else(Error::empty)?;
            let provider = live.providers.get(&list.id()).ok_or_else(unavailable)?;
            Ok(provider.to_interface::<nullable::Simple>().0)
        })
    }
}

impl ISelectionProvider_Impl for Provider_Impl {
    /// The chosen options that are published: one scrolled out of the list
    /// has no element.
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        self.resolve(|live, node| {
            if !is_list(&node) {
                return Err(unavailable());
            }
            let mut selected = Vec::new();
            let mut pending: Vec<_> = node.children().rev().collect();
            while let Some(element) = pending.pop() {
                if chosen(&element) == Some(true) {
                    selected.extend(live.unknown(element.id()));
                }
                pending.extend(element.children().rev());
            }
            unknowns(&selected)
        })
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        self.read(|node| is_list(node).then(|| node.data().is_multiselectable().into()))
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        self.read(|node| is_list(node).then(|| node.data().is_required().into()))
    }
}

impl IValueProvider_Impl for Provider_Impl {
    /// An editor queues the write. What cannot be told before it runs, such
    /// as a filter that takes nothing, changes nothing then.
    fn SetValue(&self, value: &PCWSTR) -> Result<()> {
        if self.resolve(|_, node| Ok(is_editor(&node)))? {
            return self.set_value(value);
        }
        self.read(|node| text_value(node).map(|_| ()))?;
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn Value(&self) -> Result<BSTR> {
        self.resolve(|live, node| match live.editor(&node) {
            // As a Windows password box does.
            Some(editor) if editor.password => Err(E_ACCESSDENIED.into()),
            Some(editor) => Ok(BSTR::from(editor.text.as_str())),
            None => text_value(&node).map(BSTR::from).ok_or_else(unavailable),
        })
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.resolve(|live, node| match live.editor(&node) {
            Some(editor) => Ok((!editor.writable).into()),
            None => text_value(&node)
                .map(|_| true.into())
                .ok_or_else(unavailable),
        })
    }
}
