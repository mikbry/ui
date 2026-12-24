use super::menu_list::{MenuList, MenuListBuilder, MenuListItem};
use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::overlay::PopoverState;
use crate::state::ComponentState;

/// Events for a select component.
#[derive(Debug, Clone)]
pub enum SelectEvent {
    Open,
    Close,
    Toggle,
    Confirm,
    HighlightNext,
    HighlightPrevious,
    HighlightFirst,
    HighlightLast,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for SelectEvent {}

/// Semantic metadata independent of a native Select's rendering.
#[derive(Default, PartialEq)]
pub(crate) struct SelectSemantics {
    pub(crate) invalid: bool,
    pub(crate) disabled_groups: Vec<usize>,
}

/// A pointer-scrolled popup retains partial rows until a keyboard or
/// selection transition asks to reveal the highlight again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RowWindow(Option<f32>);

impl RowWindow {
    pub(crate) fn offset(
        self,
        total: usize,
        limit: usize,
        highlighted: impl FnOnce() -> usize,
    ) -> f32 {
        if limit == 0 || total <= limit {
            return 0.;
        }
        self.0
            .unwrap_or_else(|| highlighted().saturating_sub(limit / 2) as f32)
            .clamp(0., (total - limit) as f32)
    }

    pub(crate) fn scrolled(offset: f32, total: usize, limit: usize) -> Self {
        Self(Some(offset.clamp(0., total.saturating_sub(limit) as f32)))
    }
}

/// The typed prefix and the search fallback that collapses initial repeats.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Typeahead {
    prefix: String,
    typed: String,
    last_ms: Option<f64>,
}

impl Typeahead {
    const TIMEOUT_MS: f64 = 500.0;

    /// Add a character and return whether the search should advance past
    /// the current match instead of refining it.
    fn push(&mut self, character: char, now_ms: f64) -> Option<bool> {
        if character.is_control() || !now_ms.is_finite() {
            return None;
        }
        if !self
            .last_ms
            .is_some_and(|last| (0.0..Self::TIMEOUT_MS).contains(&(now_ms - last)))
        {
            self.prefix.clear();
            self.typed.clear();
        }
        if self.prefix.is_empty() && character.is_whitespace() {
            return None;
        }
        let character: String = character.to_lowercase().collect();
        let repeated = self.prefix == character;
        let advance = self.prefix.is_empty() || repeated;
        self.typed.push_str(&character);
        if !repeated {
            self.prefix.push_str(&character);
        }
        self.last_ms = Some(now_ms);
        Some(advance)
    }
}

/// Headless state for a single-value select (#271) — the same overlay
/// shape as [`super::dropdown::Dropdown`], but its options are a
/// persisted value rather than one-shot actions: `Select` remembers which
/// item was last confirmed ([`Select::value`]), re-highlights it every
/// time it reopens instead of always restarting at the first item, and
/// gives a renderer [`Select::is_value`] to mark that committed choice
/// separately from [`Select::is_selected`]'s keyboard-highlight (a
/// dropdown-style widget commonly shows both at once — a checkmark on the
/// value, a hover/focus ring on whichever row the arrow keys are on).
///
/// Overlay hosts drive dismissal through [`crate::overlay::OverlayBinding`].
/// The renderable Select can also drive this state directly through its trigger.
pub struct Select {
    state: SelectState,
    menu: MenuList,
    trigger_keys: bool,
    on_change: Option<Box<dyn Fn(usize)>>,
}

/// State owned by the select itself. The menu owns focus and the highlighted
/// row, exposed through [`Focusable`] and [`Select::highlighted`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectState {
    popover: PopoverState,
    pub value: Option<usize>,
    pub disabled: bool,
}

impl SelectState {
    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }
}

impl ComponentState for SelectState {}

impl Select {
    pub fn builder() -> SelectBuilder {
        SelectBuilder::new()
    }

    pub fn is_open(&self) -> bool {
        self.state.is_open()
    }

    /// Opens the select, re-highlighting the current value (if any) so
    /// reopening doesn't lose context the way always restarting at the
    /// first item would.
    pub fn open(&mut self) {
        if self.is_disabled() || (self.trigger_keys && (self.is_open() || self.is_empty())) {
            return;
        }
        if let Some(value) = self.value() {
            self.menu.select_index(value);
        } else if self.trigger_keys {
            self.menu.select_first_enabled();
        }
        self.state.popover.open();
    }

    pub fn close(&mut self) {
        self.state.popover.close();
    }

    pub fn toggle(&mut self) {
        if self.is_open() {
            self.close();
        } else {
            self.open();
        }
    }

    pub fn items(&self) -> &[MenuListItem] {
        self.menu.items()
    }

    pub fn len(&self) -> usize {
        self.menu.len()
    }

    pub fn is_empty(&self) -> bool {
        self.menu.is_empty()
    }

    /// The initial or most recently committed value, if any.
    pub fn value(&self) -> Option<usize> {
        self.state.value
    }

    pub fn selected_item(&self) -> Option<&MenuListItem> {
        self.value().and_then(|index| self.items().get(index))
    }

    /// Whether `index` is the keyboard-highlighted row (not necessarily
    /// the committed [`Select::value`] — see the struct doc).
    pub fn is_selected(&self, index: usize) -> bool {
        self.menu.is_selected(index)
    }

    /// Whether `index` is the committed value.
    pub fn is_value(&self, index: usize) -> bool {
        self.value() == Some(index)
    }

    pub fn is_item_disabled(&self, index: usize) -> bool {
        self.menu.is_item_disabled(index)
    }

    /// The renderable Select's committed index, with zero as the empty fallback.
    pub fn selected(&self) -> usize {
        self.value().unwrap_or(0)
    }

    pub fn highlighted(&self) -> usize {
        self.menu.selected_index().unwrap_or(0)
    }

    pub fn option_count(&self) -> usize {
        self.len()
    }

    pub fn is_disabled(&self) -> bool {
        self.state.disabled
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.state.disabled = disabled;
    }

    pub fn move_up(&mut self) {
        if !self.is_disabled() {
            self.menu.move_up();
        }
    }

    pub fn move_down(&mut self) {
        if !self.is_disabled() {
            self.menu.move_down();
        }
    }

    pub fn highlight_next(&mut self) {
        if self.is_open() {
            self.move_down();
        }
    }

    pub fn highlight_previous(&mut self) {
        if self.is_open() {
            self.move_up();
        }
    }

    pub fn highlight_first(&mut self) {
        if self.is_open() && !self.is_disabled() {
            if let Some(index) = self.boundary_index(false) {
                self.menu.select_index(index);
            }
        }
    }

    pub fn highlight_last(&mut self) {
        if self.is_open() && !self.is_disabled() {
            if let Some(index) = self.boundary_index(true) {
                self.menu.select_index(index);
            }
        }
    }

    /// Search by label. The open list only previews the match, while a
    /// closed native trigger commits it without opening the list.
    pub(crate) fn typeahead(
        &mut self,
        state: &mut Typeahead,
        character: char,
        now_ms: f64,
    ) -> bool {
        if self.is_disabled() || self.is_empty() {
            return false;
        }
        let Some(advance) = state.push(character, now_ms) else {
            return false;
        };
        let open = self.is_open();
        let current = if open {
            self.menu.selected_index()
        } else {
            self.value()
        };
        let first = current.map_or(0, |index| index + usize::from(advance));
        let search = |prefix: &str| {
            (first..self.len()).chain(0..first).find(|&index| {
                let item = &self.items()[index];
                !item.is_disabled() && item.label().trim_start().to_lowercase().starts_with(prefix)
            })
        };
        // A run of one key cycles; another character can make that run the
        // literal prefix of a label. Prefer the literal match once refining.
        let literal = if !advance && state.typed != state.prefix {
            search(&state.typed)
        } else {
            None
        };
        let found = literal.or_else(|| search(&state.prefix));
        if let Some(index) = found {
            if open {
                self.menu.select_index(index);
            } else {
                self.select(index);
            }
        }
        true
    }

    pub(crate) fn native_key_down(&mut self, key: &str) {
        if !self.is_open() && matches!(key, "Home" | "End") {
            if let Some(index) = self.boundary_index(key == "End") {
                self.select(index);
            }
        } else {
            self.handle_key_down(key);
        }
    }

    fn boundary_index(&self, last: bool) -> Option<usize> {
        let enabled = |item: &MenuListItem| !item.is_disabled();
        if last {
            self.items().iter().rposition(enabled)
        } else {
            self.items().iter().position(enabled)
        }
    }

    /// Commits the highlighted enabled item and closes.
    pub fn confirm(&mut self) {
        if self.trigger_keys && !self.is_open() {
            return;
        }
        self.commit_highlight();
    }

    /// Commits an index directly and closes, including from the closed state.
    /// Indices past the last item clamp to the last item.
    pub fn select(&mut self, index: usize) {
        if self.is_disabled() || self.is_empty() {
            return;
        }
        let index = index.min(self.len() - 1);
        if !self.is_item_disabled(index) {
            self.menu.select_index(index);
            self.commit_highlight();
        }
    }

    fn commit_highlight(&mut self) {
        let Some(index) = self.menu.selected_index() else {
            return;
        };
        if self.is_disabled() || self.menu.is_item_disabled(index) {
            return;
        }

        self.menu.confirm();
        let changed = self.value() != Some(index);
        self.state.value = Some(index);
        self.close();
        if changed {
            if let Some(on_change) = &self.on_change {
                on_change(index);
            }
        }
    }
}

impl HeadlessComponent for Select {
    type State = SelectState;
    type Event = SelectEvent;

    fn new() -> Self {
        Self::builder().option_count(0).build()
    }

    fn state(&self) -> &Self::State {
        &self.state
    }

    fn handle_event(&mut self, event: Self::Event) {
        match event {
            SelectEvent::Open => self.open(),
            SelectEvent::Close => self.close(),
            SelectEvent::Toggle => self.toggle(),
            SelectEvent::Confirm => self.confirm(),
            SelectEvent::HighlightNext => self.highlight_next(),
            SelectEvent::HighlightPrevious => self.highlight_previous(),
            SelectEvent::HighlightFirst => self.highlight_first(),
            SelectEvent::HighlightLast => self.highlight_last(),
            SelectEvent::Focus => self.focus(),
            SelectEvent::Blur => self.blur(),
            SelectEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for Select {
    fn focus(&mut self) {
        self.menu.focus();
    }

    fn blur(&mut self) {
        self.menu.blur();
    }

    fn is_focused(&self) -> bool {
        self.menu.is_focused()
    }
}

impl KeyboardInteractable for Select {
    fn handle_key_down(&mut self, key: &str) {
        if self.is_disabled() {
            return;
        }
        if self.trigger_keys && !self.is_open() {
            if matches!(key, "Enter" | " " | "ArrowDown" | "ArrowUp") {
                self.open();
            }
            return;
        }

        match key {
            "Enter" | " " => self.confirm(),
            "Home" if self.trigger_keys => self.highlight_first(),
            "End" if self.trigger_keys => self.highlight_last(),
            "Escape" if self.trigger_keys => self.close(),
            _ => self.menu.handle_key_down(key),
        }
    }

    fn handle_key_up(&mut self, key: &str) {
        self.menu.handle_key_up(key);
    }
}

/// Lets [`crate::overlay::OverlayBinding`] drive a `Select` generically,
/// alongside any other composed menu — see that trait's own doc.
impl crate::overlay::OverlayMenu for Select {
    fn is_open(&self) -> bool {
        Select::is_open(self)
    }

    fn selected_index(&self) -> Option<usize> {
        self.menu.selected_index()
    }

    fn handle_key_down(&mut self, key: &str) {
        KeyboardInteractable::handle_key_down(self, key)
    }

    fn open(&mut self) {
        Select::open(self)
    }

    fn close(&mut self) {
        Select::close(self)
    }
}

/// Builder for [`Select`].
pub struct SelectBuilder {
    menu: MenuListBuilder,
    initial_value: Option<usize>,
    option_count: Option<usize>,
    trigger: bool,
    selected: Option<usize>,
    open: bool,
    highlighted: Option<usize>,
    disabled: bool,
    on_change: Option<Box<dyn Fn(usize)>>,
}

impl SelectBuilder {
    pub fn new() -> Self {
        Self {
            menu: MenuList::builder(),
            initial_value: None,
            option_count: None,
            trigger: false,
            selected: None,
            open: false,
            highlighted: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.menu = self.menu.item(label);
        self
    }

    pub fn item_disabled(mut self, label: impl Into<String>) -> Self {
        self.menu = self.menu.item_disabled(label);
        self
    }

    pub fn items<I, S>(mut self, labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.menu = self.menu.items(labels);
        self
    }

    pub fn on_select<F: Fn(usize) + 'static>(mut self, f: F) -> Self {
        self.menu = self.menu.on_select(f);
        self
    }

    /// Pre-commits `index` as the initial value, as if a host had
    /// already confirmed it earlier. Ignored (leaves the value unset) if
    /// `index` is out of range or disabled — a disabled item can never
    /// become the value, confirmed or not.
    pub fn value(mut self, index: usize) -> Self {
        self.initial_value = Some(index);
        self
    }

    /// Adds unnamed options for a renderable Select whose labels are managed
    /// by its host. This enables trigger keyboard behavior: activation and
    /// arrows open the closed list, Escape closes it, and Home/End navigate.
    pub fn option_count(mut self, count: usize) -> Self {
        self.option_count = Some(count);
        self
    }

    /// Use trigger keys with named, possibly disabled items. Unlike
    /// `option_count`, this permits an initially uncommitted placeholder.
    pub(crate) fn trigger(mut self) -> Self {
        self.trigger = true;
        self
    }

    /// Sets the component's initial selection, clamped to the available range.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = Some(index);
        self
    }

    /// Restores the persisted disclosure state of the component.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Restores the persisted highlight, clamped to the available range.
    pub fn highlighted(mut self, index: usize) -> Self {
        self.highlighted = Some(index);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Fires only when the committed value changes.
    pub fn on_change<F: Fn(usize) + 'static>(mut self, f: F) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    pub fn build(self) -> Select {
        let trigger_keys = self.trigger || self.option_count.is_some();
        let mut menu = self
            .menu
            .items(std::iter::repeat_n("", self.option_count.unwrap_or(0)))
            .build();
        let clamp = |index: usize| index.min(menu.len().saturating_sub(1));
        let component_value = self.selected.or(self.option_count.map(|_| 0));
        let value = self
            .initial_value
            .or_else(|| component_value.map(clamp))
            .filter(|&index| index < menu.len() && !menu.is_item_disabled(index));
        let highlight = self
            .highlighted
            .map(clamp)
            .or(if self.open || component_value.is_some() {
                value
            } else {
                None
            });
        if let Some(highlight) = highlight {
            menu.select_index(highlight);
        }

        let mut popover = PopoverState::new();
        if self.open {
            popover.open();
        }
        Select {
            state: SelectState {
                popover,
                value,
                disabled: self.disabled,
            },
            menu,
            trigger_keys,
            on_change: self.on_change,
        }
    }
}

impl Default for SelectBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;

    #[test]
    fn prefix_search_cycles_enabled_unicode_matches_and_expires() {
        let mut select = Select::builder()
            .trigger()
            .item("Choose")
            .item("Éclair")
            .item_disabled("Érable")
            .item("Étoile")
            .item("Étain")
            .item("Zinc")
            .value(0)
            .build();
        let mut state = Typeahead::default();
        for (c, now, value) in [
            ('É', 0., 1),
            ('é', 60., 3),
            ('t', 80., 3),
            ('a', 100., 4),
            ('é', 700., 1),
        ] {
            assert!(select.typeahead(&mut state, c, now));
            assert_eq!(select.value(), Some(value));
            assert!(!select.is_open());
        }
        assert!(!select.typeahead(&mut state, ' ', 1300.));
        assert!(!select.typeahead(&mut state, '\n', 1310.));
    }

    #[test]
    fn a_repeated_initial_letter_is_kept_when_the_search_refines() {
        for open in [false, true] {
            let mut select = Select::builder()
                .trigger()
                .items(["Aaron", "Arthur"])
                .value(1)
                .build();
            let mut state = Typeahead::default();
            if open {
                select.open();
            }
            for (step, (character, index)) in [('a', 0), ('a', 1), ('r', 0)].into_iter().enumerate()
            {
                assert!(select.typeahead(&mut state, character, step as f64 * 40.));
                if open {
                    assert_eq!(select.highlighted(), index);
                    assert_eq!(select.value(), Some(1));
                } else {
                    assert_eq!(select.value(), Some(index));
                }
            }
            if open {
                select.confirm();
                assert_eq!(select.value(), Some(0));
            }
        }
    }

    #[test]
    fn open_prefix_search_refines_multiword_labels_without_committing() {
        let mut select = Select::builder()
            .trigger()
            .items(["Red tea", "Red oak"])
            .value(0)
            .build();
        let mut state = Typeahead::default();
        select.open();
        for (index, c) in "red o".chars().enumerate() {
            assert!(select.typeahead(&mut state, c, index as f64 * 40.));
            assert_eq!(select.value(), Some(0));
            assert_eq!(select.highlighted(), 1);
        }
        select.confirm();
        assert!(!select.is_open());
        assert_eq!(select.value(), Some(1));
    }

    #[test]
    fn starts_closed_with_no_value() {
        let select = Select::builder().item("Small").item("Large").build();
        assert!(!select.is_open());
        assert_eq!(select.value(), None);
    }

    #[test]
    fn confirm_commits_the_highlighted_item_as_the_value_and_closes() {
        let mut select = Select::builder().item("Small").item("Large").build();
        select.open();
        select.move_down();
        select.confirm();
        assert_eq!(select.value(), Some(1));
        assert!(!select.is_open());
    }

    #[test]
    fn reopening_re_highlights_the_current_value_not_the_first_item() {
        let mut select = Select::builder()
            .item("Small")
            .item("Medium")
            .item("Large")
            .build();
        select.open();
        select.move_down();
        select.move_down();
        select.confirm();
        assert_eq!(select.value(), Some(2));

        select.open();
        assert!(
            select.is_selected(2),
            "reopening must highlight the committed value, not index 0"
        );
    }

    #[test]
    fn is_value_and_is_selected_are_independent_while_open() {
        let mut select = Select::builder().item("Small").item("Large").build();
        select.open();
        select.confirm(); // value = Some(0)
        select.open();
        select.move_down(); // highlight moves to 1, value stays 0
        assert!(select.is_value(0));
        assert!(!select.is_value(1));
        assert!(select.is_selected(1));
        assert!(!select.is_selected(0));
    }

    #[test]
    fn confirm_on_a_disabled_item_neither_commits_nor_closes() {
        let mut select = Select::builder().item_disabled("Small").build();
        select.open();
        assert_eq!(select.value(), None);
        select.confirm();
        assert_eq!(select.value(), None);
        assert!(select.is_open(), "a guarded confirm must not close either");
    }

    #[test]
    fn builder_value_is_ignored_when_the_index_is_disabled() {
        let select = Select::builder()
            .item_disabled("Small")
            .item("Large")
            .value(0)
            .build();
        assert_eq!(select.value(), None);
    }

    #[test]
    fn builder_value_is_ignored_when_out_of_range() {
        let select = Select::builder().item("Small").value(5).build();
        assert_eq!(select.value(), None);
    }

    #[test]
    fn enter_key_confirms_the_highlighted_item() {
        let mut select = Select::builder().item("Small").item("Large").build();
        select.open();
        KeyboardInteractable::handle_key_down(&mut select, "ArrowDown");
        KeyboardInteractable::handle_key_down(&mut select, "Enter");
        assert_eq!(select.value(), Some(1));
        assert!(!select.is_open());
    }

    #[test]
    fn opening_seeds_the_highlight_from_the_current_selection() {
        let mut select = Select::builder().option_count(3).selected(2).build();
        assert!(!select.is_open());
        select.open();
        assert!(select.is_open());
        assert_eq!(select.highlighted(), 2);
    }

    #[test]
    fn confirm_commits_the_highlight_and_closes() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.open();
        select.highlight_next();
        select.highlight_next();
        assert_eq!(select.highlighted(), 2);
        select.confirm();
        assert!(!select.is_open());
        assert_eq!(select.selected(), 2);
    }

    #[test]
    fn select_commits_an_index_directly_whether_open_or_closed() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        assert!(!select.is_open());
        select.select(2);
        assert_eq!(select.selected(), 2);
        assert!(!select.is_open());

        select.open();
        select.select(1);
        assert_eq!(select.selected(), 1);
        assert!(!select.is_open(), "select(index) must close the list too");
    }

    #[test]
    fn escape_closes_without_committing_the_highlight() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.open();
        select.highlight_next();
        select.close();
        assert!(!select.is_open());
        assert_eq!(
            select.selected(),
            0,
            "closing must not commit the highlight"
        );
    }

    #[test]
    fn highlight_next_and_previous_wrap_at_the_ends_while_open() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.open();
        select.highlight_previous();
        assert_eq!(
            select.highlighted(),
            2,
            "previous from the first option must wrap to the last"
        );
        select.highlight_next();
        select.highlight_next();
        assert_eq!(
            select.highlighted(),
            1,
            "next from the last option must wrap to the first, then advance"
        );
    }

    #[test]
    fn highlighting_while_closed_is_a_no_op() {
        let mut select = Select::builder().option_count(3).selected(0).build();
        select.highlight_next();
        assert_eq!(select.highlighted(), 0);
        assert!(!select.is_open());
    }

    #[test]
    fn arrow_down_opens_a_closed_select_seeded_at_the_current_selection() {
        let mut select = Select::builder().option_count(3).selected(1).build();
        select.handle_key_down(Key::Down.as_str().unwrap());
        assert!(select.is_open());
        assert_eq!(
            select.highlighted(),
            1,
            "opening via ArrowDown must not itself move the highlight"
        );
    }

    #[test]
    fn enter_opens_then_confirms_via_the_shared_key_contract() {
        let mut select = Select::builder().option_count(3).build();
        select.handle_key_down(Key::Enter.as_str().unwrap());
        assert!(select.is_open());
        select.handle_key_down(Key::Down.as_str().unwrap());
        select.handle_key_down(Key::Enter.as_str().unwrap());
        assert!(!select.is_open());
        assert_eq!(select.selected(), 1);
    }

    #[test]
    fn home_and_end_jump_the_highlight_while_open() {
        let mut select = Select::builder().option_count(4).selected(1).build();
        select.open();
        select.handle_key_down("End");
        assert_eq!(select.highlighted(), 3);
        select.handle_key_down("Home");
        assert_eq!(select.highlighted(), 0);
    }

    #[test]
    fn disabled_select_ignores_every_mutation() {
        let mut select = Select::builder()
            .option_count(3)
            .selected(0)
            .disabled(true)
            .build();
        select.open();
        select.handle_key_down("ArrowDown");
        assert!(!select.is_open());
        assert_eq!(select.selected(), 0);
    }

    #[test]
    fn zero_options_never_panics() {
        let mut select = Select::builder().option_count(0).build();
        select.open();
        select.highlight_next();
        select.confirm();
        assert!(!select.is_open());
        assert_eq!(select.selected(), 0);
    }

    #[test]
    fn out_of_range_initial_selection_clamps_at_build() {
        let select = Select::builder().option_count(3).selected(99).build();
        assert_eq!(select.selected(), 2);
    }

    #[test]
    fn on_change_fires_only_when_the_committed_value_actually_changes() {
        use std::cell::Cell;
        use std::rc::Rc;
        let calls = Rc::new(Cell::new(0));
        let calls_in = Rc::clone(&calls);
        let mut select = Select::builder()
            .option_count(3)
            .on_change(move |_| calls_in.set(calls_in.get() + 1))
            .build();
        select.open();
        select.confirm();
        assert_eq!(calls.get(), 0, "confirming the same option must not fire");
        select.open();
        select.highlight_next();
        select.confirm();
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut select = Select::builder().option_count(3).build();
        assert!(!select.is_focused());
        select.focus();
        assert!(select.is_focused());
        select.blur();
        assert!(!select.is_focused());
    }
    #[test]
    fn overlay_select_keeps_closed_key_and_repeat_confirmation_behavior() {
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let on_select_calls = calls.clone();
        let mut select = Select::builder()
            .item("First")
            .item_disabled("Unavailable")
            .item("Last")
            .on_select(move |_| on_select_calls.set(on_select_calls.get() + 1))
            .build();

        KeyboardInteractable::handle_key_down(&mut select, "ArrowDown");
        assert!(!select.is_open());
        assert_eq!(
            crate::overlay::OverlayMenu::selected_index(&select),
            Some(2)
        );
        KeyboardInteractable::handle_key_down(&mut select, "Enter");
        assert_eq!(select.value(), Some(2));

        select.open();
        select.confirm();
        assert_eq!(calls.get(), 2);
    }
}
