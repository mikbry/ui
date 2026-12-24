//! One Gregorian month, Monday-first, single optional selection. No clock,
//! time zone, parsing, locale, popup, or Date Picker policy. Dates outside the
//! inclusive range are disabled. Focus and selection are independent.
use super::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::{event::Event, state::ComponentState};
use std::fmt;

/// A validated proleptic Gregorian date in years 1..=9999.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalendarDate {
    year: u16,
    month: u8,
    day: u8,
}
impl CalendarDate {
    pub const MIN: Self = Self {
        year: 1,
        month: 1,
        day: 1,
    };
    pub const MAX: Self = Self {
        year: 9999,
        month: 12,
        day: 31,
    };
    pub fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        (year > 0
            && year <= 9999
            && (1..=12).contains(&month)
            && day > 0
            && day <= Self::month_days(year, month))
        .then_some(Self { year, month, day })
    }
    pub fn year(self) -> u16 {
        self.year
    }
    pub fn month(self) -> u8 {
        self.month
    }
    pub fn day(self) -> u8 {
        self.day
    }
    pub fn month_start(self) -> Self {
        Self { day: 1, ..self }
    }
    pub fn days_in_month(self) -> u8 {
        Self::month_days(self.year, self.month)
    }
    fn month_days(year: u16, month: u8) -> u8 {
        match month {
            2 if year.is_multiple_of(4)
                && (!year.is_multiple_of(100) || year.is_multiple_of(400)) =>
            {
                29
            }
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    // Zero-based ordinal; 0001-01-01 was Monday.
    pub(super) fn ordinal(self) -> i32 {
        let y = i32::from(self.year) - 1;
        let mut days = y * 365 + y / 4 - y / 100 + y / 400;
        for month in 1..self.month {
            days += i32::from(Self::month_days(self.year, month));
        }
        days + i32::from(self.day) - 1
    }
    /// Monday = 0, Sunday = 6, independent of host locale.
    pub fn weekday(self) -> u8 {
        (self.ordinal() % 7) as u8
    }
    /// Checked arithmetic, including at the representable year limits.
    pub fn checked_add_days(self, days: i32) -> Option<Self> {
        let ordinal = self.ordinal().checked_add(days)?;
        if !(0..=Self::MAX.ordinal()).contains(&ordinal) {
            return None;
        }
        // Binary search avoids a walk proportional to an arbitrary day delta.
        let (mut low, mut high) = (1u16, 9999u16);
        while low < high {
            let mid = (low + high).div_ceil(2);
            if (Self {
                year: mid,
                month: 1,
                day: 1,
            })
            .ordinal()
                <= ordinal
            {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        let mut remaining = ordinal
            - (Self {
                year: low,
                month: 1,
                day: 1,
            })
            .ordinal();
        let mut month = 1;
        while remaining >= i32::from(Self::month_days(low, month)) {
            remaining -= i32::from(Self::month_days(low, month));
            month += 1;
        }
        Self::new(low, month, remaining as u8 + 1)
    }
    /// Preserve day-of-month, clamping in shorter months.
    pub fn checked_add_months(self, months: i32) -> Option<Self> {
        let index = (i32::from(self.year) - 1) * 12 + i32::from(self.month) - 1;
        let index = index.checked_add(months)?;
        if !(0..9999 * 12).contains(&index) {
            return None;
        }
        let year = (index / 12 + 1) as u16;
        let month = (index % 12 + 1) as u8;
        Self::new(year, month, self.day.min(Self::month_days(year, month)))
    }
}
impl fmt::Display for CalendarDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Nonempty inclusive selectable range. Reversed bounds are rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarRange {
    start: CalendarDate,
    end: CalendarDate,
}
impl CalendarRange {
    pub fn new(start: CalendarDate, end: CalendarDate) -> Option<Self> {
        (start <= end).then_some(Self { start, end })
    }
    pub fn start(self) -> CalendarDate {
        self.start
    }
    pub fn end(self) -> CalendarDate {
        self.end
    }
    pub fn contains(self, date: CalendarDate) -> bool {
        (self.start..=self.end).contains(&date)
    }
    fn clamp(self, date: CalendarDate) -> CalendarDate {
        date.clamp(self.start, self.end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarState {
    /// First day of the displayed month, which always contains `active`.
    pub month: CalendarDate,
    /// Roving day target, always inside `range`, even while blurred/disabled.
    pub active: CalendarDate,
    pub selected: Option<CalendarDate>,
    pub range: CalendarRange,
    pub disabled: bool,
    /// Whether the day surface owns keyboard focus; controls are host-owned.
    pub focused: bool,
}
impl ComponentState for CalendarState {}
#[derive(Debug, Clone)]
pub enum CalendarEvent {
    Select(CalendarDate),
    Clear,
    Previous,
    Next,
    Focus,
    Blur,
    KeyDown(String),
}
impl Event for CalendarEvent {}

pub struct Calendar {
    state: CalendarState,
    on_change: Option<Box<dyn Fn(Option<CalendarDate>)>>,
}
impl Calendar {
    /// Clamp initial focus into the range. Construction never selects or calls
    /// a callback; it never consults today's date.
    pub fn new(initial: CalendarDate, range: CalendarRange) -> Self {
        let active = range.clamp(initial);
        Self {
            state: CalendarState {
                month: active.month_start(),
                active,
                selected: None,
                range,
                disabled: false,
                focused: false,
            },
            on_change: None,
        }
    }
    pub fn on_change(mut self, callback: impl Fn(Option<CalendarDate>) + 'static) -> Self {
        self.on_change = Some(Box::new(callback));
        self
    }
    /// Swap the change callback, returning the previous one. Hosts that must
    /// notify after releasing their own state (the browser projections) take
    /// the callback out and re-deliver its values once that state is released.
    pub fn replace_on_change(
        &mut self,
        callback: Option<Box<dyn Fn(Option<CalendarDate>)>>,
    ) -> Option<Box<dyn Fn(Option<CalendarDate>)>> {
        std::mem::replace(&mut self.on_change, callback)
    }
    pub fn selected(&self) -> Option<CalendarDate> {
        self.state.selected
    }
    pub fn is_disabled(&self) -> bool {
        self.state.disabled
    }
    pub fn set_disabled(&mut self, disabled: bool) {
        self.state.disabled = disabled;
    }
    pub fn is_date_disabled(&self, date: CalendarDate) -> bool {
        self.is_disabled() || !self.state.range.contains(date)
    }
    fn update_selection(&mut self, date: Option<CalendarDate>) {
        if self.state.selected != date {
            self.state.selected = date;
            if let Some(callback) = &self.on_change {
                callback(date);
            }
        }
    }
    fn move_to(&mut self, date: CalendarDate) {
        self.state.active = self.state.range.clamp(date);
        self.state.month = self.state.active.month_start();
    }
    /// Move the roving target without selecting. Hosts use this for pointer
    /// focus; disabled/out-of-range dates are rejected rather than clamped.
    pub fn focus_date(&mut self, date: CalendarDate) -> bool {
        if self.is_date_disabled(date) {
            return false;
        }
        self.move_to(date);
        true
    }
    /// Structural updates work while disabled. Invalidated selection clears
    /// once; focus clamps to the nearest remaining date without selecting it.
    pub fn set_range(&mut self, range: CalendarRange) {
        self.state.range = range;
        self.move_to(self.state.active);
        if self.selected().is_some_and(|date| !range.contains(date)) {
            self.update_selection(None);
        }
    }
    pub fn select(&mut self, date: CalendarDate) -> bool {
        if self.is_date_disabled(date) {
            return false;
        }
        self.move_to(date);
        self.update_selection(Some(date));
        true
    }
    pub fn clear(&mut self) {
        if !self.is_disabled() {
            self.update_selection(None);
        }
    }
    pub fn can_previous(&self) -> bool {
        !self.is_disabled() && self.state.month > self.state.range.start.month_start()
    }
    pub fn can_next(&self) -> bool {
        !self.is_disabled() && self.state.month < self.state.range.end.month_start()
    }
    pub fn previous(&mut self) {
        if self.can_previous() {
            self.move_to(self.state.active.checked_add_months(-1).unwrap());
        }
    }
    pub fn next(&mut self) {
        if self.can_next() {
            self.move_to(self.state.active.checked_add_months(1).unwrap());
        }
    }
    /// Six fixed Monday-first rows. Only the displayed month's days are
    /// present; blank cells never become focus targets or spill into year 0.
    pub fn cells(&self) -> [Option<CalendarDate>; 42] {
        let mut cells = [None; 42];
        let offset = usize::from(self.state.month.weekday());
        for day in 1..=self.state.month.days_in_month() {
            cells[offset + usize::from(day) - 1] = Some(CalendarDate {
                day,
                ..self.state.month
            });
        }
        cells
    }
    /// Unmodified day-surface keys only. Recognized keys are consumed at
    /// boundaries. Tab and modified keys remain the projection/host's job.
    /// Arrows clamp to the range; Home/End mean Monday/Sunday of this week.
    pub fn navigation_key(&mut self, key: &str) -> bool {
        if !self.is_focused() || self.is_disabled() {
            return false;
        }
        let active = self.state.active;
        let delta = match key {
            "ArrowLeft" => -1,
            "ArrowRight" => 1,
            "ArrowUp" => -7,
            "ArrowDown" => 7,
            "Home" => -i32::from(active.weekday()),
            "End" => 6 - i32::from(active.weekday()),
            "PageUp" => {
                self.previous();
                return true;
            }
            "PageDown" => {
                self.next();
                return true;
            }
            "Enter" | " " => {
                self.select(active);
                return true;
            }
            _ => return false,
        };
        let target = active.checked_add_days(delta).unwrap_or(if delta < 0 {
            CalendarDate::MIN
        } else {
            CalendarDate::MAX
        });
        self.move_to(target);
        true
    }
}
impl HeadlessComponent for Calendar {
    type State = CalendarState;
    type Event = CalendarEvent;
    fn new() -> Self {
        Self::new(
            CalendarDate::new(2000, 1, 1).unwrap(),
            CalendarRange {
                start: CalendarDate::MIN,
                end: CalendarDate::MAX,
            },
        )
    }
    fn state(&self) -> &CalendarState {
        &self.state
    }
    fn handle_event(&mut self, event: CalendarEvent) {
        match event {
            CalendarEvent::Select(date) => {
                self.select(date);
            }
            CalendarEvent::Clear => self.clear(),
            CalendarEvent::Previous => self.previous(),
            CalendarEvent::Next => self.next(),
            CalendarEvent::Focus => self.focus(),
            CalendarEvent::Blur => self.blur(),
            CalendarEvent::KeyDown(key) => {
                self.navigation_key(&key);
            }
        }
    }
}
impl Focusable for Calendar {
    fn focus(&mut self) {
        self.state.focused = true;
    }
    fn blur(&mut self) {
        self.state.focused = false;
    }
    fn is_focused(&self) -> bool {
        self.state.focused
    }
}
impl KeyboardInteractable for Calendar {
    fn handle_key_down(&mut self, key: &str) {
        self.navigation_key(key);
    }
    fn handle_key_up(&mut self, _: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    fn d(y: u16, m: u8, d: u8) -> CalendarDate {
        CalendarDate::new(y, m, d).unwrap()
    }
    fn range(a: CalendarDate, b: CalendarDate) -> CalendarRange {
        CalendarRange::new(a, b).unwrap()
    }

    #[test]
    fn gregorian_validation_arithmetic_and_limits() {
        for date in [
            (0, 1, 1),
            (10000, 1, 1),
            (2000, 0, 1),
            (2000, 13, 1),
            (2000, 1, 0),
            (1900, 2, 29),
            (2100, 2, 29),
            (2000, 4, 31),
        ] {
            assert!(CalendarDate::new(date.0, date.1, date.2).is_none());
        }
        assert_eq!(d(2000, 2, 28).checked_add_days(1), Some(d(2000, 2, 29)));
        assert_eq!(d(1900, 2, 28).checked_add_days(1), Some(d(1900, 3, 1)));
        assert_eq!(d(2024, 1, 31).checked_add_months(1), Some(d(2024, 2, 29)));
        assert_eq!(d(2024, 1, 31).checked_add_months(-1), Some(d(2023, 12, 31)));
        assert_eq!(d(1970, 1, 1).weekday(), 3);
        assert_eq!(CalendarDate::MIN.weekday(), 0);
        for (date, delta) in [
            (CalendarDate::MIN, -1),
            (CalendarDate::MAX, 1),
            (d(2000, 1, 1), i32::MAX),
            (d(2000, 1, 1), i32::MIN),
        ] {
            assert!(date.checked_add_days(delta).is_none());
            assert!(date.checked_add_months(delta).is_none());
        }
        assert!(CalendarRange::new(d(2000, 1, 2), d(2000, 1, 1)).is_none());
    }
    #[test]
    fn a_full_gregorian_cycle_has_consistent_days_and_month_cells() {
        let mut date = d(2000, 1, 1);
        let mut previous = date;
        let bounds = range(CalendarDate::MIN, CalendarDate::MAX);
        for ordinal in 0..146097 {
            assert_eq!(date.ordinal(), d(2000, 1, 1).ordinal() + ordinal);
            if ordinal > 0 {
                assert_eq!(date.checked_add_days(-1), Some(previous));
            }
            if date.day() == 1 {
                let c = Calendar::new(date, bounds);
                let cells = c.cells();
                let days: Vec<_> = cells.iter().flatten().copied().collect();
                assert_eq!(days.len(), usize::from(date.days_in_month()));
                for (i, cell) in cells.iter().enumerate() {
                    if let Some(day) = cell {
                        assert_eq!(usize::from(day.weekday()), i % 7);
                    }
                }
            }
            previous = date;
            date = date.checked_add_days(1).unwrap();
        }
        assert_eq!(date, d(2400, 1, 1));
    }
    #[test]
    fn range_selection_notifications_and_structural_repair() {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let out = calls.clone();
        let mut c = Calendar::new(d(2024, 1, 1), range(d(2024, 2, 10), d(2024, 3, 5)))
            .on_change(move |date| out.borrow_mut().push(date));
        assert_eq!(c.state.active, d(2024, 2, 10));
        assert!(!c.select(d(2024, 2, 9)));
        assert!(c.select(d(2024, 2, 20)));
        assert!(c.select(d(2024, 2, 20)));
        c.set_disabled(true);
        assert!(!c.focus_date(d(2024, 3, 1)));
        assert!(!c.select(d(2024, 3, 1)));
        c.clear();
        c.next();
        c.previous();
        assert_eq!(c.state.active, d(2024, 2, 20));
        c.set_range(range(d(2024, 3, 2), d(2024, 3, 2)));
        assert_eq!(c.state.active, d(2024, 3, 2));
        assert_eq!(c.selected(), None);
        c.set_disabled(false);
        assert!(!c.can_previous());
        assert!(!c.can_next());
        c.select(d(2024, 3, 2));
        c.clear();
        c.clear();
        assert_eq!(
            *calls.borrow(),
            [Some(d(2024, 2, 20)), None, Some(d(2024, 3, 2)), None]
        );
    }
    #[test]
    fn keyboard_crossings_clamps_and_focus_are_independent_of_selection() {
        let mut c = Calendar::new(d(2024, 1, 31), range(d(2024, 1, 15), d(2024, 3, 3)));
        assert!(!c.navigation_key("ArrowRight"));
        c.focus();
        c.navigation_key("ArrowRight");
        assert_eq!(c.state.active, d(2024, 2, 1));
        c.navigation_key("ArrowUp");
        assert_eq!(c.state.active, d(2024, 1, 25));
        c.navigation_key("PageDown");
        assert_eq!(c.state.active, d(2024, 2, 25));
        c.navigation_key("PageDown");
        assert_eq!(c.state.active, d(2024, 3, 3));
        c.navigation_key("ArrowDown");
        assert_eq!(c.state.active, d(2024, 3, 3));
        assert_eq!(c.selected(), None);
        c.navigation_key("Enter");
        assert_eq!(c.selected(), Some(d(2024, 3, 3)));
        c.navigation_key("Home");
        assert_eq!(c.state.active, d(2024, 2, 26));
        c.navigation_key("End");
        assert_eq!(c.state.active, d(2024, 3, 3));
        c.navigation_key("PageUp");
        assert_eq!(c.state.active, d(2024, 2, 3));
        c.navigation_key("PageUp");
        assert_eq!(c.state.active, d(2024, 1, 15));
        c.navigation_key("ArrowLeft");
        assert_eq!(c.state.active, d(2024, 1, 15));
        for key in ["Tab", "Escape", "a"] {
            assert!(!c.navigation_key(key));
        }
        c.blur();
        assert!(!c.navigation_key(" "));
        c.focus();
        c.set_disabled(true);
        assert!(!c.navigation_key("ArrowRight"));
        for edge in [CalendarDate::MIN, CalendarDate::MAX] {
            let mut c = Calendar::new(edge, range(CalendarDate::MIN, CalendarDate::MAX));
            c.focus();
            for key in [
                "ArrowLeft",
                "ArrowUp",
                "Home",
                "PageUp",
                "ArrowRight",
                "ArrowDown",
                "End",
                "PageDown",
            ] {
                c.navigation_key(key);
            }
            assert!(c.state.range.contains(c.state.active));
        }
    }
}
