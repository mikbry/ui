use mikui_core::components::{Button, Combobox, LowerToTree, Mikui, ScrollArea, Text, View};
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_graphics::{Point, Primitive, Rect, WgpuApp};
use mikui_runtime::{ClassParseError, NodeId, NodeKind, BREAKPOINT_MD_PX, BREAKPOINT_SM_PX};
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
    Item,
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
            recipe!("button-group", "Button Group", button_groups),
            Entry {
                id: "toggle",
                label: "Toggle",
                preview: Preview::Recipe(showcase_common::toggles::toggle),
            },
            Entry {
                id: "toggle-group",
                label: "Toggle Group",
                preview: Preview::Recipe(showcase_common::toggles::group),
            },
            Entry {
                id: "popover",
                label: "Popover",
                preview: Preview::Recipe(|| {
                    View::new().child(showcase_common::dimensions_popover())
                }),
            },
            Entry {
                id: "context-menu",
                label: "Context Menu",
                preview: Preview::Recipe(showcase_common::context_menu::recipe),
            },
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
            Entry {
                id: "field",
                label: "Field",
                preview: Preview::Recipe(showcase_common::field_example),
            },
            Entry {
                id: "input-group",
                label: "Input Group",
                preview: Preview::Recipe(|| {
                    showcase_common::input_groups(|name| println!("Input Group: {name}"))
                }),
            },
            recipe!("checkbox", "Checkbox", checkboxes),
            recipe!("radio-group", "Radio Group", radio_groups),
            recipe!("select", "Select", selects),
            Entry {
                id: "native-select",
                label: "Native Select",
                preview: Preview::Recipe(showcase_common::native_select_examples),
            },
            Entry {
                id: "combobox",
                label: "Combobox",
                preview: Preview::Recipe(comboboxes),
            },
            Entry {
                id: "slider",
                label: "Slider",
                preview: Preview::Recipe(showcase_common::slider::recipe),
            },
            recipe!("textarea", "Textarea", textareas),
        ],
    },
    Group {
        name: "Layout",
        entries: &[
            recipe!("card", "Card", card),
            Entry {
                id: "direction",
                label: "Direction",
                preview: Preview::Recipe(showcase_common::direction_preview),
            },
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
            Entry {
                id: "conversation",
                label: "Conversation",
                preview: Preview::Recipe(showcase_common::conversation),
            },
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
                id: "item",
                label: "Item",
                preview: Preview::Item,
            },
            Entry {
                id: "hover-card",
                label: "Hover Card",
                preview: Preview::Recipe(showcase_common::hover_card::recipe),
            },
            Entry {
                id: "typography",
                label: "Typography",
                preview: Preview::Recipe(showcase_common::typography::preview),
            },
            Entry {
                id: "avatar",
                label: "Avatar",
                preview: Preview::Recipe(showcase_common::avatar::recipe),
            },
            Entry {
                id: "chart",
                label: "Chart",
                preview: Preview::Recipe(showcase_common::chart::preview),
            },
        ],
    },
    Group {
        name: "Feedback",
        entries: &[
            recipe!("alert", "Alert", alerts),
            Entry {
                id: "empty",
                label: "Empty",
                preview: Preview::Recipe(showcase_common::empty::previews),
            },
            recipe!("progress", "Progress", progress),
            recipe!("skeleton", "Skeleton", skeletons),
            recipe!("spinner", "Spinner", spinners),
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

const PANES: &str = "flex flex-col sm:flex-row flex-1 h-0";

pub struct Catalogue {
    panes: NodeId,
    body: NodeId,
    data_table: Option<crate::data_table::Preview>,
    item: Option<crate::item::Preview>,
    pub toast_mount: Option<NodeId>,
    send: Rc<dyn Fn(Event)>,
    navigation: Vec<(&'static Entry, NodeId)>,
    preview: Option<(&'static Entry, NodeId)>,
    /// The column inside the preview scroll area that holds the heading and
    /// the mounted component.
    preview_content: Option<NodeId>,
}

impl Catalogue {
    pub fn build(send: impl Fn(Event) + 'static) -> Result<(Mikui, Self), ClassParseError> {
        let send: Rc<dyn Fn(Event)> = Rc::new(send);
        let mut core = Mikui::new();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let root = tree.root();
        // Grow from zero so the window bounds both scroll areas. The menu
        // stacks above the preview on narrow screens and stretches on desktop.
        let panes = tree.push_view(root, PANES)?;
        let navigation_panel = tree.push_view(panes, "flex flex-col shrink-0")?;
        let sidebar = ScrollArea::new()
            .class("h-32 flex-1 border bg-card")
            .lower_to_tree(tree, navigation_panel, &registry)?;
        let menu = tree.push_view(sidebar, "flex flex-col gap-3 p-4 w-56")?;
        let body = tree.push_view(panes, "flex flex-col flex-1")?;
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
                panes,
                body,
                data_table: None,
                item: None,
                toast_mount: None,
                send,
                navigation,
                preview: None,
                preview_content: None,
            },
        ))
    }

    pub fn sync(&mut self, app: &mut WgpuApp) -> Result<(), ClassParseError> {
        if let Some(item) = &mut self.item {
            item.sync(app);
        }
        if let Some(table) = self.data_table.as_mut() {
            if table.sync(app)? {
                app.request_redraw();
            }
        }
        Ok(())
    }

    /// Fails unless the selected component itself is on screen (#1209): its
    /// mounted nodes are present and not hidden, the preview area has a
    /// non-empty box inside the viewport, and the component's own nodes drew
    /// something visible there. Call after `update_frame`.
    ///
    /// The scene carries no node ids, so drawing is attributed by
    /// counterfactual: the check counts the visible draws in the preview
    /// scope, sets the component's own nodes to zero opacity, rebuilds the
    /// frame, counts again and restores them. The count must drop. The
    /// catalogue chrome, the preview heading and any caption a recipe draws
    /// beside its widgets keep their opacity, so they cannot satisfy the
    /// check on the component's behalf. Opacity leaves layout untouched, so
    /// nothing else moves between the two counts.
    pub fn verify_preview(&self, app: &mut WgpuApp) -> Result<(), String> {
        let (Some((entry, area)), Some(content)) = (self.preview, self.preview_content) else {
            return Err("no component is selected".into());
        };
        let id = entry.id;
        let fail = |why: &str| Err(format!("component `{id}`: {why}"));
        let viewport = app.scene().viewport;
        let Some(core) = app.core().cloned() else {
            return fail("the app has no retained tree");
        };
        let owners: Vec<(NodeId, f32)> = {
            let core = core.borrow();
            let tree = core.tree();
            let Some(content_node) = tree.get(content) else {
                return fail("its preview was removed from the tree");
            };
            // The typography document supplies its own heading.
            let heading = usize::from(id != "typography");
            let targets = content_node.children.get(heading..).unwrap_or_default();
            if targets.is_empty() {
                return fail("nothing is mounted in its preview");
            }
            let hidden = |node| tree.is_hidden_at_viewport(node, viewport.width);
            if hidden(area) || hidden(content) || targets.iter().all(|&node| hidden(node)) {
                return fail("it is hidden");
            }
            // The component's own nodes are its widgets: every node under
            // the mounted targets that is neither layout (`View`) nor a
            // standalone caption (`Text`). A widget's label is its child,
            // so it fades with it. A target with no widget at all is a text
            // document (typography): its text is the component, so the
            // targets themselves are its own nodes.
            let mut widgets = Vec::new();
            let mut stack = targets.to_vec();
            while let Some(node) = stack.pop() {
                let Some(data) = tree.get(node) else { continue };
                if !matches!(data.kind, NodeKind::View(_) | NodeKind::Text(_)) {
                    widgets.push(node);
                }
                stack.extend_from_slice(&data.children);
            }
            let own = if widgets.is_empty() {
                targets.to_vec()
            } else {
                widgets
            };
            own.into_iter()
                .filter(|&node| !hidden(node))
                .filter_map(|node| {
                    let own = tree.animated_transform(node)?;
                    Some((node, own.opacity))
                })
                .collect()
        };
        if owners.is_empty() {
            return fail("it is hidden");
        }
        if !app.scroll_area_ids().contains(&area) {
            return fail("its preview area was not laid out");
        }
        let Some((scope, shown)) = preview_draws(app.scene()) else {
            return fail("its preview area drew no clip scope");
        };
        let visible = Rect::new(Point::new(0.0, 0.0), viewport).intersect(scope);
        if visible.size.width <= 0.0 || visible.size.height <= 0.0 {
            return fail("its preview area is empty or outside the viewport");
        }
        let set = |opacity: &dyn Fn(f32) -> f32| {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            for &(node, original) in &owners {
                tree.set_opacity(node, opacity(original));
            }
        };
        set(&|_| 0.0);
        app.update_frame();
        let without = preview_draws(app.scene()).map_or(0, |(_, draws)| draws);
        set(&|original| original);
        app.update_frame();
        if shown <= without {
            return fail("it drew nothing visible in its preview area");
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
                .class("flex-1 h-0")
                .lower_to_tree(tree, self.body, &registry)?;
            // Leave room for all four keycaps beside the fixed sidebar at 360px.
            let class = match entry.id {
                // In a 240px stacked window the menu leaves 112px for both tracks and the title.
                "slider" => "flex flex-col px-4 py-1",
                "chart" => "flex flex-col gap-3 p-2",
                "kbd" | "input-group" => "flex flex-col gap-6 px-2 py-8",
                _ => "flex flex-col gap-6 p-8",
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
        let mut item = None;
        let mut toast_mount = None;
        let mounted = match entry.preview {
            Preview::Recipe(recipe) => {
                // Discarded controls may read the owner when the builder drops.
                let mut view = recipe();
                let mut core = core.borrow_mut();
                let registry = core.registry().clone();
                view.lower_to_tree(core.tree_mut(), content, &registry)
                    .map(|_| ())
                    .map_err(Into::into)
            }
            Preview::Item => crate::item::Preview::mount(&mut core.borrow_mut(), content)
                .map(|preview| item = Some(preview))
                .map_err(Into::into),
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

        let mut retired = mikui_runtime::tree::Retired::default();
        let mut core = core.borrow_mut();
        let mut scope = retired.scope(core.tree_mut());
        let tree = &mut *scope;
        if let Err(error) = mounted {
            tree.remove_node(preview);
            return Err(error);
        }
        // Item needs more room for its media, content and actions.
        if item.is_some() {
            tree.set_class(self.panes, "flex flex-col md:flex-row flex-1 h-0")?;
        } else if self.item.is_some() {
            tree.set_class(self.panes, PANES)?;
        }
        self.data_table = data_table;
        self.item = item;
        self.toast_mount = toast_mount;
        self.preview_content = Some(content);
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
        // Between sm and md, opening Item shortens the menu without a
        // window resize. Reveal the focused entry against the new clip.
        if self.item.is_some()
            && app.focused_node().is_some()
            && (BREAKPOINT_SM_PX..BREAKPOINT_MD_PX).contains(&app.scene().viewport.width)
        {
            drop(scope);
            drop(core);
            app.update_frame();
            crate::desktop::reveal_focus_after_resize(app);
        }
        Ok(true)
    }
}

/// The last top-level clip scope of `scene` (the preview; the sidebar's
/// scope comes before it) and how many visible draws it holds. A draw is
/// visible when its effective opacity and its own colour are not zero and
/// its placed bounds meet the active clip inside the viewport. Shadows,
/// backdrops and scope markers are not draws, and a primitive without
/// bounds never counts.
fn preview_draws(scene: &mikui_graphics::Scene) -> Option<(Rect, usize)> {
    let view = Rect::new(Point::new(0.0, 0.0), scene.viewport);
    let mut clips: Vec<Rect> = Vec::new();
    let mut opacity = vec![1.0f32];
    let mut scope: Option<Rect> = None;
    let mut drawn = 0usize;
    for primitive in &scene.primitives {
        let (bounds, alpha) = match primitive {
            Primitive::PushClip(rect)
            | Primitive::PushClipRounded(rect, _)
            | Primitive::PushSelectionPass(rect, _) => {
                let active = clips.last().copied().unwrap_or(view).intersect(*rect);
                if clips.is_empty() {
                    scope = Some(*rect);
                    drawn = 0;
                }
                clips.push(active);
                continue;
            }
            Primitive::PopClip => {
                clips.pop();
                continue;
            }
            Primitive::PushTransform(transform) => {
                let top = opacity.last().copied().unwrap_or(1.0);
                opacity.push(top * transform.opacity);
                continue;
            }
            Primitive::PopTransform => {
                if opacity.len() > 1 {
                    opacity.pop();
                }
                continue;
            }
            _ if clips.is_empty() => continue,
            Primitive::Quad(quad) => {
                let stroke = quad.stroke.map_or(0.0, |stroke| {
                    if stroke.width > 0.0 {
                        stroke.color.a
                    } else {
                        0.0
                    }
                });
                (Some(quad.rect), quad.fill.a.max(stroke))
            }
            Primitive::Text(text) => (Some(text.rect), text.style.color.a),
            Primitive::PositionedText { run, origin, color } => {
                // A loose box: the glyph pens widened by one em, from one em
                // above the run to its descent below the baseline.
                let em = run.font_size_px;
                let x = origin.x + run.origin_x_px;
                let y = origin.y + run.origin_y_px;
                let bottom = y + run.line_y_baseline_px + run.line_descent_px;
                let pens = run.glyphs.iter().map(|glyph| x + glyph.x_px);
                let rect = corners_rect(pens.flat_map(|pen| [[pen, y - em], [pen + em, bottom]]));
                (rect, color.a)
            }
            Primitive::Icon(icon) => (Some(icon.rect), icon.tint.a),
            Primitive::Image(image) => (Some(image.rect), 1.0),
            #[cfg(feature = "slug")]
            Primitive::SlugGlyph(glyph) => {
                let b = glyph.blob.bounds;
                let [x, y] = glyph.origin_px;
                let s = glyph.scale_px_per_unit;
                // Font units are y-up; the screen is y-down.
                let rect = corners_rect(
                    [
                        [x + b.x_min * s, y - b.y_max * s],
                        [x + b.x_max * s, y - b.y_min * s],
                    ]
                    .into_iter(),
                );
                (rect, glyph.color[3])
            }
            #[cfg(feature = "slug")]
            Primitive::VectorPath(path) => {
                let stroke = if path.stroke.is_some() {
                    path.stroke_color.a
                } else {
                    0.0
                };
                let fill = path.fill_color.map_or(0.0, |color| color.a);
                (vector_path_bounds(path), fill.max(stroke))
            }
            #[cfg(feature = "slug")]
            Primitive::VectorPathWithBorder {
                fill, border_color, ..
            } => {
                let alpha = fill.fill_color.map_or(0.0, |color| color.a);
                (vector_path_bounds(fill), alpha.max(border_color.a))
            }
            // Shadows and backdrops only decorate other draws, and layers
            // only group them.
            _ => continue,
        };
        let effective = opacity.last().copied().unwrap_or(1.0) * alpha;
        let clip = clips.last().copied().unwrap_or(view);
        let inside = bounds.is_some_and(|rect| {
            let shown = clip.intersect(rect);
            shown.size.width > 0.0 && shown.size.height > 0.0
        });
        if inside && effective > 1e-3 {
            drawn += 1;
        }
    }
    scope.map(|scope| (scope, drawn))
}

/// The axis-aligned box around `points`, or `None` if it is empty or not
/// finite.
fn corners_rect(points: impl Iterator<Item = [f32; 2]>) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for [x, y] in points {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let finite = [x0, y0, x1, y1].iter().all(|v| v.is_finite());
    (finite && x1 > x0 && y1 > y0).then(|| {
        Rect::new(
            Point::new(x0, y0),
            mikui_graphics::Size::new(x1 - x0, y1 - y0),
        )
    })
}

/// A placed vector path's screen box: its authored bounds mapped through
/// the path's own transform, then the placement (path units are y-up).
#[cfg(feature = "slug")]
fn vector_path_bounds(path: &mikui_graphics::PlacedVectorPath) -> Option<Rect> {
    let geometry = &path.path;
    let (min, max, t) = (geometry.bounds.min, geometry.bounds.max, geometry.transform);
    let [ox, oy] = path.origin_px;
    let s = path.scale_px_per_unit;
    // A stroke reaches half its width past the centreline.
    let pad = path
        .stroke
        .as_ref()
        .map_or(0.0, |stroke| stroke.width_px * 0.5);
    let corners = [
        [min.x, min.y],
        [max.x, min.y],
        [min.x, max.y],
        [max.x, max.y],
    ];
    corners_rect(corners.into_iter().flat_map(move |[x, y]| {
        let (x, y) = (t.a * x + t.c * y + t.tx, t.b * x + t.d * y + t.ty);
        [
            [ox + (x - pad) * s, oy - (y - pad) * s],
            [ox + (x + pad) * s, oy - (y + pad) * s],
        ]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::slider;
    use mikui_graphics::{pointer::hit_test, Point};
    use std::cell::Cell;
    use std::collections::HashSet;
    use std::rc::Rc;

    fn checked_app(id: &str) -> (WgpuApp, Catalogue) {
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        catalogue.select(&mut app, find(id).unwrap()).unwrap();
        app.set_surface_size(1280, 720, 1.0);
        assert!(app.update_frame());
        (app, catalogue)
    }

    fn with_tree(app: &WgpuApp, edit: impl FnOnce(&mut mikui_runtime::AppTree)) {
        edit(app.core().unwrap().borrow_mut().tree_mut());
    }

    #[test]
    fn every_catalogue_entry_passes_the_preview_check() {
        let ids: Vec<&str> = GROUPS
            .iter()
            .flat_map(|group| group.entries)
            .map(|entry| entry.id)
            .collect();
        assert_eq!(listing().matches("\n  ").count(), ids.len());
        assert!(!ids.is_empty());
        for id in ids {
            let (mut app, catalogue) = checked_app(id);
            if let Err(error) = catalogue.verify_preview(&mut app) {
                panic!("{error}");
            }
        }
    }

    #[test]
    fn preview_check_fails_when_the_target_is_hidden() {
        for id in ["button", "typography", "table"] {
            let hide = |tree: &mut mikui_runtime::AppTree, nodes: Vec<NodeId>| {
                for node in nodes {
                    tree.set_class(node, "hidden").unwrap();
                }
            };
            // The mounted component(s) only; the chrome and heading stay.
            let (mut app, catalogue) = checked_app(id);
            let content = catalogue.preview_content.unwrap();
            let skip = usize::from(id != "typography");
            let targets: Vec<NodeId> = app
                .core()
                .unwrap()
                .borrow()
                .tree()
                .get(content)
                .unwrap()
                .children[skip..]
                .to_vec();
            with_tree(&app, |tree| hide(tree, targets));
            assert!(app.update_frame());
            let error = catalogue.verify_preview(&mut app).unwrap_err();
            assert!(error.contains(id), "{error}");

            // The whole preview area.
            let (mut app, catalogue) = checked_app(id);
            let area = catalogue.preview.unwrap().1;
            with_tree(&app, |tree| hide(tree, vec![area]));
            assert!(app.update_frame());
            let error = catalogue.verify_preview(&mut app).unwrap_err();
            assert!(error.contains(id), "{error}");

            // The content column (heading included).
            let (mut app, catalogue) = checked_app(id);
            with_tree(&app, |tree| hide(tree, vec![content]));
            assert!(app.update_frame());
            let error = catalogue.verify_preview(&mut app).unwrap_err();
            assert!(error.contains(id), "{error}");
        }
    }

    #[test]
    fn preview_check_fails_when_the_target_is_removed_or_collapsed() {
        let (mut app, catalogue) = checked_app("button");
        let content = catalogue.preview_content.unwrap();
        let targets: Vec<NodeId> = app
            .core()
            .unwrap()
            .borrow()
            .tree()
            .get(content)
            .unwrap()
            .children[1..]
            .to_vec();
        with_tree(&app, |tree| {
            for node in targets {
                tree.remove_node(node);
            }
        });
        assert!(app.update_frame());
        let error = catalogue.verify_preview(&mut app).unwrap_err();
        assert!(error.contains("button"), "{error}");

        // A zero-height preview area still has chrome around it.
        let (mut app, catalogue) = checked_app("button");
        let area = catalogue.preview.unwrap().1;
        with_tree(&app, |tree| {
            tree.set_class(area, "flex-1 h-0 w-0").map(drop).unwrap()
        });
        assert!(app.update_frame());
        let error = catalogue.verify_preview(&mut app).unwrap_err();
        assert!(error.contains("button"), "{error}");
    }

    /// The nodes mounted in the preview, after the heading.
    fn mounted(app: &WgpuApp, catalogue: &Catalogue) -> Vec<NodeId> {
        let core = app.core().unwrap().borrow();
        let content = core.tree().get(catalogue.preview_content.unwrap()).unwrap();
        content.children[1..].to_vec()
    }

    #[test]
    fn preview_check_ignores_a_caption_beside_hidden_widgets() {
        let (app, catalogue) = checked_app("spinner");
        let mounted = mounted(&app, &catalogue);
        let (spinners, captions) = {
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            let mut spinners = Vec::new();
            let mut captions = Vec::new();
            let mut stack = mounted.clone();
            while let Some(node) = stack.pop() {
                let data = tree.get(node).unwrap();
                match data.kind {
                    NodeKind::View(_) => {}
                    NodeKind::Text(_) => captions.push(node),
                    _ => spinners.push(node),
                }
                stack.extend_from_slice(&data.children);
            }
            (spinners, captions)
        };
        assert_eq!(spinners.len(), 2);
        assert!(!captions.is_empty());
        // Hidden by class, or left in place at zero opacity: either way only
        // the caption draws.
        let hide = |tree: &mut mikui_runtime::AppTree, node| {
            tree.set_class(node, "hidden").map(drop).unwrap();
        };
        let fade = |tree: &mut mikui_runtime::AppTree, node| {
            assert!(tree.set_opacity(node, 0.0));
        };
        type Edit<'a> = &'a dyn Fn(&mut mikui_runtime::AppTree, NodeId);
        let edits: [(Edit, &str); 2] =
            [(&hide, "it is hidden"), (&fade, "it drew nothing visible")];
        for (edit, reason) in edits {
            let (mut app, catalogue) = checked_app("spinner");
            with_tree(&app, |tree| {
                for &node in &spinners {
                    edit(tree, node);
                }
            });
            assert!(app.update_frame());
            {
                // The wrapper and its caption stay on screen.
                let core = app.core().unwrap().borrow();
                let tree = core.tree();
                for node in mounted.iter().chain(&captions) {
                    assert!(!tree.is_hidden_at_viewport(*node, 1280.0));
                }
            }
            let error = catalogue.verify_preview(&mut app).unwrap_err();
            assert!(
                error.contains("spinner") && error.contains(reason),
                "{error}"
            );
        }
    }

    #[test]
    fn preview_check_fails_when_the_target_is_transparent() {
        let (mut app, catalogue) = checked_app("button");
        let mounted = mounted(&app, &catalogue);
        with_tree(&app, |tree| {
            for &node in &mounted {
                assert!(tree.set_opacity(node, 0.0));
            }
        });
        assert!(app.update_frame());
        let error = catalogue.verify_preview(&mut app).unwrap_err();
        assert!(
            error.contains("button") && error.contains("drew nothing visible"),
            "{error}"
        );
    }

    #[test]
    fn preview_check_fails_when_the_target_is_out_of_view() {
        let (mut app, catalogue) = checked_app("card");
        let mounted = mounted(&app, &catalogue);
        with_tree(&app, |tree| {
            for &node in &mounted {
                let class = format!("{} mt-200", tree.get(node).unwrap().class.raw());
                tree.set_class(node, class.trim()).unwrap();
            }
        });
        assert!(app.update_frame());
        let error = catalogue.verify_preview(&mut app).unwrap_err();
        assert!(
            error.contains("card") && error.contains("drew nothing visible"),
            "{error}"
        );
    }

    #[test]
    fn preview_check_leaves_the_component_as_it_found_it() {
        let (mut app, catalogue) = checked_app("button");
        let before = app.scene().clone();
        catalogue.verify_preview(&mut app).unwrap();
        assert_eq!(app.scene(), &before);
    }

    #[test]
    fn preview_check_names_the_component_when_nothing_is_selected() {
        let (core, catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(1280, 720, 1.0);
        assert!(app.update_frame());
        assert!(catalogue.verify_preview(&mut app).is_err());
    }

    #[test]
    fn switching_to_empty_retires_each_menubar_action() {
        use mikui_core::components::menubar::{self, MenubarSelection};

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        let mut stale = Vec::new();
        for _ in 0..3 {
            catalogue
                .select(&mut app, find("menubar").unwrap())
                .unwrap();
            assert!(app.update_frame());
            {
                let core = app.core().unwrap().borrow();
                let tree = core.tree();
                let bar = tree
                    .nodes()
                    .find(|node| {
                        matches!(&node.kind,
                            NodeKind::Custom { type_name, .. } if type_name == menubar::TYPE_NAME
                        )
                    })
                    .unwrap();
                for menu in [0, 1, 3] {
                    for item in 0..2 {
                        let action =
                            menubar::action(tree, bar.id, MenubarSelection { menu, item }).unwrap();
                        assert!(tree.actions().contains(action));
                        stale.push(action);
                    }
                }
            }
            catalogue.select(&mut app, find("empty").unwrap()).unwrap();
            assert!(app.update_frame());
            let core = app.core().unwrap().borrow();
            for &id in &stale {
                assert!(!core.tree().actions().fire(id).is_dirty());
                assert!(!core.tree().actions().contains(id));
            }
        }
    }

    #[test]
    fn short_window_scrolls_to_toast_independently_of_the_preview() {
        for id in ["table", "data-table", "empty"] {
            check_scrolled_selection(id, "toast");
        }
    }

    #[test]
    fn short_window_reaches_chart_from_the_grouped_sidebar() {
        check_scrolled_selection("table", "chart");
    }

    #[test]
    fn short_window_reaches_item_from_the_grouped_sidebar() {
        check_scrolled_selection("table", "item");
    }

    #[test]
    fn short_window_reaches_kbd_from_the_grouped_sidebar() {
        check_scrolled_selection("table", "kbd");
    }

    fn check_scrolled_selection(preview: &str, id: &str) {
        let entry = find(preview).unwrap();
        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(900, 240, 1.0);
        catalogue.select(&mut app, entry).unwrap();
        assert!(app.update_frame());

        let [sidebar, preview] = app.scroll_area_ids()[..] else {
            panic!("expected separate sidebar and preview scroll areas")
        };
        let button = catalogue
            .navigation
            .iter()
            .find(|(entry, _)| entry.id == id)
            .unwrap()
            .1;
        let button_rect = |app: &WgpuApp| {
            app.hit_test_entries()
                .iter()
                .find(|hit| hit.node == button)
                .map(|hit| hit.rect)
        };
        assert!(button_rect(&app).is_none());
        assert!(app.scroll_area_by(sidebar, 10_000.0));
        // Earlier groups can be partly above the viewport at the end of
        // the list. Keyboard focus must reveal the whole target again.
        assert!(app.focus_node(button));
        assert!(app.update_frame());
        let rect = button_rect(&app).unwrap();
        assert!(rect.origin.y >= 0.0 && rect.origin.y + rect.size.height <= 240.0);
        assert!(!app.scroll_area_by(preview, -40.0));
        assert!(app.scroll_area_by(preview, 40.0), "{}", entry.id);
        assert_eq!(button_rect(&app), Some(rect));

        let hit = hit_test(app.hit_test_entries(), rect.center()).unwrap();
        app.core()
            .unwrap()
            .borrow()
            .tree()
            .actions()
            .fire(hit.action.unwrap());
        let Event::Select(next) = selection.take().unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(next.id, id);
        assert!(catalogue.select(&mut app, next).unwrap());
        assert!(app.update_frame());
        assert_eq!(button_rect(&app), Some(rect));
    }

    #[test]
    fn switching_preview_layouts_keeps_sidebar_focus_visible() {
        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        // Button Group, Hover Card, Field, Input Group and Empty fit beside the menu here, but Item stacks below it.
        app.set_surface_size(640, 240, 1.);
        catalogue
            .select(&mut app, find("button-group").unwrap())
            .unwrap();
        assert!(app.update_frame());
        for id in [
            "item",
            "popover",
            "item",
            "hover-card",
            "item",
            "field",
            "item",
            "button-group",
            "item",
            "empty",
            "item",
            "native-select",
            "spinner",
            "native-select",
            "input-group",
            "field",
            "input-group",
            "empty",
            "input-group",
            "typography",
            "input-group",
            "item",
            "native-select",
            "button-group",
        ] {
            let &(entry, button) = catalogue
                .navigation
                .iter()
                .find(|(entry, _)| entry.id == id)
                .unwrap();
            assert!(app.focus_node(button));
            assert!(app.update_frame());
            mikui_runtime::interact::press(
                app.core().unwrap().borrow().tree(),
                mikui_runtime::interact::Selector::Label(entry.label),
            )
            .unwrap();
            let Event::Select(next) = selection.take().unwrap() else {
                panic!("expected selection")
            };
            assert_eq!(next.id, id);
            assert!(catalogue.select(&mut app, next).unwrap());
            app.update_frame();
            assert_eq!(app.focused_node(), Some(button));
            let hit = app
                .hit_test_entries()
                .iter()
                .find(|hit| hit.node == button)
                .expect("focused sidebar button");
            let clip = hit.clip_rect.unwrap();
            // Only Item confines the sidebar to the top h-32 panel.
            assert_eq!(clip.height_end() <= 128., id == "item");
            assert!(
                hit.rect.origin.y >= clip.origin.y && hit.rect.height_end() <= clip.height_end()
            );
        }
    }

    #[test]
    fn switching_between_context_menu_and_item_retires_the_old_commands() {
        use mikui_core::components::context_menu;

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        let core = Rc::clone(app.core().unwrap());
        for _ in 0..2 {
            catalogue
                .select(&mut app, find("context-menu").unwrap())
                .unwrap();
            assert!(app.update_frame());
            let (id, commands) = {
                let core = core.borrow();
                let tree = core.tree();
                let trigger = tree
                    .nodes()
                    .find(|node| context_menu::enabled(tree, node.id))
                    .unwrap();
                let commands = context_menu::item_ids(tree, trigger.id)
                    .iter()
                    .filter_map(|&id| {
                        let NodeKind::Button(props) = &tree.get(id)?.kind else {
                            return None;
                        };
                        props.on_press
                    })
                    .collect::<Vec<_>>();
                assert_eq!(commands.len(), 2);
                assert!(commands.iter().all(|&id| tree.actions().contains(id)));
                (trigger.id, commands)
            };
            assert!(app.focus_node(id));
            catalogue.select(&mut app, find("item").unwrap()).unwrap();
            assert!(app.update_frame());
            assert_ne!(app.focused_node(), Some(id));
            let core = core.borrow();
            assert!(core.tree().get(id).is_none());
            assert!(commands
                .iter()
                .all(|&id| !core.tree().actions().contains(id)));
        }
    }

    #[test]
    fn empty_focus_ring_follows_tab_after_switching_previews() {
        use mikui_graphics::Primitive;

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(1280, 720, 1.0);
        for id in ["native-select", "spinner", "empty"] {
            catalogue.select(&mut app, find(id).unwrap()).unwrap();
            assert!(app.update_frame());
        }

        let core = Rc::clone(app.core().unwrap());
        let actions = ["New project", "Import"].map(|label| {
            core.borrow()
                .tree()
                .nodes()
                .find(|node| matches!(&node.kind, NodeKind::Button(b) if b.label == label))
                .unwrap()
                .id
        });
        let hit = |app: &WgpuApp, id| {
            let entry = app
                .hit_test_entries()
                .iter()
                .find(|h| h.node == id)
                .unwrap();
            (entry.rect, entry.action.unwrap())
        };
        let check = |app: &WgpuApp, focused| {
            assert_eq!(app.focused_node(), Some(focused));
            for id in actions {
                let (rect, _) = hit(app, id);
                // The focus stroke surrounds the button's own chrome.
                let ring = app.scene().primitives.iter().any(|p| {
                    let Primitive::Quad(quad) = p else {
                        return false;
                    };
                    quad.stroke.as_ref().is_some_and(|s| {
                        s.width > 0.0 && s.color.a > 0.0 && quad.rect == rect.expand(s.width)
                    })
                });
                assert_eq!(ring, id == focused, "focus ring on {id:?}");
            }
        };
        assert!(app.focus_node(catalogue.preview.unwrap().1));
        assert!(app.update_frame());
        for id in actions {
            assert!(app.apply_tab_press(false));
            assert!(app.update_frame());
            check(&app, id);
            let (_, action) = hit(&app, id);
            assert!(core.borrow().tree().actions().fire(action).is_dirty());
        }
        for width in [360, 320] {
            app.set_surface_size(width, 720, 1.0);
            assert!(app.update_frame());
            crate::desktop::reveal_focus_after_resize(&mut app);
            check(&app, actions[1]);
        }
        assert!(app.apply_tab_press(true));
        assert!(app.update_frame());
        check(&app, actions[0]);
    }

    #[test]
    fn select_callbacks_are_reclaimed_on_failed_and_replaced_previews() {
        use mikui_core::components::{Component, Select, SelectOption};

        struct Unregistered;
        impl Component for Unregistered {}

        fn recipe() -> View {
            View::new().child(
                Select::native("Fruit")
                    .item(SelectOption::new("apple", "Apple"))
                    .item(SelectOption::new("plum", "Plum"))
                    .on_value_change(|_| {}),
            )
        }
        static VALID: Entry = Entry {
            id: "valid",
            label: "Valid",
            preview: Preview::Recipe(recipe),
        };
        // Unknown CSS utilities are tolerated. An unregistered sibling
        // produces a ClassParseError after the Select has been lowered.
        static FAILED: Entry = Entry {
            id: "failed",
            label: "Failed",
            preview: Preview::Recipe(|| recipe().child(Unregistered)),
        };

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
        let core = Rc::clone(app.core().unwrap());
        let initial_slots = core.borrow().tree().actions().len();
        for _ in 0..5 {
            catalogue.select(&mut app, &VALID).unwrap();
            let action = {
                let mut core = core.borrow_mut();
                let tree = core.tree_mut();
                let id = tree
                    .nodes()
                    .find_map(|node| match &node.kind {
                        NodeKind::Custom { type_name, .. } if type_name == "select" => {
                            Some(node.id)
                        }
                        _ => None,
                    })
                    .unwrap();
                mikui_core::components::select::select(tree, id, 1).unwrap()
            };
            let error = catalogue.select(&mut app, &FAILED).unwrap_err();
            assert!(error.is::<ClassParseError>());
            assert!(core.borrow().tree().actions().fire(action).is_dirty());
            catalogue
                .select(&mut app, find("progress").unwrap())
                .unwrap();
            assert!(!core.borrow().tree().actions().contains(action));
            // len counts allocated slots, including those available for reuse.
            assert_eq!(core.borrow().tree().actions().len(), initial_slots + 4);
        }
    }

    #[test]
    fn replacing_empty_releases_actions_after_removing_the_preview() {
        struct Probe(Box<dyn Fn()>);
        impl Drop for Probe {
            fn drop(&mut self) {
                (self.0)();
            }
        }

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        catalogue.select(&mut app, find("empty").unwrap()).unwrap();
        let (_, preview) = catalogue.preview.unwrap();
        let owner = app.core().unwrap();
        let dropped = Rc::new(Cell::new(0));
        let probe = {
            let owner = Rc::downgrade(owner);
            let dropped = dropped.clone();
            Probe(Box::new(move || {
                assert!(owner
                    .upgrade()
                    .unwrap()
                    .borrow()
                    .tree()
                    .get(preview)
                    .is_none());
                dropped.set(dropped.get() + 1);
            }))
        };
        let registry = owner.borrow().registry().clone();
        Button::new("Discard")
            .on_press(move || {
                let _keep = &probe;
            })
            .lower_to_tree(owner.borrow_mut().tree_mut(), preview, &registry)
            .unwrap();
        assert_eq!(dropped.get(), 0);
        catalogue
            .select(&mut app, find("menubar").unwrap())
            .unwrap();
        assert_eq!(dropped.get(), 1);
    }

    #[test]
    fn sidebar_switch_from_combobox_to_kbd_removes_the_editor() {
        use mikui_runtime::interact::{press, Selector};

        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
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
    fn toggle_previews_fit_below_and_beside_the_menu() {
        use mikui_runtime::{access_semantics, AccessRole};
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        for (route, count) in [("toggle", 2), ("toggle-group", 6)] {
            catalogue.select(&mut app, find(route).unwrap()).unwrap();
            for (width, left, top) in [(360, 0.0, 128.0), (1024, 224.0, 0.0)] {
                app.set_surface_size(width, 480, 1.0);
                assert!(app.update_frame());
                let core = app.core().unwrap().borrow();
                let hits = app
                    .hit_test_entries()
                    .iter()
                    .filter(|hit| {
                        let info = access_semantics(core.tree().get(hit.node).unwrap());
                        if !matches!(
                            info.role,
                            AccessRole::ToggleButton(_) | AccessRole::Radio(_)
                        ) {
                            return false;
                        }
                        assert!(info.name.is_some());
                        assert_eq!(hit.disabled, info.disabled);
                        assert!(
                            hit.rect.origin.x >= left
                                && hit.rect.origin.y >= top
                                && hit.rect.width_end() <= width as f32
                                && hit.rect.height_end() <= 480.0,
                            "{:?}",
                            hit.rect
                        );
                        true
                    })
                    .collect::<Vec<_>>();
                assert_eq!(hits.len(), count);
                assert_eq!(hits.iter().filter(|hit| hit.disabled).count(), 1);
            }
        }
    }

    #[test]
    fn avatar_preview_paints_one_image_and_one_passive_fallback() {
        use mikui_graphics::Primitive;

        check_scrolled_selection("table", "avatar");
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        catalogue.select(&mut app, find("avatar").unwrap()).unwrap();
        for (width, height) in [(320, 480), (900, 240)] {
            app.set_surface_size(width, height, 1.0);
            assert!(app.update_frame());
            let mut images = 0;
            let mut initials = 0;
            for primitive in &app.scene().primitives {
                let rect = match primitive {
                    Primitive::Image(image) => {
                        images += 1;
                        image.rect
                    }
                    Primitive::Text(text) if text.content == "CN" || text.content == "JD" => {
                        assert_eq!(text.content, "JD");
                        initials += 1;
                        text.rect
                    }
                    _ => continue,
                };
                assert!(rect.size.width > 0.0 && rect.size.height > 0.0);
                assert!(
                    rect.origin.x >= 0.0 && rect.width_end() <= width as f32,
                    "{rect:?}"
                );
                assert!(
                    rect.origin.y >= 0.0 && rect.height_end() <= height as f32,
                    "{rect:?}"
                );
            }
            assert_eq!((images, initials), (1, 1));
            let nodes: Vec<_> = app
                .core()
                .unwrap()
                .borrow()
                .tree()
                .nodes()
                .filter(|node| {
                    matches!(
                        mikui_runtime::access_semantics(node).name.as_deref(),
                        Some("CN" | "JD")
                    )
                })
                .map(|node| node.id)
                .collect();
            assert_eq!(nodes.len(), 2);
            for id in nodes {
                assert!(!app.hit_test_entries().iter().any(|hit| hit.node == id));
                assert!(!app.focus_node(id));
            }
        }
    }

    #[test]
    fn kbd_preview_keeps_all_legends_in_view_and_out_of_focus_order() {
        use mikui_graphics::{Primitive, TextAlign};
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        catalogue.select(&mut app, find("kbd").unwrap()).unwrap();

        for (width, height) in [(360, 600), (1024, 600), (320, 480), (900, 240)] {
            app.set_surface_size(width, height, 1.0);
            assert!(app.update_frame());
            let menu = app
                .hit_test_entries()
                .iter()
                .find(|hit| hit.node == catalogue.navigation[0].1)
                .unwrap()
                .clip_rect
                .expect("navigation clip");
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
                    rect.origin.x >= 0.0
                        && rect.origin.y >= 0.0
                        && rect.width_end() <= width as f32
                        && rect.height_end() <= height as f32
                        && if width < 640 {
                            rect.origin.y >= menu.height_end()
                        } else {
                            rect.origin.x >= menu.width_end()
                        },
                    "{text:?} outside preview at {width}×{height}, menu {menu:?}"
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
    fn native_select_is_a_separate_inputs_preview_with_two_enabled_triggers() {
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
        let entry = find("native-select").unwrap();
        assert!(listing().contains("  select\n  native-select\n"));
        assert!(catalogue.select(&mut app, entry).unwrap());
        assert!(app.update_frame());
        let core = app.core().unwrap().borrow();
        let hits: Vec<_> = app.hit_test_entries().iter().filter(|hit| {
            matches!(&core.tree().get(hit.node).unwrap().kind, NodeKind::Custom { type_name, props } if type_name == "select" && props["option_meta"].is_array())
        }).collect();
        assert_eq!(hits.iter().filter(|h| !h.disabled).count(), 2);
        assert_eq!(hits[0].rect.size.height, 32.0);
        assert_eq!(hits[1].rect.size.height, 28.0);
    }

    #[test]
    fn typography_paints_the_accessible_outline_and_scrolls_to_the_last_sample() {
        use mikui_a11y::{
            compute_accessibility_tree,
            native::{HostActions, NativeProjection},
        };
        use mikui_graphics::{FontWeight, Primitive};
        use mikui_runtime::AccessRole;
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
    fn direction_preview_mirrors_hits_without_changing_focus_or_callbacks() {
        use mikui_core::layout::Direction;
        use mikui_graphics::{Primitive, TextAlign};
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(1000, 800, 1.0);
        catalogue
            .select(&mut app, find("direction").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let core = Rc::clone(app.core().unwrap());
        let controls = |app: &WgpuApp| {
            let core = core.borrow();
            let mut seen = HashSet::new();
            app.hit_test_entries()
                .iter()
                .filter(|hit| seen.insert(hit.node))
                .filter_map(|hit| {
                    let NodeKind::Button(button) = &core.tree().get(hit.node)?.kind else {
                        return None;
                    };
                    matches!(button.label.as_str(), "Edit order" | "Confirm").then_some((
                        hit.node,
                        hit.action,
                        hit.rect.center(),
                    ))
                })
                .collect::<Vec<_>>()
        };
        let before = controls(&app);
        let [edit, confirm, rtl_edit, rtl_confirm] = before[..] else {
            panic!("two action rows")
        };
        assert!(edit.2.x < confirm.2.x && rtl_edit.2.x > rtl_confirm.2.x);
        assert!(rtl_edit.1.is_some() && rtl_edit.1 != rtl_confirm.1);
        let hit = hit_test(app.hit_test_entries(), rtl_edit.2).unwrap();
        assert_eq!((hit.node, hit.action), (rtl_edit.0, rtl_edit.1));
        let heading = |app: &WgpuApp| {
            app.scene().primitives.iter().find_map(|p| match p {
                Primitive::Text(t) if t.content.contains("طلب") => Some(t.style.align),
                _ => None,
            })
        };
        assert_eq!(heading(&app), Some(TextAlign::End));
        assert!(app.focus_node(rtl_edit.0));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node(), Some(rtl_confirm.0));
        assert!(app.apply_tab_press(true));
        {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let row = tree.get(rtl_edit.0).unwrap().parent.unwrap();
            let scope = tree.get(row).unwrap().parent.unwrap();
            assert!(tree.set_direction(scope, Some(Direction::Ltr)));
        }
        assert!(app.update_frame());
        assert_eq!(heading(&app), Some(TextAlign::Start));
        assert_eq!(app.focused_node(), Some(rtl_edit.0));
        let after = controls(&app);
        assert!(after[2].2.x < after[3].2.x);
        for (i, (node, action, point)) in after.iter().enumerate() {
            assert_eq!((*node, *action), (before[i].0, before[i].1));
            assert_eq!(
                hit_test(app.hit_test_entries(), *point).unwrap().node,
                *node
            );
        }
    }

    fn select_from_sidebar(id: &str) -> WgpuApp {
        let selection = Rc::new(Cell::new(None));
        let selected_by_button = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |entry| {
            selected_by_button.set(Some(entry));
        })
        .unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
        catalogue.select(&mut app, find("button").unwrap()).unwrap();
        assert!(app.update_frame());

        let button = catalogue
            .navigation
            .iter()
            .find(|(entry, _)| entry.id == id)
            .unwrap()
            .1;
        // Later entries may start below the fold. Use the hit list after
        // focus has scrolled the button into view.
        assert!(app.focus_node(button));
        assert!(app.update_frame());
        let hits = app.hit_test_entries();
        let nav_rect = hits.iter().find(|hit| hit.node == button).unwrap().rect;
        assert!(nav_rect.origin.y >= 0.0 && nav_rect.height_end() <= app.scene().viewport.height);
        assert!(hits
            .iter()
            .any(|hit| hit.action.is_some() && hit.rect.origin.x > nav_rect.width_end()));
        let hit = hit_test(hits, nav_rect.center()).unwrap();
        assert_eq!(hit.node, button);

        let core = Rc::clone(app.core().unwrap());
        core.borrow().tree().actions().fire(hit.action.unwrap());
        let (_, previous) = catalogue.preview.unwrap();
        let Event::Select(next) = selection.take().unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(next.id, id);
        assert!(catalogue.select(&mut app, next).unwrap());
        assert!(core.borrow().tree().get(previous).is_none());
        assert!(app.update_frame());
        app
    }

    #[test]
    fn sidebar_hit_selects_input_group() {
        use mikui_core::components::input_group::{addon_target, is_group};

        let app = select_from_sidebar("input-group");
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        assert_eq!(tree.nodes().filter(|node| is_group(node)).count(), 4);
        let prefix = tree
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(t) if t.content == "https://"))
            .unwrap();
        let editor = addon_target(tree, prefix).unwrap();
        assert!(matches!(&tree.get(editor).unwrap().kind,
            NodeKind::TextField(field) if field.id.as_deref() == Some("project-name")));
        for id in [prefix.id, editor] {
            assert!(app.hit_test_entries().iter().any(|hit| hit.node == id));
        }
    }

    #[test]
    fn short_sidebar_reaches_the_first_control_after_switching_previews() {
        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        let core = Rc::clone(app.core().unwrap());
        app.set_surface_size(390, 240, 1.0);
        catalogue.select(&mut app, find("button").unwrap()).unwrap();
        assert!(app.update_frame());

        for id in [
            "input-group",
            "button-group",
            "input-group",
            "item",
            "input-group",
            "combobox",
            "input-group",
            "kbd",
            "input-group",
            "spinner",
            "input-group",
            "empty",
            "input-group",
            "typography",
            "input-group",
        ] {
            let (_, button) = catalogue
                .navigation
                .iter()
                .find(|(entry, _)| entry.id == id)
                .unwrap();
            // Moving focus must scroll the sidebar far enough to click the entry.
            assert!(app.focus_node(*button));
            assert!(app.update_frame());
            let hits = app.hit_test_entries();
            let rect = hits.iter().find(|hit| hit.node == *button).unwrap().rect;
            assert!(rect.origin.y >= 0.0 && rect.height_end() <= 240.0);
            let hit = hit_test(hits, rect.center()).unwrap();
            assert_eq!(hit.node, *button);
            core.borrow().tree().actions().fire(hit.action.unwrap());
            let Event::Select(next) = selection.take().unwrap() else {
                panic!("expected selection")
            };
            assert_eq!(next.id, id);
            assert!(catalogue.select(&mut app, next).unwrap());
            assert!(app.update_frame());

            let preview = catalogue.preview.unwrap().1;
            assert!(app.focus_node(preview));
            assert!(app.apply_tab_press(false));
            let core = core.borrow();
            let field = core.tree().focused_text_field();
            if matches!(id, "kbd" | "spinner" | "typography") {
                assert_eq!(field, None);
                // Static previews have no controls, so Tab wraps to the sidebar.
                assert_eq!(app.focused_node(), Some(app.scroll_area_ids()[0]));
            } else if matches!(id, "button-group" | "item" | "empty") {
                assert_eq!(field, None);
                let first = match id {
                    "item" => "Open",
                    "empty" => "New project",
                    _ => "Undo",
                };
                assert!(
                    matches!(&core.tree().get(app.focused_node().unwrap()).unwrap().kind,
                    NodeKind::Button(props) if props.label == first)
                );
            } else if id == "combobox" {
                assert!(matches!(&core.tree().get(field.unwrap()).unwrap().kind,
                    NodeKind::TextField(props) if props.value == "Yew"));
            } else {
                assert!(matches!(&core.tree().get(field.unwrap()).unwrap().kind,
                    NodeKind::TextField(props) if props.id.as_deref() == Some("project-name")));
            }
        }
    }

    #[test]
    fn input_group_controls_fit_the_visible_preview() {
        use mikui_core::components::input_group::slot_parent;
        use mikui_graphics::Rect;

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        catalogue
            .select(&mut app, find("input-group").unwrap())
            .unwrap();
        let project = app.core().unwrap().borrow().tree().nodes().find(|node| {
            matches!(&node.kind, NodeKind::TextField(field) if field.id.as_deref() == Some("project-name"))
        }).unwrap().id;
        for width in [390, 640, 320, 1024, 360] {
            if width == 360 {
                let value = "long project name ".repeat(10);
                app.core()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .set_text_field_value(project, &value, value.len(), None);
            }
            app.set_surface_size(width, 800, 1.0);
            assert!(app.update_frame());
            let viewport = Rect::new(Point::new(0.0, 0.0), app.scene().viewport);
            assert_eq!(viewport.size.width, width as f32);
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            let hits = app.hit_test_entries();
            let mut actions = Vec::new();
            let mut editors = 0;
            for node in tree.nodes().filter(|n| slot_parent(tree, n).is_some()) {
                if matches!(node.kind, NodeKind::View(_)) {
                    continue;
                }
                let hit = hits.iter().find(|h| h.node == node.id).unwrap();
                let clip = viewport.intersect(hit.clip_rect.unwrap());
                let rect = hit.rect;
                assert!(rect.size.width > 0.0 && rect.size.height > 0.0);
                assert!(rect.origin.x >= clip.origin.x && rect.origin.y >= clip.origin.y);
                assert!(
                    rect.width_end() <= clip.width_end(),
                    "{width}: {rect:?} outside {clip:?}"
                );
                assert!(rect.height_end() <= clip.height_end());
                if !hit.disabled {
                    let click = hit_test(hits, rect.center()).unwrap();
                    assert_eq!(click.node, node.id);
                    if let NodeKind::Button(button) = &node.kind {
                        tree.actions().fire(click.action.unwrap());
                        actions.push(button.label.as_str());
                    } else if matches!(node.kind, NodeKind::TextField(_) | NodeKind::Custom { .. })
                    {
                        assert!(rect.size.width >= 64.0);
                        if matches!(node.kind, NodeKind::Custom { .. }) && width >= 640 {
                            assert!(rect.size.width >= 240.0);
                        }
                        editors += 1;
                    }
                }
            }
            assert_eq!(editors, 3);
            assert_eq!(actions, ["Check", "Send", "Go"]);
        }
    }

    #[test]
    fn narrow_input_group_keeps_the_caret_in_view_until_progress_replaces_it() {
        use mikui_graphics::Primitive;

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(390, 800, 1.0);
        catalogue
            .select(&mut app, find("input-group").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let core = Rc::clone(app.core().unwrap());
        assert!(app.focus_node(catalogue.preview.unwrap().1));
        assert!(app.apply_tab_press(false));
        let field = core.borrow().tree().focused_text_field().unwrap();
        let value = "café".repeat(20);
        assert!(core.borrow_mut().tree_mut().set_text_field_value(
            field,
            &value,
            value.len(),
            None
        ));
        assert!(app.update_frame());
        let hit = app
            .hit_test_entries()
            .iter()
            .find(|hit| hit.node == field)
            .unwrap();
        let visible = hit.rect.intersect(hit.clip_rect.unwrap());
        assert!(app.scene().primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Quad(q)
                if q.rect.size.width == 1.0 && q.rect.size.height > 0.0
                    && visible.intersect(q.rect) == q.rect)
        }));

        catalogue
            .select(&mut app, find("progress").unwrap())
            .unwrap();
        assert!(app.update_frame());
        assert_eq!(core.borrow().tree().focused_text_field(), None);
        assert!(!app.focus_node(field));
        // The preview scroll area is the last stop. Its status bars are inert.
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node(), Some(catalogue.preview.unwrap().1));
    }

    #[test]
    fn tab_reaches_only_live_actions_when_switching_input_group_and_data_table() {
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        let core = Rc::clone(app.core().unwrap());
        let tab = |app: &mut WgpuApp, reverse| {
            assert!(app.apply_tab_press(reverse));
            app.update_frame();
            app.focused_node().unwrap()
        };
        let button = |id, label: &str| {
            let core = core.borrow();
            assert!(matches!(&core.tree().get(id).unwrap().kind,
                NodeKind::Button(b) if b.label == label));
        };

        app.set_surface_size(390, 800, 1.0);
        catalogue
            .select(&mut app, find("input-group").unwrap())
            .unwrap();
        assert!(app.update_frame());
        // Reverse Tab skips the disabled group and enters at the last live
        // action, then walks back through the short textarea to Send.
        let go = tab(&mut app, true);
        button(go, "Go");
        let short = tab(&mut app, true);
        assert_eq!(core.borrow().tree().focused_text_field(), Some(short));
        let send = tab(&mut app, true);
        button(send, "Send");
        let area = tab(&mut app, true);
        assert_eq!(core.borrow().tree().focused_text_field(), Some(area));
        let check = tab(&mut app, true);
        button(check, "Check");
        let field = tab(&mut app, true);
        assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
        assert_eq!(tab(&mut app, false), check);

        app.set_surface_size(1024, 800, 1.0);
        catalogue
            .select(&mut app, find("data-table").unwrap())
            .unwrap();
        catalogue.sync(&mut app).unwrap();
        assert!(app.update_frame());
        for id in [field, check, area, send, short, go] {
            assert!(core.borrow().tree().get(id).is_none());
            assert!(!app.focus_node(id));
        }
        button(tab(&mut app, true), "Next >");
    }

    #[test]
    fn sidebar_hit_selects_resizable() {
        let app = select_from_sidebar("resizable");
        assert!(app
            .hit_test_entries()
            .iter()
            .any(|hit| { app.resizable_sizes(hit.node) == Some([40.0, 60.0]) }));
    }

    #[test]
    fn narrow_preview_switch_reveals_focus_and_retires_actions() {
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(360, 240, 1.0);
        catalogue.select(&mut app, find("button").unwrap()).unwrap();
        assert!(app.update_frame());
        let core = Rc::clone(app.core().unwrap());
        let mut previous = None;
        for (id, first) in [
            ("popover", "Open popover"),
            ("empty", "New project"),
            ("popover", "Open popover"),
            ("item", "Open"),
            ("popover", "Open popover"),
            ("button-group", "Undo"),
            ("popover", "Open popover"),
        ] {
            let &(entry, button) = catalogue
                .navigation
                .iter()
                .find(|(entry, _)| entry.id == id)
                .unwrap();
            assert!(app.focus_node(button));
            assert!(app.update_frame());
            assert!(catalogue.select(&mut app, entry).unwrap());
            assert!(app.update_frame());
            assert_eq!(app.focused_node(), Some(button));
            if let Some((old, action)) = previous {
                assert!(!app.focus_node(old));
                assert!(!core.borrow().tree().actions().contains(action));
            }

            // Tab from the last sidebar entry through the preview scroll area.
            assert!(app.focus_node(catalogue.navigation.last().unwrap().1));
            assert!(app.update_frame());
            for _ in 0..2 {
                assert!(app.apply_tab_press(false));
                assert!(app.update_frame());
            }
            let focused = app.focused_node().unwrap();
            assert!(matches!(&core.borrow().tree().get(focused).unwrap().kind,
                NodeKind::Button(props) if props.label == first));
            let hits = app.hit_test_entries();
            let hit = hits.iter().find(|hit| hit.node == focused).unwrap();
            let rect = hit.rect;
            assert!(rect.origin.y >= 128.0 && rect.height_end() <= 240.0);
            assert_eq!(hit_test(hits, rect.center()).unwrap().node, focused);
            previous = Some((focused, hit.action.unwrap()));
        }
    }

    #[test]
    fn grouped_slider_keeps_both_tracks_inside_the_narrow_preview() {
        use mikui_runtime::interact::{press, Selector};
        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(360, 240, 1.0);
        catalogue.select(&mut app, find("button").unwrap()).unwrap();
        assert!(app.update_frame());
        press(
            app.core().unwrap().borrow().tree(),
            Selector::Label("Slider"),
        )
        .unwrap();
        let Event::Select(next) = selection.take().unwrap() else {
            panic!("expected selection")
        };
        assert_eq!(next.id, "slider");
        catalogue.select(&mut app, next).unwrap();
        assert!(app.update_frame());
        for width in [360, 640, 320, 900] {
            if width != 360 {
                app.set_surface_size(width, 240, 1.0);
                assert!(app.update_frame());
            }
            assert!(app.focus_node(catalogue.preview.unwrap().1));
            // Each thumb is its own target, on its Slider's control.
            let targets = |part| -> Vec<_> {
                let core = app.core().unwrap().borrow();
                app.hit_test_entries()
                    .iter()
                    .filter(|hit| slider::part(core.tree(), hit.node) == Some(part))
                    .cloned()
                    .collect()
            };
            let controls = targets(slider::SliderPart::Control);
            // A disabled Slider's track takes no press.
            assert_eq!(controls.len(), 1, "{width}: {controls:?}");
            for hit in &controls {
                let clip = hit.clip_rect.expect("preview clip");
                assert_eq!(hit.rect.intersect(clip), hit.rect, "{width}: {hit:?}");
                assert!(hit.rect.size.width > 90.0, "{width}: {hit:?}");
            }
            let sliders = targets(slider::SliderPart::Thumb);
            assert_eq!(sliders.len(), 2, "{width}: {sliders:?}");
            for (index, hit) in sliders.iter().enumerate() {
                let rect = hit.rect;
                let clip = hit.clip_rect.expect("preview clip");
                let seen = rect.intersect(clip).size;
                assert!(
                    (seen.width - rect.size.width).abs() < 0.01
                        && (seen.height - rect.size.height).abs() < 0.01,
                    "{width}: {hit:?}"
                );
                assert!(rect.origin.x > 0.0 && rect.width_end() < width as f32);
                if width < 640 {
                    assert!(rect.origin.y >= 128.0);
                } else {
                    assert!(rect.origin.x > 224.0);
                }
                assert!(rect.height_end() < 240.0, "{width}: {hit:?}");
                assert_eq!(hit.disabled, index == 1);
                assert_eq!(
                    hit_test(app.hit_test_entries(), rect.center()).map(|h| h.node),
                    (!hit.disabled).then_some(hit.node)
                );
                assert_eq!(app.focus_node(hit.node), !hit.disabled);
            }
            assert_eq!(app.focused_node(), Some(sliders[0].node));
        }
        catalogue.select(&mut app, find("kbd").unwrap()).unwrap();
        assert!(app.update_frame());
        assert_eq!(app.focused_node(), None);
    }

    #[test]
    fn conversation_focus_reveals_both_controls_and_replacing_the_preview_retires_them() {
        for width in [520, 720] {
            check_conversation_focus(width);
        }
    }

    fn check_conversation_focus(width: u32) {
        use mikui_runtime::conversation::ConversationSlot;
        use mikui_runtime::interact::{press, Selector};
        let event = Rc::new(Cell::new(None));
        let sent = event.clone();
        let (core, mut catalogue) = Catalogue::build(move |e| sent.set(Some(e))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(width, 200, 1.0);
        let core = app.core().unwrap().clone();
        catalogue
            .select(&mut app, find("combobox").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let [_, preview] = app.scroll_area_ids()[..] else {
            panic!()
        };
        assert!(app.focus_node(preview));
        assert!(app.apply_tab_press(false));
        let editor = app.focused_node().unwrap();
        assert!(matches!(
            core.borrow().tree().get(editor).unwrap().kind,
            NodeKind::TextField(_)
        ));

        press(core.borrow().tree(), Selector::Label("Conversation")).unwrap();
        let Event::Select(next) = event.take().unwrap() else {
            panic!()
        };
        assert_eq!(next.id, "conversation");
        catalogue.select(&mut app, next).unwrap();
        assert!(app.update_frame());
        assert!(!app.focus_node(editor));
        assert!(!app.hit_test_entries().iter().any(|h| h.node == editor));
        let actions: Vec<_> = core
            .borrow()
            .tree()
            .nodes()
            .filter_map(|n| {
                let NodeKind::Button(b) = &n.kind else {
                    return None;
                };
                if !matches!(
                    n.class.conversation(),
                    Some(ConversationSlot::AttachmentAction | ConversationSlot::AttachmentTrigger)
                ) || b.disabled
                {
                    return None;
                }
                Some((n.id, b.on_press.unwrap()))
            })
            .collect();
        assert_eq!(actions.len(), 2);
        let [_, preview] = app.scroll_area_ids()[..] else {
            panic!()
        };
        assert!(app.focus_node(preview));
        for (shift, (id, action)) in [(false, actions[0]), (false, actions[1]), (true, actions[0])]
        {
            assert!(app.apply_tab_press(shift));
            assert_eq!(app.focused_node(), Some(id));
            app.update_frame();
            let hit = app
                .hit_test_entries()
                .iter()
                .find(|h| h.node == id)
                .unwrap();
            // The one painted 3px halo must follow focus before activation.
            let rings: Vec<_> = app
                .scene()
                .primitives
                .iter()
                .filter_map(|p| {
                    let mikui_graphics::Primitive::Quad(q) = p else {
                        return None;
                    };
                    (q.stroke.as_ref()?.width == 3.0).then_some(q.rect)
                })
                .collect();
            assert_eq!(rings, [hit.rect.expand(3.0)]);
            // The menu stacks below sm. The whole-file trigger can be taller
            // than the remaining viewport, so activate its visible portion.
            let visible = hit.rect.intersect(hit.clip_rect.expect("preview clip"));
            assert!(
                visible.size.width > 0.0 && visible.size.height > 0.0,
                "{hit:?}"
            );
            let point = visible.center();
            let (left, top) = if width < 640 {
                (0.0, 128.0)
            } else {
                (224.0, 0.0)
            };
            assert!(
                point.x > left && point.x < width as f32 && point.y >= top && point.y < 200.0,
                "{point:?}"
            );
            assert_eq!(
                hit_test(app.hit_test_entries(), point).unwrap().action,
                Some(action)
            );
        }
        catalogue.select(&mut app, find("table").unwrap()).unwrap();
        assert!(app.update_frame());
        for (id, action) in actions {
            assert!(!app.focus_node(id));
            assert!(!core.borrow().tree().actions().contains(action));
            assert!(!app.hit_test_entries().iter().any(|h| h.node == id));
        }
    }

    #[test]
    fn short_window_switches_between_progress_and_spinner() {
        use mikui_runtime::{access_semantics, AccessRole};

        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
        app.set_surface_size(900, 240, 1.0);
        catalogue
            .select(&mut app, find("progress").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let sidebar = app.scroll_area_ids()[0];
        assert!(app.scroll_area_by(sidebar, 10_000.0));

        for (id, role, names) in [
            (
                "spinner",
                AccessRole::Status,
                &["Loading", "Saving changes"][..],
            ),
            (
                "progress",
                AccessRole::ProgressBar,
                &["Upload", "Processing", "Download"][..],
            ),
        ] {
            let button = catalogue
                .navigation
                .iter()
                .find(|(entry, _)| entry.id == id)
                .unwrap()
                .1;
            let hits = app.hit_test_entries();
            let rect = hits.iter().find(|hit| hit.node == button).unwrap().rect;
            let hit = hit_test(hits, rect.center()).unwrap();
            let core = Rc::clone(app.core().unwrap());
            core.borrow().tree().actions().fire(hit.action.unwrap());
            let Event::Select(next) = selection.take().unwrap() else {
                panic!("expected selection")
            };
            assert_eq!(next.id, id);
            assert!(catalogue.select(&mut app, next).unwrap());
            assert!(app.update_frame());

            let statuses: HashSet<_> = core
                .borrow()
                .tree()
                .nodes()
                .map(access_semantics)
                .filter(|s| matches!(s.role, AccessRole::Status | AccessRole::ProgressBar))
                .map(|s| {
                    assert_eq!(s.role, role);
                    assert!(!s.focusable && s.actions.is_empty());
                    s.name.unwrap()
                })
                .collect();
            assert_eq!(statuses.len(), names.len());
            assert!(names.iter().all(|name| statuses.contains(*name)));
        }
        assert!(!app.update_frame());
    }

    #[test]
    fn narrow_sidebar_switch_retires_hover_card_before_grouped_actions() {
        check_hover_card_switch("button-group");
    }

    #[test]
    fn narrow_sidebar_switch_retires_hover_card_before_item() {
        check_hover_card_switch("item");
    }

    #[test]
    fn narrow_sidebar_switch_retires_hover_card_before_spinner() {
        check_hover_card_switch("spinner");
    }

    #[test]
    fn narrow_sidebar_switch_retires_hover_card_before_empty() {
        check_hover_card_switch("empty");
    }

    #[test]
    fn narrow_sidebar_switch_retires_hover_card_before_typography() {
        check_hover_card_switch("typography");
    }

    fn check_hover_card_switch(next: &str) {
        use mikui_core::components::{hover_card, open_hover_card};

        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(360, 240, 1.0);
        let core = Rc::clone(app.core().unwrap());
        let select = |app: &mut WgpuApp, catalogue: &mut Catalogue, id: &str| {
            let &(_, node) = catalogue
                .navigation
                .iter()
                .find(|(e, _)| e.id == id)
                .unwrap();
            assert!(app.focus_node(node));
            assert!(app.update_frame());
            let hits = app.hit_test_entries();
            let rect = hits.iter().find(|hit| hit.node == node).unwrap().rect;
            assert!(rect.origin.y >= 0.0 && rect.height_end() <= 128.0);
            let hit = hit_test(hits, rect.center()).unwrap();
            assert_eq!(hit.node, node);
            core.borrow().tree().actions().fire(hit.action.unwrap());
            let Event::Select(next) = selection.take().unwrap() else {
                panic!("expected selection")
            };
            assert_eq!(next.id, id);
            assert!(catalogue.select(app, next).unwrap());
            assert!(app.update_frame());
            assert_eq!(app.focused_node(), Some(node));
        };
        assert!(app.update_frame());
        select(&mut app, &mut catalogue, "hover-card");
        let triggers = hover_card::all_trigger_ids(core.borrow().tree());
        assert_eq!(triggers.len(), 2);
        // Traverse the remaining sidebar buttons before entering the preview.
        let selected = catalogue
            .navigation
            .iter()
            .position(|(_, node)| Some(*node) == app.focused_node())
            .unwrap();
        for &(_, node) in &catalogue.navigation[selected + 1..] {
            assert!(app.apply_tab_press(false));
            assert!(app.update_frame());
            assert_eq!(app.focused_node(), Some(node));
        }
        assert!(app.apply_tab_press(false));
        assert!(app.update_frame());
        assert_eq!(app.focused_node(), Some(catalogue.preview.unwrap().1));
        for &id in &triggers {
            assert!(app.apply_tab_press(false));
            assert!(app.update_frame());
            assert_eq!(app.focused_node(), Some(id));
            let hits = app.hit_test_entries();
            let rect = hits.iter().find(|hit| hit.node == id).unwrap().rect;
            assert!(rect.origin.y >= 128.0 && rect.height_end() <= 240.0);
            assert_eq!(hit_test(hits, rect.center()).unwrap().node, id);
        }
        let panel = hover_card::content_id_of(core.borrow().tree(), triggers[1]).unwrap();
        assert!(open_hover_card(core.borrow_mut().tree_mut(), triggers[1]));
        assert!(app.update_frame());
        assert!(app.hit_test_entries().iter().any(|hit| hit.node == panel));
        select(&mut app, &mut catalogue, next);
        assert!(hover_card::all_trigger_ids(core.borrow().tree()).is_empty());
        assert!(!app.hit_test_entries().iter().any(|hit| hit.node == panel));
        assert!(!app.focus_node(triggers[0]));
    }

    #[test]
    fn button_group_focus_and_hits_follow_the_active_preview() {
        use mikui_graphics::{Point, Rect};
        use mikui_runtime::NodeKind;

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(360, 800, 1.0);
        catalogue
            .select(&mut app, find("button-group").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let core = Rc::clone(app.core().unwrap());
        let button = |label: &str| {
            core.borrow()
                .tree()
                .nodes()
                .find(|node| matches!(&node.kind, NodeKind::Button(b) if b.label == label))
                .unwrap()
                .id
        };
        let redo = button("Redo");
        assert!(!app.focus_node(redo));
        let hits = app.hit_test_entries();
        let disabled = hits.iter().find(|hit| hit.node == redo).unwrap();
        assert!(disabled.disabled);
        assert!(hit_test(hits, disabled.rect.center()).is_none());

        let check_focus = |app: &WgpuApp, label: &str| {
            let id = button(label);
            assert_eq!(app.focused_node(), Some(id));
            let hits = app.hit_test_entries();
            let hit = hits.iter().find(|hit| hit.node == id).unwrap();
            // The scroll clip itself can overflow the drawable surface.
            let surface = Rect::new(Point::new(0.0, 0.0), app.scene().viewport);
            let visible = surface.intersect(hit.clip_rect.expect("scroll area clip"));
            let rect = hit.rect;
            assert!(
                rect.size.width > 0.0
                    && rect.size.height > 0.0
                    && rect.origin.x >= visible.origin.x
                    && rect.origin.y >= visible.origin.y
                    && rect.width_end() <= visible.width_end()
                    && rect.height_end() <= visible.height_end(),
                "{label}: {rect:?} outside {visible:?}"
            );
            let picked = hit_test(hits, rect.center()).unwrap();
            assert_eq!(picked.node, id);
            let action = picked.action.unwrap();
            assert!(core.borrow().tree().actions().fire(action).is_dirty());
            action
        };
        let undo = button("Undo");
        let traverse = |app: &mut WgpuApp| {
            // Enter the preview from the end of the sidebar, including the
            // scroll container's own Tab stop before the first action.
            let &(last, node) = catalogue.navigation.last().unwrap();
            assert!(app.focus_node(node));
            assert!(app.update_frame());
            check_focus(app, last.label);
            assert!(app.apply_tab_press(false));
            assert!(app.update_frame());
            assert_eq!(app.focused_node(), Some(catalogue.preview.unwrap().1));
            assert!(app.apply_tab_press(false));
            assert!(app.update_frame());
            let mut actions = HashSet::from([check_focus(app, "Undo")]);
            for label in ["Reset", "Zoom in", "Zoom out", "Send", "Schedule"] {
                assert!(app.apply_tab_press(false));
                assert!(app.update_frame());
                assert!(actions.insert(check_focus(app, label)));
            }
        };
        traverse(&mut app);

        let resize = |app: &mut WgpuApp, width, height| {
            app.set_surface_size(width, height, 1.0);
            assert!(app.update_frame());
            crate::desktop::reveal_focus_after_resize(app);
        };
        resize(&mut app, 1200, 800);
        traverse(&mut app);
        let reset = button("Reset");
        assert!(app.focus_node(reset));
        assert!(app.update_frame());
        check_focus(&app, "Reset");
        resize(&mut app, 360, 800);
        assert_eq!(app.focused_node(), Some(reset));
        check_focus(&app, "Reset");
        traverse(&mut app);

        // Schedule starts entirely below the fold when the preview shrinks.
        resize(&mut app, 360, 240);
        check_focus(&app, "Schedule");
        traverse(&mut app);
        resize(&mut app, 1200, 800);
        check_focus(&app, "Schedule");

        catalogue
            .select(&mut app, find("data-table").unwrap())
            .unwrap();
        assert!(app.update_frame());
        assert!(catalogue.data_table.is_some());
        assert!(!app.focus_node(undo));
        assert!(app.focus_node(button("Email")));
    }

    #[test]
    fn feedback_selection_opens_the_direct_progress_recipe() {
        use mikui_runtime::interact::{press, Selector};
        use mikui_runtime::{access_semantics, AccessRole, NodeKind};

        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |e| sent.set(Some(e))).unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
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
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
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
    fn chart_navigation_and_resize_preserve_focus_and_plot_bounds() {
        let selection = Rc::new(Cell::new(None));
        let sent = Rc::clone(&selection);
        let (core, mut catalogue) = Catalogue::build(move |event| sent.set(Some(event))).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        app.set_surface_size(1000, 900, 1.);
        app.update_frame();
        let button = catalogue
            .navigation
            .iter()
            .find(|(entry, _)| entry.id == "chart")
            .unwrap()
            .1;
        let core = Rc::clone(app.core().unwrap());
        {
            let core = core.borrow();
            let NodeKind::Button(props) = &core.tree().get(button).unwrap().kind else {
                panic!()
            };
            core.tree().actions().fire(props.on_press.unwrap());
        }
        let Event::Select(next) = selection.take().unwrap() else {
            panic!()
        };
        catalogue.select(&mut app, next).unwrap();
        assert!(app.update_frame());
        let chart = app
            .hit_test_entries()
            .iter()
            .find(|hit| {
                matches!(&core.borrow().tree().get(hit.node).unwrap().kind,
                NodeKind::Custom { type_name, .. } if type_name == "chart")
            })
            .unwrap()
            .node;
        assert!(app.focus_node(chart));
        for (width, height) in [(1000, 900), (360, 240), (320, 480), (800, 600)] {
            app.set_surface_size(width, height, 1.);
            app.update_frame();
            crate::desktop::reveal_focus_after_resize(&mut app);
            assert_eq!(app.focused_node(), Some(chart));
            let hit = app
                .hit_test_entries()
                .iter()
                .find(|hit| hit.node == chart)
                .unwrap();
            let plot = hit.rect;
            assert!(
                plot.size.width > 200. && plot.width_end() <= width as f32,
                "{width} {plot:?}"
            );
            if let Some(clip) = hit.clip_rect {
                let visible = clip.intersect(plot);
                assert!(
                    visible.size.height > 0.,
                    "{width}: {plot:?} outside {clip:?}"
                );
                assert_eq!(
                    hit_test(app.hit_test_entries(), visible.center())
                        .unwrap()
                        .node,
                    chart
                );
                assert!(hit_test(
                    app.hit_test_entries(),
                    Point::new(plot.center().x, clip.origin.y - 1.)
                )
                .is_none_or(|h| h.node != chart));
            }
        }
        catalogue.select(&mut app, find("button").unwrap()).unwrap();
        app.update_frame();
        assert!(!app.hit_test_entries().iter().any(|hit| hit.node == chart));
    }

    #[test]
    fn ids_are_unique_and_each_recipe_mounts_as_the_only_preview() {
        let mut ids = HashSet::new();
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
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
