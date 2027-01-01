//! Canonical JSON snapshots of an [`AppTree`].
//!
//! The parity gate (issue #51 acceptance criterion #2) asserts that an
//! `AppTree` built from Rust, C, and Python produces a byte-identical JSON
//! string. To make byte-identity achievable across languages we control:
//!
//! 1. **Iteration order**: traverse from the root depth-first, children in
//!    declaration order. The arena's free-list reuse never affects this
//!    order — children store node ids and we follow them, not the slot
//!    vector.
//! 2. **Field order**: fixed by the `serde::Serialize` derives. We use the
//!    derived order, not `serde_json::to_value` (which would `BTreeMap`-sort
//!    object keys). Field order is structural, not alphabetical, because
//!    the snapshot's job is to mirror the typed shape — adding a field
//!    is intentionally a breaking change to the snapshot.
//! 3. **No whitespace**: compact serialization. Pretty-print is opt-in.
//!
//! Snapshots are intentionally **structural**: the raw class string is
//! emitted alongside the resolved structure, but renderers may layer
//! additional state (cursors, focus) that the snapshot does not see. A
//! parity test that needs renderer state should bypass the snapshot.

use serde::Serialize;

use crate::tree::{AppTree, Node, NodeId, Transform};

/// Snapshot of an [`AppTree`] suitable for cross-binding diff. Ordered the
/// same way every time so byte-identical comparisons work.
#[derive(Debug, Serialize)]
pub struct TreeSnapshot {
    pub root: NodeId,
    pub nodes: Vec<NodeSnapshot>,
}

/// Snapshot of a single node. Mirrors [`Node`] but inlines children so the
/// JSON is self-contained.
#[derive(Debug, Serialize)]
pub struct NodeSnapshot {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    #[serde(flatten)]
    pub kind: KindSnapshot,
    pub class: String,
    pub resolved: crate::style::ResolvedStyle,
    /// Static rotation/scale/opacity (#267). Omitted when the node never
    /// had one set — see [`Transform::is_identity`] — so a tree built
    /// before #267 (or one that never calls `set_rotation`/`set_scale`/
    /// `set_opacity`) keeps producing the exact pre-#267 byte-identical
    /// JSON the issue #51 cross-binding parity gate checks.
    #[serde(default, skip_serializing_if = "Transform::is_identity")]
    pub transform: Transform,
    /// Computed post-layout border box (#577). `None` from [`TreeSnapshot::of`]
    /// itself — this crate has no layout engine (`mikui-layout` depends on
    /// *this* crate, not the other way around, so the dependency can't run
    /// in reverse). A backend that owns a real layout pass (e.g. `mikui-graphics`'s
    /// headless `compute_layout` + its own `WgpuLeafMeasure`) fills this in
    /// through [`TreeSnapshot::for_each_node_mut`] after building the base
    /// snapshot. `#[serde(skip_serializing_if)]` keeps a snapshot with no
    /// layout attached byte-identical to a pre-#577 one, so the existing
    /// cross-binding byte-identity parity gate (issue #51) is unaffected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutBox>,
    /// Resolved theme values (#577, extended #589), same "filled in later
    /// by a backend" story as [`Self::layout`] — `mikui-runtime` has no
    /// theme. Scoped today to: a `Button`'s fill/border/text color + label
    /// font size, idle or `disabled` (dimmed against the tracked ambient
    /// backdrop), plus its `hover:`/`active:` class-override or built-in
    /// fallback colors when the backend opts in to live interaction state;
    /// a `Card`'s idle fill/border; a `Text` node's font size and color
    /// (inherited from the tracked ambient foreground); a `TextField`'s
    /// fill/border/text/[`ResolvedTheme::placeholder`] color + font size,
    /// idle, `invalid`, `disabled`, or really focused (tree-intrinsic —
    /// `mikui_runtime::tree::AppTree::focused_text_field`, not a live
    /// opt-in). A real `render_button` `focus:` color override has no
    /// gap left to close here: it only ever paints a focus *ring*, which
    /// has no corresponding field on `ResolvedTheme` to populate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ResolvedTheme>,
    pub children: Vec<NodeSnapshot>,
}

/// Computed border box in logical pixels, post-layout-pass (#577). Plain
/// data — this crate only carries the shape; a backend with a real layout
/// engine (`mikui-layout`'s `compute_layout`, which depends on this crate's
/// `AppTree`/`ResolvedStyle` and so cannot be a dependency of this crate)
/// computes the values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct LayoutBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// An 8-bit-per-channel RGBA color, independent of any renderer's own color
/// type (`mikui-graphics`'s `Color` is `f32`-per-channel and lives in a crate
/// this one cannot depend on). Byte-valued rather than `f32` so two
/// snapshots compare for exact equality without a tolerance — the whole
/// point of a deterministic parity diff (#577).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// A node's resolved theme values (#577) — see [`NodeSnapshot::theme`] for
/// the current scope. Every field is independently optional since not every
/// `NodeKind` resolves all of them (e.g. a borderless `Ghost` button has no
/// meaningful `border`; a `Card` has no `text`/`font_size_px` at all).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct ResolvedTheme {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Rgba>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Rgba>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Rgba>,
    /// `TextField`'s placeholder color (#589) — only ever set for that
    /// `NodeKind`; every other kind leaves it `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<Rgba>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size_px: Option<f32>,
}

/// Variant payload — flattened tag, mirrors [`crate::tree::NodeKind`] but
/// owns its data (the snapshot tree may outlive the arena slot).
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KindSnapshot {
    Root,
    View,
    Text {
        content: String,
        variant: crate::props::TextVariant,
    },
    Button {
        label: String,
        variant: crate::props::ButtonVariant,
        on_press: Option<crate::actions::ActionId>,
        disabled: bool,
    },
    Card,
    ScrollArea,
    Table,
    TableCaption,
    TableSection {
        section_kind: crate::props::TableSectionKind,
    },
    TableRow,
    TableCell {
        cell_kind: crate::props::TableCellKind,
        #[serde(skip_serializing_if = "is_one_column")]
        col_span: u16,
    },
    TextField {
        value: String,
        placeholder: String,
        caret: usize,
        anchor: Option<usize>,
        disabled: bool,
        invalid: bool,
        /// Marks a password, whose `value`, `caret` and `anchor` are those of
        /// the masked text: a snapshot never carries the secret. Absent from
        /// the JSON of every other field. Not `kind`: that is the serde tag.
        #[serde(skip_serializing_if = "is_not_password")]
        field_kind: crate::tree::TextFieldKind,
    },
    /// Summarized, not a byte-for-byte mirror of [`crate::tree::ImageProps`]
    /// (#196): `source` collapses to a cheap discriminant (`"texture"` or
    /// the encoded format name) instead of inlining a host handle id or a
    /// potentially multi-megabyte byte buffer into the parity JSON — the
    /// gate compares structural shape, not image content.
    Image {
        source: ImageSourceSnapshot,
        #[serde(skip_serializing_if = "Option::is_none")]
        alt: Option<String>,
        fit: crate::props::ImageFit,
        width: u32,
        height: u32,
    },
    /// An `Icon` element (#1199). The image is kept whole, in the structured
    /// JSON form of [`crate::icon::IconImage`] (view box, shapes with their
    /// path commands, fill rule, paints, stroke; or the typed status icon),
    /// so the parity gate compares the icon exactly. It is not SVG text.
    Icon {
        image: crate::icon::IconImage,
        size: u32,
        color: crate::tree::IconColor,
        label: crate::tree::IconLabel,
        fallback: char,
    },
    Custom {
        type_name: String,
        props: serde_json::Value,
    },
}

fn is_one_column(col_span: &u16) -> bool {
    *col_span == 1
}

fn is_not_password(kind: &crate::tree::TextFieldKind) -> bool {
    *kind != crate::tree::TextFieldKind::Password
}

/// Cheap discriminant for [`crate::tree::ImageSource`] (#196) — see
/// [`KindSnapshot::Image`] for why the snapshot never inlines a handle id or
/// the encoded byte buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSourceSnapshot {
    Texture,
    Encoded { format: crate::props::ImageFormat },
}

impl TreeSnapshot {
    /// Build a snapshot rooted at the tree's root. Nodes are emitted in
    /// depth-first declaration order so the resulting JSON is stable.
    pub fn of(tree: &AppTree) -> Self {
        let root = tree.root();
        let root_node = tree.get(root).expect("root must exist");
        Self {
            root,
            nodes: vec![NodeSnapshot::of(tree, root_node)],
        }
    }

    /// Compact JSON. Use this for byte-identical comparisons.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("TreeSnapshot must serialize without error")
    }

    /// Pretty-printed JSON. Use for diagnostics only — two pretty strings
    /// can match while a compact comparison detects an extra space or a
    /// different field order, so the parity gate uses [`Self::to_json`].
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).expect("TreeSnapshot must serialize without error")
    }
}

impl NodeSnapshot {
    fn of(tree: &AppTree, node: &Node) -> Self {
        let kind = match &node.kind {
            crate::tree::NodeKind::Root => KindSnapshot::Root,
            crate::tree::NodeKind::View(_) => KindSnapshot::View,
            crate::tree::NodeKind::Text(t) => KindSnapshot::Text {
                content: t.content.clone(),
                variant: t.variant,
            },
            crate::tree::NodeKind::Button(b) => KindSnapshot::Button {
                label: b.label.clone(),
                variant: b.variant,
                on_press: b.on_press,
                disabled: b.disabled,
            },
            crate::tree::NodeKind::Card(_) => KindSnapshot::Card,
            crate::tree::NodeKind::ScrollArea(_) => KindSnapshot::ScrollArea,
            crate::tree::NodeKind::Table(_) => KindSnapshot::Table,
            crate::tree::NodeKind::TableCaption(_) => KindSnapshot::TableCaption,
            crate::tree::NodeKind::TableSection(s) => KindSnapshot::TableSection {
                section_kind: s.kind,
            },
            crate::tree::NodeKind::TableRow(_) => KindSnapshot::TableRow,
            crate::tree::NodeKind::TableCell(c) => KindSnapshot::TableCell {
                cell_kind: c.kind,
                col_span: c.col_span,
            },
            crate::tree::NodeKind::TextField(f) => KindSnapshot::TextField {
                value: f.display_value().into_owned(),
                placeholder: f.placeholder.clone(),
                caret: f.display_offset(f.caret),
                anchor: f.anchor.map(|at| f.display_offset(at)),
                disabled: f.disabled,
                invalid: f.invalid,
                field_kind: f.kind,
            },
            crate::tree::NodeKind::Image(img) => KindSnapshot::Image {
                source: match &img.source {
                    crate::tree::ImageSource::Texture(_) => ImageSourceSnapshot::Texture,
                    crate::tree::ImageSource::Encoded { format, .. } => {
                        ImageSourceSnapshot::Encoded { format: *format }
                    }
                },
                alt: img.alt.clone(),
                fit: img.fit,
                width: img.width,
                height: img.height,
            },
            crate::tree::NodeKind::Icon(icon) => KindSnapshot::Icon {
                image: icon.image.clone(),
                size: icon.size,
                color: icon.color,
                label: icon.label.clone(),
                fallback: icon.fallback,
            },
            crate::tree::NodeKind::Custom { type_name, props } => KindSnapshot::Custom {
                type_name: type_name.clone(),
                props: props.clone(),
            },
        };
        let children: Vec<NodeSnapshot> = node
            .children
            .iter()
            .filter_map(|cid| tree.get(*cid).map(|c| NodeSnapshot::of(tree, c)))
            .collect();
        Self {
            id: node.id,
            parent: node.parent,
            kind,
            class: node.class.raw().to_string(),
            resolved: node.resolved.clone(),
            transform: node.transform,
            layout: None,
            theme: None,
            children,
        }
    }

    /// Depth-first visit of this node and every descendant, root first —
    /// the same order [`NodeSnapshot::of`] built the tree in. Used by
    /// [`TreeSnapshot::for_each_node_mut`].
    fn visit_mut(&mut self, f: &mut impl FnMut(&mut NodeSnapshot)) {
        f(self);
        for child in &mut self.children {
            child.visit_mut(f);
        }
    }
}

impl TreeSnapshot {
    /// Visit every node, depth-first (root first), so a caller can attach
    /// data this crate has no way to compute itself (#577) — a computed
    /// [`NodeSnapshot::layout`] box or [`NodeSnapshot::theme`] colors,
    /// which need a real layout engine / theme that would have to depend on
    /// this crate, not the reverse. `mikui_layout`/`mikui-graphics`'s
    /// conformance-snapshot builder calls [`TreeSnapshot::of`] first, then
    /// this, keyed by [`NodeSnapshot::id`].
    pub fn for_each_node_mut(&mut self, f: &mut impl FnMut(&mut NodeSnapshot)) {
        for node in &mut self.nodes {
            node.visit_mut(f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::{ButtonVariant, TextVariant};
    use crate::tree::{NodeKind, TextFieldKind, TextFieldProps};

    fn build_sample_tree() -> AppTree {
        // Mirror the showcase shape: View → (Text + Button) under root.
        let mut tree = AppTree::new();
        let root = tree.root();
        let container = tree.push_view(root, "flex items-center").unwrap();
        tree.push_text(container, "hello", TextVariant::Heading1, "text-2xl")
            .unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        tree.push_button(container, "ok", ButtonVariant::Primary, "p-6", Some(action))
            .unwrap();
        tree
    }

    #[test]
    fn direction_preserves_exhaustive_view_and_snapshot_shapes() {
        use crate::{Direction, ViewProps};
        let props = ViewProps {
            aspect_ratio: None,
            button_group: None,
        };
        let ViewProps {
            aspect_ratio,
            button_group,
        } = props;
        assert_eq!((aspect_ratio, button_group), (None, None));

        let mut tree = build_sample_tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        let before = TreeSnapshot::of(&tree).to_json();
        assert!(tree.set_direction(view, Some(Direction::Rtl)));
        assert_eq!(tree.local_direction(view), Some(Direction::Rtl));
        let snapshot = TreeSnapshot::of(&tree);
        assert_eq!(snapshot.to_json(), before);
        let NodeSnapshot {
            id,
            parent,
            kind,
            class,
            resolved,
            transform,
            layout,
            theme,
            children,
        } = snapshot.nodes.into_iter().next().unwrap();
        let root = NodeSnapshot {
            id,
            parent,
            kind,
            class,
            resolved,
            transform,
            layout,
            theme,
            children,
        };
        assert_eq!(root.id, tree.root());
    }

    #[test]
    fn recycled_view_slots_do_not_leak_direction() {
        use crate::Direction;
        let mut tree = build_sample_tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        assert!(tree.set_direction(view, Some(Direction::Rtl)));
        tree.remove_node(view);
        let replacement = tree.push_view(tree.root(), "").unwrap();
        assert_eq!(replacement.index(), view.index());
        assert_eq!(tree.local_direction(replacement), None);
        assert!(tree.set_direction(replacement, Some(Direction::Ltr)));
        assert_eq!(tree.local_direction(view), None);
    }

    #[test]
    fn selectable_is_not_a_structural_snapshot_change() {
        let mut tree = build_sample_tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        let text = tree.get(view).unwrap().children[0];
        let button = tree.get(view).unwrap().children[1];
        let before = TreeSnapshot::of(&tree).to_json();
        assert!(tree.set_selectable(view, Some(true)));
        assert!(!tree.set_selectable(view, Some(true)));
        assert_eq!(tree.selectable_scope(text), Some(true));
        assert!(tree.set_selectable(text, Some(false)));
        assert_eq!(tree.selectable_scope(text), Some(false));
        assert!(!tree.set_selectable(button, Some(true)));
        assert_eq!(TreeSnapshot::of(&tree).to_json(), before);
    }

    #[test]
    fn recycled_slots_do_not_leak_selectable() {
        let mut tree = build_sample_tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        assert!(tree.set_selectable(view, Some(true)));
        tree.remove_node(view);
        let replacement = tree.push_view(tree.root(), "").unwrap();
        assert_eq!(replacement.index(), view.index());
        assert_eq!(tree.local_selectable(replacement), None);
        assert_eq!(tree.local_selectable(view), None);
    }

    #[test]
    fn snapshot_roundtrip_is_stable_across_calls() {
        // Same tree → same JSON, every time. This is the byte-identity
        // property the cross-binding parity tests rely on.
        let tree = build_sample_tree();
        let a = TreeSnapshot::of(&tree).to_json();
        let b = TreeSnapshot::of(&tree).to_json();
        assert_eq!(a, b);
    }

    #[test]
    fn snapshot_reflects_declaration_order() {
        let tree = build_sample_tree();
        let json = TreeSnapshot::of(&tree).to_json();
        // Text declared before Button under the container → must appear
        // first in the children array.
        let text_pos = json.find("\"hello\"").expect("text content present");
        let button_pos = json.find("\"ok\"").expect("button label present");
        assert!(
            text_pos < button_pos,
            "child order must match declaration order"
        );
    }

    #[test]
    fn snapshot_does_not_include_dropped_action_state() {
        // The snapshot carries the action id (so two construction frontends
        // can compare the *shape* of action wiring) but not the closure
        // itself — closures are not portable across languages.
        let tree = build_sample_tree();
        let json = TreeSnapshot::of(&tree).to_json();
        assert!(json.contains("on_press"));
        // The string "RefCell" / "Rc" never appears in a portable JSON.
        assert!(!json.contains("RefCell"));
    }

    #[test]
    fn two_trees_built_the_same_way_serialize_identically() {
        // Sanity: byte-identity does hold when both trees are built with
        // matching steps. Parity tests across bindings rely on this.
        // Action ids start at (0,0) on a fresh tree, so as long as both
        // sequences allocate in the same order the snapshots match.
        let a = build_sample_tree();
        let b = build_sample_tree();
        assert_eq!(
            TreeSnapshot::of(&a).to_json(),
            TreeSnapshot::of(&b).to_json()
        );
    }

    #[test]
    fn layout_and_theme_default_to_none_and_are_omitted_from_json() {
        // #577: a snapshot with nothing attached must stay byte-identical
        // to a pre-#577 one — these new fields are `Option` + `skip_serializing_if`
        // precisely so the issue #51 cross-binding byte-identity gate never
        // sees them unless a backend opts in via `for_each_node_mut`.
        let tree = build_sample_tree();
        let json = TreeSnapshot::of(&tree).to_json();
        assert!(!json.contains("\"layout\""));
        assert!(!json.contains("\"theme\""));
    }

    #[test]
    fn identity_transform_is_omitted_from_json() {
        // #267: a node that never had its transform set must keep producing
        // the exact pre-#267 JSON shape — the issue #51 parity gate's
        // byte-identity property.
        let tree = build_sample_tree();
        let json = TreeSnapshot::of(&tree).to_json();
        assert!(!json.contains("\"transform\""));
    }

    #[test]
    fn non_identity_transform_is_included_in_json() {
        let mut tree = build_sample_tree();
        let root = tree.root();
        let container = tree.get(root).unwrap().children[0];
        tree.set_rotation(container, 1.25);
        let json = TreeSnapshot::of(&tree).to_json();
        assert!(json.contains("\"transform\""));
        assert!(json.contains("\"rotation\":1.25"));
    }

    #[test]
    fn for_each_node_mut_visits_every_node_depth_first() {
        let tree = build_sample_tree();
        let mut snapshot = TreeSnapshot::of(&tree);
        let mut visited = Vec::new();
        snapshot.for_each_node_mut(&mut |node| visited.push(node.id));

        // root → container (View) → Text → Button: 4 nodes total, root first.
        assert_eq!(visited.len(), 4);
        assert_eq!(visited[0], snapshot.root);
    }

    #[test]
    fn for_each_node_mut_can_attach_layout_and_theme() {
        let tree = build_sample_tree();
        let mut snapshot = TreeSnapshot::of(&tree);
        snapshot.for_each_node_mut(&mut |node| {
            node.layout = Some(LayoutBox {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            });
            node.theme = Some(ResolvedTheme {
                fill: Some(Rgba {
                    r: 10,
                    g: 20,
                    b: 30,
                    a: 255,
                }),
                border: None,
                text: None,
                placeholder: None,
                font_size_px: None,
            });
        });
        let json = snapshot.to_json();
        assert!(json.contains("\"layout\""));
        assert!(json.contains("\"width\":3.0"));
        assert!(json.contains("\"theme\""));
        assert!(json.contains("\"fill\""));
    }

    #[test]
    fn resolved_theme_omits_unset_fields() {
        let colors = ResolvedTheme {
            fill: Some(Rgba {
                r: 1,
                g: 2,
                b: 3,
                a: 4,
            }),
            border: None,
            text: None,
            placeholder: None,
            font_size_px: None,
        };
        let json = serde_json::to_string(&colors).unwrap();
        assert_eq!(json, "{\"fill\":{\"r\":1,\"g\":2,\"b\":3,\"a\":4}}");
    }

    const SECRET: &str = "pä日ss-Zq9";

    fn password_tree() -> (AppTree, NodeId) {
        let mut tree = AppTree::new();
        let root = tree.root();
        let id = tree
            .push_text_field(root, "", "Password", "w-4", false, false, None)
            .unwrap();
        let NodeKind::TextField(field) = &mut tree.get_mut(id).unwrap().kind else {
            panic!("not a text field");
        };
        field.kind = TextFieldKind::Password;
        // Caret before the second `s`, anchor before `Z`.
        tree.set_text_field_value(id, SECRET, 7, Some(9));
        (tree, id)
    }

    fn assert_no_secret(text: &str) {
        for part in [SECRET, "pä", "日", "Zq9"] {
            assert!(!text.contains(part), "{part:?} is in {text}");
        }
    }

    #[test]
    fn a_password_snapshot_carries_only_the_masked_text() {
        let (tree, _) = password_tree();
        let snapshot = TreeSnapshot::of(&tree);
        for text in [
            snapshot.to_json(),
            snapshot.to_json_pretty(),
            format!("{snapshot:?}"),
            format!("{snapshot:#?}"),
        ] {
            assert_no_secret(&text);
        }
        assert!(snapshot.to_json().contains(r#""field_kind":"password""#));
        let KindSnapshot::TextField {
            value,
            caret,
            anchor,
            ..
        } = &snapshot.nodes[0].children[0].kind
        else {
            panic!("not a text field");
        };
        assert_eq!(value, &"•".repeat(9));
        assert_eq!((*caret, *anchor), (12, Some(18)));
        assert!(value.is_char_boundary(*caret));
        assert!(value.is_char_boundary(anchor.unwrap()));
    }

    #[test]
    fn a_password_is_masked_in_the_debug_output_of_the_tree_types() {
        let (tree, id) = password_tree();
        let node = tree.get(id).unwrap();
        let NodeKind::TextField(props) = &node.kind else {
            panic!("not a text field");
        };
        for text in [
            format!("{props:?}"),
            format!("{props:#?}"),
            format!("{:?}", node.kind),
            format!("{:#?}", node.kind),
            format!("{node:?}"),
            format!("{node:#?}"),
            format!("{tree:?}"),
            format!("{tree:#?}"),
        ] {
            assert_no_secret(&text);
        }
        assert!(format!("{props:?}").contains("caret: 12, anchor: Some(18)"));
    }

    #[test]
    fn serializing_a_password_keeps_its_value() {
        let (tree, id) = password_tree();
        let NodeKind::TextField(props) = &tree.get(id).unwrap().kind else {
            panic!("not a text field");
        };
        let json = serde_json::to_string(props).unwrap();
        let back: TextFieldProps = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, props);
        assert_eq!(back.value, SECRET);
        assert_eq!((back.caret, back.anchor), (7, Some(9)));
    }

    #[test]
    fn a_plain_field_debugs_as_derived() {
        let mut props = TextFieldProps::new("pä日ss");
        props.anchor = Some(1);
        props.id = Some("name".into());
        props.placeholder = "Name".into();
        assert_eq!(
            format!("{props:?}"),
            "TextFieldProps { value: \"pä日ss\", kind: Text, required: false, \
             placeholder: \"Name\", caret: 8, anchor: Some(1), disabled: false, \
             invalid: false, id: Some(\"name\") }"
        );
        assert_eq!(
            format!("{props:#?}"),
            r#"TextFieldProps {
    value: "pä日ss",
    kind: Text,
    required: false,
    placeholder: "Name",
    caret: 8,
    anchor: Some(
        1,
    ),
    disabled: false,
    invalid: false,
    id: Some(
        "name",
    ),
}"#
        );
    }

    #[test]
    fn text_and_email_nodes_keep_their_json() {
        let mut tree = AppTree::new();
        let root = tree.root();
        tree.push_text(root, "hi", TextVariant::Body, "p-1")
            .unwrap();
        let email = tree
            .push_text_field(root, "a@b.co", "Email", "w-4", false, false, None)
            .unwrap();
        let NodeKind::TextField(field) = &mut tree.get_mut(email).unwrap().kind else {
            panic!("not a text field");
        };
        field.kind = TextFieldKind::Email;
        let snapshot = TreeSnapshot::of(&tree);
        let json: Vec<String> = snapshot.nodes[0]
            .children
            .iter()
            .map(|node| serde_json::to_string(node).unwrap())
            .collect();
        assert_eq!(
            json,
            [
                r#"{"id":{"index":1,"generation":0},"parent":{"index":0,"generation":0},"kind":"text","content":"hi","variant":"body","class":"p-1","resolved":{"flex":false,"flex_column":false,"flex_wrap":false,"flex_grow":false,"items_center":false,"justify_between":false,"justify_center":false,"justify_around":false,"justify_evenly":false,"container":false,"mx_auto":false,"mt_auto":false,"hidden":false,"shrink_0":false,"gap":null,"space_x":null,"space_y":null,"margin_bottom":null,"margin_top":null,"padding":1,"padding_x":null,"padding_y":null,"height":null,"height_auto":false,"width":null,"max_width":null,"max_w_4xl":false,"text_size":null,"font_medium":false,"font_semibold":false,"font_bold":false,"text_center":false,"tracking_tight":false,"leading_none":false,"border":false,"border_top":false,"border_bottom":false,"rounded_lg":false,"shadow_sm":false,"background":null,"foreground":null,"tier2_count":0,"unknown_count":0,"hover":null,"focus":null,"disabled":null,"active":null,"sm":null,"md":null},"children":[]}"#,
                r#"{"id":{"index":2,"generation":0},"parent":{"index":0,"generation":0},"kind":"text_field","value":"a@b.co","placeholder":"Email","caret":6,"anchor":null,"disabled":false,"invalid":false,"class":"w-4","resolved":{"flex":false,"flex_column":false,"flex_wrap":false,"flex_grow":false,"items_center":false,"justify_between":false,"justify_center":false,"justify_around":false,"justify_evenly":false,"container":false,"mx_auto":false,"mt_auto":false,"hidden":false,"shrink_0":false,"gap":null,"space_x":null,"space_y":null,"margin_bottom":null,"margin_top":null,"padding":null,"padding_x":null,"padding_y":null,"height":null,"height_auto":false,"width":4,"max_width":null,"max_w_4xl":false,"text_size":null,"font_medium":false,"font_semibold":false,"font_bold":false,"text_center":false,"tracking_tight":false,"leading_none":false,"border":false,"border_top":false,"border_bottom":false,"rounded_lg":false,"shadow_sm":false,"background":null,"foreground":null,"tier2_count":0,"unknown_count":0,"hover":null,"focus":null,"disabled":null,"active":null,"sm":null,"md":null},"children":[]}"#,
            ]
        );
    }
}
