//! Lower a Carousel into ordinary Views, Buttons and Text.
use super::view_input::{ViewEvent, ViewInput};
use super::{Button, Component, LowerToTree, LoweringRegistry, Text};
use crate::headless::{carousel::Model, CarouselOrientation};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, Direction, NodeId, NodeKind,
};
use mikui_style::carousel::{carousel, CarouselRecipe};
use std::time::Duration;

pub struct Carousel {
    label: String,
    orientation: CarouselOrientation,
    visible: [usize; 2],
    looping: bool,
    counter: bool,
    autoplay: Option<Duration>,
    recipe: CarouselRecipe,
    previous: Button,
    next: Button,
    slides: Vec<Box<dyn Component>>,
    origin: crate::origin::Origin,
}

impl Carousel {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(previous: Button, next: Button) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: "Carousel".into(),
            orientation: CarouselOrientation::Horizontal,
            visible: [1, 1],
            looping: false,
            counter: false,
            autoplay: None,
            recipe: carousel(),
            previous,
            next,
            slides: Vec::new(),
        }
    }

    pub fn label(mut self, name: impl Into<String>) -> Self {
        self.label = name.into();
        self
    }

    pub fn slide(mut self, child: impl Component + 'static) -> Self {
        self.slides.push(Box::new(child));
        self
    }

    pub fn orientation(mut self, axis: CarouselOrientation) -> Self {
        self.orientation = axis;
        self
    }

    /// Number of slides per viewport below and above the large breakpoint.
    pub fn visible(mut self, normal: usize, large: usize) -> Self {
        self.visible = [normal.max(1), large.max(1)];
        self
    }

    pub fn gap(mut self, px: u16) -> Self {
        self.recipe.gap = px;
        self
    }

    pub fn inset(mut self, px: u16) -> Self {
        self.recipe.inset = px;
        self
    }

    pub fn compact_width(mut self, px: u16) -> Self {
        self.recipe.compact_width = px;
        self
    }

    pub fn looping(mut self, value: bool) -> Self {
        self.looping = value;
        self
    }

    pub fn counter(mut self, value: bool) -> Self {
        self.counter = value;
        self
    }

    pub fn autoplay(mut self, delay: Duration) -> Self {
        self.autoplay = Some(delay.clamp(
            Duration::from_millis(1),
            Duration::from_millis(i32::MAX as u64),
        ));
        self
    }
}

impl Component for Carousel {}
impl LowerToTree for Carousel {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let vertical = self.orientation == CarouselOrientation::Vertical;
        let root = tree.push_view(parent, self.recipe.root)?;
        let controls = tree.push_view(root, self.recipe.controls(vertical))?;
        let previous = self.previous.lower_to_tree(tree, controls, registry)?;
        let track = tree.push_view(controls, self.recipe.track(vertical))?;
        let count = self.slides.len();
        for (index, child) in self.slides.iter_mut().enumerate() {
            let item = tree.push_view(track, self.recipe.slide)?;
            // Before the child, whose states are found by the path to it.
            if let Some(key) = crate::views::place_key(child.as_ref()) {
                tree.set_key(item, key);
            }
            registry.lower(child.as_mut(), tree, item)?;
            if vertical {
                tree.set_presentation(
                    item,
                    ViewGeometry {
                        equal_children: true,
                        ..ViewGeometry::default()
                    },
                );
            }
            tree.set_presentation(
                item,
                ElementAttributes(vec![
                    ("role", "group".into()),
                    ("aria-roledescription", "slide".into()),
                    ("aria-label", format!("{} of {count}", index + 1)),
                ]),
            );
        }
        let next = self.next.lower_to_tree(tree, controls, registry)?;
        let caption = if self.counter {
            let caption = Text::new("")
                .class(self.recipe.caption_class)
                .lower_to_tree(tree, root, registry)?;
            tree.set_presentation(
                caption,
                ElementAttributes(vec![("aria-live", "polite".into())]),
            );
            Some(caption)
        } else {
            None
        };
        for (id, slot) in [
            (previous, "carousel-previous"),
            (track, "carousel-content"),
            (next, "carousel-next"),
        ] {
            tree.set_presentation(id, ElementAttributes(vec![("data-slot", slot.into())]));
        }
        tree.set_presentation(
            controls,
            ViewGeometry {
                gap: Some(u32::from(self.recipe.control_gap)),
                full_width: true,
                ..ViewGeometry::default()
            },
        );
        tree.set_presentation(
            track,
            ViewGeometry {
                height: vertical.then_some(u32::from(self.recipe.vertical_height)),
                gap: Some(u32::from(self.recipe.gap) + 2 * u32::from(self.recipe.inset)),
                padding: Some(u32::from(self.recipe.inset)),
                equal_children: true,
                fill: !vertical,
                full_width: vertical,
                clip: true,
                ..ViewGeometry::default()
            },
        );
        let mut model = Model::new(count, 0, self.looping, self.orientation, false);
        model.set_autoplay(self.autoplay);
        tree.set_binding(
            root,
            Binding {
                model,
                label: self.label.clone(),
                parts: Parts {
                    previous,
                    controls,
                    track,
                    next,
                    caption,
                },
                recipe: self.recipe,
                visible: self.visible,
            },
        );
        tree.declare_ids::<Binding>(root);
        let outputs = [root, previous, next]
            .into_iter()
            .chain(caption)
            .chain(
                tree.get(track)
                    .into_iter()
                    .flat_map(|node| node.children.iter().copied()),
            )
            .collect();
        tree.set_binding(
            root,
            ViewInput {
                controls: vec![previous, next],
                interactive: Vec::new(),
                focus: None,
                drag_surface: None,
                swipe_surface: Some(track),
                interval: autoplay_delay(tree, root),
                outputs,
                projected_width: None,
                observe_children: track,
                projected_children: Vec::new(),
                handle: input,
            },
        );
        tree.declare_ids::<crate::components::view_input::ViewInput>(root);
        navigate(tree, root, Navigation::Resize, 0.0);
        Ok(root)
    }
}

/// Mounted element IDs for platform input routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub previous: NodeId,
    pub controls: NodeId,
    pub track: NodeId,
    pub next: NodeId,
    pub caption: Option<NodeId>,
}

impl mikui_runtime::reconcile::RemapIds for Binding {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        let p = self.parts;
        Self {
            parts: Parts {
                previous: ids.node(p.previous),
                controls: ids.node(p.controls),
                track: ids.node(p.track),
                next: ids.node(p.next),
                caption: p.caption.map(|id| ids.node(id)),
            },
            ..self.clone()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Binding {
    model: Model,
    label: String,
    parts: Parts,
    recipe: CarouselRecipe,
    visible: [usize; 2],
}

pub fn parts(tree: &AppTree, root: NodeId) -> Option<Parts> {
    Some(tree.binding::<Binding>(root)?.parts)
}

pub fn selection(tree: &AppTree, root: NodeId) -> Option<usize> {
    tree.binding::<Binding>(root)?.model.selected()
}

pub fn autoplay_delay(tree: &AppTree, root: NodeId) -> Option<Duration> {
    tree.binding::<Binding>(root)?.model.autoplay_delay()
}

#[derive(Clone, Copy)]
pub enum Navigation<'a> {
    Previous,
    Next,
    Key(&'a str),
    Swipe { dx: f32, dy: f32 },
    Resize,
    Autoplay,
}

fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, width: f32) -> bool {
    let Some(parts) = parts(tree, root) else {
        return false;
    };
    let action = match event {
        ViewEvent::Activate(id) if id == parts.previous => Navigation::Previous,
        ViewEvent::Activate(id) if id == parts.next => Navigation::Next,
        ViewEvent::Key(id, key) if id == parts.previous || id == parts.next => Navigation::Key(key),
        ViewEvent::Drag { .. }
        | ViewEvent::Value(..)
        | ViewEvent::Activate(_)
        | ViewEvent::Key(..)
        | ViewEvent::Focus(_)
        | ViewEvent::SecondaryPress(_) => return false,
        ViewEvent::Swipe { dx, dy } => Navigation::Swipe { dx, dy },
        ViewEvent::Resize => Navigation::Resize,
        ViewEvent::Tick => Navigation::Autoplay,
    };
    navigate(tree, root, action, width)
}

pub fn navigate(tree: &mut AppTree, root: NodeId, action: Navigation<'_>, viewport: f32) -> bool {
    let Some(mut binding) = tree.binding::<Binding>(root).cloned() else {
        return false;
    };
    let parts = binding.parts;
    let Some(slides) = tree.get(parts.track).map(|track| track.children.clone()) else {
        return false;
    };
    let vertical = binding.model.orientation() == CarouselOrientation::Vertical;
    let requested = binding.recipe.visible_count(viewport, binding.visible);
    let visible = slides.len().min(requested);
    let stops = slides.len().saturating_sub(visible) + usize::from(!slides.is_empty());
    binding.model.set_slide_count(stops);
    let rtl = tree.direction(root) == Direction::Rtl;
    let model = &mut binding.model;
    let consumed = match action {
        Navigation::Previous => {
            model.previous();
            true
        }
        Navigation::Next => {
            model.next();
            true
        }
        Navigation::Key(key) => model.navigation_key(key, rtl),
        Navigation::Swipe { dx, dy } => model.swipe(dx, dy, rtl),
        Navigation::Autoplay => model.tick(),
        Navigation::Resize => true,
    };
    if !consumed {
        return false;
    }
    if !matches!(action, Navigation::Autoplay | Navigation::Resize) {
        model.stop_autoplay();
    }

    let first = model.selected().unwrap_or_default();
    for (index, id) in slides.into_iter().enumerate() {
        super::view::set_visible(tree, id, (first..first + visible).contains(&index));
    }
    for (id, disabled) in [
        (parts.previous, !model.can_previous()),
        (parts.next, !model.can_next()),
    ] {
        if let Some(NodeKind::Button(props)) = tree.get(id).map(|node| &node.kind) {
            let label = props.label.clone();
            tree.set_button_state(id, &label, disabled);
        }
    }
    if let Some(id) = parts.caption {
        tree.set_text(
            id,
            &format!("Slide {} of {stops}", usize::from(stops > 0) + first),
        );
    }
    tree.set_presentation(
        root,
        ElementAttributes(vec![
            ("role", "region".into()),
            ("aria-roledescription", "carousel".into()),
            ("aria-label", binding.label.clone()),
            ("data-slot", "carousel".into()),
            (
                "data-orientation",
                if vertical { "vertical" } else { "horizontal" }.into(),
            ),
            ("data-selected", first.to_string()),
        ]),
    );
    tree.set_presentation(
        root,
        ViewGeometry {
            max_width: Some(
                binding
                    .recipe
                    .frame_width(viewport, vertical, binding.visible[0] > 1),
            ),
            gap: Some(u32::from(binding.recipe.caption_gap)),
            full_width: true,
            ..ViewGeometry::default()
        },
    );
    tree.set_binding(root, binding);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    #[test]
    fn slide_geometry_respects_zoom_independent_pixels_and_logical_order() {
        use crate::components::{Card, View};
        use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
        use mikui_runtime::{ButtonVariant, ResolvedStyle, TextVariant};

        struct Measure;
        impl LeafMeasure for Measure {
            fn measure_text(
                &self,
                _: &str,
                _: TextVariant,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                Measured::new(18.0, 20.0)
            }
            fn measure_button(
                &self,
                _: &str,
                _: ButtonVariant,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                Measured::new(28.0, 28.0)
            }
            fn measure_text_field(
                &self,
                _: &str,
                _: &str,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                unreachable!()
            }
        }
        let carousel = |axis| {
            (0..3).fold(
                Carousel::new(Button::new("Previous"), Button::new("Next"))
                    .orientation(axis)
                    .visible(2, 2)
                    .gap(4)
                    .inset(1),
                |carousel, _| carousel.slide(Card::new().class("h-12")),
            )
        };
        let app = Mikui::new().child(
            View::new()
                .direction(Direction::Rtl)
                .child(carousel(CarouselOrientation::Horizontal))
                .child(carousel(CarouselOrientation::Vertical)),
        );
        let tree = app.tree();
        let wrapper = tree.get(tree.root()).unwrap().children[0];
        let roots = &tree.get(wrapper).unwrap().children;
        let layout = compute_layout(tree, Size::new(320.0, 800.0), &Measure);
        for (&root, vertical) in roots.iter().zip([false, true]) {
            let parts = parts(tree, root).unwrap();
            let slides = &tree.get(parts.track).unwrap().children;
            let track = layout.get(parts.track).unwrap();
            let first = layout.get(slides[0]).unwrap();
            let second = layout.get(slides[1]).unwrap();
            assert!(layout.get(slides[2]).is_none());
            if vertical {
                assert_eq!(track.size.height, 270.0);
                assert_eq!(first.size.height, 131.0);
                assert_eq!(second.origin.y - first.origin.y, 137.0);
                assert_eq!(
                    layout
                        .get(tree.get(slides[0]).unwrap().children[0])
                        .unwrap()
                        .size
                        .height,
                    131.0
                );
            } else {
                assert_eq!(track.size.width, 192.0);
                assert_eq!(first.size.width, 92.0);
                assert_eq!(first.origin.x - second.origin.x, 98.0);
                assert!(
                    layout.get(parts.previous).unwrap().origin.x
                        > layout.get(parts.next).unwrap().origin.x
                );
            }
        }
    }

    #[test]
    fn input_is_scoped_to_its_own_controls_and_swipe_surface() {
        let view = || {
            Carousel::new(Button::new("Previous"), Button::new("Next"))
                .slide(Text::new("one"))
                .slide(Text::new("two"))
        };
        let mut app = Mikui::new().child(view()).child(view());
        let tree = app.tree_mut();
        let roots = tree.get(tree.root()).unwrap().children.clone();
        let (root, other) = (roots[0], roots[1]);
        let controls = parts(tree, root).unwrap();
        assert_eq!(ViewInput::owner(tree, controls.next, false), Some(root));
        assert_eq!(ViewInput::owner(tree, controls.track, true), Some(root));
        assert_eq!(ViewInput::owner(tree, controls.track, false), None);
        let activate = ViewEvent::Activate(controls.next);
        assert!(!ViewInput::dispatch(tree, other, activate, 320.0));
        assert!(ViewInput::dispatch(tree, root, activate, 320.0));
        assert_eq!(selection(tree, root), Some(1));
        assert_eq!(selection(tree, other), Some(0));
    }

    #[test]
    fn visible_stops_resize_and_manual_navigation_stops_autoplay() {
        let carousel = (0..5).fold(
            Carousel::new(Button::new("Previous"), Button::new("Next"))
                .visible(2, 3)
                .counter(true)
                .autoplay(Duration::from_secs(2)),
            |carousel, i| carousel.slide(Text::new(i.to_string())),
        );
        let mut app = Mikui::new().child(carousel);
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let parts = parts(tree, root).unwrap();
        let visible = |tree: &AppTree, width| {
            tree.get(parts.track)
                .unwrap()
                .children
                .iter()
                .filter(|&&id| !tree.is_hidden_at_viewport(id, width))
                .count()
        };
        assert_eq!(visible(tree, 320.0), 2);
        assert!(navigate(tree, root, Navigation::Autoplay, 320.0));
        assert_eq!(selection(tree, root), Some(1));
        assert!(navigate(tree, root, Navigation::Key("End"), 320.0));
        assert_eq!(selection(tree, root), Some(3));
        assert!(!navigate(tree, root, Navigation::Autoplay, 320.0));
        assert!(navigate(tree, root, Navigation::Resize, 1200.0));
        assert_eq!(selection(tree, root), Some(2));
        assert_eq!(visible(tree, 1200.0), 3);
    }
}
