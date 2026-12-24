use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind, StyleClass};

use super::disclosure;
use super::{Button, Component, LowerToTree, LoweringRegistry, View};

/// Cross-platform `Collapsible` (#582) — a trigger that shows/hides its
/// content.
///
/// ## Round 4: a `"disclosure_trigger"` `Custom` leaf, not a `Button`
///
/// Earlier rounds lowered the trigger to a plain [`super::Button`] (with
/// `on_press` running the toggle) and omitted the content `View` entirely
/// while closed. Both were real bugs: `mikui_runtime::RuntimeCtx` (all a
/// registered action's closure ever sees) has no tree access at all, so a
/// `Button::on_press` closure can never flip even its *own* node's
/// open/closed state — the trigger only ever worked if the host rebuilt
/// the whole tree itself on every press — and omitting closed content
/// structurally, rather than hiding it, made it permanently unreachable
/// (no keyboard path, no assistive-tech exposure) through the default
/// component API. Now the trigger is a shared [`disclosure`] `Custom` leaf
/// (`type_name = "disclosure_trigger"`, the same one [`super::
/// AccordionItem`] uses — see that module's own doc for why one shared
/// leaf), and every backend's own click/keyboard dispatch calls
/// [`disclosure::toggle_disclosure`] directly, which has real `&mut
/// AppTree` access. The content `View` is now always present in the tree,
/// toggled purely through [`mikui_runtime::AppTree::set_class`]'s
/// `"hidden"` class.
///
/// `on_toggle` still fires a plain `Fn()`, same contract as before, purely
/// as a courtesy to a host that wants to mirror the open/closed state in
/// its *own* external bookkeeping — the tree's own visual correctness no
/// longer depends on it ever being called, let alone acted on by a
/// rebuild.
pub struct Collapsible {
    trigger_label: String,
    open: bool,
    disabled: bool,
    class: String,
    retired: mikui_runtime::tree::Retired,
    content: Vec<Box<dyn Component>>,
    preview: Option<(String, usize, String)>,
    quiet_trigger: bool,
    layout: Option<Box<dyn Component>>,
    highlight_open: bool,
    on_toggle: Option<std::rc::Rc<dyn Fn()>>,
    decided: bool,
    on_open_change: Option<Box<dyn Fn(bool)>>,
}

impl Collapsible {
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            trigger_label: trigger_label.into(),
            open: false,
            disabled: false,
            class: String::new(),
            retired: Default::default(),
            content: Vec::new(),
            preview: None,
            quiet_trigger: false,
            layout: None,
            highlight_open: false,
            on_toggle: None,
            decided: false,
            on_open_change: None,
        }
    }

    /// Lay out one [`CollapsibleTrigger`] and one [`CollapsibleContent`]
    /// alongside other content. The slots can live in different containers.
    pub fn composed(layout: impl Component + 'static) -> Self {
        let mut collapsible = Self::new("");
        collapsible.layout = Some(Box::new(layout));
        collapsible
    }

    /// Give an expanded composition the theme's muted background.
    pub fn highlight_open(mut self, highlight: bool) -> Self {
        self.highlight_open = highlight;
        self
    }

    /// A trigger that brightens its text under the pointer and has no fill,
    /// as a trace step's.
    pub fn quiet_trigger(mut self) -> Self {
        self.quiet_trigger = true;
        self
    }

    /// Display a retained text preview before the trigger. When expanded it
    /// shows the full text and uses `expanded_label` for the same trigger.
    pub fn text_preview(
        mut self,
        text: impl Into<String>,
        max_chars: usize,
        expanded_label: impl Into<String>,
    ) -> Self {
        self.preview = Some((text.into(), max_chars, expanded_label.into()));
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Trial of the comparison: the application decides `open`, so a press
    /// reports and shows nothing.
    #[doc(hidden)]
    pub fn trial_decided(mut self) -> Self {
        self.decided = true;
        self
    }

    /// Trial of the comparison: report the wanted open state, which makes the
    /// component decided.
    #[doc(hidden)]
    pub fn trial_on_open_change(mut self, handler: impl Fn(bool) + 'static) -> Self {
        self.on_open_change = Some(Box::new(handler));
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Append a content child, rendered only while [`Self::open`] is
    /// `true`.
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.content.push(Box::new(child));
        self
    }

    /// Fires when the trigger is pressed, regardless of direction — the
    /// caller reads its own external `open` flag (which it owns) to
    /// decide the new value, same contract `Button::on_press` has.
    pub fn on_toggle<F>(mut self, handler: F) -> Self
    where
        F: Fn() + 'static,
    {
        self.on_toggle = Some(std::rc::Rc::new(handler));
        self
    }
}

impl Component for Collapsible {}

impl LowerToTree for Collapsible {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        self.decided |= self.on_open_change.is_some();
        if let Some(layout) = self.layout.take() {
            return self.lower_composition(tree, parent, registry, layout, &class);
        }
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        let preview = self
            .preview
            .take()
            .map(|(full, max_chars, expanded_label)| {
                let short = full
                    .char_indices()
                    .nth(max_chars)
                    .map(|(byte, _)| format!("{}...", &full[..byte]));
                (full, short, expanded_label)
            });
        if let Some((full, None, _)) = preview.as_ref().filter(|_| self.content.is_empty()) {
            super::Text::new(full)
                .class("text-sm")
                .lower_to_tree(tree, wrapper_id, registry)?;
            return Ok(wrapper_id);
        }
        let preview = preview.map(|(full, short, label)| {
            let short = short.unwrap_or_else(|| full.clone());
            (full, short, label)
        });
        let text_id = match &preview {
            Some((full, short, _)) => Some(
                super::Text::new(if self.open { full } else { short })
                    .class("text-sm")
                    .lower_to_tree(tree, wrapper_id, registry)?,
            ),
            None => None,
        };
        let on_toggle_action = self
            .toggle_handler()
            .map(|handler| tree.actions_mut().register_local(handler));

        let (trigger_id, content_id) = disclosure::push_disclosure_trigger(
            tree,
            wrapper_id,
            disclosure::Trigger {
                label: std::mem::take(&mut self.trigger_label),
                open: self.open,
                disabled: self.disabled,
                multiple: true,
                on_toggle_action,
                accordion: None,
                decided: self.decided,
            },
        )?;
        if let Some(text) = text_id.filter(|_| !self.decided) {
            disclosure::declare_preview(tree, text, trigger_id);
        }

        if self.quiet_trigger {
            let (rest, hover, fill) = mikui_style::collapsible::QUIET_TRIGGER;
            tree.set_presentation(trigger_id, rest);
            tree.set_presentation(trigger_id, hover);
            tree.set_presentation(trigger_id, fill);
        }

        if let Some((full, short, expanded_label)) = preview {
            let Some(NodeKind::Custom { props, .. }) = tree.get(trigger_id).map(|node| &node.kind)
            else {
                unreachable!("disclosure trigger was just created");
            };
            let mut props = props.clone();
            props["preview"] =
                serde_json::json!({"full": full, "short": short, "expanded_label": expanded_label});
            tree.set_custom_props(trigger_id, &props);
            tree.set_class(trigger_id, "disclosure-trigger disclosure-preview-trigger")?;
            tree.set_presentation(
                trigger_id,
                mikui_style::collapsible::PREVIEW_HOVER_UNDERLINE,
            );
        }
        registry.lower_children(&mut self.content, &mut self.retired.scope(tree), content_id)?;

        Ok(wrapper_id)
    }
}

impl Collapsible {
    /// What a press runs, if anything listens. The wanted value is the
    /// opposite of what the view gave.
    fn toggle_handler(&mut self) -> Option<impl FnMut(&mut mikui_runtime::RuntimeCtx)> {
        let on_toggle = self.on_toggle.take();
        let report = self.on_open_change.take();
        let wanted = !self.open;
        (on_toggle.is_some() || report.is_some()).then_some(
            move |ctx: &mut mikui_runtime::RuntimeCtx| {
                if let Some(handler) = &on_toggle {
                    handler();
                }
                if let Some(report) = &report {
                    report(wanted);
                }
                ctx.mark_dirty();
            },
        )
    }

    fn lower_composition(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        layout: Box<dyn Component>,
        class: &str,
    ) -> Result<NodeId, ClassParseError> {
        let root = tree.push_view(
            parent,
            mikui_style::collapsible::collapsible(self.highlight_open, self.open, class),
        )?;
        registry.lower_boxed(layout, &mut self.retired.scope(tree), root)?;
        let mut pending = tree.get(root).expect("new disclosure").children.clone();
        let mut trigger = None;
        let mut panel = None;
        while let Some(id) = pending.pop() {
            let Some(node) = tree.get(id) else { continue };
            if node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "collapsible-composed")
            {
                continue;
            }
            if let NodeKind::Custom { type_name, props } = &node.kind {
                if type_name == "disclosure_trigger" && props["composed"] == true {
                    trigger = Some((id, props.clone()));
                }
            }
            if node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "collapsible-panel")
            {
                panel = Some(id);
            }
            pending.extend(node.children.iter());
        }
        if let (Some((trigger, mut props)), Some(panel)) = (trigger, panel) {
            let action = self
                .toggle_handler()
                .and_then(|handler| tree.register_node_action(trigger, handler));
            props["disabled"] = serde_json::json!(self.disabled || props["disabled"] == true);
            props["open"] = serde_json::json!(self.open);
            props["panel"] = serde_json::json!(panel);
            if self.highlight_open {
                props["highlight_root"] = serde_json::json!(root);
            }
            props["on_toggle_action"] = serde_json::json!(action);
            tree.set_custom_props(trigger, &props);
            disclosure::set_disclosure_content_open(tree, panel, self.open);
            let highlight = self.highlight_open.then_some(root);
            disclosure::declare(tree, trigger, panel, highlight, self.decided);
            registry.lower_children(&mut self.content, &mut self.retired.scope(tree), panel)?;
        }
        Ok(root)
    }
}

/// A disclosure button for a [composed Collapsible](Collapsible::composed).
/// Its Button supplies chrome, icons and name. Activation belongs to Collapsible.
pub struct CollapsibleTrigger {
    button: Option<Button>,
    expanded: Option<Button>,
    indicator: Option<(mikui_runtime::IconDocument, mikui_runtime::IconDocument)>,
}

impl CollapsibleTrigger {
    pub fn new(button: Button) -> Self {
        Self {
            button: Some(button),
            expanded: None,
            indicator: None,
        }
    }

    pub fn expanded(mut self, button: Button) -> Self {
        self.expanded = Some(button);
        self
    }

    /// Add dedicated leading indicators for the closed and open states.
    pub fn indicator(
        mut self,
        closed: mikui_vector::Document,
        open: mikui_vector::Document,
    ) -> Self {
        self.indicator = Some((closed.into(), open.into()));
        self
    }
}

impl Component for CollapsibleTrigger {}

impl LowerToTree for CollapsibleTrigger {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let (button, class) = self
            .button
            .take()
            .unwrap_or_else(|| Button::new(""))
            .into_presentation();
        let expanded = self
            .expanded
            .take()
            .map(|button| button.into_presentation().0);
        let props = serde_json::json!({
            "label": button.label,
            "disabled": button.disabled,
            "composed": true,
            "full_width": class.split_whitespace().any(|class| class == "w-full"),
            "open": false,
            "button": button,
            "expanded_button": expanded,
            "indicator": self.indicator.take(),
        });
        tree.push_custom(
            parent,
            "disclosure_trigger",
            props,
            format!("collapsible-trigger {class}"),
        )
    }
}

/// A retained content slot for a [composed Collapsible](Collapsible::composed).
#[derive(Default)]
pub struct CollapsibleContent {
    class: String,
    children: Vec<Box<dyn Component>>,
}

impl CollapsibleContent {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }
}

impl Component for CollapsibleContent {}

impl LowerToTree for CollapsibleContent {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let panel = View::new()
            .class(format!("collapsible-panel hidden {}", self.class))
            .lower_to_tree(tree, parent, registry)?;
        registry.lower_children(&mut self.children, tree, panel)?;
        Ok(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{disclosure, Mikui, Text};
    use mikui_runtime::NodeKind;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn closed_collapsible_keeps_its_content_in_the_tree_but_hidden() {
        let app = Mikui::new().child(
            Collapsible::new("Section")
                .open(false)
                .child(Text::new("content")),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(wrapper.kind, NodeKind::View(_)));
        assert_eq!(wrapper.children.len(), 2, "trigger + its content, hidden");
        let trigger = app.tree().get(wrapper.children[0]).unwrap();
        assert!(matches!(
            &trigger.kind,
            NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger"
        ));
        let content = app.tree().get(wrapper.children[1]).unwrap();
        assert!(content.resolved.hidden);
        assert_eq!(content.children.len(), 1);
    }

    #[test]
    fn open_collapsible_shows_its_content() {
        let app = Mikui::new().child(
            Collapsible::new("Section")
                .open(true)
                .child(Text::new("a"))
                .child(Text::new("b")),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert_eq!(wrapper.children.len(), 2, "trigger + its content view");
        let content = app.tree().get(wrapper.children[1]).unwrap();
        assert!(!content.resolved.hidden);
        assert_eq!(content.children.len(), 2);
        assert!(matches!(
            app.tree().get(content.children[0]).unwrap().kind,
            NodeKind::Text(_)
        ));
    }

    #[test]
    fn short_preview_keeps_the_trigger_and_expands_its_content() {
        let mut app = Mikui::new().child(
            Collapsible::new("More")
                .text_preview("Short", 100, "Less")
                .child(Text::new("Additional details")),
        );
        let tree = app.tree_mut();
        let wrapper = tree.get(tree.root()).unwrap().children[0];
        let [preview, trigger, panel] = tree.get(wrapper).unwrap().children[..] else {
            panic!("expected preview, trigger, and retained panel");
        };
        assert!(tree.get(panel).unwrap().resolved.hidden);
        assert_eq!(tree.get(panel).unwrap().children.len(), 1);
        for (opening, label) in [(true, "Less"), (false, "More")] {
            assert!(disclosure::toggle_disclosure(tree, trigger).is_some());
            let NodeKind::Custom { props, .. } = &tree.get(trigger).unwrap().kind else {
                panic!("expected disclosure trigger");
            };
            assert_eq!(disclosure::active_label(props), label);
            assert_eq!(tree.get(panel).unwrap().resolved.hidden, !opening);
            assert!(
                matches!(&tree.get(preview).unwrap().kind, NodeKind::Text(text) if text.content == "Short")
            );
        }
    }

    #[test]
    fn short_preview_without_children_stays_text_only() {
        let app = Mikui::new().child(Collapsible::new("More").text_preview("Short", 100, "Less"));
        let tree = app.tree();
        let wrapper = tree.get(tree.root()).unwrap().children[0];
        let [preview] = tree.get(wrapper).unwrap().children[..] else {
            panic!("expected only the preview");
        };
        assert!(
            matches!(&tree.get(preview).unwrap().kind, NodeKind::Text(text) if text.content == "Short")
        );
    }

    #[test]
    fn on_toggle_fires_via_toggle_disclosure() {
        let fired = Rc::new(Cell::new(0));
        let fired_in = Rc::clone(&fired);
        let mut app = Mikui::new().child(Collapsible::new("Section").on_toggle(move || {
            fired_in.set(fired_in.get() + 1);
        }));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let trigger = app.tree().get(wrapper).unwrap().children[0];
        let action = disclosure::toggle_disclosure(app.tree_mut(), trigger)
            .expect("a disclosure_trigger node")
            .expect("on_toggle registers an action");
        app.tree().actions().fire(action);
        assert_eq!(fired.get(), 1);
    }
}
