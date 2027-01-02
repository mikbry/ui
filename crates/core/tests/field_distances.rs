//! The distances around a Field legend and description, as the canvas and the
//! native windows lay them out.
//!
//! The expected numbers come from the classes of the reference's Field: `mb-1.5`
//! on the legend, and `last:mt-0`, `nth-last-2:-mt-1` and, after a legend of
//! variant `legend`, `-mt-1.5` on the description.

use mikui_core::components::field::set_field_errors;
use mikui_core::components::{
    Checkbox, Field, FieldGroup, FieldOrientation, FieldSet, Mikui, RadioCards, RadioGroup,
    RadioItem, Text, TextField, View,
};
use mikui_layout::{compute_layout, LayoutResult, LeafMeasure, Measured, Size};
use mikui_runtime::{AppTree, ButtonVariant, FieldSlot, NodeId, ResolvedStyle, TextVariant};

/// Lines of 20 px, so every box has a height of its own.
struct Lines;

impl LeafMeasure for Lines {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(content.len() as f32 * 8.0, 20.0)
    }

    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(label.len() as f32 * 8.0, 20.0)
    }

    fn measure_text_field(
        &self,
        _: &str,
        _: &str,
        _: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Measured::new(width.unwrap_or(64.0), 28.0)
    }

    fn measure_custom(
        &self,
        _: &str,
        _: &serde_json::Value,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(16.0, 16.0)
    }
}

fn layout(tree: &AppTree) -> LayoutResult {
    compute_layout(tree, Size::new(800.0, 600.0), &Lines)
}

fn children(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
    tree.get(id).unwrap().children.clone()
}

/// From the bottom of `above` to the top of `below`.
fn distance(layout: &LayoutResult, above: NodeId, below: NodeId) -> f32 {
    let above = layout.get(above).unwrap();
    layout.get(below).unwrap().origin.y - above.origin.y - above.size.height
}

/// The distances between the parts of `column`, which has no padding: they
/// also have to add up to its height.
fn distances(tree: &AppTree, column: NodeId) -> Vec<f32> {
    let layout = layout(tree);
    let parts = children(tree, column);
    let between: Vec<f32> = parts
        .windows(2)
        .map(|pair| distance(&layout, pair[0], pair[1]))
        .collect();
    let height = |id| layout.get(id).unwrap().size.height;
    assert_eq!(
        height(column),
        parts.iter().map(|&id| height(id)).sum::<f32>() + between.iter().sum::<f32>()
    );
    between
}

fn lowered(mikui: Mikui) -> (AppTree, NodeId) {
    let (tree, _) = mikui.into_parts();
    let first = children(&tree, tree.root())[0];
    (tree, first)
}

fn fields() -> FieldGroup {
    FieldGroup::new().child(Field::new("Name", TextField::new("")))
}

fn set(set: FieldSet) -> Vec<f32> {
    let (tree, id) = lowered(Mikui::new().child(set));
    distances(&tree, id)
}

#[test]
fn a_legend_stands_by_its_own_margin_not_the_gap() {
    let described = || FieldSet::new("L", fields()).description("d");
    // The description is last but one; the set's gap of 16 px follows it.
    assert_eq!(set(described()), [0.0, 16.0]);
    assert_eq!(set(described().compact_legend(true)), [2.0, 16.0]);
    assert_eq!(set(FieldSet::new("L", fields())), [6.0]);
    assert_eq!(
        set(FieldSet::new("L", fields()).compact_legend(true)),
        [6.0]
    );
    // Whatever gap the set was given.
    assert_eq!(set(FieldSet::new("L", fields()).class("gap-8")), [6.0]);
    assert_eq!(set(described().class("gap-8")), [0.0, 32.0]);
}

/// The caption of a radio group is parts of its own, but stands as the compact
/// legend and the description of a set do.
#[test]
fn a_radio_groups_own_caption_stands_as_a_sets() {
    let radios = RadioGroup::fields("L")
        .fieldset("d")
        .item(RadioItem::new("a", "A"));
    let (tree, id) = lowered(Mikui::new().child(radios));
    assert_eq!(distances(&tree, id), [12.0]);
    assert_eq!(distances(&tree, children(&tree, id)[0]), [2.0]);
}

/// The reference's set has `gap-4`, and `gap-3` when a checkbox or radio group
/// is its direct child, whatever the legend.
#[test]
fn only_a_checkbox_or_radio_group_brings_the_sets_parts_nearer() {
    let checkbox = || Field::new("c", Checkbox::new()).orientation(FieldOrientation::Horizontal);
    let radios = || RadioGroup::new().option("a").option("b");
    let cards = || RadioCards::new("n").option("a", "d");
    let fields_of_radios = || RadioGroup::fields("n").item(RadioItem::new("a", "A"));
    // The distance from the description to the group.
    let gap = |legend: bool, group: FieldGroup| {
        set(FieldSet::new("L", group)
            .description("d")
            .compact_legend(legend))[1]
    };
    for legend in [false, true] {
        let options = FieldGroup::new()
            .compact()
            .child(checkbox())
            .child(checkbox());
        assert_eq!(gap(legend, options), 12.0);
        assert_eq!(gap(legend, FieldGroup::new().content(radios())), 12.0);
        assert_eq!(gap(legend, FieldGroup::new().content(cards())), 12.0);
        assert_eq!(
            gap(legend, FieldGroup::new().content(fields_of_radios())),
            12.0
        );
        // Not marked as a checkbox group, or not only checkboxes.
        assert_eq!(gap(legend, FieldGroup::new().child(checkbox())), 16.0);
        assert_eq!(gap(legend, fields().compact()), 16.0);
        // With something beside them, the radios are in a plain group.
        let mixed = FieldGroup::new()
            .content(radios())
            .child(Field::new("Name", TextField::new("")));
        assert_eq!(gap(legend, mixed), 16.0);
    }
}

#[test]
fn a_description_with_a_link_moves_as_its_row() {
    let linked = |prefix: &str| FieldSet::new("L", fields()).description_link(prefix, "l", "#");
    assert_eq!(set(linked("p")), [0.0, 16.0]);
    // With no text beside it, the link itself is the description.
    assert_eq!(set(linked("")), [0.0, 16.0]);

    let group = |more: bool| {
        let group = fields().description_link("p", "l", "#");
        let group = if more {
            group.child(Field::new("More", TextField::new("")))
        } else {
            group
        };
        let (tree, id) = lowered(Mikui::new().child(group));
        distances(&tree, id)
    };
    assert_eq!(group(false), [20.0]);
    assert_eq!(group(true), [16.0, 20.0]);
}

/// A Field whose description stands under its control, both in the content.
fn field(field: Field) -> (AppTree, NodeId, NodeId) {
    let (tree, id) = lowered(Mikui::new().child(field));
    let content = children(&tree, id)[1];
    assert_eq!(tree.field_slot(content), Some(FieldSlot::Content));
    (tree, id, content)
}

fn named() -> Field {
    Field::new("Name", TextField::new("")).description("d")
}

#[test]
fn a_description_stands_by_its_place_among_the_parts() {
    // Last: the plain gap of the content, 2 px.
    let (tree, _, content) = field(named());
    assert_eq!(distances(&tree, content), [2.0]);
    // Last but one: 4 px nearer than the gap.
    let (tree, _, content) = field(named().errors(["e"]));
    assert_eq!(distances(&tree, content), [-2.0, 2.0]);
    // The same as a direct child of the Field, whose gap is 8 px.
    let (tree, id) = lowered(Mikui::new().child(named().description_before_control()));
    assert_eq!(distances(&tree, id), [4.0, 8.0]);
}

#[test]
fn an_error_added_later_moves_the_description() {
    let (mut tree, id, content) = field(named());
    let height = |tree: &AppTree, id| layout(tree).get(id).unwrap().size.height;
    let before = height(&tree, id);
    assert_eq!(distances(&tree, content), [2.0]);
    set_field_errors(&mut tree, id, ["e"]).unwrap();
    assert_eq!(distances(&tree, content), [-2.0, 2.0]);
    // The error, its gap, and the pull.
    assert_eq!(height(&tree, id), before + 20.0 + 2.0 - 4.0);
    set_field_errors(&mut tree, id, Vec::<String>::new()).unwrap();
    assert_eq!(distances(&tree, content), [2.0]);
    assert_eq!(height(&tree, id), before);
}

/// No builder ends a set with its description: mark the parts by hand.
#[test]
fn after_a_legend_the_legends_rule_wins_over_the_place() {
    let ending = |compact: bool| {
        let (mut tree, id) = lowered(
            Mikui::new().child(
                View::new()
                    .class("flex flex-col gap-4")
                    .child(Text::new("L"))
                    .child(Text::new("d")),
            ),
        );
        let parts = children(&tree, id);
        tree.set_field_slot(id, FieldSlot::Set { disabled: false });
        tree.set_field_slot(parts[0], FieldSlot::Legend { compact });
        tree.set_field_slot(parts[1], FieldSlot::Description);
        distances(&tree, id)
    };
    assert_eq!(ending(false), [0.0]);
    assert_eq!(ending(true), [6.0]);
}

#[test]
fn a_column_without_field_parts_keeps_its_gap() {
    let (mut tree, id) = lowered(
        Mikui::new().child(
            View::new()
                .class("flex flex-col gap-4")
                .child(Text::new("L"))
                .child(Text::new("d"))
                .child(Text::new("e")),
        ),
    );
    let parts = children(&tree, id);
    tree.set_field_slot(parts[0], FieldSlot::Legend { compact: false });
    tree.set_field_slot(parts[1], FieldSlot::Description);
    assert_eq!(distances(&tree, id), [16.0, 16.0]);
}

#[test]
fn only_a_sets_legend_leaves_the_gap() {
    let (mut tree, id) = lowered(
        Mikui::new().child(
            View::new()
                .class("flex flex-col gap-4")
                .child(Text::new("L"))
                .child(Text::new("e")),
        ),
    );
    let parts = children(&tree, id);
    tree.set_field_slot(id, FieldSlot::Group);
    tree.set_field_slot(parts[0], FieldSlot::Legend { compact: false });
    assert_eq!(distances(&tree, id), [16.0]);
}
