//! Which of a set of tabs is selected, and which one is the tab stop. The two
//! are separate: by default a key moves the focus and selects nothing.

/// What an event did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TabOutcome {
    /// The event was the tabs', so the host should not use it for anything else.
    pub taken: bool,
    /// The tab the focus must move to.
    pub focus: Option<usize>,
    /// The tab now wanted as selected, when it is not the selected one. With a
    /// decided selection the application has to apply it.
    pub select: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSelection {
    disabled_tabs: Vec<bool>,
    disabled: bool,
    activate_on_focus: bool,
    decided: bool,
    selected: Option<usize>,
    stop: Option<usize>,
}

impl TabSelection {
    /// One entry of `disabled_tabs` for each tab. A `value` past the end is the
    /// last tab. With `decided`, the application owns the selection: the model
    /// never changes it, and no `value` means nothing is selected. Otherwise no
    /// `value` selects the first enabled tab.
    pub fn new(disabled_tabs: &[bool], value: Option<usize>, decided: bool) -> Self {
        let last = disabled_tabs.len().checked_sub(1);
        let selected = match value {
            Some(value) => last.map(|last| value.min(last)),
            None if decided => None,
            None => disabled_tabs.iter().position(|&disabled| !disabled),
        };
        Self {
            disabled_tabs: disabled_tabs.to_vec(),
            disabled: false,
            activate_on_focus: false,
            decided,
            selected,
            stop: selected.or(last.map(|_| 0)),
        }
    }

    /// Disable the whole group, which then takes no event and has no tab stop.
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Select a tab as soon as it gets the focus. Off by default.
    pub fn with_activate_on_focus(mut self, activate_on_focus: bool) -> Self {
        self.activate_on_focus = activate_on_focus;
        self
    }

    /// Take up what a user left, mapped by the caller to the present tabs. A
    /// missing selection keeps the starting one, and a missing tab stop goes to
    /// the selected tab, else the first. A decided selection is not replaced.
    pub fn resume(&mut self, selected: Option<usize>, stop: Option<usize>) {
        let count = self.disabled_tabs.len();
        let present = |index: &usize| *index < count;
        if !self.decided {
            self.selected = selected.filter(present).or(self.selected);
        }
        self.stop = stop
            .filter(present)
            .or(self.selected)
            .or((count > 0).then_some(0));
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The one tab that Tab reaches.
    pub fn tab_stop(&self) -> Option<usize> {
        self.stop.filter(|_| !self.disabled)
    }

    /// A key on the focused tab, which is the tab stop, by its name. A name
    /// with a modifier in front is not taken. The host drops the repeats of a
    /// held Enter or Space.
    pub fn key(&mut self, key: &str, rtl: bool) -> TabOutcome {
        let Some(from) = self.tab_stop() else {
            return TabOutcome::default();
        };
        if matches!(key, "Enter" | " ") {
            return TabOutcome {
                taken: true,
                focus: None,
                select: self.want(from),
            };
        }
        let Some(movement) = movement(key, rtl) else {
            return TabOutcome::default();
        };
        let count = self.disabled_tabs.len();
        let to = match movement {
            Movement::Next => (from + 1) % count,
            Movement::Previous => (from + count - 1) % count,
            Movement::First => 0,
            Movement::Last => count - 1,
        };
        if to == from {
            return TabOutcome {
                taken: true,
                ..TabOutcome::default()
            };
        }
        self.stop = Some(to);
        TabOutcome {
            taken: true,
            focus: Some(to),
            select: self.want_on_focus(to),
        }
    }

    /// Tab `index` got the focus, by a press or otherwise. Do not report a
    /// pointer press on a disabled tab, which takes no focus (a key may land on
    /// one), nor a focus move that this model asked for.
    pub fn focus(&mut self, index: usize) -> TabOutcome {
        if self.disabled || index >= self.disabled_tabs.len() {
            return TabOutcome::default();
        }
        self.stop = Some(index);
        TabOutcome {
            taken: true,
            focus: None,
            select: self.want_on_focus(index),
        }
    }

    /// A click or a tap on tab `index`. A disabled one takes nothing and leaves
    /// the tab stop where it was.
    pub fn activate(&mut self, index: usize) -> TabOutcome {
        if self.disabled || self.disabled_tabs.get(index) != Some(&false) {
            return TabOutcome::default();
        }
        self.stop = Some(index);
        TabOutcome {
            taken: true,
            focus: Some(index),
            select: self.want(index),
        }
    }

    // The four below are for a host with no focus apart from the selection. They
    // pass over disabled tabs.

    /// The next enabled tab after the selected one, wrapping. With nothing
    /// selected, the first.
    pub fn select_next(&mut self) -> TabOutcome {
        let count = self.disabled_tabs.len();
        let after = self.selected.map_or(0, |selected| selected + 1);
        self.go_to((0..count).map(|step| (after + step) % count))
    }

    /// The previous enabled tab, wrapping. With nothing selected, the last.
    pub fn select_previous(&mut self) -> TabOutcome {
        let count = self.disabled_tabs.len();
        let before = self.selected.unwrap_or(count);
        self.go_to((1..=count).map(|step| (before + count - step) % count))
    }

    /// The first enabled tab.
    pub fn select_first(&mut self) -> TabOutcome {
        self.go_to(0..self.disabled_tabs.len())
    }

    /// The last enabled tab.
    pub fn select_last(&mut self) -> TabOutcome {
        self.go_to((0..self.disabled_tabs.len()).rev())
    }

    /// Move to and select the first enabled tab of `order`.
    fn go_to(&mut self, mut order: impl Iterator<Item = usize>) -> TabOutcome {
        let found = order.find(|&index| !self.disabled_tabs[index]);
        let Some(to) = found.filter(|_| !self.disabled) else {
            return TabOutcome::default();
        };
        let moved = self.stop != Some(to);
        self.stop = Some(to);
        let select = self.want(to);
        TabOutcome {
            taken: moved || select.is_some(),
            focus: moved.then_some(to),
            select,
        }
    }

    fn want_on_focus(&mut self, index: usize) -> Option<usize> {
        if self.activate_on_focus {
            self.want(index)
        } else {
            None
        }
    }

    /// Ask for tab `index` to be selected.
    fn want(&mut self, index: usize) -> Option<usize> {
        if self.disabled_tabs[index] || self.selected == Some(index) {
            return None;
        }
        if !self.decided {
            self.selected = Some(index);
        }
        Some(index)
    }
}

enum Movement {
    Next,
    Previous,
    First,
    Last,
}

/// The one place that says which key goes where. Up and Down go nowhere, in a
/// vertical list too.
fn movement(key: &str, rtl: bool) -> Option<Movement> {
    Some(match (key, rtl) {
        ("ArrowRight", false) | ("ArrowLeft", true) => Movement::Next,
        ("ArrowLeft", false) | ("ArrowRight", true) => Movement::Previous,
        ("Home", _) => Movement::First,
        ("End", _) => Movement::Last,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: bool = false;
    const OFF: bool = true;

    fn tabs(disabled_tabs: &[bool]) -> TabSelection {
        TabSelection::new(disabled_tabs, None, false)
    }

    fn state(tabs: &TabSelection) -> (Option<usize>, Option<usize>) {
        (tabs.selected(), tabs.tab_stop())
    }

    fn outcome(taken: bool, focus: Option<usize>, select: Option<usize>) -> TabOutcome {
        TabOutcome {
            taken,
            focus,
            select,
        }
    }

    fn nothing() -> TabOutcome {
        TabOutcome::default()
    }

    #[test]
    fn start_without_a_value_is_the_first_enabled_tab() {
        assert_eq!(state(&tabs(&[ON, ON])), (Some(0), Some(0)));
        assert_eq!(state(&tabs(&[OFF, ON, ON])), (Some(1), Some(1)));
    }

    #[test]
    fn start_with_all_tabs_disabled_selects_nothing_and_stops_at_the_first() {
        assert_eq!(state(&tabs(&[OFF, OFF])), (None, Some(0)));
    }

    #[test]
    fn start_with_a_given_value_keeps_it_even_disabled() {
        let tabs = TabSelection::new(&[ON, ON, OFF], Some(2), false);
        assert_eq!(state(&tabs), (Some(2), Some(2)));
    }

    #[test]
    fn start_with_a_value_past_the_end_is_the_last_tab() {
        for decided in [false, true] {
            let tabs = TabSelection::new(&[ON, ON], Some(9), decided);
            assert_eq!(state(&tabs), (Some(1), Some(1)));
        }
    }

    #[test]
    fn start_decided_without_a_value_selects_nothing() {
        let tabs = TabSelection::new(&[ON, ON], None, true);
        assert_eq!(state(&tabs), (None, Some(0)));
    }

    #[test]
    fn start_decided_with_a_disabled_value_keeps_it() {
        let tabs = TabSelection::new(&[ON, OFF], Some(1), true);
        assert_eq!(state(&tabs), (Some(1), Some(1)));
    }

    #[test]
    fn arrows_wrap_at_both_ends() {
        let mut tabs = tabs(&[ON, ON, ON]);
        assert_eq!(tabs.key("ArrowLeft", false), outcome(true, Some(2), None));
        assert_eq!(tabs.key("ArrowRight", false), outcome(true, Some(0), None));
        assert_eq!(state(&tabs), (Some(0), Some(0)));
    }

    #[test]
    fn arrows_are_reversed_right_to_left() {
        let mut tabs = tabs(&[ON, ON, ON]);
        assert_eq!(tabs.key("ArrowLeft", true).focus, Some(1));
        assert_eq!(tabs.key("ArrowRight", true).focus, Some(0));
        assert_eq!(tabs.key("ArrowRight", true).focus, Some(2));
    }

    #[test]
    fn up_and_down_do_nothing() {
        let mut tabs = tabs(&[ON, ON]);
        for rtl in [false, true] {
            assert_eq!(tabs.key("ArrowUp", rtl), nothing());
            assert_eq!(tabs.key("ArrowDown", rtl), nothing());
        }
        assert_eq!(state(&tabs), (Some(0), Some(0)));
    }

    #[test]
    fn home_and_end_go_to_the_first_and_last_tab_in_both_directions() {
        let mut tabs = tabs(&[ON, ON, ON]);
        for rtl in [false, true] {
            assert_eq!(tabs.key("End", rtl), outcome(true, Some(2), None));
            assert_eq!(tabs.key("Home", rtl), outcome(true, Some(0), None));
        }
        assert_eq!(tabs.key("Home", false), outcome(true, None, None));
    }

    #[test]
    fn one_tab_keeps_the_keys_on_itself() {
        let mut tabs = tabs(&[ON]).with_activate_on_focus(true);
        for key in ["ArrowLeft", "ArrowRight", "Home", "End"] {
            assert_eq!(tabs.key(key, false), outcome(true, None, None));
        }
        assert_eq!(tabs.select_next(), nothing());
        assert_eq!(tabs.select_previous(), nothing());
        assert_eq!(state(&tabs), (Some(0), Some(0)));
    }

    #[test]
    fn no_tabs_take_nothing() {
        let mut tabs = TabSelection::new(&[], Some(3), false);
        tabs.resume(Some(0), Some(0));
        for key in ["ArrowLeft", "ArrowRight", "Home", "End", "Enter", " "] {
            assert_eq!(tabs.key(key, false), nothing());
        }
        assert_eq!(tabs.focus(0), nothing());
        assert_eq!(tabs.activate(0), nothing());
        assert_eq!(tabs.select_next(), nothing());
        assert_eq!(tabs.select_previous(), nothing());
        assert_eq!(tabs.select_first(), nothing());
        assert_eq!(tabs.select_last(), nothing());
        assert_eq!(state(&tabs), (None, None));
    }

    #[test]
    fn keys_land_on_a_disabled_first_middle_and_last_tab() {
        let mut first = tabs(&[OFF, ON, ON]);
        assert_eq!(first.key("Home", false).focus, Some(0));
        let mut middle = tabs(&[ON, OFF, ON]);
        assert_eq!(middle.key("ArrowRight", false).focus, Some(1));
        let mut last = tabs(&[ON, ON, OFF]);
        assert_eq!(last.key("End", false).focus, Some(2));
        assert_eq!(last.key("Enter", false), outcome(true, None, None));
        assert_eq!(state(&last), (Some(0), Some(2)));
    }

    #[test]
    fn all_tabs_disabled_move_the_stop_and_select_nothing() {
        let mut tabs = tabs(&[OFF, OFF]).with_activate_on_focus(true);
        assert_eq!(tabs.key("ArrowRight", false), outcome(true, Some(1), None));
        assert_eq!(tabs.key(" ", false), outcome(true, None, None));
        assert_eq!(tabs.activate(0), nothing());
        assert_eq!(tabs.select_next(), nothing());
        assert_eq!(tabs.select_first(), nothing());
        assert_eq!(state(&tabs), (None, Some(1)));
    }

    #[test]
    fn enter_and_space_select_the_tab_stop() {
        let mut tabs = tabs(&[ON, ON, ON]);
        tabs.key("ArrowRight", false);
        assert_eq!(tabs.key("Enter", false), outcome(true, None, Some(1)));
        assert_eq!(tabs.key("Enter", false), outcome(true, None, None));
        tabs.key("ArrowRight", false);
        assert_eq!(tabs.key(" ", false), outcome(true, None, Some(2)));
        assert_eq!(state(&tabs), (Some(2), Some(2)));
    }

    #[test]
    fn a_name_with_a_modifier_is_not_taken() {
        let mut tabs = tabs(&[ON, ON]);
        for key in [
            "Shift+ArrowLeft",
            "Ctrl+ArrowRight",
            "Alt+Home",
            "Meta+End",
            "Shift+Enter",
        ] {
            assert_eq!(tabs.key(key, false), nothing());
        }
        assert_eq!(state(&tabs), (Some(0), Some(0)));
    }

    #[test]
    fn activate_on_focus_passes_a_disabled_tab_without_selecting_it() {
        let mut tabs = tabs(&[ON, OFF, ON]).with_activate_on_focus(true);
        assert_eq!(tabs.key("ArrowRight", false), outcome(true, Some(1), None));
        assert_eq!(state(&tabs), (Some(0), Some(1)));
        assert_eq!(
            tabs.key("ArrowRight", false),
            outcome(true, Some(2), Some(2))
        );
        assert_eq!(tabs.focus(0), outcome(true, None, Some(0)));
        assert_eq!(state(&tabs), (Some(0), Some(0)));
    }

    #[test]
    fn a_focus_moves_the_stop_and_selects_nothing_by_default() {
        let mut tabs = tabs(&[ON, ON]);
        assert_eq!(tabs.focus(1), outcome(true, None, None));
        assert_eq!(state(&tabs), (Some(0), Some(1)));
        assert_eq!(tabs.focus(2), nothing());
    }

    #[test]
    fn a_press_on_the_selected_tab_moves_the_stop_to_it() {
        let mut tabs = tabs(&[ON, ON]);
        tabs.key("ArrowRight", false);
        assert_eq!(tabs.activate(0), outcome(true, Some(0), None));
        assert_eq!(state(&tabs), (Some(0), Some(0)));
    }

    #[test]
    fn a_click_selects_unless_the_tab_is_disabled() {
        let mut tabs = tabs(&[ON, ON, OFF]);
        assert_eq!(tabs.activate(1), outcome(true, Some(1), Some(1)));
        assert_eq!(tabs.activate(2), nothing());
        assert_eq!(tabs.activate(3), nothing());
        assert_eq!(state(&tabs), (Some(1), Some(1)));
    }

    #[test]
    fn a_decided_selection_is_asked_for_and_not_changed() {
        let decided = || TabSelection::new(&[ON, ON, ON], Some(0), true);

        let mut keys = decided();
        keys.key("ArrowRight", false);
        assert_eq!(keys.key("Enter", false), outcome(true, None, Some(1)));
        assert_eq!(state(&keys), (Some(0), Some(1)));

        let mut click = decided();
        assert_eq!(click.activate(2), outcome(true, Some(2), Some(2)));
        assert_eq!(state(&click), (Some(0), Some(2)));

        let mut focus = decided().with_activate_on_focus(true);
        assert_eq!(focus.focus(1), outcome(true, None, Some(1)));
        assert_eq!(state(&focus), (Some(0), Some(1)));

        let mut direct = decided();
        assert_eq!(direct.select_next(), outcome(true, Some(1), Some(1)));
        assert_eq!(direct.select_next(), outcome(true, None, Some(1)));
        assert_eq!(state(&direct), (Some(0), Some(1)));
    }

    #[test]
    fn direct_selection_passes_disabled_tabs_and_wraps() {
        let mut tabs = tabs(&[OFF, ON, OFF, ON, OFF]);
        assert_eq!(tabs.select_next(), outcome(true, Some(3), Some(3)));
        assert_eq!(tabs.select_next(), outcome(true, Some(1), Some(1)));
        assert_eq!(tabs.select_previous(), outcome(true, Some(3), Some(3)));
        assert_eq!(tabs.select_first(), outcome(true, Some(1), Some(1)));
        assert_eq!(tabs.select_first(), nothing());
        assert_eq!(tabs.select_last(), outcome(true, Some(3), Some(3)));
        assert_eq!(state(&tabs), (Some(3), Some(3)));
    }

    #[test]
    fn direct_selection_does_nothing_without_another_enabled_tab() {
        let mut tabs = tabs(&[OFF, ON, OFF]);
        assert_eq!(tabs.select_next(), nothing());
        assert_eq!(tabs.select_previous(), nothing());
        assert_eq!(tabs.select_first(), nothing());
        assert_eq!(tabs.select_last(), nothing());
        assert_eq!(state(&tabs), (Some(1), Some(1)));
    }

    #[test]
    fn direct_selection_from_nothing_starts_at_an_end() {
        let none = || TabSelection::new(&[ON, ON, ON], None, true);
        assert_eq!(none().select_next().select, Some(0));
        assert_eq!(none().select_previous().select, Some(2));
    }

    #[test]
    fn resume_takes_up_what_the_user_left() {
        let mut tabs = tabs(&[ON, ON, ON]);
        tabs.resume(Some(1), Some(2));
        assert_eq!(state(&tabs), (Some(1), Some(2)));
    }

    #[test]
    fn resume_with_an_index_that_is_gone_uses_the_start_rules() {
        let mut both = tabs(&[OFF, ON]);
        both.resume(Some(5), Some(5));
        assert_eq!(state(&both), (Some(1), Some(1)));

        let mut stop = tabs(&[ON, ON]);
        stop.resume(Some(1), Some(5));
        assert_eq!(state(&stop), (Some(1), Some(1)));

        let mut selection = tabs(&[ON, ON]);
        selection.resume(None, Some(1));
        assert_eq!(state(&selection), (Some(0), Some(1)));
    }

    #[test]
    fn resume_does_not_replace_a_decided_selection() {
        let mut tabs = TabSelection::new(&[ON, ON], None, true);
        tabs.resume(Some(1), Some(1));
        assert_eq!(state(&tabs), (None, Some(1)));
    }

    #[test]
    fn a_disabled_group_takes_nothing() {
        let mut tabs = tabs(&[ON, ON])
            .with_disabled(true)
            .with_activate_on_focus(true);
        for key in ["ArrowLeft", "ArrowRight", "Home", "End", "Enter", " "] {
            assert_eq!(tabs.key(key, false), nothing());
        }
        assert_eq!(tabs.focus(1), nothing());
        assert_eq!(tabs.activate(1), nothing());
        assert_eq!(tabs.select_next(), nothing());
        assert_eq!(tabs.select_previous(), nothing());
        assert_eq!(tabs.select_first(), nothing());
        assert_eq!(tabs.select_last(), nothing());
        tabs.resume(Some(1), Some(1));
        assert_eq!(state(&tabs), (Some(1), None));
    }
}
