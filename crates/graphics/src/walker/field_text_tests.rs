//! The text styles of the canvas's editors, against the reference's record.

use std::collections::HashMap;

#[cfg(native_shell)]
use mikui_core::components::{combobox::ComboboxAppearance, Combobox};
use mikui_core::components::{Field, InputGroup, Mikui, TextField, Textarea, View};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_text::{BitmapTextSystem, FontId, TextSystem};

use super::{
    walk_app_tree_cached_with_capabilities, FieldPaint, WalkCache, WalkOptions, WalkOutput,
};
use crate::theme::WgpuTheme;
use crate::types::{Color, Size};
use crate::BlendSpace;
use crate::WgpuRendererRegistry;

const RECORD: &str =
    include_str!("../../../../examples/shadcn-parity/measured/shadcn-nova/input-text.json");

/// The `(size, line)` the reference gave entry `index` of an example.
fn reference(component: &str, width: u32, example: &str, index: usize) -> (f32, f32) {
    let record: serde_json::Value = serde_json::from_str(RECORD).unwrap();
    let entry = &record["components"][component][width.to_string()][example][index];
    (
        entry["size"].as_f64().unwrap() as f32,
        entry["line"].as_f64().unwrap() as f32,
    )
}

fn walk(
    tree: &AppTree,
    width: f32,
    backdrop: Option<Color>,
) -> (WalkOutput, HashMap<NodeId, FieldPaint>) {
    walk_in(tree, width, backdrop, &BitmapTextSystem::new(), None)
}

fn walk_in(
    tree: &AppTree,
    width: f32,
    backdrop: Option<Color>,
    system: &dyn TextSystem,
    font: Option<FontId>,
) -> (WalkOutput, HashMap<NodeId, FieldPaint>) {
    let registry = WgpuRendererRegistry::with_defaults();
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: Size::new(width, 900.0),
        theme: WgpuTheme::default(),
        text_system: system,
        slug_font_id: font,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: backdrop,
        blend_space: BlendSpace::Linear,
    };
    registry.debug_record_field_paint();
    let (out, _) = walk_app_tree_cached_with_capabilities(
        tree,
        &registry,
        &options,
        &mut WalkCache::default(),
        true,
    )
    .unwrap();
    let paints = registry.debug_take_field_paint().into_iter().collect();
    (out, paints)
}

/// Text fields and textareas, in tree order.
fn editors(tree: &AppTree) -> Vec<NodeId> {
    tree.nodes()
        .filter(|node| match &node.kind {
            NodeKind::TextField(_) => true,
            NodeKind::Custom { type_name, .. } => type_name == "textarea",
            _ => false,
        })
        .map(|node| node.id)
        .collect()
}

/// The first editor, after focusing it.
fn focused(core: &mut Mikui) -> NodeId {
    let editor = editors(core.tree())[0];
    core.tree_mut().focus_text_field(editor);
    editor
}

fn size_and_line(paint: &FieldPaint) -> (f32, f32) {
    (paint.text.font_size_px, paint.text.line_height_px)
}

/// A combobox with the editor the native host gives it. A build without that
/// host has no renderer for one.
#[cfg(native_shell)]
fn combobox(multiple: bool, disabled: bool) -> (Mikui, NodeId) {
    combobox_as(
        disabled,
        ComboboxAppearance {
            nova: true,
            multiple,
            ..Default::default()
        },
    )
}

#[cfg(native_shell)]
fn combobox_as(disabled: bool, appearance: ComboboxAppearance) -> (Mikui, NodeId) {
    let mut core = Mikui::new().child(
        Combobox::new("Framework")
            .item("Next.js")
            .disabled(disabled)
            .appearance(appearance),
    );
    let tree = core.tree_mut();
    let owner = tree
        .nodes()
        .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "combobox"))
        .unwrap()
        .id;
    let editor = tree
        .push_text_field(owner, "", "", "Add", false, false, None)
        .unwrap();
    tree.set_text_field_state(editor, "", 0, None, "Add", disabled);
    (core, editor)
}

#[test]
fn the_caret_has_the_colour_of_the_value() {
    let theme = WgpuTheme::default();
    assert_eq!(theme.input(true).caret_color, theme.input(true).text_color);
    assert_eq!(
        theme.input(false).caret_color,
        theme.input(false).text_color
    );
    for class in ["", "text-destructive", "focus:text-muted-foreground"] {
        let mut core = Mikui::new().child(TextField::new("a").class(class));
        let id = focused(&mut core);
        let (_, paints) = walk(core.tree(), 840.0, None);
        let paint = &paints[&id];
        assert_eq!(paint.caret, paint.text.color, "{class}");
        let expected = match class {
            "text-destructive" => theme.tokens.destructive,
            "focus:text-muted-foreground" => theme.tokens.muted_foreground,
            _ => theme.input(true).text_color,
        };
        assert_eq!(paint.text.color, expected, "{class}");

        let mut core = Mikui::new().child(Textarea::new("a").class(class));
        let id = focused(&mut core);
        let (_, paints) = walk(core.tree(), 840.0, None);
        assert_eq!(paints[&id].caret, expected, "textarea {class}");
        assert_eq!(paints[&id].text.color, expected, "textarea {class}");
    }
    let mut core = Mikui::new().child(Field::new("Name", TextField::new("a")).invalid(true));
    let id = focused(&mut core);
    let (_, paints) = walk(core.tree(), 840.0, None);
    assert_eq!(paints[&id].caret, theme.tokens.destructive);
}

#[test]
fn a_textarea_has_the_size_of_the_viewport() {
    for width in [600, 840] {
        let (size, line) = reference("field", width, "textarea", 0);
        let mut core = Mikui::new().child(Textarea::new("a\nb").rows(3));
        let id = focused(&mut core);
        let (out, paints) = walk(core.tree(), width as f32, None);
        assert_eq!(size_and_line(&paints[&id]), (size, line), "{width}");
        let rect = out
            .hit_tests
            .iter()
            .find(|hit| hit.node == id)
            .unwrap()
            .rect;
        assert_eq!(rect.size.height, 3.0 * line + 16.0, "{width}");

        // A click in the middle of line 2.
        let text = paints[&id].text_rect;
        let (_, caret) = crate::pointer::textarea_caret_hit_for_viewport(
            core.tree(),
            &out.hit_tests,
            &BitmapTextSystem::new(),
            FontId::BITMAP,
            &WgpuTheme::default(),
            Some(id),
            text.origin.x + 500.0,
            text.origin.y + line * 1.5,
            width as f32,
        )
        .unwrap();
        assert_eq!(caret, 3, "{width}");
    }
}

#[test]
fn a_size_class_wins_and_a_container_does_not() {
    for width in [600, 840] {
        // The block-start example's textarea is `font-mono text-sm`.
        let wanted = reference("input-group", width, "block-start", 1);
        let mut core = Mikui::new().child(InputGroup::textarea(
            Textarea::new("").class("font-mono text-sm"),
        ));
        let id = focused(&mut core);
        let (_, paints) = walk(core.tree(), width as f32, None);
        assert_eq!(size_and_line(&paints[&id]), wanted, "{width}");

        let plain = reference("field", width, "textarea", 0);
        for (class, wanted) in [("text-lg", (18.0, 28.0)), ("text-xs", (12.0, 16.0))] {
            let mut core = Mikui::new()
                .child(TextField::new("a").class(class))
                .child(Textarea::new("a").class(class));
            focused(&mut core);
            let (_, paints) = walk(core.tree(), width as f32, None);
            for id in editors(core.tree()) {
                assert_eq!(size_and_line(&paints[&id]), wanted, "{class} {width}");
            }
        }
        let mut core = Mikui::new().child(
            View::new()
                .class("text-xs")
                .child(TextField::new("a"))
                .child(Textarea::new("a")),
        );
        focused(&mut core);
        let (_, paints) = walk(core.tree(), width as f32, None);
        for id in editors(core.tree()) {
            assert_eq!(size_and_line(&paints[&id]), plain, "container {width}");
        }
    }
}

#[cfg(native_shell)]
#[test]
fn the_input_among_the_chips_is_small_with_a_half_strength_placeholder() {
    for width in [600, 840] {
        let wanted = reference("combobox", width, "multiple", 0);
        let (mut core, id) = combobox(true, false);
        core.tree_mut().focus_text_field(id);
        let (_, paints) = walk(core.tree(), width as f32, None);
        let paint = &paints[&id];
        assert_eq!(size_and_line(paint), wanted, "{width}");
        let placeholder = paint.placeholder.unwrap();
        assert_eq!(
            (placeholder.font_size_px, placeholder.line_height_px),
            wanted,
            "{width}"
        );
        assert_eq!(placeholder.color, paint.text.color.multiply_alpha(0.5));

        // A click on the painted caret finds it again.
        core.tree_mut()
            .set_text_field_state(id, "abcdefgh", 5, None, "Add", false);
        let (out, paints) = walk(core.tree(), width as f32, None);
        let caret = paints[&id].caret_rect.unwrap();
        let (_, _, at) = crate::pointer::text_field_caret_hit(
            core.tree(),
            &out.hit_tests,
            &BitmapTextSystem::new(),
            FontId::BITMAP,
            &WgpuTheme::default(),
            width as f32,
            Some(id),
            caret.origin.x,
        )
        .unwrap();
        assert_eq!(at, 5, "{width}");
    }
}

// The reference gives this input no height, so a browser places its line as
// any other. A field of a set height is centred on the font instead.
#[cfg(all(feature = "slug", native_shell))]
#[test]
fn only_a_field_of_a_set_height_is_centred_on_its_font() {
    let lato = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let mut system = mikui_text::CompositeTextSystem::new();
    let font = system
        .register_sfnt_face(std::sync::Arc::from(&lato[..]), 0)
        .unwrap();
    let set = Mikui::new().child(TextField::new("a").class("text-sm"));
    let (chips, chips_id) = combobox(true, false);
    for (mut core, id, moved) in [(chips, Some(chips_id), 0.0), (set, None, 0.5)] {
        let id = id.unwrap_or_else(|| editors(core.tree())[0]);
        core.tree_mut().focus_text_field(id);
        // How far below the top of its box the caret is, without and with a
        // font of outlines.
        let top = |(out, paints): (WalkOutput, HashMap<NodeId, FieldPaint>)| {
            let rect = out
                .hit_tests
                .iter()
                .find(|hit| hit.node == id)
                .unwrap()
                .rect;
            paints[&id].caret_rect.unwrap().origin.y - rect.origin.y
        };
        let plain = top(walk(core.tree(), 840.0, None));
        let outlines = top(walk_in(core.tree(), 840.0, None, &system, Some(font)));
        assert_eq!(outlines - plain, moved);
    }
}

#[test]
fn a_disabled_editor_is_half_and_a_disabled_combobox_a_quarter() {
    let theme = WgpuTheme::default();
    let value = theme.input(false).text_color;
    let muted = theme.tokens.muted_foreground;
    // Opaque: dimmed colours. Transparent: one layer.
    for backdrop in [None, Some(Color::rgba(0.0, 0.0, 0.0, 0.0))] {
        for textarea in [false, true] {
            let core = if textarea {
                Mikui::new().child(Textarea::new("").placeholder("p").disabled(true))
            } else {
                Mikui::new().child(TextField::new("").placeholder("p").disabled(true))
            };
            let id = editors(core.tree())[0];
            let (_, paints) = walk(core.tree(), 840.0, backdrop);
            let paint = &paints[&id];
            assert_eq!(paint.text.color, value.multiply_alpha(0.5), "{textarea}");
            assert_eq!(
                paint.placeholder.unwrap().color,
                muted.multiply_alpha(0.5),
                "{textarea}"
            );
        }
        #[cfg(native_shell)]
        {
            // Only a Nova field that holds the input fades it a second time,
            // as the page's `.combobox-field` does.
            for (nova, multiple, popup, alpha) in [
                (true, false, false, 0.25),
                (false, false, false, 0.5),
                (true, false, true, 0.5),
                (true, true, false, 0.25),
                (true, true, true, 0.5),
            ] {
                let (core, id) = combobox_as(
                    true,
                    ComboboxAppearance {
                        nova,
                        multiple,
                        popup,
                        ..Default::default()
                    },
                );
                let (_, paints) = walk(core.tree(), 840.0, backdrop);
                let paint = &paints[&id];
                let at = format!("nova {nova}, multiple {multiple}, popup {popup}");
                let text = value.multiply_alpha(alpha);
                assert_eq!(paint.text.color, text, "{at}");
                // Among chips the placeholder is half of the text's colour.
                let wanted = if multiple {
                    text.multiply_alpha(0.5)
                } else {
                    muted.multiply_alpha(alpha)
                };
                assert_eq!(paint.placeholder.unwrap().color, wanted, "{at}");
            }
        }
    }
}

#[test]
fn a_content_sized_field_is_measured_with_the_text_it_paints() {
    const VALUE: &str = "a value that is long enough to see";
    let width_of = |core: Mikui, viewport: f32| {
        let id = editors(core.tree())[0];
        let (out, _) = walk(core.tree(), viewport, None);
        let hit = out.hit_tests.iter().find(|hit| hit.node == id).unwrap();
        hit.rect.size.width
    };
    let row = |container: &str, class: &str| {
        Mikui::new().child(
            View::new()
                .class(format!("flex items-center {container}"))
                .child(TextField::new(VALUE).class(class)),
        )
    };
    let plain = width_of(row("", ""), 840.0);
    assert!(width_of(row("", "text-4xl"), 840.0) > plain * 1.5);
    assert_eq!(width_of(row("text-4xl", ""), 840.0), plain);
}

#[test]
fn a_grouped_textarea_has_the_height_of_its_lines() {
    let height = |viewport: f32| {
        let core = Mikui::new().child(InputGroup::textarea(Textarea::new("").rows(3)));
        let id = editors(core.tree())[0];
        let (out, _) = walk(core.tree(), viewport, None);
        let hit = out.hit_tests.iter().find(|hit| hit.node == id).unwrap();
        hit.rect.size.height
    };
    // Three lines, each 4px taller below the breakpoint.
    assert_eq!(height(600.0) - height(840.0), 12.0);
}

/// The glyph shader blends translucent text as CSS does over the page it assumes,
/// here the real one; solved for the target as well, the text was too strong.
/// Without that shader the alpha is the one solved for the target.
#[cfg(feature = "slug")]
#[test]
fn a_disabled_selects_label_keeps_the_css_alpha() {
    use mikui_core::components::Select;
    let ink = |disabled| {
        let core = Mikui::new().child(Select::native("Fruit").option("One").disabled(disabled));
        let (out, _) = walk(core.tree(), 1024.0, Some(Color::from_srgb(1.0, 1.0, 1.0)));
        let label = out.scene.primitives.iter().find_map(|p| match p {
            crate::scene::Primitive::Text(text) if !text.content.is_empty() => {
                Some(text.style.color)
            }
            _ => None,
        });
        label.expect("the label is painted")
    };
    let (enabled, disabled) = (ink(false), ink(true));
    assert_eq!(enabled.a, 1.0);
    assert!((disabled.a - 0.5).abs() < 1e-3, "{disabled:?}");
}

/// Over a ground that is not the page the shader assumes, the text still lands
/// on CSS's pixel.
#[cfg(feature = "slug")]
#[test]
fn text_for_a_backdrop_lands_on_the_css_blend_after_the_shaders_curve() {
    use mikui_color::{linear_to_srgb, srgb_to_linear, text_coverage_for_linear_blend};
    let grey = |level: f32| Color::from_srgb(level / 255.0, level / 255.0, level / 255.0);
    for (text, ground) in [(250.0, 15.0), (250.0, 38.0), (10.0, 255.0), (10.0, 229.0)] {
        for alpha in [0.25, 0.5, 0.8] {
            let css = grey(text).with_alpha(alpha);
            let given = crate::theme::text_for_backdrop(css, grey(ground), BlendSpace::Linear);
            let linear = srgb_to_linear(text / 255.0);
            let blended = text_coverage_for_linear_blend(given.a, [linear; 3]);
            let got =
                linear_to_srgb(linear * blended + srgb_to_linear(ground / 255.0) * (1.0 - blended))
                    * 255.0;
            let want = text * alpha + ground * (1.0 - alpha);
            assert!(
                (got - want).abs() < 0.5,
                "{text} over {ground}: {got}, not {want}"
            );
            let encoded =
                crate::theme::text_for_backdrop(css, grey(ground), BlendSpace::SrgbDirect);
            assert_eq!(encoded, css);
        }
    }
}

/// No shader corrects the text of a build without outlines, so it needs the
/// alpha that any other fill does.
#[cfg(not(feature = "slug"))]
#[test]
fn text_for_a_backdrop_is_solved_as_a_fill_without_the_shaders_curve() {
    let text = Color::from_srgb(0.04, 0.04, 0.04).with_alpha(0.5);
    let ground = Color::from_srgb(1.0, 1.0, 1.0);
    let given = crate::theme::text_for_backdrop(text, ground, BlendSpace::Linear);
    let fill = crate::theme::css_neutral_fill(text, ground, BlendSpace::Linear);
    assert!((given.a - fill.a).abs() < 1e-3, "{given:?}, not {fill:?}");
    assert!(given.a > 0.7, "{given:?}");
}
