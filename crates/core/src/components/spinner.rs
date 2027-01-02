use mikui_runtime::{AccessRole, Animation, AppTree, ClassParseError, IconDocument, NodeId};
use mikui_style::measured::shadcn_nova::spinner::{root_height, Place, ROOT_ANGLE};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// An indeterminate loading status. Hide or remove the node when work finishes.
/// The DOM exposes a named status. The opt-in AppKit adapter exposes the name
/// as nonfocusable static text. Neither guarantees a spoken announcement.
/// Console displays the name as text.
pub struct Spinner {
    label: String,
    decorative: bool,
    class: String,
    icon: Option<IconDocument>,
    origin: crate::origin::Origin,
}

impl Default for Spinner {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            label: Default::default(),
            decorative: Default::default(),
            class: Default::default(),
            icon: None,
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl Spinner {
    pub const TYPE_NAME: &'static str = "spinner";
    /// The side of a Spinner on its own.
    pub const SIZE: f32 = root_height(Place::Alone);
    pub const DEFAULT_LABEL: &'static str = "Loading";

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    /// The enclosing status supplies the accessible name and announcement.
    pub(crate) fn decorative(mut self) -> Self {
        self.decorative = true;
        self
    }

    /// Override the status name. Blank names fall back to "Loading".
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Turn this decorative icon in place of the arc.
    pub fn icon(mut self, icon: impl Into<IconDocument>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// One clockwise revolution, as long as the measured one.
    pub fn animation() -> Animation {
        Animation::new(ROOT_ANGLE.duration).repeat()
    }
}

impl Component for Spinner {}

impl LowerToTree for Spinner {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let mut name = self.label.trim();
        if name.is_empty() {
            name = Self::DEFAULT_LABEL;
        }
        let node = tree.push_custom(
            parent,
            Self::TYPE_NAME,
            if self.decorative {
                json!({})
            } else {
                json!({"a11y": {"role": AccessRole::Status, "name": name}})
            },
            std::mem::take(&mut self.class),
        )?;
        if let Some(icon) = self.icon.take() {
            tree.set_presentation(node, icon);
        }
        Ok(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::{access_semantics, NodeKind};

    #[test]
    fn spinner_is_a_named_passive_status() {
        for (spinner, expected) in [
            (Spinner::new(), "Loading"),
            (Spinner::new().label("  "), "Loading"),
            (Spinner::new().label("Saving changes"), "Saving changes"),
        ] {
            let app = Mikui::new().child(spinner.class("text-muted-foreground"));
            let tree = app.tree();
            let node = tree
                .get(tree.get(tree.root()).unwrap().children[0])
                .unwrap();
            assert!(
                matches!(&node.kind, NodeKind::Custom {type_name, ..} if type_name == "spinner")
            );
            assert_eq!(node.class.raw(), "text-muted-foreground");
            let status = access_semantics(node);
            assert_eq!(status.role, AccessRole::Status);
            assert_eq!(status.name.as_deref(), Some(expected));
            assert!(!status.focusable && status.actions.is_empty());
        }
    }

    #[test]
    fn the_glyph_reaches_the_tree_and_changes_nothing_else() {
        let glyph = IconDocument::new(mikui_runtime::status_document(false));
        let app = Mikui::new()
            .child(Spinner::new())
            .child(Spinner::new().icon(glyph.clone()));
        let tree = app.tree();
        let [plain, custom] = [0, 1].map(|i| {
            tree.get(tree.get(tree.root()).unwrap().children[i])
                .unwrap()
        });
        assert_eq!(tree.presentation::<IconDocument>(plain.id), None);
        assert_eq!(tree.presentation::<IconDocument>(custom.id), Some(&glyph));
        assert_eq!(plain.kind, custom.kind);
        assert_eq!(plain.class, custom.class);
    }
}
