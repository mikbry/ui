use std::cell::RefCell;
use std::rc::Rc;

use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass};

use super::disclosure;
use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::Accordion as HeadlessAccordion;

/// One trigger + its content, as given to [`Accordion::item`].
pub struct AccordionItem {
    trigger_label: String,
    open: bool,
    decided: Option<bool>,
    disabled: bool,
    content: Vec<Box<dyn Component>>,
}

impl AccordionItem {
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            trigger_label: trigger_label.into(),
            open: false,
            decided: None,
            disabled: false,
            content: Vec::new(),
        }
    }

    /// Whether it starts open. The Accordion owns the state afterwards.
    pub fn default_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Whether it is open, decided by the application. A press reports the
    /// wanted state of every item to [`Accordion::on_toggle`] and changes
    /// nothing.
    ///
    /// This decides the whole Accordion: an item without `open` is closed.
    pub fn open(mut self, open: bool) -> Self {
        self.decided = Some(open);
        self
    }

    /// Disable the trigger without removing its panel or changing its starting state.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.content.push(Box::new(child));
        self
    }
}

/// Cross-platform `Accordion` (#582) — a managed set of disclosure items,
/// single- or multiple-open.
///
/// ## Round 4: shared `"disclosure_trigger"` leaves, live tree state
///
/// Each item's trigger is the same [`disclosure`] `Custom` leaf
/// [`super::Collapsible`] uses (see that module's own doc for why: no
/// `RuntimeCtx` has tree access, so a `Button::on_press` closure can never
/// enforce the single/multiple-open invariant on *itself*, let alone its
/// siblings). Every backend's click/keyboard dispatch calls
/// [`disclosure::toggle_disclosure`] directly; it reads every sibling
/// trigger's *live* `open` prop from the tree (not a construction-time
/// snapshot) and applies the single/multiple invariant via
/// [`crate::headless::Accordion`], so repeated presses stay correct with
/// no host rebuild in between — the exact bug `on_toggle`'s own
/// construction-time snapshot had before round 4.
///
/// `on_toggle` itself still fires with a plain `Vec<bool>`, but now reads
/// a shared, mutable mirror (one per `Accordion`, written by the very
/// same closure that reports it) instead of re-deriving a fresh snapshot
/// per item — see [`Accordion::lower_to_tree`]'s own comment on why that
/// mirror, not the tree, is what the closure reads (a registered action's
/// closure has no tree access either).
pub struct Accordion {
    items: Vec<AccordionItem>,
    multiple: bool,
    bordered: bool,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_toggle: Option<std::rc::Rc<dyn Fn(Vec<bool>)>>,
    origin: crate::origin::Origin,
}

impl Accordion {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            items: Vec::new(),
            multiple: false,
            bordered: false,
            class: String::new(),
            retired: Default::default(),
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

    /// Surround the group with a rounded border and inset each item.
    pub fn bordered(mut self, bordered: bool) -> Self {
        self.bordered = bordered;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires with the *resulting* per-item `open` vec after applying the
    /// press — not just the pressed index. In single mode, pressing a
    /// closed item must close every other one; reporting only the index
    /// would leave the host unable to tell "open index 1" from "the
    /// result of toggling index 1 is index 1 open, everything else
    /// closed" without re-deriving [`crate::headless::Accordion`]'s own
    /// invariant itself. When the application decides the items with
    /// [`AccordionItem::open`], this is what the user asked for.
    pub fn on_toggle<F>(mut self, handler: F) -> Self
    where
        F: Fn(Vec<bool>) + 'static,
    {
        self.on_toggle = Some(std::rc::Rc::new(handler));
        self
    }
}

impl Default for Accordion {
    #[cfg_attr(debug_assertions, track_caller)]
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
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let custom_class = std::mem::take(&mut self.class);
        let recipe = mikui_style::accordion::accordion(self.bordered);
        let class = [recipe.root, &custom_class]
            .into_iter()
            .filter(|class| !class.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let items = &mut self.items;
        let on_toggle = super::take_handler(tree, &mut self.on_toggle);
        let multiple = self.multiple;
        let item_count = items.len();

        // One item cannot be decided alone: a press on another may close it.
        let decided = items.iter().any(|item| item.decided.is_some());
        let given = |item: &AccordionItem| {
            if decided {
                item.decided.unwrap_or(false)
            } else {
                item.open
            }
        };
        let headless = HeadlessAccordion::builder()
            .multiple(multiple)
            .items_from(items.iter().map(given))
            .build();
        let normalized_open: Vec<bool> = (0..item_count).map(|i| headless.is_open(i)).collect();

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);
        tree.set_presentation(wrapper_id, recipe);
        let mut attributes = vec![("data-slot", "accordion".to_owned())];
        if self.bordered {
            attributes.push(("data-bordered", String::new()));
        }
        tree.set_presentation(
            wrapper_id,
            mikui_runtime::view_geometry::ElementAttributes(attributes),
        );
        if self.bordered {
            tree.set_presentation(
                wrapper_id,
                mikui_runtime::view_geometry::ContentInsets {
                    inline: recipe.border,
                    top: recipe.border,
                    bottom: recipe.border,
                },
            );
        }

        // Shared across every item's own registered action — each one,
        // when fired, reads *and* writes this same mirror through
        // `disclosure::next_open`, the identical function
        // `disclosure::toggle_disclosure` applies to the tree's own
        // props. Neither side has access to the other (no tree access
        // inside a registered action; `toggle_disclosure` has no access
        // to this Rust closure's captures), but both compute the same
        // deterministic single/multiple invariant from the same starting
        // point, so they never disagree in practice.
        let mirror = on_toggle
            .as_ref()
            .map(|_| Rc::new(RefCell::new(normalized_open.clone())));

        let shown = mirror.clone();
        tree.set_after_run(wrapper_id, move |live, wrapper, ids| {
            disclosure::settle_group(live, wrapper, ids, multiple, shown.as_deref());
        });

        for (index, item) in items.iter_mut().enumerate() {
            let open = normalized_open[index];
            let on_toggle_action = match (&on_toggle, &mirror) {
                (Some(handler), Some(mirror)) if !item.disabled => {
                    let handler = Rc::clone(handler);
                    let mirror = Rc::clone(mirror);
                    Some(tree.actions_mut().register_local(move |ctx| {
                        let next = {
                            let current = mirror.borrow();
                            disclosure::next_open(&current, multiple, index)
                        };
                        if !decided {
                            *mirror.borrow_mut() = next.clone();
                        }
                        handler(next);
                        ctx.mark_dirty();
                    }))
                }
                _ => None,
            };

            let (_, content_id) = disclosure::push_disclosure_trigger(
                tree,
                wrapper_id,
                disclosure::Trigger {
                    label: std::mem::take(&mut item.trigger_label),
                    open,
                    decided,
                    disabled: item.disabled,
                    multiple,
                    on_toggle_action,
                    on_close_action: None,
                    accordion: Some(disclosure::AccordionAppearance {
                        divider: index + 1 < item_count,
                        inset: self.bordered,
                    }),
                },
            )?;

            tree.set_presentation(
                content_id,
                mikui_runtime::view_geometry::ContentInsets {
                    bottom: recipe.padding
                        + if index + 1 < item_count {
                            recipe.border
                        } else {
                            0.0
                        },
                    ..Default::default()
                },
            );
            registry.lower_children(&mut item.content, tree, content_id)?;
        }
        items.clear();

        Ok(wrapper_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::disclosure;
    use crate::components::{Mikui, Text};
    use mikui_runtime::NodeKind;

    #[test]
    fn accordion_and_preview_triggers_carry_their_recipes_hover_underline() {
        use crate::components::Collapsible;
        use mikui_style::element::HoverUnderline;

        let app = Mikui::new()
            .child(Accordion::new().item(AccordionItem::new("One")))
            .child(Collapsible::new("Show more").text_preview("A long answer", 4, "Show less"))
            .child(Collapsible::new("Plain"));
        let lines: Vec<_> = app
            .tree()
            .nodes()
            .filter(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. }
                    if type_name == "disclosure_trigger")
            })
            .map(|node| app.tree().presentation::<HoverUnderline>(node.id).copied())
            .collect();
        assert_eq!(
            lines,
            [
                Some(mikui_style::accordion::accordion(false).hover_underline),
                Some(mikui_style::collapsible::PREVIEW_HOVER_UNDERLINE),
                None,
            ]
        );
    }

    fn wrapper_id(app: &Mikui) -> NodeId {
        app.tree().get(app.tree().root()).unwrap().children[0]
    }

    fn trigger_id(app: &Mikui, wrapper: NodeId, item_index: usize) -> NodeId {
        app.tree().get(wrapper).unwrap().children[item_index * 2]
    }

    fn content_hidden(app: &Mikui, wrapper: NodeId, item_index: usize) -> bool {
        let content = app.tree().get(wrapper).unwrap().children[item_index * 2 + 1];
        app.tree().get(content).unwrap().resolved.hidden
    }

    #[test]
    fn single_mode_lowers_every_item_as_a_trigger_plus_its_always_present_content() {
        let app = Mikui::new().child(
            Accordion::new()
                .item(
                    AccordionItem::new("One")
                        .default_open(true)
                        .child(Text::new("1")),
                )
                .item(AccordionItem::new("Two").child(Text::new("2"))),
        );

        let wrapper = wrapper_id(&app);
        // trigger + content per item, regardless of open state.
        assert_eq!(app.tree().get(wrapper).unwrap().children.len(), 4);

        let trigger_one = app.tree().get(trigger_id(&app, wrapper, 0)).unwrap();
        assert!(matches!(
            &trigger_one.kind,
            NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger"
        ));
        assert!(!content_hidden(&app, wrapper, 0));
        assert!(content_hidden(&app, wrapper, 1));
    }

    #[test]
    fn single_mode_enforces_the_invariant_even_if_two_items_are_marked_open() {
        let app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One").default_open(true))
                .item(
                    AccordionItem::new("Two")
                        .default_open(true)
                        .child(Text::new("2")),
                ),
        );

        let wrapper = wrapper_id(&app);
        // Only "One" (the first item) stays open per the headless
        // invariant's first-wins rule.
        assert!(!content_hidden(&app, wrapper, 0));
        assert!(content_hidden(&app, wrapper, 1));
    }

    #[test]
    fn multiple_mode_shows_every_open_items_content() {
        let app = Mikui::new().child(
            Accordion::new()
                .multiple(true)
                .item(
                    AccordionItem::new("One")
                        .default_open(true)
                        .child(Text::new("1")),
                )
                .item(
                    AccordionItem::new("Two")
                        .default_open(true)
                        .child(Text::new("2")),
                ),
        );

        let wrapper = wrapper_id(&app);
        assert!(!content_hidden(&app, wrapper, 0));
        assert!(!content_hidden(&app, wrapper, 1));
    }

    #[test]
    fn disabled_item_does_not_change_open_state_or_register_an_action() {
        let observed = Rc::new(RefCell::new(Vec::new()));
        let callback = Rc::clone(&observed);
        let mut app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("Open").default_open(true))
                .item(AccordionItem::new("Disabled").disabled(true))
                .item(AccordionItem::new("Next"))
                .on_toggle(move |value| callback.borrow_mut().push(value)),
        );
        let wrapper = wrapper_id(&app);
        let disabled = trigger_id(&app, wrapper, 1);
        let NodeKind::Custom { props, .. } = &app.tree().get(disabled).unwrap().kind else {
            panic!("expected a disclosure trigger");
        };
        assert_eq!(props["disabled"], true);
        assert!(props["on_toggle_action"].is_null());
        assert_eq!(
            disclosure::toggle_disclosure(app.tree_mut(), disabled),
            None
        );
        assert!(!content_hidden(&app, wrapper, 0));
        assert!(observed.borrow().is_empty());
    }

    #[test]
    fn bordered_accordion_keeps_panel_insets_and_internal_dividers_when_toggled() {
        let mut app = Mikui::new().child(
            Accordion::new()
                .bordered(true)
                .item(AccordionItem::new("First"))
                .item(AccordionItem::new("Last")),
        );
        let wrapper = wrapper_id(&app);
        let trigger = trigger_id(&app, wrapper, 0);
        assert_eq!(
            disclosure::toggle_disclosure(app.tree_mut(), trigger),
            Some(None)
        );
        let group = app.tree().get(wrapper).unwrap();
        assert!(group.resolved.border && group.resolved.rounded_lg);
        // Slice::as_chunks requires Rust 1.88. The workspace supports 1.87.
        #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
        for (index, children) in group.children.chunks_exact(2).enumerate() {
            let item_trigger = app.tree().get(children[0]).unwrap();
            let panel = app.tree().get(children[1]).unwrap();
            let NodeKind::Custom { props, .. } = &item_trigger.kind else {
                panic!("expected a disclosure trigger");
            };
            assert_eq!(props["accordion"], true);
            assert_eq!(props["accordion_divider"], index == 0);
            assert_eq!(props["accordion_inset"], true);
            assert_eq!(panel.resolved.padding_x, Some(4));
            assert_eq!(panel.resolved.hidden, index != 0);
            assert_eq!(
                panel
                    .class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "accordion-divider"),
                index == 0
            );
        }
    }

    #[test]
    fn on_toggle_fires_with_the_resulting_open_vec_not_just_the_index() {
        use std::cell::RefCell;

        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_in = Rc::clone(&fired);
        let mut app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One"))
                .item(AccordionItem::new("Two"))
                .on_toggle(move |open| *fired_in.borrow_mut() = open),
        );

        let wrapper = wrapper_id(&app);
        let trigger_two = trigger_id(&app, wrapper, 1);
        let action = disclosure::toggle_disclosure(app.tree_mut(), trigger_two)
            .flatten()
            .expect("on_toggle registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*fired.borrow(), vec![false, true]);
    }

    /// Regression for round 4's actual finding: pressing item 1, then
    /// item 0, then item 0 again, with *no rebuild* in between, must keep
    /// both the tree's own visible state and the reported vec in lockstep
    /// at every step — the construction-time-only snapshot this used to
    /// read went stale after the very first press.
    #[test]
    fn repeated_presses_with_no_rebuild_keep_the_tree_and_the_reported_vec_in_sync() {
        use std::cell::RefCell;

        let reported = Rc::new(RefCell::new(Vec::new()));
        let reported_in = Rc::clone(&reported);
        let mut app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One").default_open(true))
                .item(AccordionItem::new("Two"))
                .on_toggle(move |open| *reported_in.borrow_mut() = open),
        );
        let wrapper = wrapper_id(&app);
        let trigger_one = trigger_id(&app, wrapper, 0);
        let trigger_two = trigger_id(&app, wrapper, 1);

        let press = |app: &mut Mikui, trigger: NodeId| {
            let action = disclosure::toggle_disclosure(app.tree_mut(), trigger)
                .flatten()
                .expect("on_toggle registers an action");
            app.tree().actions().fire(action);
        };

        press(&mut app, trigger_two);
        assert_eq!(*reported.borrow(), vec![false, true]);
        assert!(content_hidden(&app, wrapper, 0));
        assert!(!content_hidden(&app, wrapper, 1));

        press(&mut app, trigger_one);
        assert_eq!(*reported.borrow(), vec![true, false]);
        assert!(!content_hidden(&app, wrapper, 0));
        assert!(content_hidden(&app, wrapper, 1));

        press(&mut app, trigger_one);
        assert_eq!(*reported.borrow(), vec![false, false]);
        assert!(content_hidden(&app, wrapper, 0));
        assert!(content_hidden(&app, wrapper, 1));
    }
}
