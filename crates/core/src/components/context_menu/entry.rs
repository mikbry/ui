//! Command, toggle, radio, label and submenu entries shared by context menu renderers.
use mikui_runtime::IconDocument;
use serde_json::{json, Value};

use crate::{
    geometry::{Point, Rect, Size},
    headless::{Dropdown, MenuList},
    overlay::{place_anchored, Anchor, Side},
};

#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub enum ContextEntryKind {
    #[default]
    Command,
    Heading,
    Checkbox {
        checked: bool,
        initial: bool,
        controlled: bool,
    },
    Radio {
        group: String,
        checked: bool,
        controlled: bool,
    },
}

/// One row of a context menu. Heading rows and separators are not commands.
#[derive(Clone, Debug)]
pub struct ContextEntry {
    pub label: String,
    pub disabled: bool,
    pub shortcut: Option<String>,
    pub icon: Option<IconDocument>,
    pub destructive: bool,
    pub separator_before: bool,
    pub kind: ContextEntryKind,
    pub children: Vec<Self>,
    pub submenu_width: Option<u32>,
}

impl ContextEntry {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            disabled: false,
            shortcut: None,
            icon: None,
            destructive: false,
            separator_before: false,
            kind: ContextEntryKind::Command,
            children: Vec::new(),
            submenu_width: None,
        }
    }

    pub fn heading(label: impl Into<String>) -> Self {
        let mut row = Self::new(label).disabled(true);
        row.kind = ContextEntryKind::Heading;
        row
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn icon(mut self, icon: mikui_vector::Document) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    pub fn separated(mut self) -> Self {
        self.separator_before = true;
        self
    }

    pub fn submenu(mut self, entries: impl IntoIterator<Item = Self>) -> Self {
        self.children = entries.into_iter().collect();
        self
    }

    pub fn submenu_width(mut self, width: u32) -> Self {
        self.submenu_width = Some(width);
        self
    }

    /// A checkable item. A controlled item displays the supplied state.
    pub fn checkbox(mut self, checked: bool, controlled: bool) -> Self {
        self.kind = ContextEntryKind::Checkbox {
            checked,
            initial: checked,
            controlled,
        };
        self
    }

    /// A single choice within a named group at this menu level.
    pub fn radio(mut self, group: impl Into<String>, checked: bool, controlled: bool) -> Self {
        self.kind = ContextEntryKind::Radio {
            group: group.into(),
            checked,
            controlled,
        };
        self
    }

    pub fn is_heading(&self) -> bool {
        matches!(self.kind, ContextEntryKind::Heading)
    }

    pub fn is_checkable(&self) -> bool {
        matches!(
            self.kind,
            ContextEntryKind::Checkbox { .. } | ContextEntryKind::Radio { .. }
        )
    }

    pub fn checked(&self) -> bool {
        matches!(
            self.kind,
            ContextEntryKind::Checkbox { checked: true, .. }
                | ContextEntryKind::Radio { checked: true, .. }
        )
    }

    fn write(&self) -> Value {
        let (kind, group, checked, controlled) = match &self.kind {
            ContextEntryKind::Command => ("command", None, false, false),
            ContextEntryKind::Heading => ("heading", None, false, false),
            ContextEntryKind::Checkbox {
                checked,
                controlled,
                ..
            } => ("checkbox", None, *checked, *controlled),
            ContextEntryKind::Radio {
                group,
                checked,
                controlled,
            } => ("radio", Some(group), *checked, *controlled),
        };
        json!({
            "label": self.label, "disabled": self.disabled, "shortcut": self.shortcut,
            "icon": self.icon, "destructive": self.destructive, "separator_before": self.separator_before,
            "kind": kind, "group": group, "checked": checked, "controlled": controlled,
            "children": write_entries(&self.children), "submenu_width": self.submenu_width,
        })
    }

    fn read(value: &Value) -> Option<Self> {
        let mut row = Self::new(value["label"].as_str()?)
            .disabled(value["disabled"] == true)
            .destructive(value["destructive"] == true);
        row.shortcut = value["shortcut"].as_str().map(str::to_owned);
        row.icon = serde_json::from_value(value["icon"].clone()).ok();
        row.separator_before = value["separator_before"] == true;
        let checked = value["checked"] == true;
        let controlled = value["controlled"] == true;
        row.kind = match value["kind"].as_str() {
            Some("heading") => ContextEntryKind::Heading,
            Some("checkbox") => ContextEntryKind::Checkbox {
                checked,
                initial: checked,
                controlled,
            },
            Some("radio") => ContextEntryKind::Radio {
                group: value["group"].as_str()?.into(),
                checked,
                controlled,
            },
            _ => ContextEntryKind::Command,
        };
        row.children = read_entries(&value["children"]);
        row.submenu_width = value["submenu_width"]
            .as_u64()
            .and_then(|width| width.try_into().ok());
        Some(row)
    }
}

pub(super) fn write_entries(entries: &[ContextEntry]) -> Vec<Value> {
    entries.iter().map(ContextEntry::write).collect()
}

pub fn read_entries(value: &Value) -> Vec<ContextEntry> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(ContextEntry::read)
        .collect()
}

/// Choose a logical item. Checkable items retain the menu's open state.
pub fn select_context_entry(entries: &mut [ContextEntry], index: usize) -> bool {
    let Some(entry) = entries.get_mut(index).filter(|entry| !entry.disabled) else {
        return false;
    };
    match &mut entry.kind {
        ContextEntryKind::Checkbox {
            checked,
            controlled,
            ..
        } => {
            if !*controlled {
                *checked = !*checked;
            }
            true
        }
        ContextEntryKind::Radio {
            group, controlled, ..
        } => {
            if !*controlled {
                let selected_group = group.clone();
                for (i, entry) in entries.iter_mut().enumerate() {
                    if let ContextEntryKind::Radio {
                        group,
                        checked,
                        controlled: false,
                    } = &mut entry.kind
                    {
                        if *group == selected_group {
                            *checked = i == index;
                        }
                    }
                }
            }
            true
        }
        _ => false,
    }
}

/// Reset the local state of unchecked/checked entries when their panel unmounts.
pub fn reset_context_checks(entries: &mut [ContextEntry]) {
    for entry in entries {
        if let ContextEntryKind::Checkbox {
            checked,
            initial,
            controlled: false,
        } = &mut entry.kind
        {
            *checked = *initial;
        }
        reset_context_checks(&mut entry.children);
    }
}

pub fn context_dropdown(entries: &[ContextEntry]) -> Dropdown {
    let mut model = Dropdown::builder();
    for row in entries {
        model = if row.disabled || row.is_heading() {
            model.item_disabled(&row.label)
        } else if row.children.is_empty() {
            model.item(&row.label)
        } else {
            let children = row
                .children
                .iter()
                .fold(MenuList::builder(), |menu, child| {
                    if child.disabled || child.is_heading() {
                        menu.item_disabled(&child.label)
                    } else {
                        menu.item(&child.label)
                    }
                });
            model.submenu(&row.label, children.build())
        };
    }
    model.build()
}

pub fn point_menu_rect(point: Point, size: Size, viewport: Size, side: Side, rtl: bool) -> Rect {
    let mut point = point;
    match side {
        Side::Left | Side::Right => point.y += size.height * 0.5 + 4.0,
        Side::Top | Side::Bottom => {
            point.x += if rtl {
                -(size.width * 0.5 + 4.0)
            } else {
                size.width * 0.5 + 4.0
            }
        }
    }
    place_anchored(Anchor::Point(point), size, side, 0.0, viewport)
}

/// Keep a submenu beside its row when it fits. On narrow viewports place
/// it below that row instead of covering the active branch.
pub fn context_submenu_rect(row: Rect, size: Size, viewport: Size, rtl: bool) -> Rect {
    let gap = 4.0;
    let left = row.origin.x >= size.width + gap;
    let right = viewport.width - row.origin.x - row.size.width >= size.width + gap;
    if left || right {
        let side = if left && (rtl || !right) {
            Side::Left
        } else {
            Side::Right
        };
        let aligned = Rect::new(row.origin, Size::new(row.size.width, size.height));
        place_anchored(Anchor::Element(aligned), size, side, gap, viewport)
    } else {
        let start = if rtl {
            row.origin.x + row.size.width - size.width - 4.0
        } else {
            row.origin.x + 4.0
        };
        let aligned = Rect::new(
            Point::new(start, row.origin.y),
            Size::new(size.width, row.size.height),
        );
        place_anchored(Anchor::Element(aligned), size, Side::Bottom, 0.0, viewport)
    }
}

pub fn side_from_props(props: &Value) -> Side {
    match props["side"].as_str() {
        Some("top") => Side::Top,
        Some("left") => Side::Left,
        Some("bottom") => Side::Bottom,
        _ => Side::Right,
    }
}
