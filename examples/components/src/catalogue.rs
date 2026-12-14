use mikui_core::components::{Button, Combobox, LowerToTree, Mikui, ScrollArea, Text, View};
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_runtime::{ClassParseError, NodeId, NodeKind};
use mikui_wgpu::WgpuApp;
use std::error::Error;
use std::rc::Rc;

pub struct Entry {
    pub id: &'static str,
    pub label: &'static str,
    preview: Preview,
}

enum Preview {
    Recipe(fn() -> View),
    Resizable,
    DataTable,
    Toast,
}

pub enum Event {
    Select(&'static Entry),
    ShowToast(NodeId),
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
            preview: Preview::Recipe(|| View::new().child(shadcn_parity::$builder(false))),
        }
    };
}

fn comboboxes() -> View {
    View::new()
        .class("flex flex-col gap-3")
        .child(Text::new("Project framework").variant(TextVariant::Label))
        .child(
            Combobox::new("Project framework")
                .placeholder("Search frameworks...")
                .empty_message("No matching frameworks")
                .item("Leptos")
                .item_disabled("Dioxus")
                .item("Yew")
                .item("Sycamore")
                .item("React")
                .item("Svelte")
                .item("Vue")
                .item("Solid")
                .value(2),
        )
        .child(
            Combobox::new("Unavailable")
                .placeholder("Disabled")
                .disabled(true),
        )
}

static GROUPS: &[Group] = &[
    Group {
        name: "Actions",
        entries: &[
            recipe!("button", "Button", buttons),
            recipe!("toggle", "Toggle", toggles),
            recipe!("toggle-group", "Toggle Group", toggle_groups),
            Entry {
                id: "menubar",
                label: "Menubar",
                preview: Preview::Recipe(|| View::new().child(showcase_common::document_menubar())),
            },
        ],
    },
    Group {
        name: "Inputs",
        entries: &[
            recipe!("input", "Input", inputs),
            recipe!("checkbox", "Checkbox", checkboxes),
            recipe!("radio-group", "Radio Group", radio_groups),
            recipe!("select", "Select", selects),
            Entry {
                id: "combobox",
                label: "Combobox",
                preview: Preview::Recipe(comboboxes),
            },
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
            Entry {
                id: "resizable",
                label: "Resizable",
                preview: Preview::Resizable,
            },
        ],
    },
    Group {
        name: "Data display",
        entries: &[
            recipe!("badge", "Badge", badges),
            recipe!("table", "Table", table),
            Entry {
                id: "data-table",
                label: "Data Table",
                preview: Preview::DataTable,
            },
            Entry {
                id: "kbd",
                label: "Kbd",
                preview: Preview::Recipe(showcase_common::kbd::recipe),
            },
            Entry {
                id: "typography",
                label: "Typography",
                preview: Preview::Recipe(showcase_common::typography::preview),
            },
        ],
    },
    Group {
        name: "Feedback",
        entries: &[
            recipe!("alert", "Alert", alerts),
            recipe!("progress", "Progress", progress),
            recipe!("skeleton", "Skeleton", skeletons),
            Entry {
                id: "toast",
                label: "Toast",
                preview: Preview::Toast,
            },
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
    data_table: Option<crate::data_table::Preview>,
    pub toast_mount: Option<NodeId>,
    send: Rc<dyn Fn(Event)>,
    navigation: Vec<(&'static Entry, NodeId)>,
    preview: Option<(&'static Entry, NodeId)>,
}

impl Catalogue {
    pub fn build(send: impl Fn(Event) + 'static) -> Result<(Mikui, Self), ClassParseError> {
        let send: Rc<dyn Fn(Event)> = Rc::new(send);
        let mut core = Mikui::new();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let root = tree.root();
        // Grow from zero so the taller pane cannot set the row's minimum
        // height. Both scroll areas then stretch to the window height.
        let row = tree.push_view(root, "flex flex-1 h-0")?;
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
                let send = Rc::clone(&send);
                let node = Button::new(entry.label)
                    .variant(ButtonVariant::Ghost)
                    .class("w-48")
                    .on_press(move || send(Event::Select(entry)))
                    .lower_to_tree(tree, category, &registry)?;
                navigation.push((entry, node));
            }
        }

        Ok((
            core,
            Self {
                body,
                data_table: None,
                toast_mount: None,
                send,
                navigation,
                preview: None,
            },
        ))
    }

    pub fn sync(&mut self, app: &mut WgpuApp) -> Result<(), ClassParseError> {
        if let Some(table) = self.data_table.as_mut() {
            if table.sync(app)? {
                app.request_redraw();
            }
        }
        Ok(())
    }

    pub fn select(
        &mut self,
        app: &mut WgpuApp,
        entry: &'static Entry,
    ) -> Result<bool, Box<dyn Error>> {
        if self
            .preview
            .is_some_and(|(selected, _)| entry.id == selected.id)
        {
            return Ok(false);
        }

        let core = std::rc::Rc::clone(app.core().expect("catalogue uses a retained app tree"));
        let (preview, content) = {
            let mut core = core.borrow_mut();
            let registry = core.registry().clone();
            let tree = core.tree_mut();
            let preview = ScrollArea::new()
                .class("flex-1")
                .lower_to_tree(tree, self.body, &registry)?;
            // Leave room for all four keycaps beside the fixed sidebar at 360px.
            let class = if entry.id == "kbd" {
                "flex flex-col gap-6 px-2 py-8"
            } else {
                "flex flex-col gap-6 p-8"
            };
            let content = tree.push_view(preview, class)?;
            // The typography document supplies its own top-level heading.
            if entry.id != "typography" {
                Text::new(entry.label)
                    .variant(TextVariant::Heading1)
                    .lower_to_tree(tree, content, &registry)?;
            }
            (preview, content)
        };
        let mut data_table = None;
        let mut toast_mount = None;
        let mounted = match entry.preview {
            Preview::Recipe(recipe) => {
                let mut core = core.borrow_mut();
                let registry = core.registry().clone();
                recipe()
                    .lower_to_tree(core.tree_mut(), content, &registry)
                    .map(|_| ())
                    .map_err(Into::into)
            }
            Preview::DataTable => {
                crate::data_table::Preview::mount(&mut core.borrow_mut(), content)
                    .map(|table| data_table = Some(table))
                    .map_err(Into::into)
            }
            Preview::Resizable => crate::resizable::mount(app, content),
            Preview::Toast => {
                let send = Rc::clone(&self.send);
                crate::toast::mount(app, content, move |mount| send(Event::ShowToast(mount)))
                    .map(|mount| toast_mount = Some(mount))
            }
        };

        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        if let Err(error) = mounted {
            tree.remove_node(preview);
            return Err(error);
        }
        self.data_table = data_table;
        self.toast_mount = toast_mount;
        let previous = self.preview.replace((entry, preview));
        if let Some((_, node)) = previous {
            tree.remove_node(node);
        }
        for &(candidate, button) in &self.navigation {
            // Native buttons take their idle fill from the variant.
            let variant = if candidate.id == entry.id {
                ButtonVariant::Secondary
            } else if previous.is_some_and(|(selected, _)| candidate.id == selected.id) {
                ButtonVariant::Ghost
            } else {
                continue;
            };
            if let Some(NodeKind::Button(props)) = tree.get(button).map(|node| &node.kind) {
                tree.set_button_props(button, candidate.label, variant, props.on_press);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_wgpu::{pointer::hit_test, Point};
    use std::cell::Cell;
    use std::collections::HashSet;
    use std::rc::Rc;

    #[test]
    fn short_window_scrolls_to_toast_independently_of_the_preview() {
        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = mikui_wgpu::Mikui::from_core(core).unwrap().into_app();
        app.set_surface_size(900, 240, 1.0);
        catalogue.select(&mut app, find("table").unwrap()).unwrap();
        assert!(app.update_frame());

        let [sidebar, preview] = app.scroll_area_ids()[..] else {
            panic!("expected separate sidebar and table scroll areas")
        };
        let toast = catalogue
            .navigation
            .iter()
            .find(|(entry, _)| entry.id == "toast")
            .unwrap()
            .1;
        let toast_rect = |app: &WgpuApp| {
            app.hit_test_entries()
                .iter()
                .find(|hit| hit.node == toast)
                .map(|hit| hit.rect)
        };
        assert!(toast_rect(&app).is_none());
        assert!(app.scroll_area_by(sidebar, 10_000.0));
        let rect = toast_rect(&app).unwrap();
        assert!(rect.origin.y >= 0.0 && rect.origin.y + rect.size.height <= 240.0);
        assert!(!app.scroll_area_by(preview, -40.0));
        assert!(app.scroll_area_by(preview, 40.0));
        assert_eq!(toast_rect(&app), Some(rect));

        let hit = hit_test(app.hit_test_entries(), rect.center()).unwrap();
        let core = app.core().unwrap().borrow();
        core.tree().actions().fire(hit.action.unwrap());
        let Event::Select(next) = selection.take().unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(next.id, "toast");
    }

    #[test]
    fn sidebar_switch_from_combobox_to_kbd_removes_the_editor() {
        use mikui_runtime::interact::{press, Selector};

        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = mikui_wgpu::Mikui::from_core(core).unwrap().into_app();
        let core = Rc::clone(app.core().unwrap());
        let mut select = |app: &mut WgpuApp, label, id| {
            press(core.borrow().tree(), Selector::Label(label)).unwrap();
            let Event::Select(next) = selection.take().unwrap() else {
                panic!("expected selection")
            };
            assert_eq!(next.id, id);
            assert!(catalogue.select(app, next).unwrap());
            assert!(app.update_frame());
        };
        select(&mut app, "Combobox", "combobox");
        let editor = app
            .hit_test_entries()
            .iter()
            .find(|hit| {
                !hit.disabled
                    && matches!(
                        core.borrow().tree().get(hit.node).unwrap().kind,
                        NodeKind::TextField(_)
                    )
            })
            .unwrap()
            .node;
        assert!(app.focus_node(editor));
        select(&mut app, "Kbd", "kbd");
        assert!(core.borrow().tree().get(editor).is_none());
        assert_ne!(app.focused_node(), Some(editor));
        assert!(!app.hit_test_entries().iter().any(|hit| hit.node == editor));
    }

    #[test]
    fn kbd_preview_keeps_all_legends_in_view_and_out_of_focus_order() {
        use mikui_wgpu::{Primitive, TextAlign};
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        catalogue.select(&mut app, find("kbd").unwrap()).unwrap();

        for width in [360, 1024] {
            app.set_surface_size(width, 600, 1.0);
            assert!(app.update_frame());
            let nodes: Vec<_> = app
                .core()
                .unwrap()
                .borrow()
                .tree()
                .nodes()
                .filter_map(|node| match &node.kind {
                    mikui_runtime::NodeKind::Custom { type_name, .. }
                        if matches!(type_name.as_str(), "kbd" | "kbd_group") =>
                    {
                        Some(node.id)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(nodes.len(), 3);
            for id in nodes {
                assert!(!app.hit_test_entries().iter().any(|hit| hit.node == id));
                assert!(!app.focus_node(id));
            }

            let expected = ["Enter", "⌘", "⇧", "⌥", "⌃", "Ctrl", "+", "B"];
            let scene = app.scene();
            let mut labels = Vec::new();
            for (index, primitive) in scene.primitives.iter().enumerate() {
                let Primitive::Text(text) = primitive else {
                    continue;
                };
                if !expected.contains(&text.content.as_str()) {
                    continue;
                }
                labels.push(text.content.as_str());
                let rect = text.rect;
                assert!(
                    rect.origin.x >= 224.0 && rect.origin.x + rect.size.width <= width as f32,
                    "{text:?}"
                );
                assert_eq!(text.style.align, TextAlign::Center);
                if text.content == "+" {
                    assert!(matches!(scene.primitives[index - 1], Primitive::Text(_)));
                    continue;
                }
                assert!(rect.size.width >= 20.0);
                assert_eq!(text.style.color, app.theme().tokens.muted_foreground);
                let fill = match &scene.primitives[index - 1] {
                    Primitive::Quad(q) => q.fill,
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path) => path.fill_color.unwrap(),
                    other => panic!("missing keycap before {text:?}: {other:?}"),
                };
                assert_eq!(fill, app.theme().tokens.muted);
            }
            assert_eq!(labels, expected);
            app.toggle_theme();
        }
    }

    #[test]
    fn typography_paints_the_accessible_outline_and_scrolls_to_the_last_sample() {
        use mikui_a11y::{
            compute_accessibility_tree,
            native::{HostActions, NativeProjection},
        };
        use mikui_runtime::AccessRole;
        use mikui_wgpu::{FontWeight, Primitive};
        use std::cell::RefCell;

        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(680, 240, 1.0);
        catalogue.select(&mut app, find("button").unwrap()).unwrap();
        assert!(app.update_frame());
        let sidebar = app.scroll_area_ids()[0];
        let button = catalogue
            .navigation
            .iter()
            .find(|(entry, _)| entry.id == "typography")
            .unwrap()
            .1;
        let rect = |app: &WgpuApp| {
            app.hit_test_entries()
                .iter()
                .find(|hit| hit.node == button)
                .map(|hit| hit.rect)
        };
        assert!(rect(&app).is_none());
        // Scroll just far enough for the entire button to enter the viewport.
        while rect(&app).is_none_or(|r| r.origin.y + r.size.height > 240.) {
            assert!(app.scroll_area_by(sidebar, 40.));
        }
        let hit = hit_test(app.hit_test_entries(), rect(&app).unwrap().center()).unwrap();
        app.core()
            .unwrap()
            .borrow()
            .tree()
            .actions()
            .fire(hit.action.unwrap());
        let Event::Select(next) = selection.take().unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(next.id, "typography");
        catalogue.select(&mut app, next).unwrap();
        app.set_surface_size(680, 480, 1.0);
        let scroll = catalogue.preview.unwrap().1;
        let app = Rc::new(RefCell::new(app));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let walk = walk.unwrap();
        {
            let app = app.borrow();
            let core = app.core().unwrap().borrow();
            let access = compute_accessibility_tree(core.tree(), &walk.layout);
            let mut projection = NativeProjection::default();
            let native = projection
                .update(&access, "Components", walk.focused_node, |_| {
                    HostActions::default()
                })
                .unwrap();
            let headings: Vec<_> = native
                .iter()
                .filter(|n| matches!(n.role, AccessRole::Heading(_)))
                .collect();
            assert_eq!(headings.len(), 4);
            let mut bottom = 0.0;
            for (i, (heading, size)) in headings.iter().zip([36., 30., 24., 20.]).enumerate() {
                assert_eq!(heading.role, AccessRole::Heading(i as u8 + 1));
                assert!(!heading.focusable && heading.actions.is_empty());
                let name = heading.name.as_deref().unwrap();
                let text = app
                    .scene()
                    .primitives
                    .iter()
                    .find_map(|primitive| match primitive {
                        Primitive::Text(t) if t.content == name => Some(t),
                        _ => None,
                    })
                    .expect(name);
                assert_eq!(text.style.font_size_px, size);
                assert_eq!(text.style.weight, FontWeight::Bold);
                assert!(text.rect.origin.y >= bottom);
                bottom = text.rect.origin.y + text.rect.size.height;
                let bounds = heading.bounds.unwrap();
                assert!(bounds.size.height >= text.rect.size.height);
                assert!(
                    bounds.origin.x + bounds.size.width <= 681.,
                    "{name}: {bounds:?}"
                );
            }
            assert!(app
                .scene()
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::PositionedText { .. })));
            assert_eq!(
                native
                    .iter()
                    .filter(|n| n.role == AccessRole::ColumnHeader)
                    .count(),
                2
            );
            assert_eq!(
                native.iter().filter(|n| n.role == AccessRole::Cell).count(),
                6
            );
            let names: Vec<_> = native
                .iter()
                .skip_while(|node| node.id != headings[0].id)
                .filter_map(|node| node.name.as_deref())
                .collect();
            assert_eq!(names.len(), 22);
            assert!(names[4].ends_with("repealed the joke tax."));
            assert!(names[5].starts_with("\"After all,"));
            assert_eq!(
                &names[6..14],
                &[
                    "King's Treasury",
                    "People's happiness",
                    "Empty",
                    "Overflowing",
                    "Modest",
                    "Satisfied",
                    "Full",
                    "Ecstatic",
                ]
            );
            for (index, item) in names[14..17].iter().enumerate() {
                assert!(item.starts_with(&format!("- {}", index + 1)));
            }
            assert_eq!(names[17], "@radix-ui/react-alert-dialog");
            assert!(names[18].starts_with("A modal dialog"));
            assert_eq!(
                &names[19..],
                &[
                    "Are you absolutely sure?",
                    "Email address",
                    "Enter your email address."
                ]
            );
        }
        let mut app = app.borrow_mut();
        assert!(app.scroll_area_by(scroll, 10000.));
        app.update_frame();
        assert!(app.scene().primitives.iter().any(|p| matches!(p,
            Primitive::Text(t) if t.content == "Enter your email address." &&
                t.style.font_size_px == 14. && t.rect.origin.y > 0. &&
                t.rect.origin.y + t.rect.size.height <= 480.
        )));
    }

    #[test]
    fn sidebar_hit_selects_resizable() {
        let selection = Rc::new(Cell::new(None));
        let selected_by_button = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |entry| {
            selected_by_button.set(Some(entry));
        })
        .unwrap();
        let mut app = mikui_wgpu::Mikui::from_core(core).unwrap().into_app();
        catalogue.select(&mut app, find("button").unwrap()).unwrap();
        assert!(app.update_frame());

        let resizable = catalogue
            .navigation
            .iter()
            .find(|(entry, _)| entry.id == "resizable")
            .unwrap()
            .1;
        let hits = app.hit_test_entries();
        let nav_rect = hits.iter().find(|hit| hit.node == resizable).unwrap().rect;
        let right_edge = nav_rect.origin.x + nav_rect.size.width;
        assert!(hits
            .iter()
            .any(|hit| hit.action.is_some() && hit.rect.origin.x > right_edge));
        let center = Point {
            x: nav_rect.origin.x + nav_rect.size.width / 2.0,
            y: nav_rect.origin.y + nav_rect.size.height / 2.0,
        };
        let hit = hit_test(hits, center).unwrap();
        assert_eq!(hit.node, resizable);

        let core = Rc::clone(app.core().unwrap());
        core.borrow().tree().actions().fire(hit.action.unwrap());
        let (_, previous) = catalogue.preview.unwrap();
        let Event::Select(next) = selection.take().unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(next.id, "resizable");
        assert!(catalogue.select(&mut app, next).unwrap());
        assert!(core.borrow().tree().get(previous).is_none());
        assert!(app.update_frame());
        assert!(app
            .hit_test_entries()
            .iter()
            .any(|hit| { app.resizable_sizes(hit.node) == Some([40.0, 60.0]) }));
    }

    #[test]
    fn feedback_selection_opens_the_direct_progress_recipe() {
        use mikui_runtime::interact::{press, Selector};
        use mikui_runtime::{access_semantics, AccessRole, NodeKind};

        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |e| sent.set(Some(e))).unwrap();
        let mut app = mikui_wgpu::Mikui::from_core(core).unwrap().into_app();
        catalogue
            .select(&mut app, find("data-table").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let core = Rc::clone(app.core().unwrap());
        press(core.borrow().tree(), Selector::Label("Progress")).unwrap();
        let Event::Select(next) = selection.take().unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(next.id, "progress");
        assert!(GROUPS.iter().any(|group| group.name == "Feedback"
            && group.entries.iter().any(|entry| entry.id == next.id)));
        assert!(catalogue.select(&mut app, next).unwrap());
        assert!(app.update_frame());
        assert!(catalogue.data_table.is_none());

        let core = core.borrow();
        let bars: Vec<_> = core
            .tree()
            .nodes()
            .filter_map(|node| {
                let NodeKind::Custom { type_name, props } = &node.kind else {
                    return None;
                };
                if type_name != "progress" {
                    return None;
                }
                let semantics = access_semantics(node);
                assert_eq!(semantics.role, AccessRole::ProgressBar);
                assert!(!semantics.focusable && semantics.actions.is_empty());
                let state = mikui_core::components::progress::model(props);
                Some((
                    semantics.name.unwrap(),
                    state.fraction(),
                    semantics.disabled,
                ))
            })
            .collect();
        assert_eq!(
            bars,
            [
                ("Upload".into(), Some(0.6), false),
                ("Processing".into(), None, false),
                ("Download".into(), Some(0.4), true),
            ]
        );
    }

    #[test]
    fn toast_button_and_late_events_are_scoped_to_the_current_preview() {
        let event = Rc::new(Cell::new(None));
        let sent = Rc::clone(&event);
        let (core, mut catalogue) = Catalogue::build(move |e| sent.set(Some(e))).unwrap();
        let mut app = mikui_wgpu::Mikui::from_core(core).unwrap().into_app();
        let entry = find("toast").unwrap();
        catalogue.select(&mut app, entry).unwrap();
        assert!(app.update_frame());
        let mount = catalogue.toast_mount.unwrap();
        let owner = app.toast_stack(mount).unwrap();
        assert_eq!(owner.layout().hit_regions.len(), 6);
        assert!(owner.next_deadline().is_some());
        {
            let core = app.core().unwrap().borrow();
            let action = app
                .hit_test_entries()
                .iter()
                .find_map(|hit| match &core.tree().get(hit.node)?.kind {
                    mikui_runtime::NodeKind::Button(button) if button.label == "Show toast" => {
                        hit.action
                    }
                    _ => None,
                })
                .unwrap();
            core.tree().actions().fire(action);
        }
        let Event::ShowToast(id) = event.take().unwrap() else {
            panic!("expected toast")
        };
        assert_eq!(id, mount);
        crate::toast::show(&mut app, id);
        assert!(app.update_frame());
        assert_eq!(app.toast_stack(id).unwrap().stack().active().len(), 3);

        let core = Rc::clone(app.core().unwrap());
        let sidebar_entry = |catalogue: &Catalogue, label: &str| {
            let (_, node) = catalogue
                .navigation
                .iter()
                .find(|(entry, _)| entry.label == label)
                .unwrap();
            let core = core.borrow();
            let mikui_runtime::NodeKind::Button(button) = &core.tree().get(*node).unwrap().kind
            else {
                panic!("expected sidebar button")
            };
            core.tree().actions().fire(button.on_press.unwrap());
            let Event::Select(next) = event.take().unwrap() else {
                panic!("expected selection")
            };
            next
        };
        let table = sidebar_entry(&catalogue, "Data Table");
        assert_eq!(table.id, "data-table");
        catalogue.select(&mut app, table).unwrap();
        assert!(app.update_frame());
        assert!(catalogue.data_table.is_some());
        assert!(catalogue.toast_mount.is_none());
        assert!(app.toast_stack(id).is_none());
        let toast = sidebar_entry(&catalogue, "Toast");
        assert_eq!(toast.id, entry.id);
        catalogue.select(&mut app, toast).unwrap();
        assert!(app.update_frame());
        assert!(catalogue.data_table.is_none());
        crate::toast::show(&mut app, id);
        assert!(!app.update_frame());
        let new_mount = catalogue.toast_mount.unwrap();
        assert_ne!(new_mount, id);
        assert_eq!(
            app.toast_stack(new_mount).unwrap().stack().active().len(),
            2
        );
    }

    #[test]
    fn ids_are_unique_and_each_recipe_mounts_as_the_only_preview() {
        let mut ids = HashSet::new();
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = mikui_wgpu::Mikui::from_core(core).unwrap().into_app();
        let core = Rc::clone(app.core().unwrap());
        let nav_ids: Vec<_> = catalogue.navigation.iter().map(|(_, node)| *node).collect();
        for entry in GROUPS.iter().flat_map(|group| group.entries) {
            assert!(ids.insert(entry.id));
            let previous = catalogue.preview;
            assert!(catalogue.select(&mut app, entry).unwrap());
            assert!(app.update_frame());
            let (selected, preview) = catalogue.preview.unwrap();
            assert_eq!(selected.id, entry.id);
            let core = core.borrow();
            assert_eq!(core.tree().get(catalogue.body).unwrap().children, [preview]);
            for &(candidate, node) in &catalogue.navigation {
                let NodeKind::Button(button) = &core.tree().get(node).unwrap().kind else {
                    panic!("expected navigation button")
                };
                let expected = if candidate.id == entry.id {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                };
                assert_eq!(button.variant, expected);
                assert!(button.on_press.is_some());
            }
            if let Some((_, previous)) = previous {
                assert!(core.tree().get(previous).is_none());
            }
            if entry.id == "combobox" {
                let fields: Vec<_> = app
                    .hit_test_entries()
                    .iter()
                    .filter(|hit| {
                        matches!(
                            core.tree().get(hit.node).map(|node| &node.kind),
                            Some(mikui_runtime::NodeKind::TextField(_))
                        )
                    })
                    .map(|hit| hit.disabled)
                    .collect();
                assert_eq!(fields, [false, true]);
            }
            if entry.id == "resizable" {
                assert!(app
                    .hit_test_entries()
                    .iter()
                    .any(|hit| { app.resizable_sizes(hit.node) == Some([40.0, 60.0]) }));
            }
            if entry.id == "menubar" {
                assert!(app.hit_test_entries().iter().any(|hit| {
                    matches!(&core.tree().get(hit.node).unwrap().kind,
                        mikui_runtime::NodeKind::Custom { type_name, props }
                        if type_name == mikui_core::components::menubar::TYPE_NAME
                            && props["label"] == "Document commands"
                            && props["actions"][0][0].is_object())
                }));
            }
        }
        assert!(nav_ids
            .into_iter()
            .all(|node| core.borrow().tree().get(node).is_some()));
        assert!(find("missing").is_none());
    }
}
