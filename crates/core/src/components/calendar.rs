//! Retained calendar composition backed by a civil-date model. Navigation
//! mutates existing cells so keyboard focus need not outlive a removed node.
use std::{cell::Cell, rc::Rc};

use mikui_runtime::view_geometry::{
    ContentInsets, ContentWidth, ElementAttributes, EqualShare, ShownAt, Square, ViewGeometry,
    WideSquare,
};
use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};

use crate::headless::{CalendarDate, CalendarLocale, CalendarRange};

use mikui_style::element::{ChoiceField, LabelBox, ListMinWidth};

use super::{
    Button, ButtonIconPosition, ButtonSize, Component, LowerToTree, LoweringRegistry, Select, Text,
    View,
};

const STATE: &str = "calendar_state";
const ROOT: &str = "calendar-root";
const MONTH: &str = "calendar-month";
const ROW: &str = "calendar-week";
pub const DAY: &str = "calendar-day";
const PREVIOUS: &str = "calendar-previous-month";
const NEXT: &str = "calendar-next-month";
const YEAR_PICKER: &str = "calendar-year-picker";
const MONTH_PICKER: &str = "calendar-month-picker";
const CAPTION: &str = "calendar-caption";
const PRESET: &str = "calendar-preset";
const WEEK_NUMBER: &str = "calendar-week-number";
const WEEK_NUMBER_TEXT: &str = "calendar-week-number-text";
const BLANK: &str = "calendar-blank";
/// Weekday names and week numbers keep the line height ratio around them.
const SMALL_TEXT: &str = "text-[0.8rem] text-muted-foreground text-center";
/// The viewport width from which months stand side by side and cells may grow.
const WIDE_FROM: f32 = mikui_runtime::style::BREAKPOINT_MD_PX;

pub struct Calendar {
    state: Value,
    class: String,
    presets: Vec<(String, CalendarDate)>,
    /// Where the root's node goes, for a preset row that stands elsewhere.
    detached: Option<Rc<Cell<Option<NodeId>>>>,
    origin: crate::origin::Origin,
}

/// A Calendar's preset buttons as a row of their own, from
/// [Calendar::preset_row].
pub struct CalendarPresets {
    presets: Vec<(String, CalendarDate)>,
    button_class: String,
    calendar: Rc<Cell<Option<NodeId>>>,
    origin: crate::origin::Origin,
}

impl CalendarPresets {
    /// Add utility classes to every button.
    pub fn button_class(mut self, class: impl Into<String>) -> Self {
        self.button_class = class.into();
        self
    }
}

impl Component for CalendarPresets {}

impl LowerToTree for CalendarPresets {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let row = lower_presets(tree, parent, registry, &self.presets, &self.button_class)?;
        if let Some(root) = self.calendar.get() {
            let buttons = tree.get(row).map(|node| node.children.clone());
            for id in buttons.into_iter().flatten() {
                tree.set_binding(id, PresetTarget(root));
                tree.declare_ids::<PresetTarget>(id);
            }
        }
        Ok(row)
    }
}

/// The calendar that a preset outside it sets.
#[derive(Clone, Copy, PartialEq)]
struct PresetTarget(NodeId);

impl mikui_runtime::reconcile::RemapIds for PresetTarget {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self(ids.node(self.0))
    }
}

/// Whether this preset button stands outside its calendar.
pub fn is_detached_preset(tree: &AppTree, id: NodeId) -> bool {
    tree.binding::<PresetTarget>(id).is_some()
}

fn lower_presets(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    presets: &[(String, CalendarDate)],
    button_class: &str,
) -> Result<NodeId, ClassParseError> {
    let row = View::new()
        .class("calendar-presets flex flex-wrap w-full gap-2")
        .lower_to_tree(tree, parent, registry)?;
    for (label, date) in presets {
        let date = date_number(*date);
        let id = Button::new(label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .class(format!("{PRESET} calendar-date-{date} {button_class}"))
            .on_press(|| {})
            .lower_to_tree(tree, row, registry)?;
        // The canvas's `flex-1`: equal shares of a line, not text plus a share.
        if button_class.split_whitespace().any(|c| c == "flex-1") {
            tree.set_presentation(id, EqualShare);
        }
    }
    Ok(row)
}

impl Calendar {
    /// A calendar begins on the supplied day, without an implicit selection.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(today: CalendarDate) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            state: json!({"today": date_number(today), "view": date_number(today), "active": date_number(today),
              "start": date_number(CalendarDate::new(1900, 1, 1).unwrap()), "end": date_number(CalendarDate::MAX),
              "months": 1, "cell": 28}),
            class: String::new(),
            presets: Vec::new(),
            detached: None,
        }
    }

    pub fn month(mut self, date: CalendarDate) -> Self {
        self.state["view"] = json!(date_number(date));
        self.state["active"] = json!(date_number(date));
        self
    }

    pub fn selected(mut self, date: CalendarDate) -> Self {
        self.state["selected"] = json!(date_number(date));
        self
    }

    pub fn range_mode(mut self, selected: Option<CalendarRange>) -> Self {
        self.state["range_mode"] = json!(true);
        if let Some(selected) = selected {
            self.state["selected"] = json!(date_number(selected.start()));
            self.state["selected_end"] = json!(date_number(selected.end()));
        }
        self
    }

    pub fn caption_dropdown(mut self, years: CalendarRange) -> Self {
        self.state["dropdown"] = json!(true);
        self.state["start"] = json!(date_number(years.start()));
        self.state["end"] = json!(date_number(years.end()));
        self
    }

    pub fn long_month_names(mut self, long: bool) -> Self {
        self.state["long_month_names"] = json!(long);
        self
    }

    pub fn months(mut self, months: u8) -> Self {
        self.state["months"] = json!(months.clamp(1, 2));
        self
    }

    pub fn cell_size(mut self, pixels: u32) -> Self {
        self.state["cell"] = json!(pixels.clamp(20, 64));
        self
    }

    /// Use cells of this side from a viewport 768 px wide. Below that they
    /// keep [`Self::cell_size`].
    pub fn wide_cell_size(mut self, pixels: u32) -> Self {
        self.state["wide_cell"] = json!(pixels.clamp(20, 64));
        self
    }

    pub fn padding(mut self, pixels: u32) -> Self {
        self.state["padding"] = json!(pixels.min(32) / 4);
        self
    }

    pub fn fixed_weeks(mut self, fixed: bool) -> Self {
        self.state["fixed_weeks"] = json!(fixed);
        self
    }

    pub fn bordered(mut self, bordered: bool) -> Self {
        self.state["bordered"] = json!(bordered);
        self
    }

    pub fn week_numbers(mut self, show: bool) -> Self {
        self.state["week_numbers"] = json!(show);
        self
    }

    pub fn locale(mut self, locale: CalendarLocale) -> Self {
        self.state["locale"] = json!(locale.code());
        self
    }

    /// Disable individual dates and draw a line through them.
    pub fn unavailable(mut self, dates: impl IntoIterator<Item = CalendarDate>) -> Self {
        self.state["unavailable"] = json!(dates.into_iter().map(date_number).collect::<Vec<_>>());
        self
    }

    /// Add a secondary label per weekday, ordered Monday through Sunday.
    pub fn weekday_annotations(mut self, labels: [&str; 7]) -> Self {
        self.state["annotations"] = json!(labels);
        self
    }

    /// Add a button that sets selection and navigates to the preset date.
    pub fn preset(mut self, label: impl Into<String>, date: CalendarDate) -> Self {
        self.presets.push((label.into(), date));
        self
    }

    /// Take the presets added so far as a row that stands outside the calendar,
    /// such as in a CardFooter. Add the row to the page after the calendar.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn preset_row(&mut self) -> CalendarPresets {
        CalendarPresets {
            presets: std::mem::take(&mut self.presets),
            button_class: String::new(),
            calendar: self.detached.get_or_insert_with(Default::default).clone(),
            origin: crate::origin::Origin::caller(),
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

fn date_number(date: CalendarDate) -> u32 {
    u32::from(date.year()) * 10000 + u32::from(date.month()) * 100 + u32::from(date.day())
}

fn date(value: &Value) -> Option<CalendarDate> {
    let value = value.as_u64()?;
    CalendarDate::new(
        (value / 10000).try_into().ok()?,
        (value / 100 % 100) as u8,
        (value % 100) as u8,
    )
}

fn locale(state: &Value) -> CalendarLocale {
    CalendarLocale::from_code(state["locale"].as_str().unwrap_or("en"))
}

fn side(state: &Value) -> u32 {
    state["cell"].as_u64().unwrap_or(28) as u32
}

fn month_count(state: &Value) -> usize {
    state["months"].as_u64().unwrap_or(1) as usize
}

fn bounds(state: &Value) -> (CalendarDate, CalendarDate) {
    (
        date(&state["start"]).unwrap_or(CalendarDate::MIN),
        date(&state["end"]).unwrap_or(CalendarDate::MAX),
    )
}

fn selectable(state: &Value, day: CalendarDate) -> bool {
    let (start, end) = bounds(state);
    (start..=end).contains(&day)
        && !state["unavailable"]
            .as_array()
            .is_some_and(|dates| dates.contains(&json!(date_number(day))))
}

fn month_end(locale: CalendarLocale, first: CalendarDate) -> CalendarDate {
    locale
        .offset_month(first, 1)
        .and_then(|next| next.checked_add_days(-1))
        .unwrap_or(CalendarDate::MAX)
}

fn month_days(first: CalendarDate, last: CalendarDate) -> impl Iterator<Item = CalendarDate> {
    std::iter::successors(Some(first), move |&day| {
        (day < last).then(|| day.checked_add_days(1)).flatten()
    })
}

fn sync_active_date(state: &mut Value) {
    let Some(view) = date(&state["view"]) else {
        return;
    };
    let locale = locale(state);
    let months =
        (0..month_count(state)).filter_map(|index| locale.offset_month(view, index as i32));
    let active = date(&state["active"])
        .filter(|&day| {
            selectable(state, day)
                && months
                    .clone()
                    .any(|first| locale.offset_month(day, 0) == Some(first))
        })
        .or_else(|| {
            months
                .flat_map(|first| month_days(first, month_end(locale, first)))
                .find(|&day| selectable(state, day))
        });
    state["active"] = json!(active.map(date_number));
}

pub fn has_token(node: &mikui_runtime::Node, class: &str) -> bool {
    node.class
        .raw()
        .split_whitespace()
        .any(|token| token == class)
}

pub fn cell_width(node: &mikui_runtime::Node) -> Option<f32> {
    node.class
        .raw()
        .split_whitespace()
        .find_map(|token| token.strip_prefix("calendar-cell-")?.parse().ok())
}

pub fn is_root(node: &mikui_runtime::Node) -> bool {
    has_token(node, ROOT)
}

/// The cell sides of a Calendar: below 768 px, and from there up.
pub fn cell_sides(tree: &AppTree, root: NodeId) -> Option<(u32, u32)> {
    let (_, state) = state_for(tree, root)?;
    Some((side(&state), wide_side(&state)))
}

pub fn padding_width(tree: &AppTree, root: NodeId) -> Option<u32> {
    state_for(tree, root).map(|(_, state)| padding(&state))
}

fn padding(state: &Value) -> u32 {
    4 * state["padding"].as_u64().unwrap_or(2) as u32
}

fn wide_side(state: &Value) -> u32 {
    state["wide_cell"]
        .as_u64()
        .map_or_else(|| side(state), |wide| wide as u32)
}

pub fn is_button(node: &mikui_runtime::Node) -> bool {
    [DAY, PREVIOUS, NEXT, PRESET]
        .into_iter()
        .any(|class| has_token(node, class))
}

pub fn is_picker(node: &mikui_runtime::Node) -> bool {
    has_token(node, YEAR_PICKER) || has_token(node, MONTH_PICKER)
}

pub fn is_tab_stop(node: &mikui_runtime::Node) -> bool {
    // Only native action buttons participate in the grid's roving focus.
    // Link buttons render as anchors and keep their own sequential stop.
    let mikui_runtime::NodeKind::Button(button) = &node.kind else {
        return true;
    };
    button
        .details
        .as_ref()
        .is_some_and(|details| details.href.is_some())
        || !has_token(node, DAY)
        || has_token(node, "calendar-active")
}

pub fn day_date(node: &mikui_runtime::Node) -> Option<CalendarDate> {
    node.class.raw().split_whitespace().find_map(|token| {
        let value: u64 = token.strip_prefix("calendar-date-")?.parse().ok()?;
        date(&json!(value))
    })
}

fn ancestor(tree: &AppTree, id: NodeId, class: &str) -> Option<NodeId> {
    let mut node = tree.get(id)?;
    while !has_token(node, class) {
        node = tree.get(node.parent?)?;
    }
    Some(node.id)
}

fn state_for(tree: &AppTree, root: NodeId) -> Option<(NodeId, Value)> {
    let id = *tree.get(root)?.children.first()?;
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == STATE => Some((id, props.clone())),
        _ => None,
    }
}

fn descendant_ids(tree: &AppTree, root: NodeId) -> Vec<NodeId> {
    let mut pending = vec![root];
    let mut result = Vec::new();
    while let Some(id) = pending.pop() {
        if let Some(node) = tree.get(id) {
            result.push(id);
            pending.extend(node.children.iter().rev());
        }
    }
    result
}

pub fn control_slot(node: &mikui_runtime::Node) -> Option<&'static str> {
    [
        ROOT,
        MONTH,
        ROW,
        DAY,
        PREVIOUS,
        NEXT,
        PRESET,
        WEEK_NUMBER,
        WEEK_NUMBER_TEXT,
        "calendar-weekday",
        CAPTION,
        MONTH_PICKER,
        YEAR_PICKER,
    ]
    .into_iter()
    .find(|class| has_token(node, class))
}

impl Component for Calendar {}

impl LowerToTree for Calendar {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        sync_active_date(&mut self.state);
        let state = &self.state;
        let locale = locale(state);
        let pad = state["padding"].as_u64().unwrap_or(2);
        let bordered = state["bordered"] == true;
        let frame = if bordered {
            "calendar-bordered border rounded-lg"
        } else {
            ""
        };
        let two = month_count(state) > 1;
        let layout = if two {
            "calendar-multimonth md:flex-row"
        } else {
            ""
        };
        let class = format!(
            "{ROOT} flex flex-col gap-4 p-{pad} {layout} {frame} {}",
            self.class
        );
        let root = View::new()
            .class(class)
            .direction(locale.direction())
            .lower_to_tree(tree, parent, registry)?;
        if let Some(slot) = &self.detached {
            slot.set(Some(root));
        }
        // As wide as its content, and the border adds to it.
        tree.set_presentation(root, ContentWidth);
        if bordered {
            tree.set_presentation(
                root,
                ContentInsets {
                    inline: 1.,
                    top: 1.,
                    bottom: 1.,
                },
            );
        }
        tree.push_custom(root, STATE, state.clone(), "hidden")?;
        let cell = side(state);
        let week_numbers = state["week_numbers"] == true;
        for month_index in 0..month_count(state) {
            let month = View::new()
                .class(format!("{MONTH} flex flex-col gap-2"))
                .lower_to_tree(tree, root, registry)?;
            let caption = View::new()
                .class("calendar-header mb-2 flex items-center justify-between w-full")
                .lower_to_tree(tree, month, registry)?;
            // One Previous and one Next for all the months. Side by side they
            // stand at the two ends, and under each other in the first header.
            let rtl = locale.direction() == mikui_runtime::Direction::Rtl;
            let next = || {
                action_button("", NEXT, cell)
                    .icon(ButtonIconPosition::Start, chevron(!rtl))
                    .accessible_name("Next month")
            };
            if month_index == 0 {
                action_button("", PREVIOUS, cell)
                    .icon(ButtonIconPosition::Start, chevron(rtl))
                    .accessible_name("Previous month")
                    .lower_to_tree(tree, caption, registry)?;
                lower_caption(tree, caption, registry, state)?;
                let id = next().lower_to_tree(tree, caption, registry)?;
                if two {
                    shown_at(tree, id, false);
                    let spacer = lower_spacer(tree, caption, registry, cell)?;
                    shown_at(tree, spacer, true);
                }
            } else {
                lower_spacer(tree, caption, registry, cell)?;
                Text::new("")
                    .class(format!("{CAPTION} text-sm text-center font-medium flex-1"))
                    .lower_to_tree(tree, caption, registry)?;
                let id = next().lower_to_tree(tree, caption, registry)?;
                shown_at(tree, id, true);
                let spacer = lower_spacer(tree, caption, registry, cell)?;
                shown_at(tree, spacer, false);
            }
            let headings = View::new()
                .class("calendar-weekdays flex items-center")
                .lower_to_tree(tree, month, registry)?;
            if week_numbers {
                Text::new("")
                    .class(format!(
                        "calendar-week-number-heading calendar-cell-{cell} {SMALL_TEXT}"
                    ))
                    .lower_to_tree(tree, headings, registry)?;
            }
            for day in locale.weekdays() {
                let id = Text::new(day)
                    .class(format!("calendar-weekday {SMALL_TEXT} flex-1"))
                    .lower_to_tree(tree, headings, registry)?;
                tree.set_presentation(id, EqualShare);
            }
            for _ in 0..6 {
                let row = View::new()
                    .class(format!("{ROW} flex items-center"))
                    .lower_to_tree(tree, month, registry)?;
                if week_numbers {
                    View::new()
                        .class(format!(
                            "{WEEK_NUMBER} calendar-cell-{cell} flex items-center justify-center"
                        ))
                        .child(Text::new("").class(format!("{WEEK_NUMBER_TEXT} {SMALL_TEXT}")))
                        .lower_to_tree(tree, row, registry)?;
                }
                for _ in 0..7 {
                    action_button("", DAY, cell).lower_to_tree(tree, row, registry)?;
                }
            }
        }
        if !self.presets.is_empty() {
            lower_presets(tree, root, registry, &self.presets, "")?;
        }
        sync(tree, root, state);
        let wide = wide_side(state);
        if !self.presets.is_empty() {
            // The presets wrap inside the grid's width instead of widening it.
            let columns = if week_numbers { 8 } else { 7 };
            let months = month_count(state) as u32;
            let frame = 8 * pad as u32 + if bordered { 2 } else { 0 };
            tree.set_presentation(
                root,
                ViewGeometry {
                    max_width: Some(wide * columns * months + 16 * (months - 1) + frame),
                    ..Default::default()
                },
            );
        }
        for id in descendant_ids(tree, root) {
            if tree.get(id).and_then(cell_width).is_some() {
                tree.set_presentation(id, Square(cell));
                if wide != cell {
                    tree.set_presentation(
                        id,
                        WideSquare {
                            from: WIDE_FROM,
                            side: wide,
                        },
                    );
                }
            }
        }
        Ok(root)
    }
}

/// Show only from the wide width up, or only below it.
fn shown_at(tree: &mut AppTree, id: NodeId, wide: bool) {
    tree.set_presentation(
        id,
        ShownAt {
            from: WIDE_FROM,
            narrow: !wide,
            wide,
        },
    );
}

/// The room of an arrow, so that a caption stays centred and its row keeps the
/// height of a cell.
fn lower_spacer(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    cell: u32,
) -> Result<NodeId, ClassParseError> {
    View::new()
        .class(format!("calendar-spacer calendar-cell-{cell} shrink-0"))
        .lower_to_tree(tree, parent, registry)
}

fn action_button(label: &str, class: &str, cell: u32) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .class(format!("{class} calendar-cell-{cell} shrink-0"))
        .on_press(|| {})
}

fn chevron(points_right: bool) -> mikui_vector::Document {
    use mikui_vector::{
        Affine2, Bounds, Document, FillRule, Paint, PathCommand, Shape, Stroke, Vec2, VectorPath,
        ViewBox,
    };
    let (ends, tip) = if points_right {
        (9.0, 15.0)
    } else {
        (15.0, 9.0)
    };
    let path = VectorPath {
        commands: vec![
            PathCommand::MoveTo(Vec2::new(ends, -18.0)),
            PathCommand::LineTo(Vec2::new(tip, -12.0)),
            PathCommand::LineTo(Vec2::new(ends, -6.0)),
        ],
        fill: FillRule::NonZero,
        transform: Affine2::IDENTITY,
        bounds: Bounds::new(Vec2::new(9.0, -18.0), Vec2::new(15.0, -6.0)),
    };
    Document {
        width: Some(24.0),
        height: Some(24.0),
        view_box: Some(ViewBox {
            min_x: 0.0,
            min_y: 0.0,
            width: 24.0,
            height: 24.0,
        }),
        shapes: vec![Shape {
            path,
            fill: None,
            fill_path: None,
            stroke: Some((Stroke::new(2.0), Paint::CurrentColor { opacity: 1.0 })),
        }],
    }
}

fn lower_caption(
    tree: &mut AppTree,
    header: NodeId,
    registry: &LoweringRegistry,
    state: &Value,
) -> Result<(), ClassParseError> {
    if state["dropdown"] != true {
        Text::new("")
            .class(format!("{CAPTION} text-sm text-center font-medium"))
            .lower_to_tree(tree, header, registry)?;
        return Ok(());
    }
    let wrapper = View::new()
        .class("calendar-pickers flex items-center justify-center")
        .lower_to_tree(tree, header, registry)?;
    tree.set_presentation(
        wrapper,
        ViewGeometry {
            gap: Some(6),
            ..Default::default()
        },
    );
    let locale = locale(state);
    let long = state["long_month_names"] == true;
    let mut months = (1..=12).fold(
        Select::native("Choose the month")
            .small(true)
            .class(MONTH_PICKER),
        |select, month| select.option(locale.month_name(month, !long)),
    );
    let months = months.lower_to_tree(tree, wrapper, registry)?;
    compact_picker(tree, months, if long { 104. } else { 72. });
    let (start, end) = bounds(state);
    let mut years = (locale.parts(start).0..=locale.parts(end).0).rev().fold(
        Select::native("Choose the year")
            .small(true)
            .class(YEAR_PICKER),
        |select, year| select.option(locale.number(year)),
    );
    let years = years.lower_to_tree(tree, wrapper, registry)?;
    compact_picker(tree, years, 64.);
    Ok(())
}

/// Border 1, padding 6 and 4, gap 4 and a 14 px icon around the chosen label.
const PICKER_INSET: f32 = 30.;

fn compact_picker(tree: &mut AppTree, id: NodeId, list_width: f32) {
    // The pickers follow the calendar's month, not a choice of their own.
    tree.set_facts(id, &mikui_runtime::reconcile::Facts::NONE);
    if let Some(field) = tree.presentation::<ChoiceField>(id).copied() {
        tree.set_presentation(
            id,
            ChoiceField {
                height: 26.,
                radius: 8.,
                padding_start: 6.,
                padding_end: PICKER_INSET - 8.,
                icon_size: 14.,
                icon_inset: 5.,
                ..field
            },
        );
    }
    tree.set_presentation(id, ListMinWidth(list_width));
    if let Some(NodeKind::Custom { props, .. }) = tree.get_mut(id).map(|node| &mut node.kind) {
        props["visible_rows"] = json!(6);
    }
}

/// A closed picker is as wide as the label it shows.
fn fit_picker(tree: &mut AppTree, id: NodeId) {
    let (Some(field), Some(NodeKind::Custom { props, .. })) = (
        tree.presentation::<ChoiceField>(id).copied(),
        tree.get(id).map(|node| &node.kind),
    ) else {
        return;
    };
    let sizing = LabelBox {
        labels: vec![super::select::trigger_label(props).to_owned()],
        font_size: field.font_size,
        line_height: field.line_height,
        inline_inset: PICKER_INSET,
        height: field.height,
    };
    tree.set_presentation(id, sizing);
}

fn sync(tree: &mut AppTree, root: NodeId, state: &Value) {
    let locale = locale(state);
    let side = side(state);
    let view = date(&state["view"]).expect("Calendar always has a view");
    let selected = date(&state["selected"]);
    let end = date(&state["selected_end"]);
    let active = date(&state["active"]);
    let today = date(&state["today"]);
    let (start, limit) = bounds(state);
    let months: Vec<_> = descendant_ids(tree, root)
        .into_iter()
        .filter(|&id| tree.get(id).is_some_and(|node| has_token(node, MONTH)))
        .collect();
    for (index, id) in months.into_iter().enumerate() {
        let Some(month) = locale.offset_month(view, index as i32) else {
            continue;
        };
        let (year, number, _) = locale.parts(month);
        let caption = format!(
            "{} {}",
            locale.month_name(number, false),
            locale.number(year)
        );
        let cells = locale.grid(month, state["fixed_weeks"] == true);
        let mut row = 0;
        for child in descendant_ids(tree, id).into_iter().skip(1) {
            let Some(node) = tree.get(child) else {
                continue;
            };
            match control_slot(node) {
                Some(CAPTION) => {
                    tree.set_text(child, &caption);
                }
                Some(PREVIOUS) => update_nav(
                    tree,
                    child,
                    PREVIOUS,
                    side,
                    locale
                        .offset_month(view, -1)
                        .is_none_or(|last| locale.parts(last).0 < locale.parts(start).0),
                ),
                Some(NEXT) => update_nav(
                    tree,
                    child,
                    NEXT,
                    side,
                    locale
                        .offset_month(view, month_count(state) as i32)
                        .is_none_or(|next| next > limit),
                ),
                Some(MONTH_PICKER) => update_picker(tree, child, usize::from(number - 1)),
                Some(YEAR_PICKER) => {
                    update_picker(tree, child, (locale.parts(limit).0 - year).max(0) as usize)
                }
                Some(ROW) => {
                    let week = &cells[row * 7..row * 7 + 7];
                    row += 1;
                    let children = node.children.clone();
                    let shown = week.iter().any(Option::is_some);
                    let _ = tree.set_class(
                        child,
                        if shown {
                            "calendar-week flex items-center"
                        } else {
                            "calendar-week hidden"
                        },
                    );
                    let dates = children.iter().rev().take(7).rev().copied();
                    if children.len() == 8 {
                        let number = week
                            .iter()
                            .flatten()
                            .next()
                            .map(|&day| {
                                // Two digits, in the locale's own.
                                let week = locale.week_number(day);
                                let zero = if week < 10 {
                                    locale.number(0)
                                } else {
                                    String::new()
                                };
                                zero + &locale.number(week)
                            })
                            .unwrap_or_default();
                        let text = tree.get(children[0]).map(|cell| cell.children[0]);
                        if let Some(text) = text {
                            tree.set_text(text, &number);
                        }
                    }
                    for (id, day) in dates.zip(week) {
                        let mut class = format!("{DAY} calendar-cell-{side} shrink-0");
                        let mut label = String::new();
                        let mut full = String::new();
                        let mut disabled = true;
                        let mut variant = ButtonVariant::Ghost;
                        // Days of another month beyond the first or last one
                        // that can be reached keep their cell, empty.
                        let reachable = |day: &CalendarDate| {
                            let shown = locale.offset_month(*day, 0);
                            shown == Some(month)
                                || (shown >= locale.offset_month(start, 0)
                                    && shown <= locale.offset_month(limit, 0))
                        };
                        let day = day.filter(reachable);
                        if day.is_none() {
                            class.push_str(&format!(" {BLANK}"));
                        }
                        if let Some(day) = day {
                            let (_, _, day_of_month) = locale.parts(day);
                            let outside = locale.offset_month(day, 0) != Some(month);
                            class.push_str(&format!(" calendar-date-{}", date_number(day)));
                            label = locale.number(day_of_month);
                            full = day.to_string();
                            disabled = !selectable(state, day);
                            if state["unavailable"]
                                .as_array()
                                .is_some_and(|dates| dates.contains(&json!(date_number(day))))
                            {
                                class.push_str(" calendar-unavailable");
                            }
                            if !outside {
                                if day_of_month > 0 {
                                    if let Some(annotation) =
                                        state["annotations"][usize::from(day.weekday())].as_str()
                                    {
                                        label.push('\n');
                                        label.push_str(annotation);
                                    }
                                }
                            } else {
                                class.push_str(" calendar-outside");
                            }
                            if !outside && !disabled && active == Some(day) {
                                class.push_str(" calendar-active");
                            }
                            if today == Some(day) {
                                class.push_str(" calendar-today");
                            }
                            if selected == Some(day) || end == Some(day) {
                                variant = ButtonVariant::Primary;
                                class.push_str(" calendar-selected");
                                // A range rounds and backs its two ends.
                                if state["range_mode"] == true {
                                    if selected == Some(day) {
                                        class.push_str(" calendar-range-start");
                                    }
                                    if end == Some(day) {
                                        class.push_str(" calendar-range-end");
                                    }
                                }
                            } else if selected.is_some_and(|start| start < day)
                                && end.is_some_and(|end| day < end)
                            {
                                variant = ButtonVariant::Secondary;
                                class.push_str(" calendar-range-middle");
                            }
                        }
                        set_day(tree, id, label, full, disabled, variant, &class);
                        // An empty cell is nothing to assistive tools.
                        if day.is_none() {
                            let hidden = vec![("aria-hidden", "true".to_owned())];
                            tree.set_presentation(id, ElementAttributes(hidden));
                        } else if tree.presentation::<ElementAttributes>(id).is_some() {
                            tree.set_presentation(id, ElementAttributes(Vec::new()));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn set_day(
    tree: &mut AppTree,
    id: NodeId,
    label: String,
    name: String,
    disabled: bool,
    variant: ButtonVariant,
    class: &str,
) {
    let Some(NodeKind::Button(props)) = tree.get_mut(id).map(|node| &mut node.kind) else {
        return;
    };
    if let Some(details) = &mut props.details {
        details.accessible_name = Some(name);
    }
    let action = props.on_press;
    tree.set_button_props(id, &label, variant, action);
    tree.set_button_state(id, &label, disabled);
    let _ = tree.set_class(id, class);
}

fn update_nav(tree: &mut AppTree, id: NodeId, class: &str, side: u32, disabled: bool) {
    let Some(NodeKind::Button(button)) = tree.get(id).map(|node| &node.kind) else {
        return;
    };
    let label = button.label.clone();
    tree.set_button_state(id, &label, disabled);
    let _ = tree.set_class(id, &format!("{class} calendar-cell-{side} shrink-0"));
}

fn update_picker(tree: &mut AppTree, id: NodeId, index: usize) {
    let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind) else {
        return;
    };
    let mut props = props.clone();
    props["selected"] = json!(index);
    if props["open"] != true {
        props["highlighted"] = json!(index);
    }
    tree.set_custom_props(id, &props);
    fit_picker(tree, id);
}

fn set_view(state: &mut Value, day: CalendarDate) {
    state["view"] = json!(date_number(day));
    state["active"] = json!(date_number(day));
    sync_active_date(state);
}

/// Current selected start and end dates of a retained Calendar.
pub fn selection(tree: &AppTree, root: NodeId) -> Option<(CalendarDate, Option<CalendarDate>)> {
    let (_, state) = state_for(tree, root)?;
    Some((date(&state["selected"])?, date(&state["selected_end"])))
}

/// Reflect a date typed into a companion field in the retained Calendar.
pub fn set_date(tree: &mut AppTree, root: NodeId, selected: CalendarDate) -> bool {
    let Some((id, mut state)) = state_for(tree, root) else {
        return false;
    };
    if !selectable(&state, selected) {
        return false;
    }
    set_view(&mut state, selected);
    state["selected"] = json!(date_number(selected));
    state["selected_end"] = Value::Null;
    tree.set_custom_props(id, &state);
    sync(tree, root, &state);
    true
}

pub fn activate(tree: &mut AppTree, id: NodeId) -> Option<NodeId> {
    let node = tree.get(id)?;
    let NodeKind::Button(button) = &node.kind else {
        return None;
    };
    if button.disabled || !is_button(node) {
        return None;
    }
    let root = match tree.binding::<PresetTarget>(id) {
        Some(target) => target.0,
        None => ancestor(tree, id, ROOT)?,
    };
    let (state_id, mut state) = state_for(tree, root)?;
    let locale = locale(&state);
    let view = date(&state["view"])?;
    let delta = if has_token(node, PREVIOUS) {
        -1
    } else if has_token(node, NEXT) {
        1
    } else {
        0
    };
    if delta != 0 {
        set_view(&mut state, locale.offset_month(view, delta)?);
    } else {
        let day = day_date(node)?;
        if !selectable(&state, day) {
            return None;
        }
        let preset = has_token(node, PRESET);
        let visible = (0..month_count(&state))
            .any(|offset| locale.offset_month(view, offset as i32) == locale.offset_month(day, 0));
        if preset || !visible {
            set_view(&mut state, day);
        }
        state["active"] = json!(date_number(day));
        if state["range_mode"] == true {
            let current = date(&state["selected"]).zip(date(&state["selected_end"]));
            let selected = match current {
                None => Some((day, day)),
                Some((start, end)) if day == start && start == end => None,
                Some((start, end)) if day == start || day == end => Some((day, day)),
                Some((start, end)) if day < start => Some((day, end)),
                Some((start, _)) => Some((start, day)),
            };
            state["selected"] = json!(selected.map(|(start, _)| date_number(start)));
            state["selected_end"] = json!(selected.map(|(_, end)| date_number(end)));
        } else if date(&state["selected"]) == Some(day) && !preset {
            state["selected"] = Value::Null;
        } else {
            state["selected"] = json!(date_number(day));
            state["selected_end"] = Value::Null;
        }
    }
    tree.set_custom_props(state_id, &state);
    sync(tree, root, &state);
    Some(root)
}

pub fn change_caption(tree: &mut AppTree, id: NodeId, selection: usize) -> Option<NodeId> {
    let node = tree.get(id)?;
    if !is_picker(node) {
        return None;
    }
    let root = ancestor(tree, id, ROOT)?;
    let (state_id, mut state) = state_for(tree, root)?;
    let locale = locale(&state);
    let (mut year, mut month, _) = locale.parts(date(&state["view"])?);
    if has_token(node, MONTH_PICKER) {
        month = (selection + 1).try_into().ok()?;
    } else {
        year = locale.parts(bounds(&state).1).0 - i32::try_from(selection).ok()?;
    }
    let period = locale.month_start(year, month)?;
    set_view(&mut state, period);
    tree.set_custom_props(state_id, &state);
    sync(tree, root, &state);
    Some(root)
}

fn page_target(
    state: &Value,
    locale: CalendarLocale,
    day: CalendarDate,
    step: i32,
) -> Option<CalendarDate> {
    let first = locale.offset_month(day, step)?;
    let last = month_end(locale, first);
    let preferred = i32::from(locale.parts(day).2.min(locale.parts(last).2));
    month_days(first, last)
        .filter(|&candidate| selectable(state, candidate))
        .min_by_key(|&candidate| {
            let day = i32::from(locale.parts(candidate).2);
            ((day - preferred).abs(), -step * day)
        })
}

pub fn navigate(tree: &mut AppTree, id: NodeId, key: &str) -> Option<(NodeId, NodeId)> {
    let node = tree.get(id)?;
    if !has_token(node, DAY) {
        return None;
    }
    let root = ancestor(tree, id, ROOT)?;
    let (state_id, mut state) = state_for(tree, root)?;
    let locale = locale(&state);
    let day = day_date(node)?;
    let horizontal = if locale.direction() == mikui_runtime::Direction::Rtl {
        -1
    } else {
        1
    };
    let week_offset = i32::from((day.weekday() + 7 - locale.week_start()) % 7);
    let delta = match key {
        "ArrowLeft" => -horizontal,
        "ArrowRight" => horizontal,
        "ArrowUp" => -7,
        "ArrowDown" => 7,
        "Home" => -week_offset,
        "End" => 6 - week_offset,
        "PageUp" | "PageDown" => 0,
        _ => return None,
    };
    let step = if delta < 0 || key == "PageUp" { -1 } else { 1 };
    let target = if matches!(key, "PageUp" | "PageDown") {
        let Some(target) = page_target(&state, locale, day, step) else {
            return Some((root, id));
        };
        target
    } else {
        let mut target = day.checked_add_days(delta)?;
        let (start, end) = bounds(&state);
        while (start..=end).contains(&target) && !selectable(&state, target) {
            target = target.checked_add_days(step)?;
        }
        if !(start..=end).contains(&target) {
            return Some((root, id));
        }
        target
    };
    let view = date(&state["view"])?;
    let showing = (0..month_count(&state))
        .any(|offset| locale.offset_month(view, offset as i32) == locale.offset_month(target, 0));
    if showing {
        state["active"] = json!(date_number(target));
    } else {
        set_view(&mut state, target);
    }
    tree.set_custom_props(state_id, &state);
    sync(tree, root, &state);
    let focused = descendant_ids(tree, root).into_iter().find(|&id| {
        tree.get(id)
            .is_some_and(|node| has_token(node, "calendar-active"))
    })?;
    Some((root, focused))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn day(day: u8) -> CalendarDate {
        CalendarDate::new(2026, 1, day).unwrap()
    }

    fn control(tree: &AppTree, token: &str) -> NodeId {
        tree.nodes().find(|node| has_token(node, token)).unwrap().id
    }

    fn date_control(tree: &AppTree, date: CalendarDate) -> NodeId {
        tree.nodes()
            .find(|node| {
                day_date(node) == Some(date)
                    && has_token(node, DAY)
                    && !has_token(node, "calendar-outside")
            })
            .unwrap()
            .id
    }

    fn active_date(tree: &AppTree) -> Option<CalendarDate> {
        let mut stops = tree.nodes().filter(|node| {
            has_token(node, DAY)
                && is_tab_stop(node)
                && matches!(&node.kind, NodeKind::Button(button) if !button.disabled)
        });
        let active = stops.next().and_then(day_date);
        assert!(
            stops.next().is_none(),
            "the grid must have at most one Tab stop"
        );
        active
    }

    #[test]
    fn selecting_endpoints_updates_retained_range_and_skips_unavailable_dates() {
        let mut app = Mikui::new().child(
            Calendar::new(day(1))
                .range_mode(None)
                .unavailable([day(12)]),
        );
        let tree = app.tree_mut();
        let start = date_control(tree, day(10));
        let blocked = date_control(tree, day(12));
        let end = date_control(tree, day(14));
        assert!(activate(tree, blocked).is_none());
        activate(tree, start).unwrap();
        activate(tree, end).unwrap();
        assert!(has_token(tree.get(start).unwrap(), "calendar-selected"));
        assert!(has_token(tree.get(end).unwrap(), "calendar-selected"));
        let before = date_control(tree, day(11));
        let (_, target) = navigate(tree, before, "ArrowRight").unwrap();
        assert_eq!(day_date(tree.get(target).unwrap()), Some(day(13)));
        assert!(has_token(tree.get(target).unwrap(), "calendar-active"));
    }

    #[test]
    fn dropdown_commit_updates_the_grid_and_retains_caption_controls() {
        let range = CalendarRange::new(day(1), CalendarDate::new(2026, 12, 31).unwrap()).unwrap();
        let mut app = Mikui::new().child(Calendar::new(day(16)).caption_dropdown(range));
        let tree = app.tree_mut();
        let picker = control(tree, MONTH_PICKER);
        super::super::select::select(tree, picker, 1);
        let february = CalendarDate::new(2026, 2, 1).unwrap();
        assert_eq!(control(tree, MONTH_PICKER), picker);
        assert!(has_token(
            tree.get(date_control(tree, february)).unwrap(),
            "calendar-active"
        ));
    }

    /// The reference's arrows have the default button's 10 px corners, not a
    /// small icon button's 8.
    #[test]
    fn the_arrows_have_the_corners_of_a_default_button() {
        let mut app = Mikui::new().child(Calendar::new(day(1)));
        let tree = app.tree_mut();
        for arrow in [PREVIOUS, NEXT] {
            let id = control(tree, arrow);
            let Some(NodeKind::Button(button)) = tree.get(id).map(|node| &node.kind) else {
                panic!("{arrow} is a button");
            };
            let size = button.details.as_ref().and_then(|details| details.size);
            assert_eq!(size, Some(ButtonSize::Icon));
        }
    }

    #[test]
    fn initial_month_navigation_and_caption_use_an_enabled_grid_stop() {
        let february = CalendarDate::new(2026, 2, 1).unwrap();
        let march = CalendarDate::new(2026, 3, 1).unwrap();
        let range = CalendarRange::new(day(1), CalendarDate::new(2026, 12, 31).unwrap()).unwrap();
        let mut app =
            Mikui::new().child(Calendar::new(day(1)).caption_dropdown(range).unavailable([
                day(1),
                february,
                march,
            ]));
        let tree = app.tree_mut();
        assert_eq!(active_date(tree), Some(day(2)));
        let next = control(tree, NEXT);
        activate(tree, next).unwrap();
        assert_eq!(active_date(tree), february.checked_add_days(1));
        let picker = control(tree, MONTH_PICKER);
        super::super::select::select(tree, picker, 2);
        assert_eq!(active_date(tree), march.checked_add_days(1));
    }

    #[test]
    fn a_fully_unavailable_first_month_uses_the_second_displayed_month() {
        let unavailable = (1..=31).map(day);
        let app = Mikui::new().child(Calendar::new(day(12)).months(2).unavailable(unavailable));
        assert_eq!(active_date(app.tree()), CalendarDate::new(2026, 2, 1));
    }

    #[test]
    fn page_navigation_clamps_january_and_march_to_short_february() {
        for (year, end) in [(2026, 28), (2028, 29)] {
            for (month, key) in [(1, "PageDown"), (3, "PageUp")] {
                let start = CalendarDate::new(year, month, 31).unwrap();
                let mut app = Mikui::new().child(Calendar::new(start));
                let tree = app.tree_mut();
                let id = date_control(tree, start);
                let (_, focus) = navigate(tree, id, key).unwrap();
                let expected = CalendarDate::new(year, 2, end);
                assert_eq!(day_date(tree.get(focus).unwrap()), expected);
                assert_eq!(active_date(tree), expected);
            }
        }
    }

    #[test]
    fn paging_never_skips_an_entire_month_when_its_clamped_day_is_disabled() {
        let blocked = CalendarDate::new(2026, 2, 28).unwrap();
        let mut app = Mikui::new().child(Calendar::new(day(31)).unavailable([blocked]));
        let tree = app.tree_mut();
        let id = date_control(tree, day(31));
        let (_, target) = navigate(tree, id, "PageDown").unwrap();
        assert_eq!(
            day_date(tree.get(target).unwrap()),
            CalendarDate::new(2026, 2, 27)
        );
        assert_eq!(active_date(tree), CalendarDate::new(2026, 2, 27));
    }

    #[test]
    fn page_navigation_clamps_using_the_persian_month_length() {
        let locale = CalendarLocale::Persian;
        let start = locale
            .month_start(1404, 11)
            .unwrap()
            .checked_add_days(29)
            .unwrap();
        let mut app = Mikui::new().child(Calendar::new(start).locale(locale));
        let tree = app.tree_mut();
        let id = date_control(tree, start);
        let (_, target) = navigate(tree, id, "PageDown").unwrap();
        let date = day_date(tree.get(target).unwrap()).unwrap();
        assert_eq!(locale.parts(date), (1404, 12, 29));
        assert_eq!(active_date(tree), Some(date));
    }
}
