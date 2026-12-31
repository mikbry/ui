//! Collect changes under the tree write lock. UIA delivery may synchronously
//! reenter WM_GETOBJECT, so raise only after both tree and routes are public.
//!
//! Properties are compared element by element. A menu or tooltip that opens or
//! closes, a live region and a new choice are told by comparing presented
//! frames, so that the empty tree of a resize or a failed frame tells nothing.
use super::{
    chosen, control_type, expanded_state, heading_level, is_dialog, is_list, live_setting, name,
    nullable, one_of_several, patterns, progress_range, related_ids, string, text_value,
    toggle_state, Context, Provider, RELATIONS,
};
use crate::app::retained_accessibility::elements::{
    Announce, Choices, Control, EditorText, Heard, Notice, Shown,
};
use accesskit::{Action, Live, Role};
use accesskit_consumer::{Node, NodeId, TreeChangeHandler, TreeState};
use std::collections::HashMap;
use std::ptr;
use std::sync::Weak;
use windows::core::{ComObject, IUnknown, Interface};
#[cfg(test)]
use windows::Win32::System::Variant::VT_BSTR;
use windows::Win32::{System::Variant::VARIANT, UI::Accessibility::*};

enum Event {
    Children,
    Automation(UIA_EVENT_ID),
    Property(UIA_PROPERTY_ID, VARIANT, VARIANT),
}

#[derive(Default)]
pub(in super::super) struct Events(Vec<(IRawElementProviderSimple, Event)>);

impl Events {
    #[cfg(test)]
    pub(in super::super) fn invalidated_parents(&self) -> Vec<&IRawElementProviderSimple> {
        self.0
            .iter()
            .filter_map(|(provider, event)| matches!(event, Event::Children).then_some(provider))
            .collect()
    }

    #[cfg(test)]
    pub(in super::super) fn automation(&self) -> Vec<(&IRawElementProviderSimple, UIA_EVENT_ID)> {
        self.0
            .iter()
            .filter_map(|(provider, event)| match event {
                Event::Automation(id) => Some((provider, *id)),
                _ => None,
            })
            .collect()
    }

    /// The strings that property changes tell, old and new.
    #[cfg(test)]
    pub(in super::super) fn told(&self) -> Vec<String> {
        self.0
            .iter()
            .filter_map(|(_, event)| match event {
                Event::Property(_, old, new) => Some([old, new]),
                _ => None,
            })
            .flatten()
            .filter(|value| value.vt() == VT_BSTR)
            // SAFETY: VT_BSTR selects this member; the variant owns it.
            .map(|value| unsafe { value.Anonymous.Anonymous.Anonymous.bstrVal.to_string() })
            .collect()
    }

    #[cfg(test)]
    pub(in super::super) fn properties(&self) -> Vec<UIA_PROPERTY_ID> {
        self.0
            .iter()
            .filter_map(|(_, event)| match event {
                Event::Property(id, ..) => Some(*id),
                _ => None,
            })
            .collect()
    }

    pub(in super::super) fn raise(self, alive: impl Fn() -> bool) {
        for (provider, event) in self.0 {
            if !alive() {
                break;
            }
            // SAFETY: the queue owns each provider and property value for
            // the call. ChildrenInvalidated takes no removed-child ID.
            // A disconnect during delivery must not unwind the window proc.
            let _ = unsafe {
                match event {
                    Event::Children => UiaRaiseStructureChangedEvent(
                        &provider,
                        StructureChangeType_ChildrenInvalidated,
                        ptr::null_mut(),
                        0,
                    ),
                    Event::Automation(id) => UiaRaiseAutomationEvent(&provider, id),
                    Event::Property(id, old, new) => {
                        UiaRaiseAutomationPropertyChangedEvent(&provider, id, &old, &new)
                    }
                }
            };
        }
    }
}

pub(super) struct Changes<'a> {
    context: Weak<Context>,
    providers: &'a mut HashMap<NodeId, ComObject<Provider>>,
    events: Events,
    /// Relations that changed, read once every provider of the frame exists.
    relations: Vec<(NodeId, UIA_PROPERTY_ID)>,
}

impl<'a> Changes<'a> {
    pub(super) fn new(
        context: Weak<Context>,
        providers: &'a mut HashMap<NodeId, ComObject<Provider>>,
    ) -> Self {
        Self {
            context,
            providers,
            events: Events::default(),
            relations: Vec::new(),
        }
    }

    /// What changed in each editor of a presented frame since the last one.
    /// A new editor tells nothing.
    pub(super) fn editor_changes(
        &mut self,
        tree: &TreeState,
        now: &HashMap<u64, EditorText>,
        before: &HashMap<u64, EditorText>,
    ) {
        for (&id, editor) in now {
            let Some(old) = before.get(&id) else {
                continue;
            };
            let id = accesskit::NodeId(id);
            let Some(node) = tree.node_by_tree_local_id(id, accesskit::TreeId::ROOT) else {
                continue;
            };
            let change = editor.change_since(old);
            if change.text {
                if !old.password && !editor.password {
                    let [before, after] = [old, editor].map(|text| text.text.as_str().into());
                    let property = UIA_ValueValuePropertyId;
                    self.push(&node, Event::Property(property, before, after));
                }
                self.push(&node, Event::Automation(UIA_Text_TextChangedEventId));
            }
            if change.selection {
                let event = UIA_Text_TextSelectionChangedEventId;
                self.push(&node, Event::Automation(event));
            }
        }
    }

    /// `heard` is given for the tree of a presented frame.
    pub(super) fn finish(
        mut self,
        tree: &TreeState,
        choices: &Choices<u64>,
        heard: Option<&mut Heard<NodeId>>,
    ) -> Events {
        for (id, property) in std::mem::take(&mut self.relations) {
            let Some(node) = tree.node_by_id(id) else {
                continue;
            };
            let related: Vec<_> = related_ids(&node, property)
                .iter()
                .filter_map(|&id| tree.node_by_tree_local_id(id, accesskit::TreeId::ROOT))
                .filter_map(|other| self.providers.get(&other.id()))
                .filter_map(|provider| {
                    let simple = provider.to_interface::<nullable::Simple>().0;
                    simple.cast::<IUnknown>().ok()
                })
                .collect();
            // As AccessKit does, the old value is not told.
            if let Ok(value) = super::relation_value(property, &related) {
                self.push_id(id, Event::Property(property, VARIANT::default(), value));
            }
        }
        if let Some(heard) = heard {
            let now = shown(tree, choices);
            let providers = &self.providers;
            let notices = heard.update(now, |id| providers.contains_key(&id), tree.root_id());
            for notice in notices {
                let (id, event) = match notice {
                    // No SelectionItem event is valid on a combo box, which
                    // is no selection item. Its Value change is raised above.
                    Notice::Chose(_) => continue,
                    Notice::MenuOpened(id) => (id, UIA_MenuOpenedEventId),
                    Notice::MenuClosed(id) => (id, UIA_MenuClosedEventId),
                    Notice::ToolTipOpened(id) => (id, UIA_ToolTipOpenedEventId),
                    Notice::ToolTipClosed(id) => (id, UIA_ToolTipClosedEventId),
                    Notice::Announced(id) => (id, UIA_LiveRegionChangedEventId),
                    Notice::Selected(id) => (id, UIA_SelectionItem_ElementSelectedEventId),
                    Notice::Added(id) => (id, UIA_SelectionItem_ElementAddedToSelectionEventId),
                    Notice::Removed(id) => {
                        (id, UIA_SelectionItem_ElementRemovedFromSelectionEventId)
                    }
                };
                self.push_id(id, Event::Automation(event));
            }
        }
        self.events
    }

    fn push(&mut self, node: &Node, event: Event) {
        self.push_id(node.id(), event);
    }

    fn push_id(&mut self, id: NodeId, event: Event) {
        if let Some(provider) = self.providers.get(&id) {
            self.events
                .0
                .push((provider.to_interface::<nullable::Simple>().0, event));
        }
    }

    /// A property of a pattern that both sides have and that differs.
    fn changed<T: PartialEq + Into<VARIANT>>(
        &mut self,
        node: &Node,
        property: UIA_PROPERTY_ID,
        before: Option<T>,
        after: Option<T>,
    ) {
        if let (Some(before), Some(after)) = (before, after) {
            if before != after {
                self.push(node, Event::Property(property, before.into(), after.into()));
            }
        }
    }

    /// The properties of patterns both sides have, and of those that came or
    /// went.
    fn pattern_changes(&mut self, old: &Node, new: &Node) {
        for ((_, id, before), (.., after)) in patterns(old).into_iter().zip(patterns(new)) {
            if before != after {
                self.push(new, Event::Property(id, before.into(), after.into()));
            }
        }
        self.changed(
            new,
            UIA_ExpandCollapseExpandCollapseStatePropertyId,
            expanded_state(old).map(|state| state.0),
            expanded_state(new).map(|state| state.0),
        );
        self.changed(
            new,
            UIA_ToggleToggleStatePropertyId,
            toggle_state(old).map(|state| state.0),
            toggle_state(new).map(|state| state.0),
        );
        self.changed(
            new,
            UIA_SelectionItemIsSelectedPropertyId,
            chosen(old),
            chosen(new),
        );
        let multiple = |node: &Node| is_list(node).then(|| node.data().is_multiselectable());
        let required = |node: &Node| is_list(node).then(|| node.data().is_required());
        self.changed(
            new,
            UIA_SelectionCanSelectMultiplePropertyId,
            multiple(old),
            multiple(new),
        );
        self.changed(
            new,
            UIA_SelectionIsSelectionRequiredPropertyId,
            required(old),
            required(new),
        );
        self.changed(
            new,
            UIA_ValueValuePropertyId,
            text_value(old),
            text_value(new),
        );
        // Two roles can be one control type, as a shown and a hidden password.
        let [before, after] = [old, new].map(|node| control_type(node.role()).0);
        self.changed(new, UIA_ControlTypePropertyId, Some(before), Some(after));
        if is_dialog(old) != is_dialog(new) {
            self.push(
                new,
                Event::Property(
                    UIA_IsDialogPropertyId,
                    is_dialog(old).into(),
                    is_dialog(new).into(),
                ),
            );
        }
        for property in RELATIONS {
            if related_ids(old, property) != related_ids(new, property) {
                self.relations.push((new.id(), property));
            }
        }
    }
}

/// What events compare of each element, in reading order.
fn shown(tree: &TreeState, choices: &Choices<u64>) -> Vec<Shown<NodeId>> {
    let mut shown = Vec::new();
    // A control comes before its rows.
    let mut ids = HashMap::new();
    let mut pending = vec![(tree.root(), Vec::new())];
    while let Some((node, above)) = pending.pop() {
        let control = match node.role() {
            Role::Menu => Control::Menu,
            Role::Tooltip => Control::ToolTip,
            Role::MenuItemRadio => Control::RadioItem,
            Role::Tab => Control::Tab,
            _ => Control::Other,
        };
        let announce = match live_setting(&node) {
            Live::Off => Announce::Off,
            Live::Polite => Announce::Polite,
            Live::Assertive => Announce::Assertive,
        };
        let selected = chosen(&node);
        let below: Vec<_> = std::iter::once(node.id())
            .chain(above.iter().copied())
            .collect();
        for child in node.children().rev() {
            pending.push((child, below.clone()));
        }
        let at = node.locate().0 .0;
        ids.insert(at, node.id());
        let held = choices.control(at);
        let row = choices.row(at);
        if control != Control::Other
            || announce != Announce::Off
            || selected.is_some()
            || held.is_some()
        {
            shown.push(Shown {
                id: node.id(),
                control,
                name: name(&node).map(str::to_owned),
                announce,
                selected: selected == Some(true),
                multiple: held.is_some_and(|(multiple, _)| multiple) || one_of_several(&node),
                choice: held.map(|(_, chosen)| chosen.to_vec()),
                of: row.and_then(|(control, key)| Some((*ids.get(control)?, key.clone()))),
                above,
            });
        }
    }
    shown
}

impl TreeChangeHandler for Changes<'_> {
    fn node_added(&mut self, node: &Node) {
        self.providers
            .insert(node.id(), Provider::new(self.context.clone(), node.id()));
    }

    fn node_removed(&mut self, node: &Node) {
        self.providers.remove(&node.id());
    }

    fn node_updated(&mut self, old: &Node, new: &Node) {
        // A rebound button has a new child ID even when name, position,
        // enabled state and keyboard focus are all unchanged.
        if old.data().children() != new.data().children() {
            self.push(new, Event::Children);
        }
        if old.level() != new.level() {
            self.push(
                new,
                Event::Property(
                    UIA_HeadingLevelPropertyId,
                    heading_level(old).0.into(),
                    heading_level(new).0.into(),
                ),
            );
        }
        if name(old) != name(new) {
            self.push(
                new,
                Event::Property(UIA_NamePropertyId, string(name(old)), string(name(new))),
            );
        }
        if old.data().description() != new.data().description() {
            self.push(
                new,
                Event::Property(
                    UIA_FullDescriptionPropertyId,
                    string(old.data().description()),
                    string(new.data().description()),
                ),
            );
        }
        self.pattern_changes(old, new);
        // An unknown amount withdraws RangeValue. Never report a fabricated
        // old/new number across that boundary, even when the last value was zero.
        let before = progress_range(old);
        let after = progress_range(new);
        if let (Some(a), Some(b)) = (&before, &after) {
            for (id, from, to) in [
                (UIA_RangeValueMaximumPropertyId, a.max, b.max),
                (UIA_RangeValueValuePropertyId, a.value, b.value),
            ] {
                if from != to {
                    self.push(new, Event::Property(id, from.into(), to.into()));
                }
            }
        }
        for (id, before, after) in [
            (
                UIA_IsEnabledPropertyId,
                !old.is_disabled(),
                !new.is_disabled(),
            ),
            (
                UIA_HasKeyboardFocusPropertyId,
                old.is_focused(),
                new.is_focused(),
            ),
            (
                UIA_IsKeyboardFocusablePropertyId,
                old.data().supports_action(Action::Focus),
                new.data().supports_action(Action::Focus),
            ),
        ] {
            if before != after {
                self.push(new, Event::Property(id, before.into(), after.into()));
            }
        }
    }

    fn focus_moved(&mut self, _: Option<&Node>, new: Option<&Node>) {
        if let Some(node) = new {
            self.push(node, Event::Automation(UIA_AutomationFocusChangedEventId));
        }
    }
}
