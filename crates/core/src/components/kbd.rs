//! Informational keyboard labels. Neither builder registers a shortcut or action.

use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AccessRole, AccessSemantics, AppTree, ClassParseError, NodeId, StyleClass, TextVariant,
};
use mikui_style::kbd::{kbd, KbdRecipe};
use serde_json::{json, Value};

use super::{
    view_input::{InlineElement, Passive},
    Component, LowerToTree, LoweringRegistry, View,
};

/// A single keycap, such as `Kbd::new("Enter")`.
pub struct Kbd {
    label: String,
    accessible_name: Option<String>,
    class: String,
    inline: bool,
    inverted: bool,
    origin: crate::origin::Origin,
}

impl Kbd {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: label.into(),
            accessible_name: None,
            class: String::new(),
            inline: false,
            inverted: false,
        }
    }

    /// Supply a spoken name for a symbol, localized by the caller.
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.inline = true;
        self.accessible_name = Some(name.into());
        self
    }

    /// Compose an inline keyboard label from ordinary elements.
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    /// Use the inline recipe for a keycap on an inverse surface.
    pub fn inverted(mut self) -> Self {
        self.inline = true;
        self.inverted = true;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Kbd {}

impl LowerToTree for Kbd {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let name = self
            .accessible_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&self.label);
        if self.inline {
            return lower_cap(
                tree,
                parent,
                &self.label,
                name,
                &self.class,
                &kbd(self.inverted),
            );
        }
        let props = json!({
            "label": self.label,
            "a11y": {"role": "static_text", "name": name},
        });
        tree.push_custom(parent, "kbd", props, std::mem::take(&mut self.class))
    }
}

/// A chord of ordered keycaps. By default the caps sit side by side.
///
/// ```
/// use mikui_core::components::KbdGroup;
/// let copy = KbdGroup::new().key("Ctrl").key("C").separator("+");
/// ```
pub struct KbdGroup {
    keys: Vec<String>,
    separator: Option<String>,
    class: String,
    inline: bool,
    inverted: bool,
    surrounding: Option<(String, String)>,
    origin: crate::origin::Origin,
}

impl Default for KbdGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            keys: Default::default(),
            separator: Default::default(),
            class: Default::default(),
            inline: Default::default(),
            inverted: Default::default(),
            surrounding: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl KbdGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn key(mut self, label: impl Into<String>) -> Self {
        self.keys.push(label.into());
        self
    }

    /// Plain text between adjacent caps, outside the cap backgrounds.
    pub fn separator(mut self, text: impl Into<String>) -> Self {
        self.separator = Some(text.into());
        self
    }

    /// Compose an inline chord from ordinary elements.
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    /// Use the inline recipe for keycaps on an inverse surface.
    pub fn inverted(mut self) -> Self {
        self.inline = true;
        self.inverted = true;
        self
    }

    /// Place the chord within a short sentence.
    pub fn surrounding(mut self, leading: impl Into<String>, trailing: impl Into<String>) -> Self {
        self.inline = true;
        self.surrounding = Some((leading.into(), trailing.into()));
        self
    }

    /// Arrange inline chords in a centered vertical stack.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn stack(chords: impl IntoIterator<Item = Self>) -> View {
        chords
            .into_iter()
            .fold(View::new().class(kbd(false).stack), |stack, chord| {
                stack.child(chord.inline())
            })
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for KbdGroup {}

impl LowerToTree for KbdGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let separator = self.separator.as_deref().filter(|s| !s.is_empty());
        let name = self.keys.join(&format!(" {} ", separator.unwrap_or("+")));
        if self.inline {
            return self.lower_inline(tree, parent, separator, name);
        }
        let props = json!({
            "keys": self.keys,
            "separator": separator,
            "a11y": {"role": "static_text", "name": name},
        });
        tree.push_custom(parent, "kbd_group", props, std::mem::take(&mut self.class))
    }
}

impl KbdGroup {
    fn lower_inline(
        &self,
        tree: &mut AppTree,
        parent: NodeId,
        separator: Option<&str>,
        name: String,
    ) -> Result<NodeId, ClassParseError> {
        let recipe = kbd(self.inverted);
        let authored = StyleClass::from_str(&self.class).parse()?;
        let sentence = if self.surrounding.is_some() {
            let sentence = tree.push_view(parent, recipe.sentence)?;
            tree.set_presentation(sentence, Passive);
            tree.set_presentation(
                sentence,
                ViewGeometry {
                    gap: Some(recipe.gap),
                    ..Default::default()
                },
            );
            Some(sentence)
        } else {
            None
        };
        let container = sentence.unwrap_or(parent);
        if let Some((leading, _)) = self
            .surrounding
            .as_ref()
            .filter(|(leading, _)| !leading.is_empty())
        {
            inline_text(tree, container, leading, recipe.prose)?;
        }
        let chord = tree.push_view(container, format!("{} {}", recipe.chord, self.class))?;
        keyboard_part(tree, chord, "kbd-group", name);
        tree.set_presentation(
            chord,
            ViewGeometry {
                gap: authored.gap.is_none().then_some(recipe.gap),
                ..Default::default()
            },
        );
        for (index, label) in self.keys.iter().enumerate() {
            if let Some(separator) = separator.filter(|_| index > 0) {
                inline_text(tree, chord, separator, recipe.separator)?;
            }
            lower_cap(tree, chord, label, label, "", &recipe)?;
        }
        if let Some((_, trailing)) = self
            .surrounding
            .as_ref()
            .filter(|(_, trailing)| !trailing.is_empty())
        {
            inline_text(tree, container, trailing, recipe.prose)?;
        }
        Ok(sentence.unwrap_or(chord))
    }
}

fn lower_cap(
    tree: &mut AppTree,
    parent: NodeId,
    label: &str,
    name: &str,
    class: &str,
    recipe: &KbdRecipe,
) -> Result<NodeId, ClassParseError> {
    let authored = StyleClass::from_str(class).parse()?;
    let cap = tree.push_view(parent, format!("{} {class}", recipe.cap))?;
    keyboard_part(tree, cap, "kbd", name.to_owned());
    if name != label {
        // Treat the symbol as a single named graphic on the accessibility tree.
        tree.set_presentation(
            cap,
            ElementAttributes(vec![
                ("data-slot", "kbd".into()),
                ("role", "img".into()),
                ("aria-label", name.into()),
            ]),
        );
    }
    tree.set_presentation(cap, recipe.surface);
    tree.set_presentation(
        cap,
        ViewGeometry {
            height: (authored.height.is_none() && !authored.height_auto).then_some(recipe.height),
            padding_inline: (authored.padding.is_none() && authored.padding_x.is_none())
                .then_some(recipe.padding_inline),
            ..Default::default()
        },
    );
    inline_text(tree, cap, label, recipe.label)?;

    // Reserve the cap's minimum inline size, even for an empty or narrow label.
    // The spacer has no block size and the text can still determine a larger width.
    let width_floor = tree.push_view(cap, recipe.width_floor)?;
    tree.set_presentation(width_floor, InlineElement::Span);
    tree.set_presentation(width_floor, Passive);
    tree.set_presentation(
        width_floor,
        ViewGeometry {
            height: Some(0),
            ..Default::default()
        },
    );
    tree.set_presentation(
        width_floor,
        ElementAttributes(vec![("aria-hidden", "true".into())]),
    );
    Ok(cap)
}

fn keyboard_part(tree: &mut AppTree, id: NodeId, slot: &str, name: String) {
    tree.set_presentation(id, InlineElement::Keyboard);
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", slot.into())]));
    tree.set_presentation(
        id,
        AccessSemantics {
            role: AccessRole::StaticText,
            name: (!name.is_empty()).then_some(name),
            ..Default::default()
        },
    );
}

fn inline_text(
    tree: &mut AppTree,
    parent: NodeId,
    content: &str,
    class: &str,
) -> Result<(), ClassParseError> {
    let text = tree.push_text(parent, content, TextVariant::Body, class)?;
    tree.set_presentation(text, InlineElement::Span);
    tree.set_presentation(text, Passive);
    Ok(())
}

/// Read the labels in either keycap schema without interpreting key names.
pub fn labels(props: &Value) -> impl Iterator<Item = &str> {
    props
        .get("label")
        .and_then(Value::as_str)
        .into_iter()
        .chain(
            props
                .get("keys")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
}

pub fn separator(props: &Value) -> Option<&str> {
    props
        .get("separator")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;
    use mikui_runtime::{access_semantics, AccessRole, NodeKind};

    #[test]
    fn inline_sentence_keeps_ordered_literal_text_and_passive_parts() {
        let app = Mikui::new().child(
            KbdGroup::new()
                .key("⌘")
                .key("<Enter>")
                .separator("+")
                .surrounding("Use", "to open"),
        );
        let tree = app.tree();
        let sentence = tree.get(tree.root()).unwrap().children[0];
        let [leading, chord, trailing] = tree.get(sentence).unwrap().children[..] else {
            panic!("expected a phrase around a chord")
        };
        let [command, plus, enter] = tree.get(chord).unwrap().children[..] else {
            panic!("expected two keys and a separator")
        };
        let label = |cap| tree.get(cap).unwrap().children[0];
        for (id, value) in [
            (leading, "Use"),
            (label(command), "⌘"),
            (plus, "+"),
            (label(enter), "<Enter>"),
            (trailing, "to open"),
        ] {
            let node = tree.get(id).unwrap();
            assert!(matches!(&node.kind, NodeKind::Text(text) if text.content == value));
            assert!(matches!(
                tree.presentation::<InlineElement>(id),
                Some(InlineElement::Span)
            ));
        }
        for (id, name) in [(chord, "⌘ + <Enter>"), (command, "⌘"), (enter, "<Enter>")] {
            let node = tree.get(id).unwrap();
            assert!(matches!(node.kind, NodeKind::View(_)));
            let semantics = mikui_runtime::tree_access_semantics(tree, node);
            assert_eq!(semantics.role, AccessRole::StaticText);
            assert_eq!(semantics.name.as_deref(), Some(name));
            assert!(!semantics.focusable && semantics.actions.is_empty());
            assert!(matches!(
                tree.presentation::<InlineElement>(id),
                Some(InlineElement::Keyboard)
            ));
            assert!(tree.presentation::<Passive>(id).is_some());
        }
        assert!(tree.actions().is_empty());
        assert!(tree
            .nodes()
            .all(|node| !matches!(node.kind, NodeKind::Custom { .. })));
    }

    #[test]
    fn cap_width_tracks_the_label_and_chords_use_recipe_spacing() {
        use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
        use mikui_runtime::{ButtonVariant, ResolvedStyle};
        use mikui_style::element::{Paint, Surface};

        struct Fixture;

        impl LeafMeasure for Fixture {
            fn measure_text(
                &self,
                value: &str,
                _: TextVariant,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                Measured::new(value.chars().count() as f32 * 6.0, 12.0)
            }
            fn measure_button(
                &self,
                _: &str,
                _: ButtonVariant,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                Measured::default()
            }
            fn measure_text_field(
                &self,
                _: &str,
                _: &str,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                Measured::default()
            }
        }

        let app = Mikui::new().child(KbdGroup::stack([
            KbdGroup::new().key("⌘").key("Ctrl"),
            KbdGroup::new().key("S").inverted(),
        ]));
        let tree = app.tree();
        let stack = tree.get(tree.root()).unwrap().children[0];
        let [first, second] = tree.get(stack).unwrap().children[..] else {
            panic!("expected two chords")
        };
        let [single, wide] = tree.get(first).unwrap().children[..] else {
            panic!("expected two caps")
        };
        let reverse = tree.get(second).unwrap().children[0];
        let layout = compute_layout(tree, Size::new(220.0, 100.0), &Fixture);
        let single_rect = layout.get(single).unwrap();
        let wide_rect = layout.get(wide).unwrap();
        assert_eq!(single_rect.size, Size::new(20.0, 20.0));
        assert_eq!(wide_rect.size, Size::new(32.0, 20.0));
        assert_eq!(
            wide_rect.origin.x - single_rect.origin.x - single_rect.size.width,
            4.0
        );
        let first_rect = layout.get(first).unwrap();
        let second_rect = layout.get(second).unwrap();
        assert_eq!(
            second_rect.origin.y - first_rect.origin.y - first_rect.size.height,
            16.0
        );
        assert_eq!(
            tree.presentation::<Surface>(single).unwrap().fill,
            Paint::Muted
        );
        assert_eq!(
            tree.presentation::<Surface>(reverse).unwrap().fill,
            Paint::BackgroundTint {
                light: 0.2,
                dark: 0.1
            }
        );
    }

    #[test]
    fn keycaps_are_static_text_with_literal_ordered_labels() {
        let app = Mikui::new().child(
            View::new()
                .child(Kbd::new("<Enter>").class("text-sm"))
                .child(KbdGroup::new().key("⌘").key("⇧").key("B").class("gap-1"))
                .child(KbdGroup::new().key("Ctrl").key("+").separator("then")),
        );
        let caps: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| {
                let NodeKind::Custom { type_name, props } = &node.kind else {
                    return None;
                };
                let semantics = access_semantics(node);
                assert_eq!(semantics.role, AccessRole::StaticText);
                assert!(!semantics.focusable && semantics.actions.is_empty());
                Some((
                    type_name.as_str(),
                    node.class.raw(),
                    labels(props).collect::<Vec<_>>(),
                    separator(props),
                    semantics.name.unwrap(),
                ))
            })
            .collect();
        assert_eq!(
            caps,
            [
                ("kbd", "text-sm", vec!["<Enter>"], None, "<Enter>".into()),
                (
                    "kbd_group",
                    "gap-1",
                    vec!["⌘", "⇧", "B"],
                    None,
                    "⌘ + ⇧ + B".into()
                ),
                (
                    "kbd_group",
                    "",
                    vec!["Ctrl", "+"],
                    Some("then"),
                    "Ctrl then +".into()
                ),
            ]
        );
    }
}
