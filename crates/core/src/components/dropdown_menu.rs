//! Action menus lowered to an ordinary button, floating Views and named rows.
use super::{
    overlay::{self, AnchorSpec},
    Button, Component, Icon, IconLabel, LowerToTree, LoweringRegistry,
};
use crate::{
    headless::menu::{Item, Kind, Menu},
    layout::Direction,
};
use mikui_runtime::{
    reconcile::Facts,
    view_geometry::{ElementAttributes, ViewGeometry},
    ActionId, AppTree, ClassParseError, NodeId, TextVariant,
};
pub use mikui_style::dropdown_menu::{MenuRecipe, MenuWidth};
use mikui_style::{
    element::{AnchorAlignmentOffset, AnchorIntrinsicHeight, AnchorIntrinsicWidth},
    menubar::MenubarRecipe,
};
use std::rc::Rc;
mod compare;
pub(super) mod input;

/// Whether the panel or the check mark shows is the menu's own state.
const SHOWN: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ChoiceLabel;

pub struct DropdownMenu {
    trigger: Button,
    prefer_above: bool,
    reflect_choice: bool,
    ring_border: bool,
    content: MenuContent,
    recipe: MenuRecipe,
    origin: crate::origin::Origin,
}

impl DropdownMenu {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(mut trigger: Button) -> Self {
        if trigger.on_press_handler().is_none() {
            trigger = trigger.on_press(|| {});
        }
        Self {
            origin: crate::origin::Origin::caller(),
            trigger,
            prefer_above: false,
            reflect_choice: false,
            ring_border: false,
            content: MenuContent::default(),
            recipe: mikui_style::dropdown_menu::menu(),
        }
    }
    /// Reflect a single radio group's checked label on the trigger.
    pub(crate) fn reflect_choice(mut self) -> Self {
        self.reflect_choice = true;
        self
    }
    /// The trigger takes a border in the ring colour on focus in dark too, where
    /// an outline button keeps its own.
    pub(crate) fn ring_border(mut self) -> Self {
        self.ring_border = true;
        self
    }
    pub(crate) fn selected_index(tree: &AppTree, root: NodeId) -> Option<usize> {
        tree.binding::<Level>(root)?
            .model
            .items
            .iter()
            .position(|item| matches!(item.kind, Kind::Radio { checked: true, .. }))
    }
    pub fn entries(mut self, entries: impl IntoIterator<Item = MenuEntry>) -> Self {
        self.content.entries.extend(entries);
        self
    }
    /// Prefer the space above the trigger, flipping below when needed.
    pub fn prefer_above(mut self, above: bool) -> Self {
        self.prefer_above = above;
        self
    }
    pub fn width(mut self, width: MenuWidth) -> Self {
        self.content.width = width;
        self
    }
    /// Explicit physical alignment. By default the panel follows the reading direction.
    pub fn align_end(mut self, end: bool) -> Self {
        self.content.end = Some(end);
        self
    }
    pub fn recipe(mut self, recipe: MenuRecipe) -> Self {
        self.recipe = recipe;
        self
    }
}

#[derive(Default)]
pub(super) struct MenuContent {
    pub entries: Vec<MenuEntry>,
    pub width: MenuWidth,
    pub end: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Slots {
    #[default]
    Dropdown,
    Menubar,
}

impl Slots {
    fn name(self, dropdown: &'static str, menubar: &'static str) -> &'static str {
        match self {
            Self::Dropdown => dropdown,
            Self::Menubar => menubar,
        }
    }
}

#[derive(Clone, Copy)]
struct MenuStyle<'a> {
    recipe: MenuRecipe,
    menubar: Option<&'a MenubarRecipe>,
}

impl MenuStyle<'_> {
    fn slots(self) -> Slots {
        if self.menubar.is_some() {
            Slots::Menubar
        } else {
            Slots::Dropdown
        }
    }
}

impl MenuContent {
    pub(super) fn lower_in_bar(
        &mut self,
        tree: &mut AppTree,
        registry: &LoweringRegistry,
        root: NodeId,
        trigger: NodeId,
        recipe: &MenubarRecipe,
        label: &str,
    ) -> Result<(), ClassParseError> {
        self.lower(
            tree,
            registry,
            root,
            trigger,
            MenuStyle {
                recipe: recipe.menu,
                menubar: Some(recipe),
            },
            Some(label),
        )?;
        compare::keep_state(tree, root, None);
        Ok(())
    }

    fn lower(
        &mut self,
        tree: &mut AppTree,
        registry: &LoweringRegistry,
        root: NodeId,
        trigger: NodeId,
        style: MenuStyle<'_>,
        name: Option<&str>,
    ) -> Result<(), ClassParseError> {
        let rtl = tree.direction(root) == Direction::Rtl;
        let mut build = Build {
            tree,
            registry,
            style,
            top: root,
            rtl,
        };
        build.lower(
            root,
            trigger,
            &mut self.entries,
            self.width,
            self.end.unwrap_or(rtl),
            name,
        )
    }
}

enum Part {
    Item,
    Heading,
    Separator,
}
pub struct MenuEntry {
    part: Part,
    item: Item,
    danger: bool,
    inset: bool,
    fixed_check: bool,
    shortcut: Option<String>,
    icon: Option<Icon>,
    content: Option<Box<dyn Component>>,
    children: Vec<Self>,
    width: MenuWidth,
    action: Option<Rc<dyn Fn()>>,
    change: Option<Rc<dyn Fn(bool)>>,
}
impl MenuEntry {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            part: Part::Item,
            item: Item {
                label: label.into(),
                kind: Kind::Action,
                disabled: false,
                close_on_click: true,
            },
            danger: false,
            inset: false,
            fixed_check: false,
            shortcut: None,
            icon: None,
            content: None,
            children: vec![],
            width: MenuWidth::Default,
            action: None,
            change: None,
        }
    }
    pub fn label(label: impl Into<String>) -> Self {
        Self {
            part: Part::Heading,
            ..Self::new(label)
        }
    }
    pub fn separator() -> Self {
        Self {
            part: Part::Separator,
            ..Self::new("")
        }
    }
    /// Replace the visual label with passive, two-line content. The entry
    /// keeps its label for accessible naming and typeahead, and owns focus.
    /// Content with nested controls falls back to the original label.
    pub fn content(mut self, content: impl Component + 'static) -> Self {
        self.content = Some(Box::new(content));
        self
    }
    pub fn shortcut(mut self, value: impl Into<String>) -> Self {
        self.shortcut = Some(value.into());
        self
    }
    pub fn icon(mut self, document: mikui_vector::Document) -> Self {
        self.icon = Some(Icon::from_document(document, IconLabel::Decorative));
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.item.disabled = disabled;
        self
    }
    pub fn destructive(mut self) -> Self {
        self.danger = true;
        self
    }
    /// Reserve the same leading space as an indicator or icon.
    pub fn inset(mut self) -> Self {
        self.inset = true;
        self
    }
    /// Keep a checkbox or radio value fixed while allowing normal activation.
    pub fn fixed_check(mut self) -> Self {
        self.fixed_check = true;
        self
    }
    pub fn checkbox(mut self, checked: bool) -> Self {
        self.item.kind = Kind::Checkbox { checked, key: None };
        self.item.close_on_click = false;
        self
    }
    /// Share a checked value with another entry in the same menu tree.
    pub fn check_key(mut self, name: impl Into<String>) -> Self {
        if let Kind::Checkbox { key, .. } = &mut self.item.kind {
            *key = Some(name.into());
        }
        self
    }
    pub fn radio(mut self, group: impl Into<String>, checked: bool) -> Self {
        self.item.kind = Kind::Radio {
            group: group.into(),
            checked,
        };
        self.item.close_on_click = false;
        self
    }
    pub fn submenu(mut self, items: impl IntoIterator<Item = Self>) -> Self {
        self.item.kind = Kind::Branch;
        self.children = items.into_iter().collect();
        self
    }
    pub fn width(mut self, width: MenuWidth) -> Self {
        self.width = width;
        self
    }
    pub fn close_on_click(mut self, close: bool) -> Self {
        self.item.close_on_click = close;
        self
    }
    pub fn on_select(mut self, action: impl Fn() + 'static) -> Self {
        self.action = Some(Rc::new(action));
        self
    }
    pub(super) fn command(&self) -> bool {
        matches!(self.part, Part::Item)
    }
    pub(super) fn append_action(&mut self, action: impl Fn() + 'static) {
        let previous = self.action.take();
        self.action = Some(Rc::new(move || {
            if let Some(previous) = &previous {
                previous();
            }
            action();
        }));
    }
    pub fn on_checked_change(mut self, change: impl Fn(bool) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    control: NodeId,
    mark: Option<NodeId>,
    child: Option<NodeId>,
    danger: bool,
    inset: bool,
    action: Option<ActionId>,
    change: [Option<ActionId>; 2],
}
#[derive(Clone, Debug, PartialEq)]
struct Level {
    model: Menu,
    fixed_checks: Vec<bool>,
    rows: Vec<Row>,
    recipe: MenuRecipe,
    slots: Slots,
    top: NodeId,
}
struct Build<'a> {
    tree: &'a mut AppTree,
    registry: &'a LoweringRegistry,
    style: MenuStyle<'a>,
    top: NodeId,
    rtl: bool,
}
impl Component for DropdownMenu {}
impl LowerToTree for DropdownMenu {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let root = tree.push_view(parent, self.recipe.root)?;
        // A trigger that reflects the choice, and the label the view gave it,
        // taken before the menu writes the chosen entry there.
        let mut reflected = None;
        let result = tree.with_owned_actions(root, |tree| {
            let trigger = self.trigger.lower_to_tree(tree, root, registry)?;
            let mut attributes = vec![
                ("data-slot", "dropdown-menu-trigger".into()),
                ("aria-haspopup", "menu".into()),
            ];
            if self.ring_border {
                attributes.push(("data-focus-border", "ring".into()));
            }
            super::button::set_owner_attributes(tree, trigger, attributes);
            if self.reflect_choice {
                tree.set_presentation(trigger, ChoiceLabel);
                if let Some(mikui_runtime::NodeKind::Button(button)) =
                    tree.get(trigger).map(|node| &node.kind)
                {
                    reflected = Some((trigger, button.label.clone()));
                }
            }
            if self.prefer_above {
                tree.set_presentation(trigger, overlay::PreferAbove);
            }
            overlay::bind_route(tree, trigger, root, input::handle);
            self.content.lower(
                tree,
                registry,
                root,
                trigger,
                MenuStyle {
                    recipe: self.recipe,
                    menubar: None,
                },
                None,
            )
        });
        if result.is_err() {
            tree.remove_node(root);
        } else {
            compare::keep_state(tree, root, reflected);
        }
        result.map(|()| root)
    }
}

impl Build<'_> {
    fn check_icon(&mut self, parent: NodeId) -> Result<NodeId, ClassParseError> {
        Icon::from_document(super::icon::glyph::check_document(), IconLabel::Decorative)
            .size(self.style.recipe.icon_size)
            .lower_to_tree(self.tree, parent, self.registry)
    }

    fn lower(
        &mut self,
        root: NodeId,
        trigger: NodeId,
        entries: &mut [MenuEntry],
        width: MenuWidth,
        end: bool,
        name: Option<&str>,
    ) -> Result<(), ClassParseError> {
        let style = self.style.recipe;
        let panel = self
            .tree
            .push_view(root, format!("hidden {}", style.panel))?;
        let nested = root != self.top;
        self.tree.set_presentation(
            panel,
            if nested {
                style.nested_elevation
            } else {
                style.elevation
            },
        );
        let slots = self.style.slots();
        let slot = if nested {
            slots.name("dropdown-menu-sub-content", "menubar-sub-content")
        } else {
            slots.name("dropdown-menu-content", "menubar-content")
        };
        if let Some(recipe) = self.style.menubar {
            self.tree.set_presentation(panel, AnchorIntrinsicHeight);
            if nested {
                self.tree
                    .set_presentation(trigger, AnchorAlignmentOffset(recipe.sub_align_offset));
            }
            if width == MenuWidth::Default {
                let min = if nested {
                    recipe.sub_min_width
                } else {
                    recipe.min_width
                };
                self.tree.set_presentation(
                    panel,
                    AnchorIntrinsicWidth {
                        min,
                        match_trigger: !nested,
                    },
                );
            }
            overlay::bind_route(self.tree, panel, root, input::handle);
        }
        let mut attributes = vec![
            ("role", "menu".into()),
            ("data-slot", slot.into()),
            ("tabindex", "-1".into()),
            ("dir", if self.rtl { "rtl" } else { "ltr" }.into()),
        ];
        if let Some(name) = name {
            attributes.push(("aria-label", name.into()));
        }
        self.tree
            .set_presentation(panel, ElementAttributes(attributes));
        self.tree.set_presentation(
            panel,
            ViewGeometry {
                padding: Some(style.padding),
                ..Default::default()
            },
        );
        let viewport = self.tree.push_scroll_area(panel, style.viewport)?;
        self.tree
            .set_presentation(viewport, mikui_runtime::view_geometry::Frameless);
        let body = if self.style.menubar.is_some() {
            let body = self.tree.push_view(viewport, style.branch)?;
            self.tree.set_presentation(body, super::view_input::Passive);
            body
        } else {
            viewport
        };
        let mut rows = Vec::new();
        let mut items = Vec::new();
        let mut fixed_checks = Vec::new();
        let mut outputs = vec![trigger];
        let mut height = 2 * style.padding;
        for entry in entries {
            match entry.part {
                Part::Separator => {
                    let wrap = self.tree.push_view(body, style.rule)?;
                    self.box_size(wrap, style.rule_height, 0);
                    let line = self.tree.push_view(wrap, "")?;
                    self.box_size(line, style.line_height, 0);
                    self.tree.set_presentation(line, style.separator);
                    self.tree.set_presentation(
                        wrap,
                        ElementAttributes(vec![
                            ("role", "separator".into()),
                            (
                                "data-slot",
                                slots
                                    .name("dropdown-menu-separator", "menubar-separator")
                                    .into(),
                            ),
                        ]),
                    );
                    height += style.rule_height;
                }
                Part::Heading => {
                    let wrap = self.tree.push_view(body, style.row)?;
                    self.box_size(wrap, style.label_height, style.inline_padding);
                    self.tree.set_presentation(
                        wrap,
                        ElementAttributes(vec![(
                            "data-slot",
                            slots.name("dropdown-menu-label", "menubar-label").into(),
                        )]),
                    );
                    self.tree
                        .push_text(wrap, &entry.item.label, TextVariant::Body, style.label)?;
                    height += style.label_height;
                }
                Part::Item => {
                    let row_height = style.row_height(entry.content.is_some());
                    let row = self.row(body, entry, row_height)?;
                    overlay::bind_route(self.tree, row.control, root, input::handle);
                    outputs.push(row.control);
                    outputs.extend(row.mark);
                    rows.push(row);
                    items.push(entry.item.clone());
                    fixed_checks.push(entry.fixed_check && entry.item.kind.checked().is_some());
                    height += row_height;
                }
            }
        }
        let mut model = Menu::new(items, self.rtl);
        model.normalize_radios(&fixed_checks);
        let spec = AnchorSpec {
            placement: None,
            nested,
            end,
            rtl: self.rtl,
            width: style.width(width) as f32,
            height: self.style.menubar.map_or(height as f32, |_| f32::INFINITY),
            gap: self.style.menubar.map_or(style.offset, |recipe| {
                if nested {
                    recipe.sub_gap
                } else {
                    style.offset
                }
            }),
            inset: style.inset,
            radius: style.radius,
            outputs,
            focus: None,
        };
        if !nested && self.style.menubar.is_none() {
            self.tree
                .set_presentation(panel, overlay::CollisionRule::Menu);
        }
        overlay::bind_anchor(self.tree, root, trigger, panel, spec);
        input::project(
            self.tree,
            root,
            Level {
                model,
                fixed_checks,
                rows,
                recipe: style,
                slots,
                top: self.top,
            },
        );
        Ok(())
    }
    fn box_size(&mut self, id: NodeId, height: u32, inset: u32) {
        self.tree.set_presentation(
            id,
            ViewGeometry {
                full_width: true,
                height: Some(height),
                padding_inline: Some(inset),
                gap: Some(self.style.recipe.gap),
                ..Default::default()
            },
        );
    }
    fn row(
        &mut self,
        panel: NodeId,
        entry: &mut MenuEntry,
        height: u32,
    ) -> Result<Row, ClassParseError> {
        let style = self.style.recipe;
        let branch = if entry.item.kind == Kind::Branch {
            Some(self.tree.push_view(panel, style.branch)?)
        } else {
            None
        };
        let control = self.tree.push_view(branch.unwrap_or(panel), style.row)?;
        self.tree.set_presentation(
            control,
            ViewGeometry {
                full_width: true,
                height: self.style.menubar.is_none().then_some(height),
                padding: self.style.menubar.map(|bar| bar.row_padding),
                padding_inline: Some(style.inline_padding),
                gap: Some(style.gap),
                ..Default::default()
            },
        );
        let checkable = entry.item.kind.checked().is_some();
        let menubar = self.style.menubar;
        let leading_mark = if menubar.is_some() && (checkable || entry.inset) {
            let slot = self.tree.push_view(control, style.mark_slot())?;
            self.tree.set_presentation(slot, super::view_input::Passive);
            self.tree.set_presentation(
                slot,
                ElementAttributes(vec![
                    ("aria-hidden", "true".into()),
                    ("data-slot", "menubar-indicator".into()),
                ]),
            );
            if checkable {
                let mark = self.tree.push_view(slot, "")?;
                self.tree.set_presentation(mark, super::view_input::Passive);
                self.check_icon(mark)?;
                Some(mark)
            } else {
                None
            }
        } else {
            None
        };
        if menubar.is_none() && entry.inset && entry.icon.is_none() {
            let inset = self.tree.push_view(control, style.mark_slot())?;
            self.tree
                .set_presentation(inset, super::view_input::Passive);
        }
        if let Some(icon) = entry.icon.take() {
            let icon = if entry.danger {
                icon.role(mikui_runtime::ColorRole::Destructive)
            } else {
                icon
            };
            icon.size(style.icon_size)
                .lower_to_tree(self.tree, control, self.registry)?;
        }
        let label = self.tree.push_view(control, "")?;
        self.tree.set_presentation(
            label,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
        let class = if entry.item.disabled {
            style.muted
        } else if entry.danger {
            style.destructive
        } else {
            style.action
        };
        let composed = if let Some(content) = &mut entry.content {
            let child = self.registry.lower(&mut **content, self.tree, label)?;
            if super::view_input::contains_control(self.tree, label) {
                self.tree.remove_node(child);
                false
            } else {
                true
            }
        } else {
            false
        };
        if !composed {
            self.tree
                .push_text(label, &entry.item.label, TextVariant::Body, class)?;
        }
        if let Some(key) = &entry.shortcut {
            let shortcut = self
                .tree
                .push_text(control, key, TextVariant::Body, style.shortcut)?;
            if menubar.is_some() {
                self.tree.set_presentation(
                    shortcut,
                    ElementAttributes(vec![("data-slot", "menubar-shortcut".into())]),
                );
            }
        }
        let mark = if checkable && menubar.is_none() {
            let mark = self.tree.push_view(control, "")?;
            self.tree.set_presentation(
                mark,
                ElementAttributes(vec![
                    ("aria-hidden", "true".into()),
                    ("data-slot", "dropdown-menu-indicator".into()),
                ]),
            );
            self.check_icon(mark)?;
            Some(mark)
        } else {
            leading_mark
        };
        if let Some(child) = branch {
            Icon::from_document(
                super::icon::glyph::chevron_document(self.rtl),
                IconLabel::Decorative,
            )
            .size(style.icon_size)
            .lower_to_tree(self.tree, control, self.registry)?;
            self.lower(
                child,
                control,
                &mut entry.children,
                entry.width,
                false,
                menubar.map(|_| entry.item.label.as_str()),
            )?;
        }
        let action = entry.action.clone().and_then(|f| {
            self.tree.register_node_action(control, move |ctx| {
                f();
                ctx.mark_dirty();
            })
        });
        let change = [false, true].map(|value| {
            entry.change.clone().and_then(|f| {
                self.tree.register_node_action(control, move |ctx| {
                    f(value);
                    ctx.mark_dirty();
                })
            })
        });
        for (action, purpose) in [
            (action, "on_select"),
            (change[0], "on_uncheck"),
            (change[1], "on_check"),
        ] {
            if let Some(action) = action {
                self.tree.set_action_purpose(action, purpose);
            }
        }
        Ok(Row {
            control,
            mark,
            child: branch,
            danger: entry.danger,
            inset: entry.inset,
            action,
            change,
        })
    }
}
