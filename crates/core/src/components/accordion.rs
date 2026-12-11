use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, StyleClass};

use super::{Button, Component, LowerToTree, LoweringRegistry};
use crate::headless::Accordion as HeadlessAccordion;

/// One trigger + its content, as given to [`Accordion::item`].
pub struct AccordionItem {
    trigger_label: String,
    open: bool,
    content: Vec<Box<dyn Component>>,
}

impl AccordionItem {
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            trigger_label: trigger_label.into(),
            open: false,
            content: Vec::new(),
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.content.push(Box::new(child));
        self
    }
}

/// Cross-platform `Accordion` (#582) — a managed set of [`super::
/// Collapsible`]-style disclosure items, single- or multiple-open.
///
/// Composition over [`super::View`]/[`Button`], same zero-new-backend-code
/// shape [`super::Collapsible`] uses and for the same reason (a
/// `NodeKind::Custom` node's children never get a layout pass — see that
/// type's own doc comment). The single/multiple-open invariant itself —
/// the one piece of real interaction logic here — is
/// [`crate::headless::Accordion`], run once at construction time over
/// every item's initial `open` flag so the tree this lowers never
/// disagrees with that invariant, even if the caller passed more than one
/// `AccordionItem::open(true)` under single mode.
pub struct Accordion {
    items: Vec<AccordionItem>,
    multiple: bool,
    class: String,
    on_toggle: Option<std::rc::Rc<dyn Fn(usize)>>,
}

impl Accordion {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            multiple: false,
            class: String::new(),
            on_toggle: None,
        }
    }

    pub fn item(mut self, item: AccordionItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn multiple(mut self, multiple: bool) -> Self {
        self.multiple = multiple;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires with the pressed item's index — same "host owns the state,
    /// rebuilds from it" contract [`super::Collapsible::on_toggle`] has.
    pub fn on_toggle<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_toggle = Some(std::rc::Rc::new(handler));
        self
    }
}

impl Default for Accordion {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Accordion {}

impl LowerToTree for Accordion {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let items = std::mem::take(&mut self.items);
        let on_toggle = self.on_toggle.take();

        let headless = HeadlessAccordion::builder()
            .multiple(self.multiple)
            .items_from(items.iter().map(|item| item.open))
            .build();

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        for (index, mut item) in items.into_iter().enumerate() {
            let open = headless.is_open(index);
            let glyph = if open { "v" } else { ">" };
            let mut trigger = Button::new(format!("{glyph} {}", item.trigger_label))
                .variant(ButtonVariant::Ghost);
            if let Some(on_toggle) = on_toggle.clone() {
                trigger = trigger.on_press(move || on_toggle(index));
            }
            registry.lower_boxed(Box::new(trigger), tree, wrapper_id)?;

            if open {
                for child in std::mem::take(&mut item.content) {
                    registry.lower_boxed(child, tree, wrapper_id)?;
                }
            }
        }

        Ok(wrapper_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Mikui, Text};
    use mikui_runtime::NodeKind;

    #[test]
    fn single_mode_only_the_open_items_content_is_rendered() {
        let app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One").open(true).child(Text::new("1")))
                .item(AccordionItem::new("Two").child(Text::new("2"))),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        // trigger "One" + its content + trigger "Two" (closed, no content)
        assert_eq!(wrapper.children.len(), 3);

        let trigger_one = app.tree().get(wrapper.children[0]).unwrap();
        let NodeKind::Button(b) = &trigger_one.kind else {
            panic!("expected a Button")
        };
        assert_eq!(b.label, "v One");

        assert!(matches!(
            app.tree().get(wrapper.children[1]).unwrap().kind,
            NodeKind::Text(_)
        ));

        let trigger_two = app.tree().get(wrapper.children[2]).unwrap();
        let NodeKind::Button(b) = &trigger_two.kind else {
            panic!("expected a Button")
        };
        assert_eq!(b.label, "> Two");
    }

    #[test]
    fn single_mode_enforces_the_invariant_even_if_two_items_are_marked_open() {
        let app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One").open(true))
                .item(AccordionItem::new("Two").open(true).child(Text::new("2"))),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        // Only "One" (the first item) stays open per the headless
        // invariant's first-wins rule, so "Two"'s content never renders:
        // two triggers + zero content children.
        assert_eq!(wrapper.children.len(), 2);

        let trigger_one = app.tree().get(wrapper.children[0]).unwrap();
        let NodeKind::Button(b) = &trigger_one.kind else {
            panic!("expected a Button")
        };
        assert_eq!(b.label, "v One");
    }

    #[test]
    fn multiple_mode_renders_every_open_items_content() {
        let app = Mikui::new().child(
            Accordion::new()
                .multiple(true)
                .item(AccordionItem::new("One").open(true).child(Text::new("1")))
                .item(AccordionItem::new("Two").open(true).child(Text::new("2"))),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        // Two triggers, both open, both with content: 4 children.
        assert_eq!(wrapper.children.len(), 4);
    }

    #[test]
    fn on_toggle_fires_with_the_pressed_items_index() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One"))
                .item(AccordionItem::new("Two"))
                .on_toggle(move |index| fired_in.borrow_mut().push(index)),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let trigger_two = app.tree().get(wrapper.children[1]).unwrap();
        let NodeKind::Button(b) = &trigger_two.kind else {
            panic!("expected a Button")
        };
        app.tree().actions().fire(b.on_press.unwrap());
        assert_eq!(*fired.borrow(), vec![1]);
    }
}
