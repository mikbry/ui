use mikui_core::components::{
    Button, LowerToTree, LoweringRegistry, Mikui, ScrollArea, Text, View,
};
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_runtime::{AppTree, ClassParseError, NodeId};

const NAV_BUTTON: &str = "w-48";
const CURRENT_BUTTON: &str = "w-48 bg-accent text-accent-foreground";

pub struct Entry {
    pub id: &'static str,
    pub label: &'static str,
    preview: fn() -> View,
}

struct Group {
    name: &'static str,
    entries: &'static [Entry],
}

macro_rules! recipe {
    ($id:literal, $label:literal, $builder:ident) => {
        Entry {
            id: $id,
            label: $label,
            preview: || View::new().child(shadcn_parity::$builder(false)),
        }
    };
}

static GROUPS: &[Group] = &[
    Group {
        name: "Actions",
        entries: &[
            recipe!("button", "Button", buttons),
            recipe!("toggle", "Toggle", toggles),
            recipe!("toggle-group", "Toggle Group", toggle_groups),
        ],
    },
    Group {
        name: "Inputs",
        entries: &[
            recipe!("input", "Input", inputs),
            recipe!("checkbox", "Checkbox", checkboxes),
            recipe!("radio-group", "Radio Group", radio_groups),
            recipe!("select", "Select", selects),
            recipe!("slider", "Slider", sliders),
            recipe!("textarea", "Textarea", textareas),
        ],
    },
    Group {
        name: "Layout",
        entries: &[
            recipe!("card", "Card", card),
            recipe!("scroll-area", "Scroll Area", scroll_area),
            recipe!("separator", "Separator", separators),
        ],
    },
    Group {
        name: "Data display",
        entries: &[
            recipe!("badge", "Badge", badges),
            recipe!("table", "Table", table),
        ],
    },
    Group {
        name: "Feedback",
        entries: &[
            recipe!("alert", "Alert", alerts),
            recipe!("skeleton", "Skeleton", skeletons),
        ],
    },
];

pub fn find(id: &str) -> Option<&'static Entry> {
    GROUPS
        .iter()
        .flat_map(|group| group.entries)
        .find(|entry| entry.id == id)
}

pub fn listing() -> String {
    use std::fmt::Write as _;

    let mut list = String::new();
    for group in GROUPS {
        writeln!(list, "{}", group.name).unwrap();
        for entry in group.entries {
            writeln!(list, "  {}", entry.id).unwrap();
        }
    }
    list
}

pub struct Catalogue {
    body: NodeId,
    navigation: Vec<(&'static Entry, NodeId)>,
    selected: &'static Entry,
    preview: NodeId,
}

impl Catalogue {
    pub fn build(
        selected: &'static Entry,
        on_select: impl Fn(&'static Entry) + Clone + 'static,
    ) -> Result<(Mikui, Self), ClassParseError> {
        let mut core = Mikui::new();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let root = tree.root();
        let row = tree.push_view(root, "flex flex-1")?;
        let sidebar = ScrollArea::new()
            .class("w-56 shrink-0 border bg-card")
            .lower_to_tree(tree, row, &registry)?;
        let menu = tree.push_view(sidebar, "flex flex-col gap-3 p-4")?;
        let body = tree.push_view(row, "flex flex-col flex-1")?;
        let mut navigation = Vec::new();

        for group in GROUPS {
            let category = tree.push_view(menu, "flex flex-col gap-1")?;
            Text::new(group.name)
                .variant(TextVariant::Label)
                .class("px-2 text-sm text-muted-foreground")
                .lower_to_tree(tree, category, &registry)?;

            for entry in group.entries {
                let on_select = on_select.clone();
                let class = if entry.id == selected.id {
                    CURRENT_BUTTON
                } else {
                    NAV_BUTTON
                };
                let node = Button::new(entry.label)
                    .variant(ButtonVariant::Ghost)
                    .class(class)
                    .on_press(move || on_select(entry))
                    .lower_to_tree(tree, category, &registry)?;
                navigation.push((entry, node));
            }
        }

        let preview = mount_preview(tree, &registry, body, selected)?;
        Ok((
            core,
            Self {
                body,
                navigation,
                selected,
                preview,
            },
        ))
    }

    pub fn select(
        &mut self,
        core: &mut Mikui,
        entry: &'static Entry,
    ) -> Result<bool, ClassParseError> {
        if entry.id == self.selected.id {
            return Ok(false);
        }

        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let preview = mount_preview(tree, &registry, self.body, entry)?;
        tree.remove_node(self.preview);
        for &(candidate, button) in &self.navigation {
            if candidate.id == self.selected.id {
                tree.set_class(button, NAV_BUTTON)?;
            } else if candidate.id == entry.id {
                tree.set_class(button, CURRENT_BUTTON)?;
            }
        }
        self.selected = entry;
        self.preview = preview;
        Ok(true)
    }
}

fn mount_preview(
    tree: &mut AppTree,
    registry: &LoweringRegistry,
    parent: NodeId,
    entry: &Entry,
) -> Result<NodeId, ClassParseError> {
    ScrollArea::new()
        .class("flex-1")
        .child(
            View::new()
                .class("flex flex-col gap-6 p-8")
                .child(Text::new(entry.label).variant(TextVariant::Heading1))
                .child((entry.preview)()),
        )
        .lower_to_tree(tree, parent, registry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_wgpu::{pointer::hit_test, Point};
    use std::cell::Cell;
    use std::collections::HashSet;
    use std::rc::Rc;

    #[test]
    fn sidebar_hit_selects_a_new_rendered_preview() {
        let selection = Rc::new(Cell::new(None));
        let selected_by_button = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(find("button").unwrap(), move |entry| {
            selected_by_button.set(Some(entry));
        })
        .unwrap();
        let mut app = mikui_wgpu::Mikui::from_core(core).unwrap().into_app();
        assert!(app.update_frame());

        let checkbox = catalogue
            .navigation
            .iter()
            .find(|(entry, _)| entry.id == "checkbox")
            .unwrap()
            .1;
        let hits = app.hit_test_entries();
        let nav_rect = hits.iter().find(|hit| hit.node == checkbox).unwrap().rect;
        let right_edge = nav_rect.origin.x + nav_rect.size.width;
        assert!(hits
            .iter()
            .any(|hit| hit.action.is_some() && hit.rect.origin.x > right_edge));
        let center = Point {
            x: nav_rect.origin.x + nav_rect.size.width / 2.0,
            y: nav_rect.origin.y + nav_rect.size.height / 2.0,
        };
        let hit = hit_test(hits, center).unwrap();
        assert_eq!(hit.node, checkbox);

        let core = app.core().unwrap();
        core.borrow().tree().actions().fire(hit.action.unwrap());
        let previous = catalogue.preview;
        let next = selection.take().unwrap();
        assert_eq!(next.id, "checkbox");
        assert!(catalogue.select(&mut core.borrow_mut(), next).unwrap());
        assert!(core.borrow().tree().get(previous).is_none());
        assert!(app.update_frame());
    }

    #[test]
    fn ids_are_unique_and_each_recipe_mounts_as_the_only_preview() {
        let mut ids = HashSet::new();
        let initial = find("button").unwrap();
        let (mut core, mut catalogue) = Catalogue::build(initial, |_| {}).unwrap();
        let nav_ids: Vec<_> = catalogue.navigation.iter().map(|(_, node)| *node).collect();
        for entry in GROUPS.iter().flat_map(|group| group.entries) {
            assert!(ids.insert(entry.id));
            let previous = catalogue.preview;
            let changed = catalogue.select(&mut core, entry).unwrap();
            assert_eq!(catalogue.selected.id, entry.id);
            assert_eq!(
                core.tree().get(catalogue.body).unwrap().children,
                [catalogue.preview]
            );
            if changed {
                assert!(core.tree().get(previous).is_none());
            }
        }
        assert!(nav_ids
            .into_iter()
            .all(|node| core.tree().get(node).is_some()));
        assert!(find("missing").is_none());
    }
}
