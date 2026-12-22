//! Shared interaction policy for a navigation landmark with disclosure groups.

/// A destination. Hosts decide how to follow the destination on activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationLink {
    pub label: String,
    pub href: String,
    pub current: bool,
}

impl NavigationLink {
    pub fn new(label: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            href: href.into(),
            current: false,
        }
    }

    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationItem {
    Link(NavigationLink),
    Group {
        label: String,
        links: Vec<NavigationLink>,
    },
}

/// Positions are stable for the lifetime of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavigationTarget {
    Item(usize),
    Link { group: usize, index: usize },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum NavigationLayout {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationKey {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Escape,
}

impl NavigationKey {
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "ArrowLeft" => Self::Left,
            "ArrowRight" => Self::Right,
            "ArrowUp" => Self::Up,
            "ArrowDown" => Self::Down,
            "Home" => Self::Home,
            "End" => Self::End,
            "Escape" => Self::Escape,
            _ => return None,
        })
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NavigationOutcome {
    pub handled: bool,
    pub focus: Option<NavigationTarget>,
    pub activate: Option<NavigationTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationMenu {
    items: Vec<NavigationItem>,
    layout: NavigationLayout,
    open: Option<usize>,
    preview: bool,
}

impl NavigationMenu {
    pub fn new(items: Vec<NavigationItem>) -> Self {
        Self {
            items,
            layout: NavigationLayout::Horizontal,
            open: None,
            preview: false,
        }
    }

    pub fn items(&self) -> &[NavigationItem] {
        &self.items
    }

    pub fn layout(&self) -> NavigationLayout {
        self.layout
    }

    pub fn set_layout(&mut self, layout: NavigationLayout) {
        if self.layout != layout && self.preview {
            self.dismiss(None);
        }
        self.layout = layout;
    }

    pub fn open_group(&self) -> Option<usize> {
        self.open
    }

    /// Synchronize with a panel opened or dismissed by generic hover timing.
    pub(crate) fn restore_open(&mut self, open: Option<usize>, preview: bool) {
        self.open = open.filter(|&index| self.group(index).is_some_and(|links| !links.is_empty()));
        self.preview = self.open.is_some() && preview;
    }

    pub fn link(&self, target: NavigationTarget) -> Option<&NavigationLink> {
        match target {
            NavigationTarget::Item(index) => match self.items.get(index)? {
                NavigationItem::Link(link) => Some(link),
                NavigationItem::Group { .. } => None,
            },
            NavigationTarget::Link { group, index } => self.group(group)?.get(index),
        }
    }

    pub fn label(&self, target: NavigationTarget) -> Option<&str> {
        match target {
            NavigationTarget::Item(index) => Some(match self.items.get(index)? {
                NavigationItem::Link(link) => &link.label,
                NavigationItem::Group { label, .. } => label,
            }),
            NavigationTarget::Link { .. } => Some(&self.link(target)?.label),
        }
    }

    fn group(&self, index: usize) -> Option<&[NavigationLink]> {
        match self.items.get(index)? {
            NavigationItem::Group { links, .. } => Some(links),
            NavigationItem::Link(_) => None,
        }
    }

    pub fn contains(&self, target: NavigationTarget) -> bool {
        match target {
            NavigationTarget::Item(index) => self.items.get(index).is_some_and(
                |item| !matches!(item, NavigationItem::Group { links, .. } if links.is_empty()),
            ),
            NavigationTarget::Link { group, .. } => {
                self.open == Some(group) && self.link(target).is_some()
            }
        }
    }

    /// The order used by sequential focus, with the open panel after its trigger.
    pub fn targets(&self) -> impl Iterator<Item = NavigationTarget> + '_ {
        (0..self.items.len()).flat_map(|group| {
            let item = NavigationTarget::Item(group);
            let links = self
                .open
                .filter(|open| *open == group)
                .and_then(|_| self.group(group))
                .map_or(0, <[_]>::len);
            self.contains(item)
                .then_some(item)
                .into_iter()
                .chain((0..links).map(move |index| NavigationTarget::Link { group, index }))
        })
    }

    /// Sequential focus stops at the boundary. With no current focus, enter
    /// at the first (or last, when reversing) available target.
    pub fn next_target(
        &self,
        current: Option<NavigationTarget>,
        reverse: bool,
    ) -> Option<NavigationTarget> {
        let order: Vec<_> = self.targets().collect();
        let Some(current) = current else {
            return if reverse { order.last() } else { order.first() }.copied();
        };
        let index = order.iter().position(|target| *target == current)?;
        let next = if reverse {
            index.checked_sub(1)?
        } else {
            index + 1
        };
        order.get(next).copied()
    }

    /// Hover previews groups in the horizontal layout. A focused panel is
    /// preserved until focus leaves or the user explicitly changes groups.
    pub fn hover(&mut self, item: usize, focused: Option<NavigationTarget>) {
        if self.layout != NavigationLayout::Horizontal
            || matches!(focused, Some(NavigationTarget::Link { .. }))
            || self.open == Some(item)
            || !self.contains(NavigationTarget::Item(item))
        {
            return;
        }
        self.open = self.group(item).map(|_| item);
        self.preview = self.open.is_some();
    }

    /// Focusing a hovered panel makes it persist after the pointer leaves.
    pub fn focus_changed(&mut self, target: Option<NavigationTarget>) {
        match target {
            Some(NavigationTarget::Link { group, .. }) if self.open == Some(group) => {
                self.preview = false;
            }
            Some(NavigationTarget::Item(group)) if self.open == Some(group) => {}
            _ => {
                self.dismiss(None);
            }
        }
    }

    pub fn pointer_left(&mut self) {
        if self.preview {
            self.dismiss(None);
        }
    }

    /// Close the panel, requesting focus restoration only for a panel link.
    pub fn dismiss(&mut self, focused: Option<NavigationTarget>) -> NavigationOutcome {
        let open = self.open.take();
        self.preview = false;
        NavigationOutcome {
            handled: open.is_some(),
            focus: match focused {
                Some(NavigationTarget::Link { group, .. }) if open == Some(group) => {
                    Some(NavigationTarget::Item(group))
                }
                _ => None,
            },
            activate: None,
        }
    }

    pub fn press(&mut self, target: NavigationTarget) -> NavigationOutcome {
        if !self.contains(target) {
            return NavigationOutcome::default();
        }
        if self.link(target).is_some() {
            let mut outcome = self.dismiss(Some(target));
            outcome.handled = true;
            outcome.activate = Some(target);
            return outcome;
        }
        let NavigationTarget::Item(group) = target else {
            unreachable!("panel targets are links");
        };
        if self.open == Some(group) && !self.preview {
            return self.dismiss(Some(target));
        }
        self.open = Some(group);
        self.preview = false;
        NavigationOutcome {
            handled: true,
            ..NavigationOutcome::default()
        }
    }

    /// Route an unmodified navigation key from an actual local focus target.
    pub fn key(
        &mut self,
        target: NavigationTarget,
        key: NavigationKey,
        rtl: bool,
    ) -> NavigationOutcome {
        self.key_with(target, key, rtl, true, |_| true)
    }

    /// In a composed navigation menu, the top-level list stops at its
    /// endpoints, while links in an open panel can cycle.
    pub(crate) fn key_visible(
        &mut self,
        target: NavigationTarget,
        key: NavigationKey,
        rtl: bool,
        available: impl Fn(NavigationTarget) -> bool,
    ) -> NavigationOutcome {
        self.key_with(target, key, rtl, false, available)
    }

    fn key_with(
        &mut self,
        target: NavigationTarget,
        key: NavigationKey,
        rtl: bool,
        wrap_top: bool,
        available: impl Fn(NavigationTarget) -> bool,
    ) -> NavigationOutcome {
        use NavigationKey::*;
        if !self.contains(target) || !available(target) {
            return NavigationOutcome::default();
        }
        if key == Escape {
            return self.dismiss(Some(target));
        }

        let focus = match target {
            NavigationTarget::Item(group) => {
                let into_panel = match self.layout {
                    NavigationLayout::Horizontal => key == Down || (wrap_top && key == Up),
                    NavigationLayout::Vertical => key == if rtl { Left } else { Right },
                };
                if into_panel {
                    let count = self.group(group).map_or(0, <[_]>::len);
                    let mut links = (0..count)
                        .map(|index| NavigationTarget::Link { group, index })
                        .filter(|&link| available(link));
                    let focus = if key == Up {
                        links.next_back()
                    } else {
                        links.next()
                    };
                    if focus.is_some() {
                        self.open = Some(group);
                        self.preview = false;
                    }
                    focus
                } else {
                    let step = match (self.layout, key) {
                        (_, Home) => Some(Step::First),
                        (_, End) => Some(Step::Last),
                        (NavigationLayout::Vertical, Up) => Some(Step::Previous),
                        (NavigationLayout::Vertical, Down) => Some(Step::Next),
                        (NavigationLayout::Horizontal, Left | Right) => {
                            Some(if (key == Right) ^ rtl {
                                Step::Next
                            } else {
                                Step::Previous
                            })
                        }
                        _ => None,
                    };
                    step.map(|step| {
                        let items = (0..self.items.len()).filter(|&i| {
                            let item = NavigationTarget::Item(i);
                            self.contains(item) && available(item)
                        });
                        let next = adjacent(items, group, step, wrap_top).unwrap_or(group);
                        if next != group || wrap_top {
                            self.dismiss(None);
                        }
                        NavigationTarget::Item(next)
                    })
                }
            }
            NavigationTarget::Link { group, index } => {
                if self.layout == NavigationLayout::Vertical
                    && key == if rtl { Right } else { Left }
                {
                    return self.dismiss(Some(target));
                }
                let step = match key {
                    Up => Step::Previous,
                    Down => Step::Next,
                    Home if wrap_top => Step::First,
                    End if wrap_top => Step::Last,
                    Left | Right if !wrap_top && self.layout == NavigationLayout::Horizontal => {
                        if (key == Right) ^ rtl {
                            Step::Next
                        } else {
                            Step::Previous
                        }
                    }
                    _ => return NavigationOutcome::default(),
                };
                let links = (0..self.group(group).unwrap().len())
                    .filter(|&index| available(NavigationTarget::Link { group, index }));
                adjacent(links, index, step, true)
                    .map(|index| NavigationTarget::Link { group, index })
            }
        };

        NavigationOutcome {
            handled: focus.is_some(),
            focus,
            activate: None,
        }
    }
}

#[derive(Clone, Copy)]
enum Step {
    Previous,
    Next,
    First,
    Last,
}

fn adjacent(
    mut items: impl DoubleEndedIterator<Item = usize> + Clone,
    current: usize,
    step: Step,
    wrap: bool,
) -> Option<usize> {
    match step {
        Step::First => items.next(),
        Step::Last => items.last(),
        Step::Previous => {
            items
                .clone()
                .rfind(|&i| i < current)
                .or_else(|| if wrap { items.last() } else { None })
        }
        Step::Next => {
            items
                .clone()
                .find(|&i| i > current)
                .or_else(|| if wrap { items.next() } else { None })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NavigationKey::*;
    use NavigationTarget::{Item, Link};

    fn menu() -> NavigationMenu {
        NavigationMenu::new(vec![
            NavigationItem::Group {
                label: "Learn".into(),
                links: vec![
                    NavigationLink::new("Intro", "/intro"),
                    NavigationLink::new("API", "/api"),
                ],
            },
            NavigationItem::Group {
                label: "Empty".into(),
                links: vec![],
            },
            NavigationItem::Link(NavigationLink::new("About", "/about").current(true)),
        ])
    }

    #[test]
    fn keyboard_wraps_and_skips_empty_groups_in_both_directions() {
        let mut menu = menu();
        assert_eq!(menu.key(Item(0), Right, false).focus, Some(Item(2)));
        assert_eq!(menu.key(Item(2), Left, true).focus, Some(Item(0)));
        assert_eq!(menu.key(Item(0), Home, false).focus, Some(Item(0)));
        assert_eq!(menu.key(Item(0), End, false).focus, Some(Item(2)));
        assert!(!menu.press(Item(1)).handled);
        assert!(!menu.key(Item(99), Down, false).handled);
    }

    #[test]
    fn link_activation_closes_and_returns_exact_target() {
        let mut menu = menu();
        let first = Link { group: 0, index: 0 };
        let last = Link { group: 0, index: 1 };
        assert!(!menu.press(first).handled);
        assert_eq!(menu.key(Item(0), Up, false).focus, Some(last));
        assert_eq!(
            menu.targets().collect::<Vec<_>>(),
            [Item(0), first, last, Item(2)]
        );
        assert_eq!(menu.key(last, Down, false).focus, Some(first));
        assert_eq!(menu.key(first, Escape, false).focus, Some(Item(0)));
        assert_eq!(menu.open_group(), None);
        menu.press(Item(0));
        let result = menu.press(last);
        assert_eq!(result.activate, Some(last));
        assert_eq!(result.focus, Some(Item(0)));
        assert_eq!(menu.link(last).unwrap().href, "/api");
        assert_eq!(menu.open_group(), None);
        assert_eq!(menu.press(Item(2)).activate, Some(Item(2)));
        assert!(menu.link(Item(2)).unwrap().current);
    }

    #[test]
    fn hover_click_focus_exit_and_responsive_layout_share_one_open_state() {
        let mut menu = menu();
        menu.hover(0, None);
        menu.pointer_left();
        assert_eq!(menu.open_group(), None);
        menu.hover(0, None);
        menu.press(Item(0));
        menu.pointer_left();
        assert_eq!(menu.open_group(), Some(0));
        menu.press(Item(0));
        assert_eq!(menu.open_group(), None);
        menu.hover(0, None);
        menu.set_layout(NavigationLayout::Vertical);
        menu.hover(0, None);
        assert_eq!(menu.open_group(), None);
        assert_eq!(menu.key(Item(0), Down, true).focus, Some(Item(2)));
        let link = Link { group: 0, index: 0 };
        assert_eq!(menu.key(Item(0), Left, true).focus, Some(link));
        assert_eq!(menu.key(link, Right, true).focus, Some(Item(0)));
        menu.press(Item(0));
        menu.focus_changed(None);
        assert_eq!(menu.open_group(), None);
    }
}
