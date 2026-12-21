//! Retained carousel with ordinary child controls and a shared headless model.
use super::{Button, Component, LowerToTree, LoweringRegistry, Text};
use crate::headless::{Carousel as Model, CarouselOrientation, Focusable};
use mikui_runtime::{
    carousel::CarouselState, AppTree, ClassParseError, Direction, NodeId, NodeKind,
};

pub struct Carousel {
    options: CarouselState,
    previous: Button,
    next: Button,
    slides: Vec<Box<dyn Component>>,
    retired: mikui_runtime::tree::Retired,
}

impl Carousel {
    pub fn new(previous: Button, next: Button) -> Self {
        Self {
            options: CarouselState::default(),
            previous,
            next,
            slides: Vec::new(),
            retired: Default::default(),
        }
    }

    pub fn label(mut self, name: impl Into<String>) -> Self {
        self.options.label = name.into();
        self
    }

    pub fn slide(mut self, child: impl Component + 'static) -> Self {
        self.slides.push(Box::new(child));
        self
    }

    pub fn orientation(mut self, axis: CarouselOrientation) -> Self {
        self.options.vertical = axis == CarouselOrientation::Vertical;
        self
    }

    /// Number of slides per viewport below and above the large breakpoint.
    pub fn visible(mut self, normal: usize, large: usize) -> Self {
        self.options.visible = normal.max(1);
        self.options.wide_visible = large.max(1);
        self
    }

    pub fn gap(mut self, px: u16) -> Self {
        self.options.gap = px;
        self
    }

    pub fn inset(mut self, px: u16) -> Self {
        self.options.inset = px;
        self
    }

    pub fn compact_width(mut self, px: u16) -> Self {
        self.options.compact_width = px;
        self
    }

    pub fn looping(mut self, value: bool) -> Self {
        self.options.looping = value;
        self
    }

    pub fn counter(mut self, value: bool) -> Self {
        self.options.counter = value;
        self
    }

    pub fn autoplay(mut self, delay: std::time::Duration) -> Self {
        self.options.autoplay_ms = Some(delay.as_millis().clamp(1, i32::MAX as u128) as u32);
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
        let root = tree.push_view(parent, "")?;
        self.previous.lower_to_tree(tree, root, registry)?;
        let track = tree.push_view(root, "")?;
        registry.lower_children(&mut self.slides, &mut self.retired.scope(tree), track)?;
        self.next.lower_to_tree(tree, root, registry)?;
        if self.options.counter {
            Text::new("")
                .class("text-center text-sm text-muted-foreground")
                .lower_to_tree(tree, root, registry)?;
        }
        tree.set_carousel(root, std::mem::take(&mut self.options));
        navigate(tree, root, Navigation::Resize, 0.0);
        Ok(root)
    }
}

#[derive(Clone, Copy)]
pub enum Navigation<'a> {
    Previous,
    Next,
    Key(&'a str),
    Resize,
    Autoplay,
}

pub fn trigger(tree: &AppTree, id: NodeId) -> Option<(NodeId, Navigation<'static>)> {
    let root = tree.get(id)?.parent?;
    tree.carousel(root)?;
    let children = &tree.get(root)?.children;
    if children.first() == Some(&id) {
        Some((root, Navigation::Previous))
    } else if children.get(2) == Some(&id) {
        Some((root, Navigation::Next))
    } else {
        None
    }
}

pub fn navigate(tree: &mut AppTree, root: NodeId, action: Navigation<'_>, viewport: f32) -> bool {
    let Some(mut state) = tree.carousel(root).cloned() else {
        return false;
    };
    let Some([previous, track, next, rest @ ..]) = tree.get(root).map(|n| n.children.as_slice())
    else {
        return false;
    };
    let (previous, next, caption) = (*previous, *next, rest.first().copied());
    let Some(count) = tree.get(*track).map(|n| n.children.len()) else {
        return false;
    };
    let stops = count.saturating_sub(state.visible_count(viewport, count)) + usize::from(count > 0);
    let mut model = Model::builder()
        .slide_count(stops)
        .selected(state.first(viewport, count))
        .looping(state.looping)
        .orientation(if state.vertical {
            CarouselOrientation::Vertical
        } else {
            CarouselOrientation::Horizontal
        })
        .build();
    match action {
        Navigation::Previous => model.previous(),
        Navigation::Next => model.next(),
        Navigation::Key(key) => {
            model.focus();
            let key = match (tree.direction(root), key) {
                (Direction::Rtl, "ArrowLeft") => "ArrowRight",
                (Direction::Rtl, "ArrowRight") => "ArrowLeft",
                _ => key,
            };
            if !model.navigation_key(key) {
                return false;
            }
        }
        Navigation::Autoplay => {
            if state.stopped || state.autoplay_ms.is_none() || stops < 2 {
                return false;
            }
            if model.can_next() {
                model.next()
            } else {
                model.select(0)
            }
        }
        Navigation::Resize => {}
    }
    if !matches!(action, Navigation::Resize | Navigation::Autoplay) && state.autoplay_ms.is_some() {
        state.stopped = true;
    }
    state.selected = model.selected().unwrap_or_default();
    for (id, disabled) in [(previous, !model.can_previous()), (next, !model.can_next())] {
        if let Some(NodeKind::Button(props)) = tree.get(id).map(|node| &node.kind) {
            let label = props.label.clone();
            tree.set_button_state(id, &label, disabled);
        }
    }
    if let Some(id) = caption {
        tree.set_text(
            id,
            &format!(
                "Slide {} of {stops}",
                usize::from(stops > 0) + state.selected
            ),
        );
    }
    tree.set_carousel(root, state);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    #[test]
    fn visible_stops_resize_and_manual_navigation_stops_autoplay() {
        let carousel = (0..5).fold(
            Carousel::new(Button::new("Previous"), Button::new("Next"))
                .visible(2, 3)
                .counter(true)
                .autoplay(std::time::Duration::from_secs(2)),
            |carousel, i| carousel.slide(Text::new(i.to_string())),
        );
        let mut app = Mikui::new().child(carousel);
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        assert!(navigate(tree, root, Navigation::Autoplay, 320.0));
        assert_eq!(tree.carousel(root).unwrap().selected, 1);
        assert!(navigate(tree, root, Navigation::Key("End"), 320.0));
        assert_eq!(tree.carousel(root).unwrap().selected, 3);
        assert!(!navigate(tree, root, Navigation::Autoplay, 320.0));
        assert!(navigate(tree, root, Navigation::Resize, 1200.0));
        assert_eq!(tree.carousel(root).unwrap().selected, 2);
    }
}
