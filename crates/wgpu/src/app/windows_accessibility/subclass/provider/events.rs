//! Collect changes under the tree write lock. UIA delivery may synchronously
//! reenter WM_GETOBJECT, so raise only after both tree and routes are public.
use super::{heading_level, name, nullable, progress_range, string, Context, Provider};
use accesskit::{Action, Live};
use accesskit_consumer::{Node, NodeId, TreeChangeHandler};
use std::collections::HashMap;
use std::ptr;
use std::sync::Weak;
use windows::core::ComObject;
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
        }
    }

    pub(super) fn finish(self) -> Events {
        self.events
    }

    fn push(&mut self, node: &Node, event: Event) {
        if let Some(provider) = self.providers.get(&node.id()) {
            self.events
                .0
                .push((provider.to_interface::<nullable::Simple>().0, event));
        }
    }
}

impl TreeChangeHandler for Changes<'_> {
    fn node_added(&mut self, node: &Node) {
        self.providers
            .insert(node.id(), Provider::new(self.context.clone(), node.id()));
        if node.live() != Live::Off && name(node).is_some() {
            self.push(node, Event::Automation(UIA_LiveRegionChangedEventId));
        }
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
        if new.live() != Live::Off
            && name(new).is_some()
            && (new.live() != old.live() || name(new) != name(old))
        {
            self.push(new, Event::Automation(UIA_LiveRegionChangedEventId));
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
                UIA_IsRangeValuePatternAvailablePropertyId,
                before.is_some(),
                after.is_some(),
            ),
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
