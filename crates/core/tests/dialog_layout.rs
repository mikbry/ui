//! A generic Dialog's panel, spacing and close button, from the shared recipe.
use mikui_core::components::{alert_dialog, dialog, Button, Dialog, DialogWidth, Text};
use mikui_core::prelude::*;
use mikui_layout::{LayoutResult, LeafMeasure, Measured, Point, Rect, Size};
use mikui_runtime::{
    AppTree, ButtonProps, ButtonSize, ButtonVariant, Direction, NodeId, NodeKind, ResolvedStyle,
    TextVariant,
};

/// Titles are 16 high, other text 20 high a line; buttons 32, the icon one 28.
struct Fixed;

impl LeafMeasure for Fixed {
    fn measure_text(
        &self,
        content: &str,
        variant: TextVariant,
        _: &ResolvedStyle,
        max: Option<f32>,
    ) -> Measured {
        let line = if variant == TextVariant::Heading2 {
            16.0
        } else {
            20.0
        };
        let width = content.chars().count() as f32 * 8.0;
        let lines = max.map_or(1.0, |max| (width / max.max(1.0)).ceil().max(1.0));
        Measured::new(max.map_or(width, |max| width.min(max)), lines * line)
    }
    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(label.chars().count() as f32 * 8.0 + 20.0, 32.0)
    }
    fn measure_button_node(
        &self,
        button: &ButtonProps,
        style: &ResolvedStyle,
        max: Option<f32>,
    ) -> Measured {
        match button.details.as_ref().and_then(|details| details.size) {
            Some(ButtonSize::IconSm) => Measured::new(28.0, 28.0),
            _ => self.measure_button(&button.label, button.variant, style, max),
        }
    }
    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(100.0, 32.0)
    }
}

struct Open {
    panel: Rect,
    footer_top: Option<f32>,
    layout: LayoutResult,
    app: Mikui,
    id: NodeId,
}

impl Open {
    fn new(dialog: Dialog, window: f32, rtl: bool) -> Self {
        let mut app = Mikui::new().child(dialog);
        let tree = app.tree_mut();
        let trigger = tree
            .nodes()
            .find(|node| dialog::is_dialog(tree, node.id))
            .unwrap()
            .id;
        if rtl {
            let root = tree.get(trigger).unwrap().parent.unwrap();
            assert!(tree.set_direction(root, Some(Direction::Rtl)));
        }
        assert!(alert_dialog::open_alert_dialog(tree, trigger));
        let id = dialog::panel(tree, trigger).unwrap();
        let size = Size::new(window, 820.0);
        let mut layout = mikui_layout::compute_layout(app.tree(), size, &Fixed);
        let visible = Rect::new(Point::new(0.0, 0.0), size);
        let (panel, footer_top) = layout
            .insert_dialog(app.tree(), &Fixed, window, id, visible)
            .unwrap();
        Self {
            panel,
            footer_top,
            layout,
            app,
            id,
        }
    }

    fn tree(&self) -> &AppTree {
        self.app.tree()
    }

    /// A node's box relative to the panel.
    fn rect(&self, id: NodeId) -> [f32; 4] {
        let r = self.layout.get(id).unwrap();
        [
            r.origin.x - self.panel.origin.x,
            r.origin.y - self.panel.origin.y,
            r.size.width,
            r.size.height,
        ]
    }

    fn part(&self, index: usize) -> [f32; 4] {
        self.rect(self.tree().get(self.id).unwrap().children[index])
    }

    fn button(&self, name: &str) -> Option<NodeId> {
        self.tree()
            .nodes()
            .find(|node| {
                matches!(&node.kind, NodeKind::Button(_))
                    && (matches!(&node.kind, NodeKind::Button(p) if p.label == name)
                        || mikui_runtime::tree_access_semantics(self.tree(), node)
                            .name
                            .as_deref()
                            == Some(name))
            })
            .map(|node| node.id)
    }
}

fn dialog() -> Dialog {
    Dialog::new("Open", "Title")
        .description("Words")
        .child(Text::new("Body"))
        .footer_close(Button::new("No"))
        .footer_button(Button::new("Save").on_press(|| {}))
}

#[test]
fn header_body_and_footer_have_the_reference_spacing_in_both_directions() {
    for rtl in [false, true] {
        let open = Open::new(dialog(), 700.0, rtl);
        assert_eq!(open.panel.size.width, 384.0);
        // A text's box is as wide as its words, at the start side.
        let x = |left: f32, width: f32| if rtl { 384.0 - left - width } else { left };
        assert_eq!(open.part(0), [x(16.0, 40.0), 16.0, 40.0, 16.0], "title");
        assert_eq!(
            open.part(1),
            [x(16.0, 40.0), 40.0, 40.0, 20.0],
            "description"
        );
        assert_eq!(open.part(2), [16.0, 76.0, 352.0, 20.0], "body");
        assert_eq!(open.part(3), [0.0, 112.0, 384.0, 65.0], "footer");
        assert_eq!(open.footer_top, Some(open.panel.origin.y + 112.0));
        assert_eq!(open.panel.size.height, 177.0);
        // "No" is 36 wide and "Save" 52, at the end side.
        let cancel = open.rect(open.button("No").unwrap());
        let save = open.rect(open.button("Save").unwrap());
        assert_eq!(cancel, [x(272.0, 36.0), 129.0, 36.0, 32.0]);
        assert_eq!(save, [x(316.0, 52.0), 129.0, 52.0, 32.0]);
        assert_eq!(
            open.rect(open.button("Close").unwrap()),
            [x(348.0, 28.0), 8.0, 28.0, 28.0]
        );
    }
}

#[test]
fn below_640_the_panel_has_no_maximum_and_the_footer_stacks_in_reverse() {
    for (width, rtl) in [(320.0, false), (448.0, false), (448.0, true), (639.0, true)] {
        let open = Open::new(dialog().width(DialogWidth::Small), width, rtl);
        assert_eq!(open.panel.size.width, width - 32.0);
        let inner = width - 64.0;
        assert_eq!(open.part(3), [0.0, 112.0, width - 32.0, 105.0]);
        let save = open.rect(open.button("Save").unwrap());
        assert_eq!(save, [16.0, 129.0, inner, 32.0]);
        let cancel = open.rect(open.button("No").unwrap());
        assert_eq!(cancel, [16.0, 169.0, inner, 32.0]);
    }
}

#[test]
fn the_three_widths_are_distinct_from_640() {
    for (width, expected) in [
        (DialogWidth::Small, 320.0),
        (DialogWidth::Default, 384.0),
        (DialogWidth::Medium, 448.0),
    ] {
        for window in [640.0, 800.0] {
            assert_eq!(
                Open::new(dialog().width(width), window, false)
                    .panel
                    .size
                    .width,
                expected
            );
        }
    }
    assert_eq!(DialogWidth::default(), DialogWidth::Default);
}

#[test]
fn without_a_footer_description_or_close_button_nothing_is_left_for_them() {
    let open = Open::new(
        Dialog::new("Open", "Title")
            .description("Words")
            .show_close_button(false),
        700.0,
        false,
    );
    assert_eq!(open.footer_top, None);
    assert_eq!(open.panel.size.height, 16.0 + 16.0 + 8.0 + 20.0 + 16.0);
    assert_eq!(open.button("Close"), None);
    let open = Open::new(Dialog::new("Open", "Title"), 700.0, false);
    assert_eq!(open.panel.size.height, 48.0);
}

#[test]
fn a_scrolling_body_spans_the_panel_and_takes_at_most_half_the_window() {
    let long = (0..80).fold(Dialog::new("Open", "Title").scrollable(true), |d, _| {
        d.child(Text::new("Line"))
    });
    let open = Open::new(long, 700.0, false);
    assert_eq!(open.part(2), [0.0, 48.0, 384.0, 410.0]);
    assert_eq!(open.panel.size.height, 48.0 + 410.0 + 16.0);
    let short = Dialog::new("Open", "Title")
        .scrollable(true)
        .child(Text::new("Line"));
    assert_eq!(Open::new(short, 700.0, false).part(2)[3], 20.0);
}
