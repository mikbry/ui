//! Renderer-independent transcript positioning and read position.
//!
//! A host reports measured rows in document order. The model issues offsets
//! in the same coordinate system and exposes visibility and scroll affordances.

use mikui_runtime::{AccessRole, AccessSemantics};

pub(crate) const VIEWPORT_LABEL: &str = "Messages";
pub(crate) fn viewport_semantics() -> AccessSemantics {
    AccessSemantics {
        role: AccessRole::ScrollView,
        name: Some(VIEWPORT_LABEL.into()),
        ..Default::default()
    }
}
pub(crate) fn status_semantics(text: &str) -> AccessSemantics {
    AccessSemantics {
        role: AccessRole::Status,
        name: Some(text.into()),
        ..Default::default()
    }
}

const EDGE_THRESHOLD: f32 = 8.0;
const PREVIOUS_ITEM_PEEK: f32 = 64.0;
const POSITION_EPSILON: f32 = 0.5;

/// Where a transcript opens once rows have been measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Position {
    Start,
    #[default]
    End,
    /// Show the last anchored turn, or the end when the turn already fits.
    LastAnchor,
}

/// Alignment of the requested row in the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    End,
    Center,
    Nearest,
}

/// One measured row. Nonempty IDs must be unique and stable across observations.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// An empty ID represents a non-addressable row.
    pub id: String,
    /// Offset from the start of the scroll content, including content padding.
    pub top: f32,
    pub height: f32,
    /// Whether this row begins a turn, independently of message role.
    pub anchor: bool,
}

impl Item {
    fn addressable(&self) -> bool {
        !self.id.is_empty() && self.top.is_finite() && self.height.is_finite() && self.height >= 0.0
    }

    fn bottom(&self) -> f32 {
        (self.top + self.height).min(f32::MAX)
    }

    fn intersects(&self, top: f32, bottom: f32) -> bool {
        top < bottom && self.height > 0.0 && self.bottom() > top && self.top < bottom
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Command {
    Start,
    End,
    Message(String, Align),
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Free,
    Following,
    Anchored {
        id: String,
        needs_room: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: String,
    anchor: bool,
}

impl Row {
    fn matches(&self, item: &Item) -> bool {
        self.id == item.id && self.anchor == item.anchor
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Reader {
    id: String,
    viewport_top: f32,
}

#[derive(Clone, Copy)]
struct Metrics {
    viewport: f32,
    extent: f32,
}

impl Metrics {
    fn end(self, spacer: f32) -> f32 {
        ((self.extent - self.viewport) + spacer).clamp(0.0, f32::MAX)
    }

    fn clamp(self, offset: f32, spacer: f32) -> f32 {
        offset.clamp(0.0, self.end(spacer))
    }
}

/// Scroll commands, visible row IDs and reading position for one transcript.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageScroller {
    opening: Option<Position>,
    pending: Option<Command>,
    mode: Mode,
    rows: Vec<Row>,
    reader: Option<Reader>,
    last_offset: Option<f32>,
    last_viewport: f32,
    margin: f32,
    previous_item_peek: f32,
    edge_threshold: f32,
    padding: (f32, f32),
    auto_scroll: bool,
    preserve_prepend: bool,
    allow_spacer: bool,
    spacer: f32,
    scrollable: (bool, bool),
    current_anchor: Option<String>,
    visible: Vec<String>,
}

impl Default for MessageScroller {
    fn default() -> Self {
        Self::new(Position::default())
    }
}

impl MessageScroller {
    pub fn new(position: Position) -> Self {
        Self {
            opening: Some(position),
            pending: None,
            mode: Mode::Free,
            rows: Vec::new(),
            reader: None,
            last_offset: None,
            last_viewport: 0.,
            margin: 0.0,
            previous_item_peek: PREVIOUS_ITEM_PEEK,
            edge_threshold: EDGE_THRESHOLD,
            padding: (0.0, 0.0),
            auto_scroll: false,
            preserve_prepend: true,
            allow_spacer: false,
            spacer: 0.0,
            scrollable: (false, false),
            current_anchor: None,
            visible: Vec::new(),
        }
    }

    pub fn set_scroll_margin(&mut self, margin: f32) {
        self.margin = dimension(margin);
    }

    pub fn set_previous_item_peek(&mut self, peek: f32) {
        self.previous_item_peek = dimension(peek);
    }

    /// Distance from a real content edge still treated as being at that edge.
    pub fn set_scroll_edge_threshold(&mut self, threshold: f32) {
        self.edge_threshold = dimension(threshold);
    }

    /// Content padding already included in the observed row positions and extent.
    pub fn set_content_padding(&mut self, start: f32, end: f32) {
        self.padding = (dimension(start), dimension(end));
    }

    /// Follow the live bottom after opening or returning to it.
    pub fn set_auto_scroll(&mut self, enabled: bool) {
        if enabled
            && !self.auto_scroll
            && self.last_offset.is_some()
            && self.mode == Mode::Free
            && !self.scrollable.1
            && self.spacer == 0.0
        {
            self.mode = Mode::Following;
        } else if !enabled && self.mode == Mode::Following {
            self.mode = Mode::Free;
        }
        self.auto_scroll = enabled;
    }

    pub fn set_preserve_scroll_on_prepend(&mut self, enabled: bool) {
        self.preserve_prepend = enabled;
    }

    /// Reserve tail space when an exact alignment extends past the natural end.
    /// A host opting in must apply [`Self::tail_spacer_height`] on each observation
    /// before writing the requested offset.
    pub fn set_tail_spacer_enabled(&mut self, enabled: bool) {
        self.allow_spacer = enabled;
        if !enabled {
            self.spacer = 0.0;
        }
    }

    pub fn tail_spacer_height(&self) -> f32 {
        self.spacer
    }

    /// Release any current follow or turn hold on an explicit reader gesture.
    pub fn release(&mut self) {
        self.mode = Mode::Free;
    }

    /// Queue a jump. Before any rows are measured, keep the target until it
    /// mounts. With mounted rows, a missing ID is rejected.
    pub fn scroll_to_message(&mut self, id: &str, align: Align) -> bool {
        if id.is_empty() || (!self.rows.is_empty() && !self.rows.iter().any(|row| row.id == id)) {
            return false;
        }
        self.command(Command::Message(id.to_owned(), align));
        true
    }

    pub fn scroll_to_start(&mut self) {
        self.command(Command::Start);
    }

    pub fn scroll_to_end(&mut self) {
        self.command(Command::End);
    }

    fn command(&mut self, command: Command) {
        self.opening = None;
        self.pending = Some(command);
    }

    /// Reconcile one measured frame and return an offset to apply immediately.
    /// `extent` is the natural content height, including padding and excluding
    /// any tail spacer. Invalid geometry or a zero-height viewport waits for a
    /// later frame without consuming commands. Status and visibility represent
    /// the requested position, or the observed position when no move is needed.
    pub fn observe(
        &mut self,
        offset: f32,
        viewport: f32,
        extent: f32,
        items: &[Item],
    ) -> Option<f32> {
        if !offset.is_finite() || !viewport.is_finite() || viewport <= 0.0 || !extent.is_finite() {
            return None;
        }
        let metrics = Metrics {
            viewport,
            extent: extent.max(0.0),
        };
        let at = metrics.clamp(offset, self.spacer);
        let desired = self.reconcile(at, metrics, items);
        let desired = if changed(offset, desired) {
            desired
        } else {
            at
        };
        self.last_viewport = viewport;
        self.last_offset = Some(desired);
        self.remember_rows(items);
        self.publish(desired, metrics, items);
        changed(offset, desired).then_some(desired)
    }

    /// Last anchor that reached the reading line, even after it scrolls offscreen.
    pub fn current_anchor_id(&self) -> Option<&str> {
        self.current_anchor.as_deref()
    }

    /// Addressable rows intersecting the viewport below the reading line, in
    /// document order. The peek above the current turn is outside this region.
    pub fn visible_ids(&self) -> &[String] {
        &self.visible
    }

    /// Whether the viewport can move toward the start and end of real content.
    pub fn scrollable(&self) -> (bool, bool) {
        self.scrollable
    }

    fn reconcile(&mut self, offset: f32, metrics: Metrics, items: &[Item]) -> f32 {
        if let Some(command) = &self.pending {
            let target = match command {
                Command::Start => Some((0.0, false)),
                Command::End => Some((metrics.end(0.0), true)),
                Command::Message(id, align) => find(items, id).map(|item| {
                    (
                        self.offset_for(item, *align, offset, metrics.viewport, self.margin),
                        false,
                    )
                }),
            };
            if let Some((target, follow)) = target {
                let spacer = matches!(command, Command::Message(_, _));
                self.pending = None;
                self.mode = if follow && self.auto_scroll {
                    Mode::Following
                } else {
                    Mode::Free
                };
                return self.place(target, metrics, spacer);
            }
            return offset;
        }
        if !items.is_empty() {
            if let Some(opening) = self.opening.take() {
                return self.open(opening, metrics, items);
            }
        }
        if let Some(restore) = self.prepend_offset(items) {
            return metrics.clamp(restore, self.spacer);
        }
        let moved = self
            .last_offset
            .is_some_and(|last| changed(offset, metrics.clamp(last, self.spacer)));
        if moved {
            self.mode = if self.auto_scroll
                && metrics.end(0.0) - offset <= self.edge_threshold
                && self.spacer == 0.0
            {
                Mode::Following
            } else {
                Mode::Free
            };
        }
        if let Some(anchor) = self.new_anchor(items) {
            return self.hold(anchor, metrics);
        }
        if let Mode::Anchored { id, needs_room } = &self.mode {
            if let Some(item) = find(items, id) {
                let needed_room = *needs_room;
                let offset = self.hold(item, metrics);
                if self.auto_scroll
                    && needed_room
                    && matches!(
                        self.mode,
                        Mode::Anchored {
                            needs_room: false,
                            ..
                        }
                    )
                {
                    return self.open(Position::End, metrics, items);
                }
                return offset;
            }
            self.mode = Mode::Free;
        }
        // An edge caption can wrap after reaching the end. Preserve that
        // edge during viewport reflow, without following newly appended
        // content or overriding a move away from the edge.
        let resized_at_end = !moved
            && self.scrollable == (true, false)
            && self.spacer == 0.
            && changed(self.last_viewport, metrics.viewport)
            && self.same_ids(items);
        if self.mode == Mode::Following || resized_at_end {
            return self.place(metrics.end(0.0), metrics, false);
        }
        // A released spacer never forces movement while the reader is above
        // it, and shrinks when real content grows into the reserved space.
        if self.spacer > 0.0 {
            self.spacer = self
                .spacer
                .min((offset - (metrics.extent - metrics.viewport)).max(0.0));
        }
        metrics.clamp(offset, self.spacer)
    }

    fn open(&mut self, position: Position, metrics: Metrics, items: &[Item]) -> f32 {
        if position == Position::LastAnchor {
            if let Some(anchor) = items
                .iter()
                .rev()
                .find(|item| item.anchor && item.addressable())
            {
                if metrics.extent - anchor.top > metrics.viewport {
                    return self.hold(anchor, metrics);
                }
            }
        }
        if position == Position::Start {
            self.mode = Mode::Free;
            self.place(0.0, metrics, false)
        } else {
            self.mode = if self.auto_scroll {
                Mode::Following
            } else {
                Mode::Free
            };
            self.place(metrics.end(0.0), metrics, false)
        }
    }

    fn hold(&mut self, item: &Item, metrics: Metrics) -> f32 {
        let target = self.offset_for(
            item,
            Align::Start,
            0.0,
            metrics.viewport,
            self.margin + self.previous_item_peek,
        );
        let needed = target > metrics.end(0.0);
        match &mut self.mode {
            Mode::Anchored { id, needs_room } if *id == item.id => *needs_room = needed,
            _ => {
                self.mode = Mode::Anchored {
                    id: item.id.clone(),
                    needs_room: needed,
                }
            }
        }
        self.place(target, metrics, true)
    }

    fn place(&mut self, target: f32, metrics: Metrics, reserve_tail: bool) -> f32 {
        let target = target.clamp(0.0, f32::MAX);
        self.spacer = if reserve_tail && self.allow_spacer {
            (target - (metrics.extent - metrics.viewport))
                .clamp(0.0, f32::MAX)
                .ceil()
        } else {
            0.0
        };
        metrics.clamp(target, self.spacer)
    }

    fn offset_for(
        &self,
        item: &Item,
        align: Align,
        offset: f32,
        viewport: f32,
        margin: f32,
    ) -> f32 {
        let (start, end) = self.padding;
        let above = item.top - start - margin;
        let below = item.bottom() - viewport + end + margin;
        match align {
            Align::Start => above,
            Align::End => below,
            Align::Center => above - ((viewport - start - end).max(0.0) - item.height) / 2.0,
            Align::Nearest
                if item.top >= offset + start && item.bottom() <= offset + viewport - end =>
            {
                offset
            }
            Align::Nearest if item.top < offset + start => above,
            Align::Nearest => below,
        }
    }

    fn prepend_offset(&self, items: &[Item]) -> Option<f32> {
        if !self.preserve_prepend || items.len() <= self.rows.len() {
            return None;
        }
        let (previous_index, previous_first) = self
            .rows
            .iter()
            .enumerate()
            .find(|(_, row)| !row.id.is_empty())?;
        let first = items.iter().position(|item| item.id == previous_first.id)?;
        if first <= previous_index {
            return None;
        }
        let reader = self.reader.as_ref()?;
        Some(find(items, &reader.id)?.top - reader.viewport_top)
    }

    fn new_anchor<'a>(&self, items: &'a [Item]) -> Option<&'a Item> {
        if self.rows.is_empty()
            || items.len() < self.rows.len()
            || !self
                .rows
                .iter()
                .zip(items)
                .all(|(row, item)| row.id == item.id)
        {
            return None;
        }
        if items.len() == self.rows.len() {
            return self.rows.iter().zip(items).find_map(|(old, item)| {
                (!old.anchor && item.anchor && item.addressable()).then_some(item)
            });
        }
        let mut anchors = items[self.rows.len()..]
            .iter()
            .filter(|item| item.anchor && item.addressable());
        let first = anchors.next()?;
        if self.mode == Mode::Following && anchors.next().is_some() {
            return None;
        }
        Some(first)
    }

    // Reflow can increase or decrease total height. Use stable row identities
    // to distinguish that from an append, even when both happen in one frame.
    fn same_ids(&self, items: &[Item]) -> bool {
        self.rows
            .iter()
            .map(|row| &row.id)
            .eq(items.iter().map(|item| &item.id))
    }

    fn remember_rows(&mut self, items: &[Item]) {
        // Keep anchor changes for the next turn even when row IDs are unchanged.
        if self.rows.len() == items.len()
            && self
                .rows
                .iter()
                .zip(items)
                .all(|(row, item)| row.matches(item))
        {
            return;
        }
        self.rows.clear();
        self.rows.extend(items.iter().map(|item| Row {
            id: item.id.clone(),
            anchor: item.anchor,
        }));
    }

    fn publish(&mut self, offset: f32, metrics: Metrics, items: &[Item]) {
        self.scrollable = (
            offset > self.edge_threshold,
            metrics.end(0.0) - offset > self.edge_threshold,
        );
        let line = offset + self.margin + self.previous_item_peek;
        let bottom = offset + metrics.viewport;
        let mut anchor = None;
        let mut reader = None;
        let mut visible_count = 0;
        for item in items.iter().filter(|item| item.addressable()) {
            if item.anchor && item.top <= line + POSITION_EPSILON {
                anchor = Some(item.id.as_str());
            }
            if reader.is_none() && item.intersects(offset, bottom) {
                reader = Some(item);
            }
            if item.intersects(line, bottom) {
                if let Some(id) = self.visible.get_mut(visible_count) {
                    id.clone_from(&item.id);
                } else {
                    self.visible.push(item.id.clone());
                }
                visible_count += 1;
            }
        }
        self.visible.truncate(visible_count);
        if self.current_anchor.as_deref() != anchor {
            self.current_anchor = anchor.map(str::to_owned);
        }
        match (self.reader.as_mut(), reader) {
            (Some(current), Some(item)) => {
                current.id.clone_from(&item.id);
                current.viewport_top = item.top - offset;
            }
            (None, Some(item)) => {
                self.reader = Some(Reader {
                    id: item.id.clone(),
                    viewport_top: item.top - offset,
                })
            }
            (_, None) => self.reader = None,
        }
    }
}

fn find<'a>(items: &'a [Item], id: &str) -> Option<&'a Item> {
    items
        .iter()
        .find(|item| item.id == id && item.addressable())
}

fn changed(previous: f32, next: f32) -> bool {
    (previous - next).abs() > POSITION_EPSILON
}

fn dimension(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, top: f32, height: f32, anchor: bool) -> Item {
        Item {
            id: id.into(),
            top,
            height,
            anchor,
        }
    }

    #[test]
    fn commands_apply_the_padded_start_center_end_and_nearest_geometry() {
        let rows = [
            item("target", 130., 50., false),
            item("last", 420., 40., false),
        ];
        let mut model = MessageScroller::new(Position::Start);
        model.set_content_padding(16., 20.);
        model.set_scroll_margin(12.);
        assert_eq!(model.observe(0., 100., 520., &rows), None);
        for (align, offset, target) in [
            (Align::Start, 0., Some(102.)),
            (Align::Center, 0., Some(95.)),
            (Align::End, 0., Some(112.)),
            (Align::Nearest, 100., None),
            (Align::Nearest, 200., Some(102.)),
            (Align::Nearest, 40., Some(112.)),
        ] {
            assert!(model.scroll_to_message("target", align));
            assert_eq!(model.observe(offset, 100., 520., &rows), target);
        }
    }

    #[test]
    fn queues_before_rows_exist_and_clamps_late_alignments_without_a_spacer() {
        let mut model = MessageScroller::new(Position::End);
        assert!(!model.scroll_to_message("", Align::Start));
        assert!(model.scroll_to_message("target", Align::Start));
        assert_eq!(model.observe(0., 0., 0., &[]), None);
        let first = item("first", 10., 50., true);
        assert_eq!(
            model.observe(0., 100., 500., std::slice::from_ref(&first)),
            None
        );
        assert!(!model.scroll_to_message("missing", Align::Center));
        let rows = [first, item("target", 350., 20., true)];
        assert_eq!(model.observe(0., 100., 370., &rows), Some(270.));
        assert_eq!(model.observe(270., 100., 370., &rows), None);
        assert_eq!(model.tail_spacer_height(), 0.);
        assert_eq!(model.visible_ids(), &["target"]);
        model.scroll_to_start();
        assert_eq!(model.observe(270., 100., 370., &rows), Some(0.));
    }

    #[test]
    fn late_jumps_can_reserve_space_without_reporting_it_as_scrollable_content() {
        let rows = [item("first", 0., 40., true), item("last", 430., 30., true)];
        let mut model = MessageScroller::new(Position::Start);
        model.set_tail_spacer_enabled(true);
        model.set_scroll_margin(10.);
        model.observe(0., 120., 480., &rows);
        assert!(model.scroll_to_message("last", Align::Start));
        assert_eq!(model.observe(0., 120., 480., &rows), Some(420.));
        assert_eq!(model.tail_spacer_height(), 60.);
        assert_eq!(model.scrollable(), (true, false));
        assert_eq!(model.observe(420., 120., 480., &rows), None);
        assert_eq!(model.tail_spacer_height(), 60.);
        model.scroll_to_end();
        assert_eq!(model.observe(420., 120., 480., &rows), Some(360.));
        assert_eq!(model.tail_spacer_height(), 0.);
    }

    #[test]
    fn visibility_starts_at_the_reading_line_and_retains_the_current_turn() {
        let rows = [
            item("first", 0., 30., true),
            item("reply", 45., 35., false),
            item("second", 94., 45., true),
            item("", 138., 8., false),
            item("second reply", 141., 52., false),
        ];
        let mut model = MessageScroller::new(Position::Start);
        model.observe(0., 120., 300., &rows);
        assert_eq!(model.current_anchor_id(), Some("first"));
        assert_eq!(model.visible_ids(), &["reply", "second"]);
        model.observe(31., 120., 300., &rows);
        assert_eq!(model.current_anchor_id(), Some("second"));
        assert_eq!(model.visible_ids(), &["second", "second reply"]);
        model.observe(148., 120., 300., &rows);
        assert_eq!(model.current_anchor_id(), Some("second"));
        assert!(model.visible_ids().is_empty());
    }

    #[test]
    fn scrollability_uses_the_threshold_at_both_edges() {
        let rows = [item("row", 0., 300., true)];
        let mut model = MessageScroller::new(Position::Start);
        for (offset, state) in [
            (0., (false, true)),
            (8., (false, true)),
            (8.5, (true, true)),
            (191.5, (true, true)),
            (192., (true, false)),
            (200., (true, false)),
        ] {
            assert_eq!(model.observe(offset, 100., 300., &rows), None);
            assert_eq!(model.scrollable(), state);
        }
        assert_eq!(model.observe(200., 400., 300., &rows), Some(0.));
        assert_eq!(model.scrollable(), (false, false));
    }

    #[test]
    fn resizing_during_an_append_does_not_opt_the_reader_into_following() {
        let first = item("first", 0., 500., true);
        let mut model = MessageScroller::new(Position::End);
        assert_eq!(
            model.observe(0., 200., 500., std::slice::from_ref(&first)),
            Some(300.)
        );
        let mut cleared = model.clone();
        let same_id = [item("first", 0., 500., false)];
        assert_eq!(cleared.observe(300., 180., 500., &same_id), Some(320.));
        assert_eq!(cleared.current_anchor_id(), None);
        assert!(!cleared.rows[0].anchor);
        let mut reflow = model.clone();
        let same = [item("first", 0., 550., true)];
        assert_eq!(reflow.observe(300., 180., 550., &same), Some(370.));
        let mut combined = model.clone();
        let replaced = [
            item("first", 0., 450., true),
            item("reply", 450., 50., false),
        ];
        assert_eq!(combined.observe(300., 180., 500., &replaced), None);
        assert_eq!(combined.scrollable(), (true, true));
        let rows = [first, item("reply", 500., 50., false)];
        assert_eq!(model.observe(300., 180., 550., &rows), None);
        assert_eq!(model.scrollable(), (true, true));
    }

    #[test]
    fn wrapping_edge_feedback_keeps_end_visible_until_the_reader_moves() {
        let rows = [item("first", 0., 500., true)];
        let mut model = MessageScroller::new(Position::Start);
        model.observe(0., 200., 500., &rows);
        model.scroll_to_end();
        assert_eq!(model.observe(100., 200., 500., &rows), Some(300.));
        assert_eq!(model.observe(300., 180., 500., &rows), Some(320.));
        assert_eq!(model.scrollable(), (true, false));
        assert_eq!(model.observe(320., 180., 550., &rows), None);
        assert_eq!(model.scrollable(), (true, true));
        model.observe(370., 180., 550., &rows);
        assert_eq!(model.observe(250., 160., 550., &rows), None);
        assert_eq!(model.scrollable(), (true, true));
    }

    #[test]
    fn opening_last_anchor_falls_back_to_end_for_a_short_turn() {
        let mut model = MessageScroller::new(Position::LastAnchor);
        let rows = [
            item("first", 0., 100., true),
            item("latest", 140., 160., true),
        ];
        assert_eq!(model.observe(0., 100., 300., &rows), Some(76.));
        assert_eq!(model.current_anchor_id(), Some("latest"));

        let mut model = MessageScroller::new(Position::LastAnchor);
        let rows = [
            item("first", 0., 100., true),
            item("latest", 250., 50., true),
        ];
        assert_eq!(model.observe(0., 100., 300., &rows), Some(200.));
    }

    #[test]
    fn prepending_keeps_the_same_row_position_even_if_the_host_already_restored_it() {
        let old = [
            item("first", 0., 60., false),
            item("reader", 65., 155., false),
        ];
        let new = [
            item("history", 0., 70., true),
            item("first", 90., 60., false),
            item("reader", 155., 155., false),
        ];
        for (offset, expected) in [(70., Some(160.)), (160., None)] {
            let mut model = MessageScroller::new(Position::Start);
            model.observe(0., 100., 220., &old);
            model.observe(70., 100., 220., &old);
            assert_eq!(model.observe(offset, 100., 310., &new), expected);
            assert_eq!(model.observe(160., 100., 310., &new), None);
        }
    }

    #[test]
    fn following_resumes_when_a_short_turn_fills_the_viewport_and_stops_on_user_scroll() {
        for (allow_tail, target) in [(false, 240.), (true, 256.)] {
            let initial = item("first", 0., 300., true);
            let mut model = MessageScroller::new(Position::End);
            model.set_auto_scroll(true);
            model.set_tail_spacer_enabled(allow_tail);
            assert_eq!(
                model.observe(0., 100., 300., std::slice::from_ref(&initial)),
                Some(200.)
            );
            let mut rows = [initial, item("new turn", 320., 20., true)];
            assert_eq!(model.observe(200., 100., 340., &rows), Some(target));
            assert_eq!(
                model.tail_spacer_height(),
                if allow_tail { 16. } else { 0. }
            );
            rows[1].height = 60.;
            assert_eq!(model.observe(target, 100., 380., &rows), Some(280.));
            assert_eq!(model.tail_spacer_height(), 0.);
            assert_eq!(model.observe(150., 100., 380., &rows), None);
            rows[1].height = 80.;
            assert_eq!(model.observe(150., 100., 400., &rows), None);
            model.scroll_to_end();
            assert_eq!(model.observe(150., 100., 400., &rows), Some(300.));
            rows[1].height = 100.;
            assert_eq!(model.observe(300., 100., 420., &rows), Some(320.));
        }
    }
}
