//! High-level [`Mikui`] entry point for the console backend.
//!
//! Sprint 4: the backend now owns an `mikui_core::Mikui` (which itself wraps
//! an `mikui_runtime::AppTree`). The navigation loop reads the runtime tree,
//! looks up actions through the tree's `ActionRegistry`, and fires them on
//! Enter/Space — closures register dirty bits via `RuntimeCtx`, the renderer
//! observes them.

use crossterm::{
    event::{
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    style::{Color, StyledContent, Stylize},
};
use mikui_core::components::command::CommandKey;
use mikui_core::components::{input_group, Component, InputOtpKey};
use mikui_core::headless::TextEditState;
use mikui_runtime::{ButtonVariant, ColorRole, NodeId, NodeKind, TextFieldProps};

use std::panic::{self, AssertUnwindSafe};

use crate::app::ConsoleApp;
use crate::components::resizable::{self, ConsoleResizable, ResizeKey, ResizeRow};
use crate::components::retained_layout::RetainedLayout;
use crate::components::{
    clip_resize_rows, materialize_windowed_areas, walk_tree_with_size, ConsoleAlertDialogTrigger,
    ConsoleBadgeVariant, ConsoleCheckbox, ConsoleCommandQuery, ConsoleContextMenuTrigger,
    ConsoleDisclosureTrigger, ConsoleHoverCardTrigger, ConsoleInputOtp, ConsoleRadioGroup,
    ConsoleSegmentedSelect, ConsoleSelect, ConsoleSlider, ConsoleTabs, ConsoleToggle, Line,
    ScrollWindow, Selectable,
};
use crate::renderer::frame::{FrameOutput, StyledFrame};
use crate::renderer::{ConsoleRenderer, PanicScreen, RetainedPresenter, TerminalSession};
use crate::terminal_text::{clip_to_columns, cluster_width, column_width, grapheme_indices};

mod combobox;
mod context_menu;
mod interaction;
#[cfg(test)]
mod interaction_tests;
mod menubar;
#[cfg(test)]
mod nested_scroll_tests;
mod overlay;
mod popover;
#[cfg(test)]
mod retained_tests;
#[cfg(test)]
mod tabs_tests;
mod toast;
mod view_input;

/// Console backend for the shared `mikui-core` component tree.
pub struct Mikui {
    app: ConsoleApp,
    core: mikui_core::components::Mikui,
    layout: Vec<Line>,
    /// Every interactive control (`Button` or `MenuList` item) in
    /// tree-walk order. `self.app`'s cursor is an index into this one
    /// `Vec`, so Up/Down/Enter navigate and activate whichever kind of
    /// control the cursor currently lands on (#189 round 3).
    selectables: Vec<Selectable>,
    /// Whether the last `build_layout()` walked at least one paged
    /// `ScrollArea` — see `has_scroll_area()`'s own doc for why this is a
    /// stored field read directly from `ScrollStats::total_pages_per_area`
    /// (#337 review follow-up) rather than re-derived from `self.layout`'s
    /// `Line`s on demand.
    has_scroll_area: bool,
    has_resizable: bool,
    /// How many paged `ScrollArea`s the last `build_layout()` walked
    /// (#345) — `has_scroll_area` alone can't tell "one" from "several,"
    /// but Tab/Shift-Tab (scroll-focus cycling) and the footer's own hint
    /// for them only make sense once there is more than one to switch
    /// between.
    scroll_area_count: usize,
    /// Every paged `ScrollArea`'s own `NodeId`, in the same
    /// tree-walk order `scroll_area_count` counts in (#345 review
    /// follow-up) — what Tab/Shift-Tab (`ConsoleApp::focus_next_scroll_
    /// area`/`focus_prev_scroll_area`) and `clamp_focused_scroll_area`
    /// actually cycle/clamp through. `scroll_area_count` alone is just a
    /// number; cycling needs each area's own identity, or "next" has no
    /// way to say which area that actually is once ordinal position
    /// alone isn't trustworthy identity (see `ConsoleApp::scroll_pages`'s
    /// own doc for why).
    scroll_area_ids: Vec<mikui_runtime::NodeId>,
    /// #312: whether the currently-selected row is in typed-input edit
    /// mode. A `TextField` can't just read arrow keys as "type into
    /// me" — Up/Down/Left/Right are this loop's existing navigation
    /// keys — so Enter toggles a dedicated edit mode (vim-style modal
    /// editing) the same way a real `<input>` needs a click to focus
    /// before typing does anything: while `editing` is set, every key
    /// `run()`'s match handles is interpreted as *content* for the
    /// selected field instead of navigation, and Enter/Esc commits back
    /// out to navigation. Left/Right/Home/End/Backspace/Delete now drive a
    /// real mid-string caret through `mikui_core::headless::TextEditState`
    /// (#449) — the pre-#449 append/remove-at-the-end-only restriction
    /// (#312's own acceptance criteria allowed it for console specifically,
    /// pending `TextEditState`'s promotion out of `mikui-graphics`) is gone.
    ///
    /// A struct field rather than a local in `run()` (#337 round 3) so
    /// `handle_resize` can clear it from outside the loop body too — see
    /// that method's own doc for why a resize must end the edit session.
    editing: bool,
    retained_layout: Option<RetainedLayout>,
    combobox: combobox::Input,
    menubars: menubar::Menubars,
    popovers: popover::Panels,
    context: context_menu::ContextMenus,
    toast: toast::ToastOverlay,
}

/// The console draws a Select's options from its props.
fn inline_selects(mut core: mikui_core::components::Mikui) -> mikui_core::components::Mikui {
    mikui_core::components::overlay::keep_select_inline(core.tree_mut());
    core
}

impl Mikui {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self {
            app: ConsoleApp::new()?,
            core: inline_selects(
                mikui_core::components::Mikui::new().register::<ConsoleResizable>(),
            ),
            layout: Vec::new(),
            selectables: Vec::new(),
            has_scroll_area: false,
            has_resizable: false,
            scroll_area_count: 0,
            scroll_area_ids: Vec::new(),
            editing: false,
            retained_layout: None,
            combobox: combobox::Input::default(),
            menubars: menubar::Menubars::default(),
            context: context_menu::ContextMenus::default(),
            popovers: Default::default(),
            toast: toast::ToastOverlay::default(),
        })
    }

    /// Wrap an existing `mikui_core::Mikui` (and its `AppTree`) so the
    /// console backend can run it. Used by `mikui-c` / `mikui-py` to hand
    /// their already-built tree to the real interactive loop without
    /// having to rebuild via `.child(...)`.
    pub fn from_core(core: mikui_core::components::Mikui) -> std::io::Result<Self> {
        Ok(Self {
            app: ConsoleApp::new()?,
            core: inline_selects(core.register::<ConsoleResizable>()),
            layout: Vec::new(),
            selectables: Vec::new(),
            has_scroll_area: false,
            has_resizable: false,
            scroll_area_count: 0,
            scroll_area_ids: Vec::new(),
            editing: false,
            retained_layout: None,
            combobox: combobox::Input::default(),
            menubars: menubar::Menubars::default(),
            context: context_menu::ContextMenus::default(),
            popovers: Default::default(),
            toast: toast::ToastOverlay::default(),
        })
    }

    /// Matches the web `Mikui` API: append a component to the tree.
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.core = self.core.child(child);
        self
    }

    /// Share the session's Toast stack with ordinary action callbacks.
    /// Add a [`crate::toast::ToastViewport`] to the tree.
    /// The first visible viewport owns the rows. B enters local browsing.
    pub fn toasts(&self) -> std::rc::Rc<std::cell::RefCell<crate::ConsoleToastStack>> {
        self.toast.stack.clone()
    }

    /// Run an interactive Console session. Visible, enabled Menubars, Context Menus and
    /// Comboboxes request mouse reports, as do visible Toast controls.
    /// Comboboxes and open Context Menus request focus reports for dismissal on blur.
    /// On Windows, if the console hides its Quick Edit setting, the session
    /// leaves it untouched and the host may reserve clicks for selection.
    pub fn run(self) -> std::io::Result<()> {
        self.run_with_output(false, None)
    }

    /// Run with retained terminal rows. Unchanged frames write no bytes.
    ///
    /// Uses the same input, tree update and identity-preserving layout route
    /// as [`Self::run`]. Text, Button, Toggle, Checkbox, TextField, Select,
    /// Combobox, RadioGroup and SegmentedSelect leaves can reuse their layouts at the
    /// root or inside ordinary Views across keyed insertions, moves, removals
    /// and prop changes. Insert with the runtime's `push_*` operations, then
    /// `AppTree::reorder_children` to place the new generational IDs. Leaves
    /// are projected again when their data or inherited row style changes.
    /// Removing the selected leaf clamps selection and ends its edit session;
    /// surviving fields keep their caret and selection by generational identity.
    /// Hidden ancestors also invalidate their rows. Trees with scrolling,
    /// overlays, measured Views or other unsupported scopes use full layout.
    /// Noninteractive trees keep the one-shot full repaint behavior.
    /// The session owns stdout; callbacks that print to it must use `run`
    /// instead, since external writes cannot be detected by the presenter.
    pub fn run_retained(self) -> std::io::Result<()> {
        self.run_with_output(true, None)
    }

    fn run_with_output(
        mut self,
        retained: bool,
        navigation: Option<menubar::NavigationReceiver>,
    ) -> std::io::Result<()> {
        self.retained_layout = retained.then(RetainedLayout::default);
        self.build_layout();

        let has_scroll_area = self.has_scroll_area();
        if self.selectables.is_empty()
            && !has_scroll_area
            && !self.has_resizable
            && (!self.toast.mounted() || self.toast.stack.borrow().stack().active().is_empty())
        {
            // No interactive controls at all (not even a MenuList with no
            // items) and nothing to page through either — render once
            // without the "Press q/Esc" footer and return. The footer
            // would advertise keys the program never reads. A MenuList
            // with items always has *something* here now, so a menu-only
            // tree takes the interactive path below instead of this early
            // return (#189 round 3); a `ScrollArea`-only tree (#337) does
            // too, since PageUp/PageDown still needs the loop even with
            // zero selectables.
            return self.render(false, self.app.renderer().size());
        }

        // Seed the cursor from a `MenuList`'s construction-time
        // `selected_index` (falling back to 0, the existing button-only
        // default) exactly once, before the loop starts. Later
        // `build_layout()` refreshes (after confirming an item) must not
        // reset wherever the user has since navigated to.
        let seed = self
            .selectables
            .iter()
            .position(|s| matches!(s, Selectable::MenuItem(item) if item.initial))
            .unwrap_or(0);
        self.app.set_selected_index(seed);
        // #345: start scroll focus on whichever top-level `ScrollArea` (if
        // any) the seeded selection lands in, rather than always area 0.
        self.sync_focused_scroll_area();

        let mut terminal = TerminalSession::enter()?;

        // Each session gets its own history. Cleanup also runs after errors.
        let presenter = retained.then(|| RetainedPresenter::new(std::io::stdout()));
        let screen = PanicScreen::install(&terminal);
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            self.run_session(presenter, navigation, &mut terminal, &screen)
        }));
        screen.remove();
        match result {
            Ok(result) => result.and(terminal.finish()),
            Err(payload) => {
                // The panic goes on to the caller; an I/O error here has no
                // way out.
                let _ = terminal.abandon();
                panic::resume_unwind(payload)
            }
        }
    }

    fn run_session(
        &mut self,
        mut presenter: Option<RetainedPresenter<std::io::Stdout>>,
        mut navigation: Option<menubar::NavigationReceiver>,
        terminal: &mut TerminalSession,
        screen: &PanicScreen,
    ) -> std::io::Result<()> {
        loop {
            // An action can mount a clipped field or bar. Subscribe
            // before sampling size so a resize cannot race the blocking read.
            #[cfg(windows)]
            if !terminal.input.watches_resize()
                && (self.has_menubar()
                    || self.has_popover()
                    || self.toast.mounted()
                    || self.has_combobox()
                    || self.context.visible())
            {
                terminal.input.watch_resize()?;
            }
            let current_size = self.app.renderer().size();
            if current_size != self.app.last_terminal_size() {
                if presenter.is_none() {
                    self.app.renderer().clear_all()?;
                }
                self.handle_resize(current_size);
            }

            self.toast.expire();
            // A callback panicked and caught it: repaint from nothing.
            if screen.take_interrupted() {
                terminal.resume()?;
                if let Some(presenter) = presenter.as_mut() {
                    presenter.invalidate();
                }
            }
            self.publish_focus();
            if let Some(presenter) = presenter.as_mut() {
                self.render_retained(presenter, current_size)?;
            } else {
                self.render(true, current_size)?;
            }
            let field_visible = self.combobox_visible(current_size);
            terminal.set_reporting(
                field_visible || self.context.open() || self.toast.needs_focus_events(),
                field_visible
                    || self.context.visible()
                    || self.menubars.needs_mouse()
                    || self.has_popover()
                    || self.toast.has_controls(),
            )?;

            let Some(input) = menubar::read_input(
                &mut navigation,
                self.toast.next_deadline(),
                self.toast.held_press()
                    || self.combobox.held_press()
                    || self.context.armed.is_some(),
            )?
            else {
                continue;
            };
            if self.input_is_stale() {
                continue;
            }
            // Do not reinterpret a queued press against a newly uncovered
            // control. Focus events still need to reach a blurred session.
            let (targets_toast, needs_geometry) = match input {
                menubar::SessionInput::Terminal(Event::Mouse(mouse)) => {
                    (self.toast.covers(mouse), true)
                }
                menubar::SessionInput::Terminal(Event::Key(_))
                | menubar::SessionInput::Navigation(_) => {
                    let browsing = self.toast.browsing();
                    let overlay = matches!(
                        self.selectables.get(self.app.selected_index()),
                        Some(
                            Selectable::Menubar(_)
                                | Selectable::Combobox(_)
                                | Selectable::ContextMenuTrigger(_)
                        )
                    );
                    (browsing, browsing || overlay)
                }
                _ => (false, false),
            };
            if (targets_toast && self.toast.expire())
                || (needs_geometry && self.app.renderer().size() != current_size)
            {
                self.toast.cancel_press();
                self.combobox.cancel_press();
                self.context.armed = None;
                continue;
            }
            let evt = match input {
                menubar::SessionInput::Terminal(event) => event,
                menubar::SessionInput::Navigation(key) => {
                    self.handle_navigation_key(&key);
                    continue;
                }
            };
            if self.combobox_event(&evt) {
                continue;
            }
            match evt {
                Event::FocusLost => {
                    self.toast.set_focused(false);
                    if self.context.open() {
                        self.close_selected_context_menu();
                    }
                }
                Event::FocusGained => self.toast.set_focused(true),
                Event::Mouse(mouse) => self.handle_mouse(mouse),
                // Crossterm also reports `KeyEventKind::Release`/`Repeat`
                // on platforms that support them (Windows in particular) —
                // without this filter, a single physical keystroke would
                // insert its character twice on those platforms.
                Event::Key(KeyEvent {
                    kind: KeyEventKind::Release,
                    ..
                }) => continue,
                Event::Key(event) if self.context_key(event) => {}
                // #582: a `CommandQuery` row in edit mode takes Up/Down
                // *and* Enter for its own list-navigation purposes
                // (move/confirm the highlighted item, not the global
                // cursor/leave-edit-mode those keys mean everywhere
                // else) — checked first, same reason the `InputOtp` arm
                // below is, so it doesn't fall into `TextField`'s
                // generic branch, whose Up/Down/Enter all mean something
                // else entirely.
                Event::Key(KeyEvent { code, .. })
                    if self.editing
                        && matches!(
                            self.selectables.get(self.app.selected_index()),
                            Some(Selectable::CommandQuery(_))
                        ) =>
                {
                    match code {
                        KeyCode::Esc => self.stop_editing(),
                        KeyCode::Enter => self.confirm_command(),
                        KeyCode::Up => self.move_command_highlight(-1),
                        KeyCode::Down => self.move_command_highlight(1),
                        KeyCode::Backspace => {
                            self.edit_selected_command_query(CommandKey::Backspace)
                        }
                        KeyCode::Char(c) => self.edit_selected_command_query(CommandKey::Insert(c)),
                        _ => {}
                    }
                }
                // #582: an open `ContextMenu` trigger row takes its own
                // Up/Down/Enter/Esc — same reasoning as the `CommandQuery`
                // arm just above (not gated on `self.editing`: `open` is
                // already the live gate, see [`ConsoleContextMenuTrigger`]'s
                // own doc), checked first so `Esc` closes the menu here
                // instead of falling into the generic arm's `KeyCode::Char('q')
                // | KeyCode::Esc => break` (quit).
                Event::Key(KeyEvent { code, kind, .. })
                    if matches!(
                        self.selectables.get(self.app.selected_index()),
                        Some(Selectable::ContextMenuTrigger(trigger))
                            if trigger.open || (code == KeyCode::Enter && !self.toast.browsing())
                    ) =>
                {
                    self.handle_context_menu_key(code, kind);
                }
                // #672 round 2: an open `AlertDialog` trigger row — same
                // reasoning and shape as the `ContextMenu` arm just
                // above, except Up/Down there only ever has two stops
                // (Cancel/Action — see `ConsoleAlertDialogTrigger`'s own
                // doc) and `Enter` both fires the highlighted button's
                // own action *and* closes the dialog (see
                // `confirm_alert_dialog`'s own doc for why closing can't
                // happen inside either `Button`'s `on_press` itself,
                // same reasoning `AlertDialog`'s own doc gives).
                Event::Key(KeyEvent { code, .. })
                    if matches!(
                        self.selectables.get(self.app.selected_index()),
                        Some(Selectable::AlertDialogTrigger(trigger)) if trigger.open
                    ) =>
                {
                    match code {
                        KeyCode::Esc => self.close_selected_alert_dialog(),
                        KeyCode::Enter => self.confirm_alert_dialog(),
                        KeyCode::Up => self.move_alert_dialog_highlight(-1),
                        KeyCode::Down => self.move_alert_dialog_highlight(1),
                        _ => {}
                    }
                }
                // #582: an `InputOtp` row in edit mode takes its own,
                // narrower key set (just Backspace/Char — no mid-string
                // caret, no Delete/Home/End, see `mikui_core::components::
                // InputOtp`'s own doc for why), checked first so it
                // doesn't fall into `TextField`'s branch below (whose
                // `edit_selected_text_field` would just silently no-op
                // for it, per that method's own defensive pattern-match).
                Event::Key(KeyEvent { code, .. })
                    if self.editing
                        && matches!(
                            self.selectables.get(self.app.selected_index()),
                            Some(Selectable::InputOtp(_))
                        ) =>
                {
                    match code {
                        KeyCode::Enter | KeyCode::Esc => self.stop_editing(),
                        KeyCode::Backspace => self.edit_selected_input_otp(InputOtpKey::Backspace),
                        KeyCode::Char(c) => self.edit_selected_input_otp(InputOtpKey::Insert(c)),
                        _ => {}
                    }
                }
                // Tab leaves toast browsing before traversing the group.
                // While editing, the group handles Tab before either editor.
                Event::Key(key) if !self.editing && self.toast.key(key) => {}
                Event::Key(KeyEvent {
                    code: code @ (KeyCode::Tab | KeyCode::BackTab),
                    ..
                }) if self.tab_input_group(code == KeyCode::BackTab) => {}
                // #581: a `Textarea` row in edit mode needs a different
                // key vocabulary from a `TextField`'s — see
                // `apply_textarea_editing_key`'s own doc comment.
                Event::Key(KeyEvent { code, .. })
                    if self.editing
                        && matches!(
                            self.selectables.get(self.app.selected_index()),
                            Some(Selectable::Textarea(_))
                        ) =>
                {
                    self.apply_textarea_editing_key(code);
                }
                Event::Key(key) if self.editing => self.apply_text_field_editing_key(key),
                Event::Key(key) if self.route_surface_key(key) => {}
                Event::Key(key) if self.handle_menubar_terminal_key(key) => {}
                Event::Key(key) if self.popover_key(key) => {}
                Event::Key(key) if self.handle_resize_handle_key(key) => {}
                Event::Key(key) if self.handle_toggle_key(key) => {}
                Event::Key(key) if self.handle_native_select_key(key) => {}
                Event::Key(key) if self.handle_view_input_key(key) => {}
                Event::Key(KeyEvent { code, .. }) => match code {
                    // #580/#598: on a `Slider`/`SegmentedSelect` row,
                    // Left/Right adjust the control's own value instead
                    // of moving the selection cursor — these guarded arms
                    // must come before the generic `Left | Up`/`Right |
                    // Down` navigation arms below, which stay bound to
                    // Up/Down only once a row claims Left/Right for
                    // itself. See `ConsoleSlider`'s own doc for why.
                    KeyCode::Home | KeyCode::End => {
                        if let Some(Selectable::Chart { node, .. }) =
                            self.selectables.get(self.app.selected_index())
                        {
                            use mikui_core::headless::ChartSelection;
                            let step = if code == KeyCode::Home {
                                ChartSelection::First
                            } else {
                                ChartSelection::Last
                            };
                            mikui_core::components::chart::select(
                                self.core.tree_mut(),
                                *node,
                                step,
                            );
                            self.build_layout();
                        }
                    }
                    KeyCode::Left if self.selected_is_adjustable() => {
                        self.adjust_selected(false);
                    }
                    KeyCode::Right if self.selected_is_adjustable() => {
                        self.adjust_selected(true);
                    }
                    KeyCode::Left | KeyCode::Up => self.step_cursor(true),
                    KeyCode::Right | KeyCode::Down => self.step_cursor(false),
                    KeyCode::Enter => self.handle_enter(),
                    KeyCode::Char(' ') => self.activate_selected(),
                    KeyCode::PageDown => {
                        self.app.scroll_page_down();
                        self.build_layout();
                    }
                    KeyCode::PageUp => {
                        self.app.scroll_page_up();
                        self.build_layout();
                    }
                    // #345: explicit scroll-focus cycling, independent of
                    // the selection cursor — the only way to reach a
                    // `ScrollArea` with no interactive controls of its own
                    // (e.g. a scrollable log/text pane), and a quick jump
                    // between areas without walking every control in
                    // between. Tab was free: this run loop never read it
                    // before #345. No `build_layout()` needed: scroll focus
                    // never changes page content, only which area PageUp/
                    // PageDown target next and which `ScrollIndicator`
                    // renders its "> " marker — both read live from
                    // `self.app` on the very next `render()` call, below in
                    // this same loop (see `Line::ScrollIndicator::area`'s
                    // own doc for why that's never cached).
                    KeyCode::Tab => {
                        self.app.focus_next_scroll_area(&self.scroll_area_ids);
                    }
                    KeyCode::BackTab => {
                        self.app.focus_prev_scroll_area(&self.scroll_area_ids);
                    }
                    KeyCode::Esc if self.dismiss_surface() => {}
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    _ => {}
                },
                Event::Resize(_, _) => continue,
                _ => {}
            }
        }

        Ok(())
    }

    fn handle_toggle_key(&mut self, key: KeyEvent) -> bool {
        if self.input_is_stale() {
            return true;
        }
        use mikui_core::{components::toggle_group, input::Key};
        let Some(Selectable::Toggle(toggle)) = self.selectables.get(self.app.selected_index())
        else {
            return false;
        };
        let id = toggle.node;
        if !toggle_group::enabled(self.core.tree(), id) {
            return false;
        }
        let navigation = match key.code {
            KeyCode::Enter | KeyCode::Char(' ') => return key.kind == KeyEventKind::Repeat,
            KeyCode::Left => Key::Left,
            KeyCode::Right => Key::Right,
            KeyCode::Home => Key::Home,
            KeyCode::End => Key::End,
            _ => return false,
        };
        let Some(target) = toggle_group::navigate(self.core.tree_mut(), id, navigation) else {
            return false;
        };
        if let Some(index) = self
            .selectables
            .iter()
            .position(|row| matches!(row,Selectable::Toggle(item) if item.node == target))
        {
            self.app.set_selected_index(index);
        }
        true
    }

    /// Tab normally belongs to scroll-area switching. In a group outside
    /// that mode it leaves editing and follows the ordinary cursor order.
    fn tab_input_group(&mut self, reverse: bool) -> bool {
        let tree = self.core.tree();
        let Some(crate::components::SelectableId::Node(id)) = self
            .selectables
            .get(self.app.selected_index())
            .map(Selectable::id)
        else {
            return false;
        };
        if self.has_scroll_area
            || tree
                .get(id)
                .and_then(|node| input_group::slot_parent(tree, node))
                .is_none()
        {
            return false;
        }
        self.stop_editing();
        for _ in 0..self.selectables.len() {
            if reverse {
                self.app.select_prev(self.selectables.len());
            } else {
                self.app.select_next(self.selectables.len());
            }
            let skip = match &self.selectables[self.app.selected_index()] {
                Selectable::Button(button) => button.disabled || button.on_press.is_none(),
                Selectable::TextField(field) => field.disabled,
                Selectable::Textarea(area) => area.disabled,
                _ => false,
            };
            if !skip {
                break;
            }
        }
        true
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.input_is_stale() {
            return;
        }
        // Respect paint order and keep both halves of a gesture with its owner.
        let held = self.toast.held_press();
        if held && mouse.kind == MouseEventKind::Down(MouseButton::Right) {
            return;
        }
        if self.toast.mouse(mouse) || held {
            self.combobox.cancel_press();
            self.context.armed = None;
        } else if !self.combobox_mouse(mouse)
            && !self.context_mouse(mouse)
            && mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && !self.popover_press(mouse.column, mouse.row)
        {
            self.handle_menubar_click(mouse.column, mouse.row);
        }
    }

    /// `run`'s own `KeyCode::Enter` arm, pulled out so a test can drive
    /// it directly rather than re-implementing the same selection match
    /// a second time (#582 review). An enabled `TextField`/`InputOtp`
    /// starts typed-input edit mode (#312/#582); anything else activates
    /// normally.
    fn handle_enter(&mut self) {
        if self.input_is_stale() {
            return;
        }
        match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::TextField(field)) if !field.disabled => {
                self.editing = true;
            }
            Some(Selectable::Textarea(field)) if !field.disabled => {
                self.editing = true;
            }
            // Native checkboxes activate on Space.
            Some(Selectable::Checkbox(_)) => {}
            Some(Selectable::InputOtp(otp)) if !otp.disabled => {
                self.editing = true;
            }
            Some(Selectable::CommandQuery(query)) if !query.disabled => {
                self.editing = true;
            }
            // #582: opens the menu — no `self.editing` flag to set
            // (unlike `TextField`/`InputOtp`/`CommandQuery`): `open` is
            // already live tree state, read straight back by `run`'s own
            // dedicated "selected row is an open trigger" match arm (see
            // [`ConsoleContextMenuTrigger`]'s own doc for why there's no
            // console-side duplicate of it).
            Some(Selectable::ContextMenuTrigger(trigger)) if !trigger.disabled => {
                let node = trigger.node;
                mikui_core::components::open_context_menu(self.core.tree_mut(), node);
                self.build_layout();
            }
            // #672 round 2: opens the dialog — same shape as
            // `ContextMenuTrigger` just above, same reason.
            Some(Selectable::AlertDialogTrigger(trigger)) if !trigger.disabled => {
                let node = trigger.node;
                mikui_core::components::alert_dialog::open_alert_dialog(self.core.tree_mut(), node);
                self.build_layout();
            }
            _ => self.activate_selected(),
        }
    }

    /// End typed-input edit mode (#312/#582) — `run`'s shared Enter/Esc
    /// arm inside both the `TextField` and `InputOtp` editing branches,
    /// pulled out (#582 review) so a test can confirm it's what those
    /// branches actually call, not just assert on `self.editing`
    /// directly (which a test can set regardless of whether `run`'s own
    /// code path still reaches it).
    fn stop_editing(&mut self) {
        self.editing = false;
    }

    /// Fire the currently-selected control's registered action (Enter/Space
    /// on a `Button`/`MenuList` item), if it has one. Split out of `run`'s
    /// match arms so Enter's `TextField`-vs-everything-else branch (#312)
    /// doesn't duplicate the fire-and-rebuild sequence.
    ///
    /// A `Toggle` (#580) is special-cased ahead of `on_activate()` — unlike
    /// a `Button`/`MenuList` item, the action to fire isn't known until
    /// `mikui_core::components::toggle::activate` has actually flipped
    /// `checked` and picked `on_check_action`/`on_uncheck_action`
    /// accordingly, so there's nothing for `Selectable::on_activate` to
    /// precompute (it always returns `None` for a `Toggle`, see that
    /// method's doc).
    fn activate_selected(&mut self) {
        if self.input_is_stale() {
            return;
        }
        if self.activate_popover() {
            return;
        }
        if self.activate_view_input() {
            return;
        }
        let Some(selectable) = self.selectables.get(self.app.selected_index()) else {
            return;
        };

        if let Selectable::Button(button) = selectable {
            if mikui_core::components::overlay::routed(self.core.tree(), button.node)
                && matches!(
                    self.core.tree().get(button.node).map(|node| &node.kind),
                    Some(NodeKind::View(_))
                )
            {
                if !button.disabled {
                    self.activate_surface(button.node);
                }
                return;
            }
        }
        if let Selectable::Combobox(field) = selectable {
            self.activate_combobox(field.node);
            return;
        }

        if let Selectable::Toggle(toggle) = selectable {
            if toggle.disabled {
                return;
            }
            let node = toggle.node;
            let action_id = mikui_core::components::toggle::activate(self.core.tree_mut(), node);
            // `activate` already wrote the flipped `checked` prop back to
            // the tree even when `action_id` comes back `None` (that only
            // means no `on_change` was registered for this flip's
            // direction, not that nothing changed) — mark dirty and
            // rebuild `self.selectables` unconditionally, or its cached
            // `ConsoleToggle::checked` (what `render`'s `Line::Toggle` arm
            // actually reads) goes stale until some unrelated action
            // happens to trigger a rebuild.
            self.core.tree_mut().mark_dirty();
            if let Some(action_id) = action_id {
                let ctx = self.core.tree().actions().fire(action_id);
                if ctx.is_dirty() {
                    self.core.tree_mut().mark_dirty();
                }
            }
            self.build_layout();
            return;
        }

        // #582 round 4: same special case as `Toggle` just above, same
        // reason — the action to fire (if any) isn't known until
        // `disclosure::toggle_disclosure` has actually mutated the tree
        // (and, in single-mode `Accordion`, possibly closed a sibling
        // too), so there's nothing for `Selectable::on_activate` to
        // precompute.
        if let Selectable::DisclosureTrigger(trigger) = selectable {
            if trigger.disabled {
                return;
            }
            let node = trigger.node;
            let Some(action_id) =
                mikui_core::components::disclosure::toggle_disclosure(self.core.tree_mut(), node)
            else {
                return;
            };
            self.core.tree_mut().mark_dirty();
            if let Some(action_id) = action_id {
                let ctx = self.core.tree().actions().fire(action_id);
                if ctx.is_dirty() {
                    self.core.tree_mut().mark_dirty();
                }
            }
            self.build_layout();
            return;
        }

        if let Selectable::Checkbox(checkbox) = selectable {
            if checkbox.disabled {
                return;
            }
            let node = checkbox.node;
            let action_id = mikui_core::components::checkbox::activate(self.core.tree_mut(), node);
            // Same unconditional-rebuild reasoning as the `Toggle` arm
            // above: `activate` already wrote the flipped `checked`/
            // cleared `indeterminate` back to the tree even when
            // `action_id` comes back `None`.
            self.core.tree_mut().mark_dirty();
            if let Some(action_id) = action_id {
                let ctx = self.core.tree().actions().fire(action_id);
                if ctx.is_dirty() {
                    self.core.tree_mut().mark_dirty();
                }
            }
            self.build_layout();
            return;
        }

        let Some(action_id) = selectable.on_activate() else {
            return;
        };
        let button = match selectable {
            Selectable::Button(button) => Some(button.node),
            _ => None,
        };
        self.fire_action(action_id);
        if !button.is_some_and(|id| self.activate_surface(id)) {
            self.build_layout();
        }
    }

    fn fire_action(&mut self, action_id: mikui_runtime::ActionId) {
        // Fire through `AppTree::fire_action` (not `ActionRegistry::fire`,
        // which cannot route a live *remote* action to the hook a binding
        // like mikui-c installs — see that method's docs; #562 follow-up),
        // **capture** the returned `RuntimeCtx`, and propagate its dirty
        // bit to the tree. Dropping the ctx (the Codex round-7
        // anti-pattern) means action-driven state changes never trigger a
        // redraw — the console loop re-renders every iteration so we'd
        // survive, but the substrate's contract is broken without this
        // hop.
        let ctx = self.core.tree_mut().fire_action(action_id);
        if ctx.is_dirty() {
            self.core.tree_mut().mark_dirty();
        }
    }

    fn selected_select(&self) -> Option<NodeId> {
        match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::Select(select)) => Some(select.node),
            _ => None,
        }
    }

    // Only the cursor owner can confirm a highlight. Compare identities
    // because a layout pass can also move a control to a different index.
    fn close_departed_select(&mut self, previous: Option<NodeId>) -> bool {
        let Some(node) = previous.filter(|&id| self.selected_select() != Some(id)) else {
            return false;
        };
        if !matches!(self.core.tree().get(node).map(|n| &n.kind),
            Some(NodeKind::Custom { props, .. }) if props["open"] == true)
        {
            return false;
        }
        mikui_core::components::select::close(self.core.tree_mut(), node);
        true
    }

    fn step_cursor(&mut self, backwards: bool) {
        if self.input_is_stale() {
            return;
        }
        if self.popovers.open() {
            return self.move_popover_cursor(backwards);
        }
        let previous = self.selected_select();
        if backwards {
            self.app.select_prev(self.selectables.len());
        } else {
            self.app.select_next(self.selectables.len());
        }
        self.sync_focused_scroll_area();
        if self.close_departed_select(previous) {
            self.build_layout();
        }
    }

    // Pointer targets are resolved against the painted layout. Move first,
    // then collapse the old rows before projecting the new popup.
    fn focus_control(&mut self, index: usize) {
        if self.input_is_stale() {
            return;
        }
        let previous = self.selected_select();
        self.app.set_selected_index(index);
        self.sync_focused_scroll_area();
        self.close_departed_select(previous);
    }

    /// Move the console's per-area scroll focus (#345) onto whichever
    /// top-level `ScrollArea` the currently-selected control lives inside,
    /// extending the existing unified selection cursor to double as the
    /// `ScrollArea` focus model: PageUp/PageDown already target whatever
    /// `ConsoleApp::focused_scroll_area` says, so moving the cursor onto a
    /// control inside a *different* `ScrollArea` must move that too, or
    /// Up/Down navigation and PageUp/PageDown scrolling would silently
    /// disagree about which area is "current." A no-op when the selection
    /// sits outside every `ScrollArea` (`Selectable::scroll_area` is
    /// `None`) — scroll focus then simply stays wherever it last was,
    /// rather than resetting to some arbitrary default; Tab/Shift-Tab (see
    /// `run`'s own `KeyCode::Tab`/`KeyCode::BackTab` arms) are the explicit
    /// way to reach an area the cursor can't, e.g. one with no interactive
    /// controls of its own.
    fn sync_focused_scroll_area(&mut self) {
        // Cursor moves normally skip layout. An entering or departing
        // preview changes the retained rows under that cursor.
        if self
            .selectables
            .iter()
            .any(|row| matches!(row, Selectable::HoverCardTrigger(_)))
            && self.sync_hover_cards()
        {
            self.build_layout();
        }
        if let Some(area) = self
            .selectables
            .get(self.app.selected_index())
            .and_then(Selectable::scroll_area)
        {
            self.app.set_focused_scroll_area(area);
        }
        self.publish_focus();
    }

    /// Whether Left/Right should adjust the currently-selected row's own
    /// value rather than move the selection cursor — see
    /// `ConsoleSlider`'s own doc for why this split exists only on the
    /// console backend.
    fn selected_is_adjustable(&self) -> bool {
        self.selectables
            .get(self.app.selected_index())
            .is_some_and(Selectable::is_adjustable)
    }

    /// Whether the currently-selected row is a `Textarea` (#581) — its
    /// edit-mode key vocabulary differs from `TextField`'s, since Enter
    /// inserts a newline there instead of ending the edit session (see
    /// `run`'s own matching `if self.editing && matches!(...,
    /// Some(Selectable::Textarea(_)))` guard), so `footer_instructions`
    /// needs to know which "Enter" hint to show while editing.
    fn selected_is_textarea(&self) -> bool {
        matches!(
            self.selectables.get(self.app.selected_index()),
            Some(Selectable::Textarea(_))
        )
    }

    /// Step the currently-selected `Slider`/`SegmentedSelect` row
    /// (`forward = true` for Right, `false` for Left) and unconditionally
    /// mark the tree dirty + rebuild — mirrors `activate_selected`'s own
    /// "always redraw, the write-back already happened whether or not an
    /// action fired" contract. A `Slider` never has an action to fire at
    /// all (see `mikui_core::components::Slider`'s own doc), so an
    /// unconditional rebuild is the only way its row would ever reflect
    /// the new value; a `SegmentedSelect` at an already-clamped end still
    /// writes back (its own `select`'s contract), so the same
    /// unconditional rebuild keeps both rows consistent with one rule.
    /// No-op if nothing adjustable is selected.
    fn adjust_selected(&mut self, forward: bool) {
        if self.input_is_stale() {
            return;
        }
        let Some(selectable) = self.selectables.get(self.app.selected_index()) else {
            return;
        };

        match selectable {
            Selectable::Chart { node, .. } => {
                use mikui_core::headless::ChartSelection;
                let step = if forward {
                    ChartSelection::Next
                } else {
                    ChartSelection::Previous
                };
                mikui_core::components::chart::select(self.core.tree_mut(), *node, step);
            }
            Selectable::Slider(slider) => {
                let node = slider.node;
                // A thumb's owner updates what else shows the value.
                let key = if forward { "ArrowRight" } else { "ArrowLeft" };
                if self.press_on_owner(node, key) {
                    return;
                }
                if forward {
                    mikui_core::components::slider::increment(self.core.tree_mut(), node);
                } else {
                    mikui_core::components::slider::decrement(self.core.tree_mut(), node);
                }
                self.core.tree_mut().mark_dirty();
            }
            Selectable::SegmentedSelect(select) => {
                let node = select.node;
                let action_id = if forward {
                    mikui_core::components::segmented_select::select_next(
                        self.core.tree_mut(),
                        node,
                    )
                } else {
                    mikui_core::components::segmented_select::select_previous(
                        self.core.tree_mut(),
                        node,
                    )
                };
                self.core.tree_mut().mark_dirty();
                if let Some(action_id) = action_id {
                    let ctx = self.core.tree().actions().fire(action_id);
                    if ctx.is_dirty() {
                        self.core.tree_mut().mark_dirty();
                    }
                }
            }
            Selectable::RadioGroup(group) => {
                // Same write-back shape as the `SegmentedSelect` arm
                // above — `select_next`/`select_previous` wrap instead
                // of clamping here, see `ConsoleRadioGroup`'s own doc.
                let node = group.node;
                let action_id = if forward {
                    mikui_core::components::radio_group::select_next(self.core.tree_mut(), node)
                } else {
                    mikui_core::components::radio_group::select_previous(self.core.tree_mut(), node)
                };
                self.core.tree_mut().mark_dirty();
                if let Some(action_id) = action_id {
                    let ctx = self.core.tree().actions().fire(action_id);
                    if ctx.is_dirty() {
                        self.core.tree_mut().mark_dirty();
                    }
                }
            }
            Selectable::Tabs(tabs) => {
                // `select_*` wrap, pass over disabled tabs and hide the other
                // panels; `build_layout()` below picks that up.
                let node = tabs.node;
                let action_id = if forward {
                    mikui_core::components::tabs::select_next(self.core.tree_mut(), node)
                } else {
                    mikui_core::components::tabs::select_previous(self.core.tree_mut(), node)
                };
                self.core.tree_mut().mark_dirty();
                if let Some(action_id) = action_id {
                    let ctx = self.core.tree().actions().fire(action_id);
                    if ctx.is_dirty() {
                        self.core.tree_mut().mark_dirty();
                    }
                }
            }
            Selectable::Select(select) => {
                // Same write-back shape as `RadioGroup`/`SegmentedSelect`
                // above — `select_next`/`select_previous` wrap and
                // commit directly.
                let node = select.node;
                let action_id = if forward {
                    mikui_core::components::select::select_next(self.core.tree_mut(), node)
                } else {
                    mikui_core::components::select::select_previous(self.core.tree_mut(), node)
                };
                self.core.tree_mut().mark_dirty();
                if let Some(action_id) = action_id {
                    let ctx = self.core.tree().actions().fire(action_id);
                    if ctx.is_dirty() {
                        self.core.tree_mut().mark_dirty();
                    }
                }
            }
            _ => return,
        }

        self.build_layout();
    }

    fn handle_native_select_key(&mut self, key: KeyEvent) -> bool {
        let Some(Selectable::Select(select)) = self.selectables.get(self.app.selected_index())
        else {
            return false;
        };
        let node = select.node;
        let Some(NodeKind::Custom { props, .. }) =
            self.core.tree().get(node).map(|node| &node.kind)
        else {
            return false;
        };
        use mikui_core::components::select::{is_list, is_native};
        if !(is_native(props) || is_list(props)) || select.disabled {
            return false;
        }
        let open = props["open"] == true;
        let leaving = matches!(
            key.code,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::PageUp | KeyCode::PageDown
        );
        let name = match key.code {
            KeyCode::Enter | KeyCode::Char(' ') if key.kind == KeyEventKind::Repeat => return true,
            KeyCode::Enter | KeyCode::Char(' ') => "Enter",
            KeyCode::Up if open => "ArrowUp",
            KeyCode::Down if open => "ArrowDown",
            KeyCode::Home if open => "Home",
            KeyCode::End if open => "End",
            KeyCode::Esc if open => "Escape",
            _ if open && leaving => "Escape",
            _ => return false,
        };
        if let Some(action) =
            mikui_core::components::select::key_down(self.core.tree_mut(), node, name)
        {
            self.core.tree_mut().fire_action(action).drain_emitted();
        }
        self.core.tree_mut().mark_dirty();
        self.build_layout();
        // Let the normal page/focus handler run after cancellation.
        !leaving
    }

    fn apply_text_field_editing_key(&mut self, key: KeyEvent) {
        let extend = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Enter | KeyCode::Esc => self.editing = false,
            KeyCode::Backspace => self.edit_selected_text_field(TextEditState::backspace),
            KeyCode::Delete => self.edit_selected_text_field(TextEditState::delete),
            KeyCode::Left => self.edit_selected_text_field(|state| state.move_left(extend)),
            KeyCode::Right => self.edit_selected_text_field(|state| state.move_right(extend)),
            KeyCode::Home => self.edit_selected_text_field(|state| state.move_home(extend)),
            KeyCode::End => self.edit_selected_text_field(|state| state.move_end(extend)),
            KeyCode::Char('a') if key.modifiers == KeyModifiers::CONTROL => {
                self.edit_selected_text_field(TextEditState::select_all);
            }
            KeyCode::Char(c) => self.edit_selected_text_field(|state| state.insert_char(c)),
            _ => {}
        }
    }

    /// Apply `edit` to the currently-selected `TextField`'s live
    /// caret/text state — a `TextEditState` built fresh from the node's
    /// current value, caret and anchor via `TextEditState::from_parts`, the same
    /// transient-state pattern `mikui-graphics`/`mikui-web` already drive
    /// their own text-field key handling through (#449) — then write the
    /// result back into the tree via
    /// `mikui_runtime::AppTree::edit_text_field`, fire its change reports
    /// and re-walk. A no-op
    /// if the selection isn't an enabled `TextField` — e.g. a stray
    /// character key pressed while `editing` is somehow still set but the
    /// cursor has moved (shouldn't happen since `editing` only ever
    /// toggles for the selected row, but this stays defensive rather than
    /// assuming it).
    fn edit_selected_text_field(&mut self, edit: impl FnOnce(&mut TextEditState)) {
        let Some(Selectable::TextField(field)) = self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        let node = field.node;
        let Some(field) = self.text_field_props(node).filter(|field| !field.disabled) else {
            return;
        };
        let mut state = TextEditState::from_parts(&field.value, field.caret, field.anchor);
        edit(&mut state);
        self.core
            .tree_mut()
            .edit_text_field(node, state.text(), state.caret(), state.anchor());
        self.fire_action_reports();
        self.build_layout();
    }

    /// Fire the change handlers that user edits queued.
    fn fire_action_reports(&mut self) {
        while let Some((action, value)) = self.core.tree_mut().take_action_report() {
            if self
                .core
                .tree_mut()
                .fire_action_with(action, value)
                .is_dirty()
            {
                self.core.tree_mut().mark_dirty();
            }
        }
    }

    /// Apply `key` to the currently-selected `InputOtp`'s live value
    /// through `mikui_core::components::input_otp::apply_key` — the
    /// console's own keystroke-by-keystroke dispatch, same role
    /// [`edit_selected_text_field`] plays for a `TextField`, and the same
    /// defensive no-op-if-the-selection-moved guard that method's own doc
    /// explains. Fires `on_complete` the moment `apply_key` reports the
    /// value just became complete, the same "fire whatever it hands
    /// back" step `activate_selected`'s own `Toggle` special case takes.
    fn edit_selected_input_otp(&mut self, key: mikui_core::components::InputOtpKey) {
        let Some(Selectable::InputOtp(otp)) = self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if otp.disabled {
            return;
        }
        let node = otp.node;
        let outcome = mikui_core::components::input_otp::apply_key(self.core.tree_mut(), node, key);
        if let Some(Some(action_id)) = outcome {
            let mut ctx = self.core.tree().actions().fire(action_id);
            if ctx.is_dirty() {
                self.core.tree_mut().mark_dirty();
            }
            ctx.drain_emitted();
        }
        self.build_layout();
    }

    /// Mirrors [`Self::edit_selected_input_otp`]'s own shape: defensive
    /// guard, delegate to the core function, fire any returned action,
    /// rebuild. `mikui_core::components::command::apply_query_key` never
    /// returns an action itself (only `confirm_command`'s `Enter` does),
    /// so there's nothing to fire here, just a changed-or-not signal to
    /// rebuild on.
    fn edit_selected_command_query(&mut self, key: CommandKey) {
        let Some(Selectable::CommandQuery(query)) = self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if query.disabled {
            return;
        }
        let node = query.node;
        mikui_core::components::command::apply_query_key(self.core.tree_mut(), node, key);
        self.build_layout();
    }

    /// Move the highlighted item among a `Command`'s own sibling
    /// `Button` rows — `Up`/`Down` while editing a `CommandQuery` row,
    /// not the console's own global selection cursor (see
    /// [`ConsoleCommandQuery`]'s own doc for why).
    fn move_command_highlight(&mut self, delta: i32) {
        let Some(Selectable::CommandQuery(query)) = self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if query.disabled {
            return;
        }
        let node = query.node;
        mikui_core::components::command::move_highlight(self.core.tree_mut(), node, delta);
        self.build_layout();
    }

    /// `Enter` while editing a `CommandQuery` row — confirms the
    /// currently-highlighted item instead of leaving edit mode (see
    /// [`ConsoleCommandQuery`]'s own doc for why).
    fn confirm_command(&mut self) {
        let Some(Selectable::CommandQuery(query)) = self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if query.disabled {
            return;
        }
        let node = query.node;
        let outcome = mikui_core::components::command::confirm_highlighted(self.core.tree(), node);
        if let Some(Some(action_id)) = outcome {
            let mut ctx = self.core.tree().actions().fire(action_id);
            if ctx.is_dirty() {
                self.core.tree_mut().mark_dirty();
            }
            ctx.drain_emitted();
        }
        self.build_layout();
    }

    /// Whether `node` is the `Button` a `Command`'s or an open
    /// `ContextMenu`'s own `highlighted` index currently names, while
    /// that component's own row is the one currently selected —
    /// `Line::Button`'s own render arm folds this into `is_selected`
    /// (reusing the existing white-on-blue "selected" look rather than a
    /// new color state), since the console's own row cursor stays
    /// parked on the `CommandQuery`/`ContextMenuTrigger` row itself the
    /// whole time (Up/Down are intercepted for the item highlight
    /// instead, see [`ConsoleCommandQuery`]'s own doc) — without this,
    /// there would be no visible cue at all for which item Enter is
    /// about to confirm. One method dispatching on which `Selectable` is
    /// actually selected, not two near-identical copies — mirrors
    /// `mikui_core::components::command::highlighted_button_id`'s own
    /// "one call site per backend, not one per component" reasoning.
    /// `CommandQuery` additionally gates on `self.editing` (it shares
    /// the same row cursor as every other control, "selected" alone
    /// doesn't mean "currently being navigated"); `ContextMenuTrigger`
    /// doesn't need to — `trigger.open` already is that gate, live tree
    /// state with nothing console-side to duplicate (see
    /// [`crate::components::ConsoleContextMenuTrigger`]'s own doc).
    fn is_item_highlighted(&self, node: mikui_runtime::NodeId) -> bool {
        match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::CommandQuery(query)) if self.editing => {
                mikui_core::components::command::highlighted_button_id(self.core.tree(), query.node)
                    == Some(node)
            }
            Some(Selectable::ContextMenuTrigger(trigger)) if trigger.open => {
                mikui_core::components::command::highlighted_button_id(
                    self.core.tree(),
                    trigger.node,
                ) == Some(node)
            }
            // #672 round 2: same shared dispatcher, now also covering
            // `AlertDialog` — see that fn's own doc.
            Some(Selectable::AlertDialogTrigger(trigger)) if trigger.open => {
                mikui_core::components::command::highlighted_button_id(
                    self.core.tree(),
                    trigger.node,
                ) == Some(node)
            }
            _ => false,
        }
    }

    fn handle_context_menu_key(&mut self, code: KeyCode, kind: KeyEventKind) {
        match code {
            KeyCode::Enter if kind == KeyEventKind::Press => {
                if matches!(
                    self.selectables.get(self.app.selected_index()),
                    Some(Selectable::ContextMenuTrigger(trigger)) if trigger.open
                ) {
                    self.confirm_context_menu();
                } else {
                    self.handle_enter();
                }
            }
            KeyCode::Esc => self.close_selected_context_menu(),
            KeyCode::Up => self.move_context_menu_highlight(-1),
            KeyCode::Down => self.move_context_menu_highlight(1),
            _ => {}
        }
    }

    /// Move an open `ContextMenu`'s highlighted item — `run`'s own
    /// "selected row is an open trigger" match arm's `Up`/`Down` (see
    /// [`ConsoleContextMenuTrigger`]'s own doc for why there's no
    /// `self.editing`-style flag gating this, unlike
    /// [`Self::move_command_highlight`]'s `CommandQuery` case).
    fn move_context_menu_highlight(&mut self, delta: i32) {
        let Some(Selectable::ContextMenuTrigger(trigger)) =
            self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if !trigger.open {
            return;
        }
        let node = trigger.node;
        mikui_core::components::context_menu::move_highlight(self.core.tree_mut(), node, delta);
        self.build_layout();
    }

    /// `Enter` on an open `ContextMenu` trigger — confirms the
    /// highlighted item, fires its action, and closes (see
    /// [`mikui_core::components::ContextMenu`]'s own doc for why closing
    /// can't happen inside the item's own `on_press`).
    fn confirm_context_menu(&mut self) {
        let Some(Selectable::ContextMenuTrigger(trigger)) =
            self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if !trigger.open {
            return;
        }
        let node = trigger.node;
        let outcome =
            mikui_core::components::context_menu::confirm_highlighted(self.core.tree(), node);
        if let Some(Some(action_id)) = outcome {
            let mut ctx = self.core.tree().actions().fire(action_id);
            if ctx.is_dirty() {
                self.core.tree_mut().mark_dirty();
            }
            ctx.drain_emitted();
        }
        mikui_core::components::close_context_menu(self.core.tree_mut(), node);
        self.build_layout();
    }

    /// `Esc` on an open `ContextMenu` trigger — closes without
    /// confirming anything. Checked before `run`'s own generic
    /// `KeyCode::Esc => break` (quit) arm, the same way `CommandQuery`'s
    /// own editing-mode `Esc` arm takes priority over it.
    fn close_selected_context_menu(&mut self) {
        let Some(Selectable::ContextMenuTrigger(trigger)) =
            self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        let node = trigger.node;
        mikui_core::components::close_context_menu(self.core.tree_mut(), node);
        self.build_layout();
    }

    /// `Up`/`Down` on an open `AlertDialog` trigger (#672 round 2) —
    /// `ConsoleAlertDialogTrigger`'s own console-only equivalent of
    /// `mikui-graphics`'s real Tab-focus trap between Cancel/Action: moves
    /// the highlighted button (the console has no per-`NodeId` cursor
    /// of its own, see `AlertDialog`'s trigger-prop doc), wrapping
    /// between the two.
    fn move_alert_dialog_highlight(&mut self, delta: i32) {
        let Some(Selectable::AlertDialogTrigger(trigger)) =
            self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if !trigger.open {
            return;
        }
        let node = trigger.node;
        mikui_core::components::alert_dialog::move_highlight(self.core.tree_mut(), node, delta);
        self.build_layout();
    }

    /// `Enter` on an open `AlertDialog` trigger — fires the highlighted
    /// button's (Cancel's or Action's) own action, then closes the
    /// dialog and refocuses the trigger row — same "caller closes it,
    /// not the button's own `on_press`" shape `ContextMenu`'s own
    /// `confirm_context_menu` follows, for the same reason
    /// (`AlertDialog`'s own doc).
    fn confirm_alert_dialog(&mut self) {
        let Some(Selectable::AlertDialogTrigger(trigger)) =
            self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if !trigger.open {
            return;
        }
        let node = trigger.node;
        if let Some(button_id) =
            mikui_core::components::alert_dialog::highlighted_button_id(self.core.tree(), node)
        {
            if let mikui_runtime::NodeKind::Button(b) =
                &self.core.tree().get(button_id).unwrap().kind
            {
                if let Some(action_id) = b.on_press {
                    let mut ctx = self.core.tree().actions().fire(action_id);
                    if ctx.is_dirty() {
                        self.core.tree_mut().mark_dirty();
                    }
                    ctx.drain_emitted();
                }
            }
        }
        mikui_core::components::alert_dialog::close_alert_dialog(self.core.tree_mut(), node);
        self.build_layout();
    }

    /// `Esc` on an open `AlertDialog` trigger — closes without
    /// confirming anything, same shape as `close_selected_context_menu`.
    fn close_selected_alert_dialog(&mut self) {
        let Some(Selectable::AlertDialogTrigger(trigger)) =
            self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        let node = trigger.node;
        mikui_core::components::alert_dialog::close_alert_dialog(self.core.tree_mut(), node);
        self.build_layout();
    }

    fn text_field_props(&self, node: NodeId) -> Option<&TextFieldProps> {
        match &self.core.tree().get(node)?.kind {
            NodeKind::TextField(field) => Some(field),
            _ => None,
        }
    }

    /// Apply `edit` to the currently-selected `Textarea`'s live edit
    /// state (#581) — the textarea counterpart of
    /// `edit_selected_text_field`, but simpler: it hands the whole
    /// write-back to `mikui_core::components::textarea::edit`, which
    /// already reads `value`/`caret`/`anchor`/`preferred_column` fresh
    /// from the node's current props and writes all four back — the
    /// same helper `mikui-graphics`'s own `apply_focused_textarea_key` and
    /// `mikui-web`'s `sync_textarea` drive, so there is no separate
    /// `TextareaEditState::from_parts`/write-back dance to duplicate
    /// here. A no-op if the selection isn't an enabled `Textarea` (same
    /// defensive reasoning `edit_selected_text_field`'s own doc gives).
    fn edit_selected_textarea(
        &mut self,
        edit: impl FnOnce(&mut mikui_core::headless::TextareaEditState),
    ) {
        let Some(Selectable::Textarea(field)) = self.selectables.get(self.app.selected_index())
        else {
            return;
        };
        if field.disabled {
            return;
        }
        let node = field.node;
        mikui_core::components::textarea::edit(self.core.tree_mut(), node, edit);
        self.fire_action_reports();
        self.build_layout();
    }

    /// `run`'s own key dispatch while editing a selected `Textarea` row
    /// (#581) — split out so it is directly testable (not just through
    /// the blocking `crossterm::event::read()` loop `run` drives), the
    /// same reason every other `run`-match-arm behavior in this file is
    /// tested through a dedicated method instead of the loop itself.
    ///
    /// Needs a different key vocabulary from `TextField`'s own `if self.
    /// editing` arm: Enter inserts a newline instead of ending the edit
    /// session (`TextareaEditState::insert_newline`'s own doc: Enter is
    /// not reserved for host submit/confirm the way it is on
    /// `TextField`), and Up/Down drive the field's own sticky-column
    /// vertical movement rather than meaning anything navigational,
    /// since edit mode already exclusively owns every arrow key here
    /// regardless of widget kind — there is no competing "move the
    /// selection cursor" meaning for Up/Down to fall back to mid-edit
    /// the way there could be on an always-live-keyboard-focus backend
    /// (wgpu/web). Only Esc ends a `Textarea`'s edit session.
    fn apply_textarea_editing_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc => self.editing = false,
            KeyCode::Enter => self.edit_selected_textarea(|state| state.insert_newline()),
            KeyCode::Backspace => self.edit_selected_textarea(|state| state.backspace()),
            KeyCode::Delete => self.edit_selected_textarea(|state| state.delete()),
            KeyCode::Left => self.edit_selected_textarea(|state| state.move_left(false)),
            KeyCode::Right => self.edit_selected_textarea(|state| state.move_right(false)),
            KeyCode::Up => self.edit_selected_textarea(|state| state.move_up(false)),
            KeyCode::Down => self.edit_selected_textarea(|state| state.move_down(false)),
            KeyCode::Home => self.edit_selected_textarea(|state| state.move_home(false)),
            KeyCode::End => self.edit_selected_textarea(|state| state.move_end(false)),
            KeyCode::Char(c) => self.edit_selected_textarea(|state| state.insert_char(c)),
            _ => {}
        }
    }

    fn selected_resize_handle(&self) -> Option<NodeId> {
        match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::ResizeHandle(handle)) => Some(handle.node),
            _ => None,
        }
    }

    fn handle_resize_handle_key(&mut self, key: KeyEvent) -> bool {
        let Some(node) = self.selected_resize_handle() else {
            return false;
        };
        match resizable::resize_key(self.core.tree_mut(), node, key) {
            ResizeKey::Ignored => false,
            ResizeKey::Consumed => true,
            ResizeKey::Changed => {
                self.build_layout_following(Some(node));
                true
            }
        }
    }

    /// Whether the current layout contains a `ScrollArea` (#337). Review
    /// follow-up: this used to re-derive the answer on demand by scanning
    /// `self.layout` for a bare `Line::ScrollIndicator` — but `#267` can
    /// wrap that same indicator in `Line::Dimmed` whenever the `ScrollArea`
    /// (or an ancestor) has opacity below `1.0`, which that scan never
    /// matched. A text-only scroll area faded to, say, `0.5` made `run()`
    /// think there was no scroll area at all, render only the first page,
    /// and exit — every later page became unreachable. Reading
    /// [`crate::components::ScrollStats::total_pages_per_area`] straight from
    /// `walk_tree`'s own return value (stored here by `build_layout`,
    /// below) instead of pattern-matching a `Line` variant is immune to
    /// however many layers of wrapping a future review might add on top of
    /// `Line::ScrollIndicator`.
    fn has_scroll_area(&self) -> bool {
        self.has_scroll_area
    }

    fn build_layout(&mut self) {
        self.build_layout_following(None);
    }

    fn build_layout_following(&mut self, resize_focus: Option<NodeId>) {
        // Before `selected_select` reads the previous rows.
        self.bind_interaction();
        let previous = self.selected_select();
        self.build_layout_pass(resize_focus);
        let select_closed = self.close_departed_select(previous);
        // #582: every `HoverCard` trigger's own `open` is derived purely
        // from selection, so it must be re-synced after *every*
        // `build_layout` call, not just a specific key handler — see
        // `sync_hover_cards`'s own doc. A second pass only runs when
        // something actually changed, picking up the newly shown/hidden
        // content row; one extra pass is always enough here, since this
        // fixture's own hover-card content never sits *before* its own
        // trigger in document order, so toggling it can't shift which
        // selectable index the trigger itself (or anything above it)
        // occupies.
        if self.sync_hover_cards() || select_closed {
            self.build_layout_pass(resize_focus);
        }
        self.sync_context_menus();
        let focused = self.selected_menubar();
        self.menubars.sync(
            self.core.tree(),
            (CONTENT_START_ROW..u16::MAX).zip(&self.layout),
            focused,
            self.app.last_terminal_size(),
        );
        // Last: drop dead ids, then publish the row the cursor is on.
        self.app.interaction.prune(self.core.tree());
        self.publish_focus();
    }

    fn build_layout_pass(&mut self, resize_focus: Option<NodeId>) {
        self.bind_interaction();
        // Use the size already sampled by the session (or resize event),
        // keeping projection and output on the same viewport.
        let (width, height) = self.app.last_terminal_size();
        // Review follow-up to #345: capture which control is actually
        // selected, by persistent identity, before `self.selectables` is
        // thrown away and rebuilt below — neither a raw index nor a
        // recomputed traversal ordinal (this fix's own predecessor)
        // survives that rebuild unchanged. A raw index drifts whenever an
        // unrelated top-level `ScrollArea` pages to a differently-sized
        // window; a traversal ordinal drifts whenever *any* control
        // anywhere in the tree is added or removed, even one on a hidden
        // page of a different area — both are the same root cause
        // (identity recomputed from the current tree/layout shape) hit
        // two different ways. `SelectableId` carries identity from the
        // tree node itself instead, so there's nothing to recompute and
        // nothing for an unrelated change elsewhere to shift (see its own
        // doc). Also capture which `ScrollArea` (if any) it was in — see
        // the same-area fallback below.
        let previously_selected = self.selectables.get(self.app.selected_index());
        let selected_identity = previously_selected.map(Selectable::id);
        let selected_area = previously_selected.and_then(Selectable::scroll_area);

        let bounds = self.surface_bounds();
        mikui_core::components::overlay::reconcile(self.core.tree_mut(), bounds);
        view_input::resize(self.core.tree_mut());
        let modal = mikui_core::components::overlay::navigation_panel(self.core.tree()).is_some();
        let cached = self
            .retained_layout
            .as_mut()
            .filter(|_| !modal)
            .and_then(|cache| cache.build(self.core.tree(), (width, height)));
        let retained_rows = cached.is_some();
        let (mut layout, mut selectables, stats) = cached.unwrap_or_else(|| {
            build_layout_for_height(
                self.core.tree_mut(),
                self.app.scroll_pages(),
                height,
                width as usize,
                resize_focus,
            )
        });
        self.popovers.project(
            self.core.tree(),
            &mut layout,
            &mut selectables,
            (width, height),
            selected_identity,
        );
        let area_ids: Vec<mikui_runtime::NodeId> = stats
            .total_pages_per_area
            .iter()
            .map(|(id, _)| *id)
            .collect();
        // #345: clamp every tracked area's own page (not just the focused
        // one — `clamp_scroll_page` alone would let a non-focused area's
        // page run away) and the focus itself, in case the tree's own
        // `ScrollArea`s shrank or shuffled out from under it.
        if let Some((area, page)) = stats.resize_focus_page {
            self.app.set_scroll_page(area, page);
        }
        self.app.clamp_all_scroll_pages(&stats.total_pages_per_area);
        self.app.clamp_focused_scroll_area(&area_ids);

        // Re-find the previously-selected control by identity rather than
        // trusting its old positional index to still point at it.
        //
        // Review follow-up to #345, round 3: when that exact control is no
        // longer visible at all (it scrolled out of its *own* area's new
        // page, say after a PageDown), fall back to a replacement still
        // inside that *same* `ScrollArea` rather than falling straight
        // through to a raw index clamp — a plain clamp has no notion of
        // *which* area the old index pointed into, so it could (and in the
        // reported repro, did) silently land the selection in a
        // completely different, unrelated area. Only once that area has
        // nothing selectable either (it has no interactive controls at
        // all, or the area itself is gone) does this fall through to the
        // plain clamp as a last resort.
        let exact_match = selected_identity
            .and_then(|identity| selectables.iter().position(|s| s.id() == identity));
        // A removed/hidden retained leaf must not lend its edit session to the
        // control selected by the positional fallback, including a new field
        // in a recycled arena slot. Surviving identities retain their state.
        // A shrinking split can also clip the selected field out of its pane.
        if (retained_rows || self.has_resizable || stats.has_resizable) && exact_match.is_none() {
            self.stop_editing();
        }
        let same_area_match = exact_match.or_else(|| {
            selected_area.and_then(|area| {
                selectables
                    .iter()
                    .position(|s| s.scroll_area() == Some(area))
            })
        });
        match same_area_match {
            Some(new_index) => self.app.set_selected_index(new_index),
            None => self.app.clamp_selected_index(selectables.len()),
        }

        self.toast.mount(self.core.tree(), stats.toast_viewport);
        self.layout = layout;
        self.selectables = selectables;
        self.has_scroll_area = !area_ids.is_empty();
        self.has_resizable = stats.has_resizable;
        self.scroll_area_count = area_ids.len();
        self.scroll_area_ids = area_ids;
    }

    /// Opens whichever `HoverCard` trigger is the currently selected row
    /// and closes every other one — no open/close delay at all here (a
    /// terminal has no continuous "hovering" to delay against; moving
    /// the selection cursor is already a discrete, deliberate gesture).
    /// Returns whether any trigger's state actually changed, so
    /// `build_layout` knows whether a second pass is needed to pick up
    /// the newly shown/hidden content row.
    fn sync_hover_cards(&mut self) -> bool {
        let selected_trigger = match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::HoverCardTrigger(trigger)) => Some(trigger.node),
            _ => None,
        };
        crate::components::select_hover_card(self.core.tree_mut(), selected_trigger)
    }

    /// React to the terminal having resized since the last frame (#337
    /// round 3): record the new size, rebuild the layout at it (a
    /// `ScrollArea`'s page size is derived from the terminal's own row
    /// count — see `build_layout`/`build_layout_for_height` — so a resize
    /// changes how many lines fit per page), and exit typed-input edit
    /// mode.
    ///
    /// The last step matters because the rebuild a resize triggers can
    /// shift *which* control now occupies `self.app.selected_index()` — a
    /// different page budget can leave the same index pointing at a
    /// different row than before, even after `clamp_selected_index` keeps
    /// it merely in-bounds (#337 round 2's own fix guarantees "a valid
    /// index," not "the same field"). If an edit session survived that,
    /// a later keystroke would silently edit whatever (possibly
    /// different) field now sits there instead of the one the user was
    /// actually editing. Unconditionally ending the session on resize —
    /// the same "commit back to navigation" outcome Enter/Esc already
    /// produce, just triggered by a different event — is simpler and
    /// safer than tracking whether the specific field being edited
    /// survived the rebuild at the same index.
    fn handle_resize(&mut self, size: (u16, u16)) {
        self.bind_interaction();
        self.cancel_combobox();
        self.context.armed = None;
        self.toast.resized();
        self.app.set_last_terminal_size(size);
        let follow = match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::Chart { node, .. }) => Some(*node),
            _ => self.selected_resize_handle(),
        };
        self.build_layout_following(follow);
        self.editing = false;
    }

    fn render(&mut self, interactive: bool, size: (u16, u16)) -> std::io::Result<()> {
        let renderer: &ConsoleRenderer = self.app.renderer();
        let (width, height) = (usize::from(size.0), usize::from(size.1));
        let (last_w, last_h) = self.app.last_terminal_size();

        let clear_width = width.max(last_w as usize);
        let clear_height = height.max(last_h as usize);
        renderer.paint_blank(clear_width, clear_height)?;

        if interactive && (self.toast.mounted() || self.context.visible() || self.popovers.open()) {
            let frame = self.interactive_frame(size)?;
            for (row, spans) in frame.rows.iter().enumerate() {
                let visible = crate::renderer::visible_spans(
                    spans,
                    size.0.saturating_sub(crate::renderer::RESERVED_COLUMNS),
                );
                ConsoleRenderer.print_spans(0, row as u16, &visible)?;
            }
        } else {
            self.render_content(interactive, size, &mut ConsoleRenderer)?;
        }
        self.app.renderer().flush()
    }

    fn render_retained<W: std::io::Write>(
        &mut self,
        presenter: &mut RetainedPresenter<W>,
        size: (u16, u16),
    ) -> std::io::Result<usize> {
        let frame = self.interactive_frame(size)?;
        presenter.present_spans(size, &frame.rows)
    }

    fn interactive_frame(&mut self, size: (u16, u16)) -> std::io::Result<StyledFrame> {
        let mut frame = StyledFrame::new(size);
        self.render_content(true, size, &mut frame)?;
        // Open menu/dialog controls keep exclusive input and paint priority.
        if self.toast.mounted()
            && self.selectables.iter().any(|item| match item {
                Selectable::Combobox(field) => field.open,
                Selectable::AlertDialogTrigger(trigger) => trigger.open,
                Selectable::ContextMenuTrigger(trigger) => trigger.open,
                Selectable::Menubar(bar) => self
                    .menubars
                    .visible(bar.node)
                    .is_some_and(|state| state.model.open_menu().is_some()),
                _ => false,
            })
        {
            self.toast.suspend();
        } else {
            self.toast.paint(&mut frame, size);
        }
        Ok(frame)
    }

    fn render_content(
        &self,
        interactive: bool,
        size: (u16, u16),
        output: &mut impl FrameOutput,
    ) -> std::io::Result<()> {
        let (width, height) = (usize::from(size.0), usize::from(size.1));
        let split_limit = size.1.saturating_sub(u16::from(interactive));
        self.render_lines(
            &self.layout,
            CONTENT_START_ROW,
            split_limit,
            combobox::root_columns(size.0),
            size.0.saturating_sub(4),
            output,
        )?;

        if interactive {
            if self.paint_combobox(output, size)? {
                return Ok(());
            }
            let focused = self
                .selected_menubar()
                .and_then(|id| self.menubars.visible(id));
            let mut instr_y = height.saturating_sub(1).min(self.layout.len() + 4);
            if let Some(bar) = focused.filter(|bar| bar.model.open_menu().is_some()) {
                instr_y = height.saturating_sub(1);
                menubar::render_popup(bar, width, instr_y as u16, output)?;
            }
            if self.paint_context_menu(output)? {
                return output.print_footer(
                    size.1.saturating_sub(1),
                    &crate::terminal_text::fit_to_columns(
                        "↑↓ Select | Enter Activate | Esc Close",
                        width.saturating_sub(1),
                    ),
                );
            }
            let instructions = match (focused, self.selectables.get(self.app.selected_index())) {
                (Some(bar), _) => menubar::instructions(&bar.model, width),
                (_, Some(Selectable::ResizeHandle(handle))) => {
                    resize_footer(handle.orientation, width)
                }
                (_, Some(Selectable::Toggle(toggle)))
                    if mikui_core::components::toggle_group::enabled(
                        self.core.tree(),
                        toggle.node,
                    ) =>
                {
                    let hint = if mikui_core::components::toggle_group::group(
                        self.core.tree(),
                        toggle.node,
                    )
                    .is_some()
                    {
                        "↑↓ Row  ←→ Item  Space Toggle  q Quit"
                    } else {
                        "↑↓ Row  Space/Enter Toggle  q Quit"
                    };
                    hint.chars().take(width.saturating_sub(1)).collect()
                }
                _ if self.popovers.open() && !self.editing => {
                    "↑↓ Move | Enter Edit | Space Activate | Esc Close".to_owned()
                }
                _ => footer_instructions(
                    self.editing,
                    self.selected_is_textarea(),
                    !self.selectables.is_empty(),
                    self.selected_is_adjustable(),
                    self.has_scroll_area(),
                    self.scroll_area_count,
                    width,
                ),
            };
            output.print_footer(instr_y as u16, &instructions)?;
        }

        Ok(())
    }

    fn editor_row(&self, editor: NodeId, row: u32, columns: u16, chrome: usize) -> EditorRow {
        let tree = self.core.tree();
        let inline = tree
            .get(editor)
            .filter(|node| matches!(input_group::slot_parent(tree, node), Some((_, true))))
            .and_then(|node| tree.get(node.parent?));
        let Some(inline) = inline else {
            return EditorRow::default();
        };
        let mut line = EditorRow::default();
        // Both root and pane widths start at column 2. Editors start at 4.
        let mut available = usize::from(columns.saturating_sub(2)).saturating_sub(chrome);
        // Actions already have independent selectable rows. Only the first
        // visible line of a multiline editor shares cells with its add-ons.
        if row == 0 {
            let mut addons = &mut line.leading;
            for &id in &inline.children {
                if id == editor {
                    addons = &mut line.trailing;
                } else if let Some(NodeKind::Text(text)) = tree.get(id).map(|node| &node.kind) {
                    if !tree.is_hidden_at_viewport(id, f32::INFINITY) {
                        // Even oversized add-ons must leave space for [█] or | █.
                        let shown = clip_to_columns(&text.content, available.saturating_sub(1));
                        available -= column_width(shown);
                        addons.push(shown.to_owned().dark_grey());
                    }
                }
            }
        }
        line.columns = Some(available);
        line
    }

    fn render_lines(
        &self,
        lines: &[Line],
        start: u16,
        split_limit: u16,
        columns: u16,
        button_end: u16,
        output: &mut dyn FrameOutput,
    ) -> std::io::Result<()> {
        let editing = self.editing;
        // A ScrollArea may show only part of the selected textarea. While
        // editing, use those rows as the viewport that follows the caret.
        let editor_rows = if editing && self.selected_is_textarea() {
            let selected = self.app.selected_index();
            let mut rows = self.layout.iter().filter_map(|line| match line {
                Line::Textarea(index, row) if *index == selected => Some(*row),
                _ => None,
            });
            rows.next()
                .map(|first| first..rows.next_back().unwrap_or(first) + 1)
        } else {
            None
        };
        for (current_row, line) in (start..u16::MAX).zip(lines) {
            match line {
                Line::ResizeRow(row) if current_row < split_limit => {
                    self.render_resize_row(row, current_row, output)?;
                }
                Line::ResizeRow(_) => {}
                Line::Heading(_)
                | Line::Body(_)
                | Line::Muted(_)
                | Line::Colored { .. }
                | Line::CardTop
                | Line::CardBottom
                | Line::Image { .. }
                | Line::Badge { .. }
                | Line::Separator => {
                    if let Some(styled) = simple_line_styled_content(line) {
                        output.print_styled(2, current_row, styled)?;
                    }
                }
                // #345: unlike the group above, "is this the focused
                // ScrollArea" is decided here, against the live
                // `ConsoleApp::focused_scroll_area()`, every render — never
                // baked into the `Line` at walk time. Same reason
                // `Line::Button`/`Line::MenuListItem`/etc. below compare
                // `self.app.selected_index()` live instead of caching
                // "selected" in the `Line`: focus (like selection) can
                // change without `self.layout` being rebuilt — Tab/Shift-Tab
                // and arrow-key focus-follow (`Mikui::sync_focused_scroll_
                // area`) both mutate only `self.app`, not the tree, so
                // nothing triggers `build_layout()` for them. Caching
                // "focused" in the `Line` the way an earlier cut of #345
                // did left the `>` marker stuck on whichever area was
                // focused as of the last rebuild — stale the moment focus
                // moved without one.
                Line::ScrollIndicator {
                    page,
                    total_pages,
                    area,
                } => {
                    let focused = Some(*area) == self.app.focused_scroll_area();
                    output.print_styled(
                        2,
                        current_row,
                        scroll_indicator_styled_content(*page, *total_pages, focused),
                    )?;
                }
                // #267: the one representable piece of the per-node
                // transform primitive this backend has — see
                // `Line::Dimmed`'s own doc comment for why it's a binary
                // dim-or-not cue, and `simple_line_styled_content`'s doc
                // for why only the simple, position-independent variants
                // can ever appear wrapped here — the `Selectable`-indexed
                // interactive rows dim through `dim_if` instead (see each
                // one's own `Line::*` match arm above).
                //
                // A wrapped `Line::ScrollIndicator` (#345) needs the same
                // live-focus treatment as the unwrapped arm above, not
                // `simple_line_styled_content`'s (which no longer has an
                // answer for it at all — see that function's own doc) —
                // handled as its own case here rather than falling through,
                // same "would otherwise vanish" concern the #267 review
                // already found for a dimmed `Line::Badge`.
                Line::Dimmed(inner) => {
                    if let Line::ScrollIndicator {
                        page,
                        total_pages,
                        area,
                    } = inner.as_ref()
                    {
                        let focused = Some(*area) == self.app.focused_scroll_area();
                        output.print_styled(
                            2,
                            current_row,
                            scroll_indicator_styled_content(*page, *total_pages, focused).dim(),
                        )?;
                    } else if let Some(styled) = simple_line_styled_content(inner) {
                        output.print_styled(2, current_row, styled.dim())?;
                    }
                }
                Line::Spacer => {}
                Line::ButtonGroup(items) => {
                    let rtl = line.buttons_rtl(self.core.tree(), &self.selectables);
                    let mut spans: Vec<_> = items
                        .iter()
                        .map(|item| {
                            if let Some(Selectable::Button(button)) =
                                item.and_then(|i| self.selectables.get(i))
                            {
                                let selected = *item == Some(self.app.selected_index());
                                dim_if(button_styled_content(button, selected), button.dimmed)
                            } else {
                                "│".to_string().dark_grey()
                            }
                        })
                        .collect();
                    let x = if rtl {
                        spans.reverse();
                        let cells = spans.iter().map(|span| column_width(span.content())).sum();
                        usize::from(button_end).saturating_sub(cells) as u16
                    } else {
                        4
                    };
                    output.print_spans(x, current_row, &spans)?;
                }
                Line::Button(index) => {
                    if let Some(Selectable::Button(button)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index
                            || self.is_item_highlighted(button.node);
                        let styled = button_styled_content(button, is_selected);
                        let x = if line.buttons_rtl(self.core.tree(), &self.selectables) {
                            let cells = column_width(styled.content());
                            usize::from(button_end).saturating_sub(cells) as u16
                        } else {
                            4
                        };
                        output.print_styled(x, current_row, dim_if(styled, button.dimmed))?;
                    }
                }
                Line::Menubar { node, index, .. } => {
                    if let Some(bar) = self.menubars.visible(*node) {
                        let focused = *index == Some(self.app.selected_index());
                        menubar::render_bar(bar, focused, current_row, output)?;
                    }
                }
                Line::MenuListItem(index) => {
                    if let Some(Selectable::MenuItem(item)) = self.selectables.get(*index) {
                        // Acceptance criterion #2 of #189: the current
                        // selection must be visually distinct. Decided here,
                        // against the live cursor — never baked into the
                        // `Line` at walk time — so it reflects every
                        // Up/Down/gamepad-equivalent move the user has made,
                        // not just the construction-time default. A leading
                        // marker (">"/" ") keeps the row legible even
                        // without color (no-color terminals, piped output);
                        // the inverse-video style is the color-terminal cue
                        // on top of that.
                        let is_selected = self.app.selected_index() == *index;
                        if is_selected {
                            let text = format!("> {}", item.label);
                            output.print_styled(
                                4,
                                current_row,
                                dim_if(text.black().on_white().bold(), item.dimmed),
                            )?;
                        } else {
                            let text = format!("  {}", item.label);
                            output.print_styled(
                                4,
                                current_row,
                                dim_if(text.dark_grey(), item.dimmed),
                            )?;
                        }
                    }
                }
                Line::TableHeaderRow(text) => {
                    output.print_styled(2, current_row, text.clone().white().bold())?;
                }
                Line::TableRow(text) => {
                    output.print_styled(2, current_row, text.clone().white())?;
                }
                Line::TableFooterRow(text) => {
                    output.print_styled(2, current_row, text.clone().dark_grey())?;
                }
                Line::TableRule(text) => {
                    output.print_styled(2, current_row, text.clone().dark_grey())?;
                }
                Line::TextField(index) => {
                    if let Some(Selectable::TextField(field)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        let is_editing = is_selected && editing;
                        let line =
                            self.editor_row(field.node, 0, columns, 2 + usize::from(field.invalid));
                        if let Some(selection) = text_field_selection_content(
                            field,
                            self.text_field_props(field.node),
                            is_editing,
                            line.columns,
                        ) {
                            line.print(output, current_row, &selection)?;
                        } else {
                            let content = text_field_styled_content(
                                field,
                                is_selected,
                                is_editing,
                                line.columns,
                            );
                            line.print(output, current_row, &[dim_if(content, field.dimmed)])?;
                        }
                    }
                }
                Line::Toggle(index) => {
                    if let Some(Selectable::Toggle(toggle)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(toggle_styled_content(toggle, is_selected), toggle.dimmed),
                        )?;
                    }
                }
                Line::Checkbox(index) => {
                    if let Some(Selectable::Checkbox(checkbox)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                checkbox_styled_content(checkbox, is_selected),
                                checkbox.dimmed,
                            ),
                        )?;
                    }
                }
                Line::Chart {
                    index,
                    text,
                    color,
                    dimmed,
                } => {
                    let focused = self.app.selected_index() == *index;
                    let prefix = if focused { "> " } else { "  " };
                    let label = format!("{prefix}{text}");
                    let styled = match color {
                        Some([r, g, b]) => label.with(Color::Rgb {
                            r: *r,
                            g: *g,
                            b: *b,
                        }),
                        None => label.bold(),
                    };
                    output.print_styled(
                        2,
                        current_row,
                        dim_if(if focused { styled.reverse() } else { styled }, *dimmed),
                    )?;
                }
                Line::Slider(index) => {
                    if let Some(Selectable::Slider(slider)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        let name = crate::components::thumb_name(self.core.tree(), slider.node);
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                slider_styled_content(slider, name, is_selected),
                                slider.dimmed,
                            ),
                        )?;
                    }
                }
                Line::SegmentedSelect(index) => {
                    if let Some(Selectable::SegmentedSelect(select)) = self.selectables.get(*index)
                    {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                segmented_select_styled_content(select, is_selected),
                                select.dimmed,
                            ),
                        )?;
                    }
                }
                Line::InputOtp(index) => {
                    if let Some(Selectable::InputOtp(otp)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        let is_editing = is_selected && editing;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                input_otp_styled_content(otp, is_selected, is_editing),
                                otp.dimmed,
                            ),
                        )?;
                    }
                }
                Line::CommandQuery(index) => {
                    if let Some(Selectable::CommandQuery(query)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        let is_editing = is_selected && editing;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                command_query_styled_content(query, is_selected, is_editing),
                                query.dimmed,
                            ),
                        )?;
                    }
                }
                Line::ContextMenuTrigger(index) => {
                    if let Some(Selectable::ContextMenuTrigger(trigger)) =
                        self.selectables.get(*index)
                    {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                context_menu_trigger_styled_content(trigger, is_selected),
                                trigger.dimmed,
                            ),
                        )?;
                    }
                }
                Line::HoverCardTrigger(index) => {
                    if let Some(Selectable::HoverCardTrigger(trigger)) =
                        self.selectables.get(*index)
                    {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                hover_card_trigger_styled_content(trigger, is_selected),
                                trigger.dimmed,
                            ),
                        )?;
                    }
                }
                Line::AlertDialogTrigger(index) => {
                    if let Some(Selectable::AlertDialogTrigger(trigger)) =
                        self.selectables.get(*index)
                    {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                alert_dialog_trigger_styled_content(trigger, is_selected),
                                trigger.dimmed,
                            ),
                        )?;
                    }
                }
                Line::DisclosureTrigger(index) => {
                    if let Some(Selectable::DisclosureTrigger(trigger)) =
                        self.selectables.get(*index)
                    {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(
                                disclosure_trigger_styled_content(trigger, is_selected),
                                trigger.dimmed,
                            ),
                        )?;
                    }
                }
                Line::RadioGroup(index) => {
                    if let Some(Selectable::RadioGroup(group)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(radio_group_styled_content(group, is_selected), group.dimmed),
                        )?;
                    }
                }
                Line::Tabs(index) => {
                    if let Some(Selectable::Tabs(tabs)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        let spans: Vec<_> = tabs_styled_content(tabs, is_selected)
                            .into_iter()
                            .map(|span| dim_if(span, tabs.dimmed))
                            .collect();
                        output.print_spans(4, current_row, &spans)?;
                    }
                }
                Line::Combobox(index) => {
                    if current_row < split_limit {
                        self.paint_combobox_field(*index, current_row, columns, output)?;
                    }
                }
                Line::Select(index) => {
                    if let Some(Selectable::Select(select)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        output.print_styled(
                            4,
                            current_row,
                            dim_if(select_styled_content(select, is_selected), select.dimmed),
                        )?;
                    }
                }
                Line::Textarea(index, row) => {
                    if let Some(Selectable::Textarea(field)) = self.selectables.get(*index) {
                        let is_selected = self.app.selected_index() == *index;
                        let viewport = (is_selected && editing)
                            .then(|| editor_rows.clone().unwrap_or(0..field.rows));
                        let line = self.editor_row(field.node, *row, columns, 2);
                        let content = textarea_styled_content(
                            field,
                            *row,
                            is_selected,
                            viewport,
                            line.columns,
                        );
                        line.print(output, current_row, &[dim_if(content, field.dimmed)])?;
                    }
                }
            }
        }
        Ok(())
    }

    fn render_resize_row(
        &self,
        row: &ResizeRow,
        y: u16,
        output: &mut dyn FrameOutput,
    ) -> std::io::Result<()> {
        let mut spans = Vec::new();
        if let Some((index, true)) = row.divider {
            spans.push(divider_style(
                "─",
                row.columns[0],
                self.app.selected_index() == index,
                true,
            ));
        } else {
            self.render_resize_pane(row.primary.as_deref(), row.columns[0], &mut spans)?;
            if let Some((index, false)) = row.divider {
                spans.push(divider_style(
                    "│",
                    1,
                    self.app.selected_index() == index,
                    false,
                ));
                self.render_resize_pane(row.secondary.as_deref(), row.columns[1], &mut spans)?;
            }
        }
        output.print_spans(2, y, &spans)
    }

    fn render_resize_pane(
        &self,
        line: Option<&Line>,
        columns: u16,
        spans: &mut Vec<StyledContent<String>>,
    ) -> std::io::Result<()> {
        let mut pane = crate::renderer::frame::PaneRow::new(columns);
        if let Some(line) = line {
            // PaneRow subtracts the two-column text gutter, leaving
            // two cells on either side of a Button inside the pane.
            self.render_lines(
                std::slice::from_ref(line),
                0,
                1,
                columns,
                columns,
                &mut pane,
            )?;
        }
        let visible = crate::renderer::visible_spans(&pane.spans, columns);
        let used: usize = visible
            .iter()
            .map(|span| column_width(span.content()))
            .sum();
        spans.extend(visible);
        if used < usize::from(columns) {
            spans.push(crossterm::style::style(
                " ".repeat(usize::from(columns) - used),
            ));
        }
        Ok(())
    }
}

fn divider_style(glyph: &str, width: u16, selected: bool, vertical: bool) -> StyledContent<String> {
    let mut line = glyph.repeat(usize::from(width));
    if selected {
        let marker = if vertical { '═' } else { '║' };
        line = marker.to_string().repeat(usize::from(width));
        line.black().on_white().bold()
    } else {
        line.dark_grey()
    }
}

fn resize_footer(orientation: mikui_core::headless::ResizableOrientation, width: usize) -> String {
    use mikui_core::headless::ResizableOrientation;
    let hint = match orientation {
        ResizableOrientation::Horizontal => "←→: Resize | ↑↓: Select | Home/End: Limits | q: Quit",
        ResizableOrientation::Vertical => "↑↓: Resize | ←→: Select | Home/End: Limits | q: Quit",
    };
    hint.chars().take(width.saturating_sub(1)).collect()
}

/// Maximum width of a card border, including both corners.
pub(crate) const CARD_BORDER_WIDTH: usize = 40;

const CONTENT_START_ROW: u16 = 2;

/// Structural rows `render()` always reserves regardless of content: the
/// top margin `current_row` starts at (2) plus the footer's own gap below
/// the last content row (2). This is *on top of* whatever non-`ScrollArea`
/// lines (a heading above it, a footer section below) this particular
/// frame happens to have — see `build_layout_for_height`, which measures
/// those separately each rebuild rather than assuming this flat constant
/// alone ever covers them (#337 round 2: it didn't, and a heading above a
/// full-height `ScrollArea` overflowed the terminal by exactly the
/// heading's own row count).
const SCROLL_WINDOW_MARGIN: usize = CONTENT_START_ROW as usize + 2;

/// How many flattened lines make up one `ScrollArea` page (#337) for a
/// terminal that is `height` rows tall, given `non_scroll_lines` other
/// lines this frame (headings, footers, anything outside any `ScrollArea`)
/// and `scroll_area_count` top-level `ScrollArea`s sharing the remaining
/// budget equally (the console has no per-area sizing — every `ScrollArea`
/// in a frame currently gets the same page size). Always at least 1, so a
/// cramped terminal still makes progress one line at a time instead of
/// dividing by zero or showing nothing.
fn scroll_window_lines(height: u16, non_scroll_lines: usize, scroll_area_count: usize) -> usize {
    let scroll_area_count = scroll_area_count.max(1);
    let available = (height as usize)
        .saturating_sub(SCROLL_WINDOW_MARGIN)
        .saturating_sub(non_scroll_lines)
        // Each top-level `ScrollArea` prints its own `[page/total_pages]`
        // indicator row in addition to its windowed content.
        .saturating_sub(scroll_area_count);
    (available / scroll_area_count).max(1)
}

/// Walk `tree` into a flattened layout + selectables, sized against a
/// terminal that is `height` rows tall (#337 round 2).
///
/// Pulled out of [`Mikui::build_layout`] as a free function taking `height`
/// as a plain parameter — rather than reading it from
/// `ConsoleRenderer::size()` internally — so the pagination-budget
/// arithmetic is unit-testable against any height, not just whatever a
/// headless test's real `crossterm::size()` fallback happens to report.
///
/// Runs two passes: a probe walk with an effectively unbounded
/// [`ScrollWindow::page_lines`] (`usize::MAX`, so every top-level
/// `ScrollArea` shows its entire content unwindowed on "page 1 of 1") to
/// measure how many of this frame's lines sit *outside* any `ScrollArea` —
/// a heading above it, a footer below — then the real, windowed walk sized
/// against the budget that leaves. A single flat margin
/// (`SCROLL_WINDOW_MARGIN`) can't know that, so without this probe a
/// heading (or any other sibling content) above a `ScrollArea` silently
/// stole rows a fixed-size page assumed it had, overflowing the terminal.
fn build_layout_for_height(
    tree: &mut mikui_runtime::AppTree,
    // One entry per top-level `ScrollArea`, keyed by that area's own
    // `NodeId` (#345 review follow-up — an ordinal-indexed predecessor
    // drifted onto the wrong area whenever a sibling was added or
    // removed) — the page each independently shows. An area missing an
    // entry (a brand new area this walk, or one that's never paged yet)
    // falls back to page 0, same as `ScrollWindow`'s own doc. No
    // `focused_scroll_area` parameter — which area is focused is a
    // render-time fact compared live, not something the walk needs to know
    // (see `Line::ScrollIndicator::area`'s own doc).
    scroll_pages: &[(mikui_runtime::NodeId, usize)],
    height: u16,
    width: usize,
    resize_focus: Option<NodeId>,
) -> (Vec<Line>, Vec<Selectable>, crate::components::ScrollStats) {
    // Every row (including a `Table`'s) prints starting at the same
    // left-margin `x` offset `render()` uses (2) — budget a `Table`'s
    // column-width negotiation (#274) against what's left after that
    // margin plus a matching right-hand gutter, rather than the raw
    // terminal width, so a maximally wide table row doesn't itself sit
    // flush against the terminal's last column.
    let table_width = width.saturating_sub(4);
    let content_rows = usize::from(height.saturating_sub(CONTENT_START_ROW + 1));
    let mut probe_layout = Vec::new();
    let mut probe_selectables = Vec::new();
    let probe_stats = walk_tree_with_size(
        tree,
        &mut probe_layout,
        &mut probe_selectables,
        ScrollWindow {
            page: 0,
            page_lines: usize::MAX,
            ..ScrollWindow::default()
        },
        table_width,
        content_rows,
        None,
    );
    let non_scroll_lines = probe_layout
        .len()
        .saturating_sub(probe_stats.rendered_scroll_content_lines)
        .saturating_sub(probe_stats.scroll_area_count);
    let page_lines = scroll_window_lines(height, non_scroll_lines, probe_stats.scroll_area_count);

    let scroll = ScrollWindow {
        page: 0,
        page_lines,
        pages: scroll_pages,
    };
    // A split below a scroll area can be shorter in the real walk than in
    // the probe. So the areas in split panes are mounted from a real walk,
    // whose placeholders hold their lines, and the frame is walked again.
    let mut retired = mikui_runtime::tree::Retired::default();
    let mut mount = |tree: &mut mikui_runtime::AppTree,
                     stats: &crate::components::ScrollStats,
                     in_pane: bool| {
        let include = |area| {
            let pane = stats
                .nested_page_rows
                .iter()
                .any(|(id, rows)| *id == area && rows.is_some());
            pane == in_pane
        };
        if let Err(error) =
            materialize_windowed_areas(&mut retired.scope(tree), &scroll, stats, include)
        {
            eprintln!("mikui-console: could not build collection rows: {error}");
        }
        if tree.has_windowed_rows() {
            view_input::resize(tree);
        }
    };
    let walk = |tree: &mikui_runtime::AppTree| {
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree_with_size(
            tree,
            &mut layout,
            &mut selectables,
            scroll,
            table_width,
            content_rows,
            resize_focus,
        );
        (layout, selectables, stats)
    };
    mount(tree, &probe_stats, false);
    let (mut layout, mut selectables, mut stats) = walk(tree);
    if stats
        .nested_page_rows
        .iter()
        .any(|(_, rows)| rows.is_some())
    {
        mount(tree, &stats, true);
        (layout, selectables, stats) = walk(tree);
    }
    if stats.has_resizable {
        clip_resize_rows(&mut layout, &mut selectables, content_rows);
    }
    (layout, selectables, stats)
}

/// The plain (non-dimmed) styled content for one of the simple,
/// position-independent `Line` variants — every one `render()` prints at a
/// fixed column (`2`) with no live selection/edit state to read. Pulled out
/// of `render()`'s own match so `#267`'s `Line::Dimmed` arm can reuse the
/// exact same styling logic and chain `.dim()` onto the result, rather than
/// duplicating each variant's text/color decision a second time.
///
/// `None` for `Line::Spacer` (prints nothing, just advances the row), for
/// the `Selectable`-indexed, interactive variants (`Line::Button`/
/// `Line::MenuListItem`/`Line::TextField`/`Line::Toggle`/`Line::Checkbox`/
/// `Line::Slider`/`Line::SegmentedSelect`/`Line::RadioGroup`/`Line::Tabs`/
/// `Line::Select`/`Line::Textarea`), and for `Line::ScrollIndicator` (#345)
/// — every one of them reads live state (cursor/edit-mode, or scroll focus)
/// this helper has no access to, so `render()` handles each directly in its
/// own dedicated match arm instead, comparing against `self.app` fresh on
/// every call rather than anything baked into the `Line` at walk time (an
/// earlier cut of #345 cached scroll focus in the `Line` itself and went
/// stale the moment focus changed without a `build_layout()` rebuild —
/// exactly the kind of bug this live-comparison pattern, already used for
/// selection, avoids). `walk_children` never wraps any of these in
/// `Line::Dimmed` in the first place (see that variant's own doc comment),
/// so `render()`'s `Line::Dimmed` arm never actually calls this with one of
/// them nested inside — a dimmed `ScrollIndicator` gets its own matching
/// special case there instead (see that arm's own doc), and the rest dim
/// through their own `ConsoleButton`/etc. struct's `dimmed` field and
/// [`dim_if`] — see
/// [`crate::components::ConsoleButton::dimmed`]'s doc.
fn simple_line_styled_content(line: &Line) -> Option<StyledContent<String>> {
    match line {
        Line::Heading(text) => Some(text.clone().white().bold()),
        Line::Body(text) => Some(text.clone().white()),
        Line::Muted(text) => Some(text.clone().dark_grey()),
        Line::Colored {
            line,
            background,
            foreground,
        } => simple_line_styled_content(line)
            .map(|styled| apply_color_roles(styled, *background, *foreground)),
        Line::CardTop => Some(card_border_row(true, CARD_BORDER_WIDTH).dark_grey()),
        Line::CardBottom => Some(card_border_row(false, CARD_BORDER_WIDTH).dark_grey()),
        // Documented stub (#196): no sixel/kitty-graphics support here, so
        // an `Image` node's terminal-native visual cue is a bracketed
        // placeholder carrying its dimensions, same bracketing idiom
        // `button_styled_content`'s `[ ]` and `Line::CardTop`/`CardBottom`'s
        // border rows already use for "this is chrome, not real content."
        Line::Image { width, height } => Some(format!("[image {width}x{height}]").dark_grey()),
        // #267 review follow-up: `Line::Badge` must go through this helper
        // (previously `render()` called `badge_styled_content` directly in
        // its own dedicated match arm, bypassing this function entirely) —
        // `walk_children` wraps a `Badge` in `Line::Dimmed` exactly like
        // `Text`/`Image` whenever its own or an ancestor's opacity drops
        // below `1.0`, and the `Line::Dimmed` arm in `render()` has no way
        // to style a badge except through this function.
        Line::Badge { label, variant } => Some(badge_styled_content(label, *variant)),
        // #581: a dashed full-width row — orientation is not representable
        // here (see `Line::Separator`'s own doc), so horizontal and
        // vertical render identically. Reuses `CARD_BORDER_WIDTH` for the
        // same reason `card_border_row` does: a fixed-width row is simpler
        // than threading the live terminal width through every `Line`
        // variant for one cosmetic rule.
        Line::Separator => Some("─".repeat(CARD_BORDER_WIDTH).dark_grey()),
        // #274: each of these already arrives as one fully-formatted,
        // width-fitted row string from `push_table_lines` — no further
        // column work happens here, just the plain native visual cue each
        // row kind gets (bold for a header row, same as a `Heading`; a
        // muted horizontal rule between the header and body, same as a
        // `Card`'s own border rows).
        Line::TableHeaderRow(text) => Some(text.clone().white().bold()),
        Line::TableRow(text) => Some(text.clone().white()),
        Line::TableFooterRow(text) => Some(text.clone().white()),
        Line::TableRule(rule) => Some(rule.clone().dark_grey()),
        Line::Spacer
        | Line::Button(_)
        | Line::ButtonGroup(_)
        | Line::MenuListItem(_)
        | Line::Menubar { .. }
        | Line::TextField(_)
        | Line::Toggle(_)
        | Line::Checkbox(_)
        | Line::Chart { .. }
        | Line::Slider(_)
        | Line::SegmentedSelect(_)
        | Line::RadioGroup(_)
        | Line::Tabs(_)
        | Line::Combobox(_)
        | Line::Select(_)
        | Line::Textarea(_, _)
        | Line::ScrollIndicator { .. }
        | Line::InputOtp(_)
        | Line::CommandQuery(_)
        | Line::ContextMenuTrigger(_)
        | Line::HoverCardTrigger(_)
        | Line::AlertDialogTrigger(_)
        | Line::DisclosureTrigger(_)
        | Line::Dimmed(_)
        | Line::ResizeRow(_) => None,
    }
}

/// The (possibly focused-marked) styled content for a `Line::ScrollIndicator`
/// row (#345) — pulled out of `render()`'s own dedicated match arm so it's
/// unit-testable, and so the `Line::Dimmed` arm's matching special case can
/// reuse the exact same text/color decision and chain `.dim()` onto the
/// result, mirroring `simple_line_styled_content`'s own reuse pattern for
/// everything else. `focused` is always decided by the caller against the
/// live `ConsoleApp::focused_scroll_area()`, never read from the `Line`
/// itself — see this function's own call sites in `render()` for why.
fn scroll_indicator_styled_content(
    page: usize,
    total_pages: usize,
    focused: bool,
) -> StyledContent<String> {
    // The same "> "/"  " leading-marker convention `Line::MenuListItem`
    // already uses for the selection cursor — legible without relying on
    // color, and truthful even in a tree with just one `ScrollArea` (it's
    // trivially always the focused one there).
    let marker = if focused { "> " } else { "  " };
    format!("{marker}[{page}/{total_pages}]").dark_grey()
}

/// Build the single-line footer hint `render()` prints at the bottom of the
/// frame, sized to fit within `width` columns rather than assuming
/// unlimited width (review follow-up to #345). `ConsoleRenderer::print_footer`
/// writes its string starting at column 0 with no width awareness of its
/// own — a line that runs past the terminal's last column doesn't just get
/// clipped, it auto-wraps onto the next row, and on the bottom row that
/// *scrolls the whole screen* on every redraw, permanently shifting every
/// other line (content, focus indicators, everything) up by one. #345's own
/// `"Tab: Switch area"` hint hit exactly that: it only ever joins the rest
/// of this line once two or more top-level `ScrollArea`s exist to switch
/// between, and doing so pushed the full line to 96 columns against the
/// common 80-column terminal's `width`.
///
/// The base hints (navigation, `PgUp`/`PgDn` once a `ScrollArea` is
/// present, `q: Quit` always last) are assumed to always fit — there is no
/// narrower-still fallback for them, matching every other row in this
/// renderer, which has no per-row width tracking of its own either (see
/// `CARD_BORDER_WIDTH`'s own doc). `Tab: Switch area` is the one hint this
/// function treats as optional: it is spliced in right before `q: Quit`
/// only if the resulting line still fits `width`; otherwise it is simply
/// omitted rather than forced to wrap. As a last-resort safety net (in
/// case the base hints alone somehow don't fit, or a future hint grows
/// this line further), the final string is hard-truncated to `width`
/// columns — leaving the row's very last column untouched
/// (`width.saturating_sub(1)`), since filling a row all the way to its
/// final cell is itself what risks triggering an auto-wrap on some
/// terminals.
fn footer_instructions(
    editing: bool,
    selected_is_textarea: bool,
    has_selectables: bool,
    selected_is_adjustable: bool,
    has_scroll_area: bool,
    scroll_area_count: usize,
    width: usize,
) -> String {
    if editing {
        // #581 review: see `selected_is_textarea`'s own doc for why this
        // hint differs for a `Textarea` row — only Esc actually exits
        // while one is selected, so the hint must say so rather than
        // naming a key (Enter) that does something else entirely there.
        return if selected_is_textarea {
            "Type to edit | Enter: Newline | Esc: Done editing".to_string()
        } else {
            "Type to edit | Enter/Esc: Done editing".to_string()
        };
    }
    let mut parts: Vec<&str> = Vec::new();
    if has_selectables {
        parts.push("↑↓: Select | Space/Enter: Activate");
        // #580/#598: ←→ adjust a Slider/SegmentedSelect row instead of
        // navigating — see `ConsoleSlider`'s own doc for why. The hint
        // reflects whatever is currently selected, since the key's own
        // meaning depends on it.
        parts.push(if selected_is_adjustable {
            "←→: Adjust"
        } else {
            "←→: Select"
        });
    }
    if has_scroll_area {
        parts.push("PgUp/PgDn: Scroll");
    }
    parts.push("q: Quit");

    let max_width = width.saturating_sub(1);

    if scroll_area_count > 1 {
        let mut with_switch_area = parts.clone();
        with_switch_area.insert(with_switch_area.len() - 1, "Tab: Switch area");
        let joined = with_switch_area.join(" | ");
        if joined.chars().count() <= max_width {
            return joined;
        }
    }

    let joined = parts.join(" | ");
    if joined.chars().count() <= max_width {
        joined
    } else {
        joined.chars().take(max_width).collect()
    }
}

/// Chain `.dim()` onto `content` when `dimmed` is set — the `Selectable`-
/// indexed rows' own counterpart to [`Line::Dimmed`]'s wrapping (see that
/// variant's doc, and [`crate::components::ConsoleButton::dimmed`]'s, for
/// why these rows carry the flag on their own struct instead of being
/// wrapped the same way the simple variants are).
fn dim_if(content: StyledContent<String>, dimmed: bool) -> StyledContent<String> {
    if dimmed {
        content.dim()
    } else {
        content
    }
}

/// One border row of a `Card`'s bordered box: `┌────┐` for the top,
/// `└────┘` for the bottom.
pub(crate) fn card_border_row(top: bool, width: usize) -> String {
    if width < 2 {
        return "─".repeat(width);
    }
    let (left, right) = if top { ('┌', '┐') } else { ('└', '┘') };
    format!("{left}{}{right}", "─".repeat(width - 2))
}

/// Decide the styled text for one `Button` row.
///
/// Style the button's base colors and state overrides per channel. Console
/// selection supplies the hover state, with disabled taking precedence.
fn button_styled_content(
    button: &crate::components::ConsoleButton,
    is_selected: bool,
) -> StyledContent<String> {
    let text = format!("[ {} ]", button.label);
    let background = button.style.background;
    let foreground = button.style.foreground;

    if button.disabled {
        let (bg, fg) = button.style.disabled_colors().unwrap_or_default();
        let foreground = fg.or(foreground);
        let styled = apply_color_roles(text.dark_grey(), bg.or(background), foreground);
        // An authored foreground replaces the fallback dark-grey disabled cue.
        let styled = dim_if(styled, foreground.is_some());
        return if is_selected {
            styled.underlined()
        } else {
            styled
        };
    }

    if is_selected {
        if let Some((bg, fg)) = button.style.hover_colors() {
            if bg.is_some() || fg.is_some() {
                return apply_color_roles(text.bold(), bg.or(background), fg.or(foreground));
            }
        }
    }

    let styled = match (is_selected, button.variant) {
        (true, ButtonVariant::Primary) => text.white().on_blue().bold(),
        (true, ButtonVariant::Secondary) => text.black().on_grey().bold(),
        (true, ButtonVariant::Destructive) => text.white().on_red().bold(),
        (true, ButtonVariant::Outline) => text.blue().bold(),
        (true, ButtonVariant::Ghost) => text.blue().bold(),
        (true, ButtonVariant::Link) => text.blue().bold().underlined(),
        (false, ButtonVariant::Primary) => text.white().on_blue(),
        (false, ButtonVariant::Secondary) => text.dark_grey(),
        (false, ButtonVariant::Destructive) => text.white().on_dark_red(),
        (false, ButtonVariant::Outline) => text.white(),
        (false, ButtonVariant::Ghost) => text.dark_grey(),
        (false, ButtonVariant::Link) => text.white().underlined(),
        // `ButtonVariant` is `#[non_exhaustive]` — future variants fall back
        // to the Primary style until their own arm lands.
        (true, _) => text.white().on_blue().bold(),
        (false, _) => text.white().on_blue(),
    };
    apply_color_roles(styled, background, foreground)
}

/// Decide the styled text for one `Badge` row (#580).
///
/// Parenthesized rather than `button_styled_content`'s `[ ]` brackets —
/// deliberately: brackets are this crate's "this is a control" convention
/// (`Button`/`TextField` rows), and a badge is never selectable, so it gets
/// its own, visually distinct wrapper instead of looking like a dimmed
/// button. Never selected/hovered/disabled — a badge has no such state —
/// so, unlike `button_styled_content`, this has exactly one style per
/// variant rather than a `(is_selected, variant)` match.
fn badge_styled_content(label: &str, variant: ConsoleBadgeVariant) -> StyledContent<String> {
    let text = format!("({label})");
    match variant {
        // Filled chip, mirroring `BadgeVariant::Default`'s
        // `primary`/`primary-foreground` fill+label pair in `mikui-graphics`'s
        // `badge_style`.
        ConsoleBadgeVariant::Default => text.black().on_white(),
        ConsoleBadgeVariant::Destructive => text.white().on_red(),
        ConsoleBadgeVariant::Secondary => text.black().on_grey(),
        // No terminal "outline" primitive — a plain, undimmed foreground is
        // this crate's closest equivalent to a hairline stroke with no
        // fill, same spirit as `button_styled_content`'s unselected
        // `Outline` arm.
        ConsoleBadgeVariant::Outline => text.white(),
        ConsoleBadgeVariant::Ghost => text.dark_grey(),
        ConsoleBadgeVariant::Link => text.blue().underlined(),
    }
}

/// Decide the styled text for one `Toggle` row (#580).
///
/// `[x] label` / `[ ] label` — the same checkbox-style bracket convention
/// `button_styled_content`'s `[ ]`/`text_field_styled_content`'s `[...]`
/// already establish for "this is a control", with an `x` standing in for
/// `checked` the way a real terminal checkbox prompt would. Mirrors
/// `button_styled_content`'s own `(is_selected, disabled)` precedence:
/// disabled dims to flat grey regardless of `checked`/selection (still
/// underlined while selected, so the keyboard cursor stays visible on a
/// disabled row); otherwise selected highlights, matching `Primary`'s own
/// inverse-video look.
/// The plain (unstyled) text a `Toggle` row renders — factored out of
/// [`toggle_styled_content`] so `components.rs`'s `cell_display_text`
/// (#274 review round 3) can show the same representation inside a static
/// table cell without duplicating the bracket convention.
pub(crate) fn toggle_plain_text(checked: bool, label: &str) -> String {
    let mark = if checked { 'x' } else { ' ' };
    format!("[{mark}] {label}")
}

fn toggle_styled_content(toggle: &ConsoleToggle, is_selected: bool) -> StyledContent<String> {
    let text = toggle_plain_text(toggle.checked, &toggle.label);

    if toggle.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue().bold()
    } else {
        text.white()
    }
}

/// Decide the styled text for one `Checkbox` row (#581): a bracketed
/// mark — `[x]` checked, `[~]` indeterminate, `[ ]` neither — same
/// no-color-terminal-legible reasoning as `toggle_styled_content`'s own
/// mark. No label text (unlike `Toggle`'s own inline label) — see
/// `ConsoleCheckbox`'s own doc for why; the caller pairs this row with a
/// separate `Label`/`Text` row.
fn checkbox_styled_content(checkbox: &ConsoleCheckbox, is_selected: bool) -> StyledContent<String> {
    let mark = if checkbox.indeterminate {
        '~'
    } else if checkbox.checked {
        'x'
    } else {
        ' '
    };
    let text = format!("[{mark}]");

    if checkbox.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue().bold()
    } else {
        text.white()
    }
}

/// Decide the styled text for one `Slider` row (#580/#598): a fixed-width
/// `#`-filled bar (fraction of `[min, max]` `value` falls at) followed by
/// the raw value — a no-color terminal still sees the fill level, the
/// same reasoning `toggle_styled_content`'s bracketed mark follows.
/// The plain (unstyled) text a `Slider` row renders — factored out of
/// [`slider_styled_content`] for the same reason [`toggle_plain_text`] was
/// (#274 review round 3): `cell_display_text` needs the identical
/// fill-bar-plus-value representation, not a second copy of it.
pub(crate) fn slider_plain_text(min: f32, max: f32, value: f32) -> String {
    const BAR_WIDTH: usize = 10;
    let range = max - min;
    let fraction = if range > 0.0 {
        ((value - min) / range).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = (fraction * BAR_WIDTH as f32).round() as usize;
    let bar = "#".repeat(filled) + &"-".repeat(BAR_WIDTH - filled);
    format!("[{bar}] {value}")
}

fn slider_styled_content(
    slider: &ConsoleSlider,
    name: Option<&str>,
    is_selected: bool,
) -> StyledContent<String> {
    let mut text = slider_plain_text(slider.min, slider.max, slider.value);
    if let Some(name) = name {
        text = format!("{text}  {name}");
    }

    if slider.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue().bold()
    } else {
        text.white()
    }
}

/// The plain (unstyled) text a `SegmentedSelect` row renders — factored
/// out of [`segmented_select_styled_content`] for the same reason
/// [`toggle_plain_text`] was (#274 review round 3).
pub(crate) fn segmented_select_plain_text(options: &[String], selected: usize) -> String {
    options
        .iter()
        .enumerate()
        .map(|(i, option)| {
            if i == selected {
                format!("[{option}]")
            } else {
                option.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The plain (unstyled) text a `MenuList` renders inside a `Table` cell
/// (#274 review round 8) — unlike `toggle_plain_text`/`slider_plain_text`/
/// `segmented_select_plain_text` above, a `MenuList` has no standalone
/// single-line representation of its own at all (its real rendering is
/// one `Line::MenuListItem` per item, each a separate row with its own
/// selection-cursor state — see `push_menu_list_lines`) — so there is
/// nothing existing to factor out of here; this is the one and only
/// place a `MenuList`'s items get flattened into a single line. Joined
/// with the same `", "` convention `cell_display_text`'s generic
/// children-fallback uses between a cell's (space-separated) child
/// nodes, just with a comma so a multi-item menu reads as a list rather
/// than running its item labels together.
pub(crate) fn menu_list_plain_text(items: &[String]) -> String {
    items.join(", ")
}

/// Decide the styled text for one `SegmentedSelect` row (#580/#598):
/// every option label, space-separated, with the selected one bracketed
/// — the same "this is the active choice" convention `toggle_styled_
/// content`'s `[x]` mark uses.
fn segmented_select_styled_content(
    select: &ConsoleSegmentedSelect,
    is_selected: bool,
) -> StyledContent<String> {
    let text = segmented_select_plain_text(&select.options, select.selected);

    if select.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue().bold()
    } else {
        text.white()
    }
}

/// Decide the styled text for one `RadioGroup` row (#581): same
/// bracket-the-selected-option convention as
/// `segmented_select_styled_content`, except a `None` selection (unlike
/// `SegmentedSelect`, which always has *some* option highlighted) brackets
/// nothing — see [`ConsoleRadioGroup`]'s own doc.
fn radio_group_styled_content(
    group: &ConsoleRadioGroup,
    is_selected: bool,
) -> StyledContent<String> {
    let text = group
        .options
        .iter()
        .enumerate()
        .map(|(i, option)| {
            if group.selected == Some(i) {
                format!("[{option}]")
            } else {
                option.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    if group.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue().bold()
    } else {
        text.white()
    }
}

/// Decide the styled text for one `Tabs` bar row (#581), with the selected
/// tab in brackets. A disabled tab is a dim span of its own; without one the
/// row is a single span.
fn tabs_styled_content(tabs: &ConsoleTabs, is_selected: bool) -> Vec<StyledContent<String>> {
    let style = |text: String| {
        if tabs.disabled {
            if is_selected {
                text.dark_grey().underlined()
            } else {
                text.dark_grey()
            }
        } else if is_selected {
            text.white().on_blue().bold()
        } else {
            text.white()
        }
    };
    let off = |i| !tabs.disabled && tabs.disabled_tabs.get(i) == Some(&true);

    let mut spans = Vec::new();
    let mut text = String::new();
    for (i, label) in tabs.labels.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        let label = if i == tabs.selected {
            format!("[{label}]")
        } else {
            label.clone()
        };
        if !off(i) {
            text.push_str(&label);
            continue;
        }
        if !text.is_empty() {
            spans.push(style(std::mem::take(&mut text)));
        }
        // Bold would hide dim on many terminals.
        spans.push(if is_selected {
            label.white().on_blue().dim()
        } else {
            label.white().dim()
        });
    }
    if !text.is_empty() || spans.is_empty() {
        spans.push(style(text));
    }
    spans
}

/// Keep the trigger on one line. The chevrons indicate Left/Right cycling.
/// An expanded Native Select paints its grouped rows below this trigger.
fn select_styled_content(select: &ConsoleSelect, is_selected: bool) -> StyledContent<String> {
    let value = select
        .options
        .get(select.selected)
        .map(String::as_str)
        .unwrap_or("");
    let text = format!("\u{2039} {value} \u{203a}");

    if select.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue().bold()
    } else {
        text.white()
    }
}

#[derive(Default)]
struct EditorRow {
    leading: Vec<StyledContent<String>>,
    trailing: Vec<StyledContent<String>>,
    /// Standalone editors keep their existing full-width projection.
    columns: Option<usize>,
}

impl EditorRow {
    fn print(
        mut self,
        output: &mut dyn FrameOutput,
        row: u16,
        content: &[StyledContent<String>],
    ) -> std::io::Result<()> {
        if self.leading.is_empty() && self.trailing.is_empty() {
            return output.print_spans(4, row, content);
        }
        self.leading.extend_from_slice(content);
        self.leading.append(&mut self.trailing);
        output.print_spans(4, row, &self.leading)
    }
}

/// Byte range for the visible value, excluding the editor chrome. Keep
/// context on both sides of the active end of a selection. The underlying
/// caret, anchor and value always stay in document coordinates.
fn editor_window(
    text: &str,
    caret: Option<usize>,
    columns: Option<usize>,
) -> std::ops::Range<usize> {
    let Some(columns) = columns else {
        return 0..text.len();
    };
    let Some(caret) = caret else {
        return 0..clip_to_columns(text, columns).len();
    };
    let columns = columns.saturating_sub(column_width(TEXT_FIELD_CURSOR));
    let (left, right) = text.split_at(caret);
    let left_budget = (columns / 2).max(columns.saturating_sub(column_width(right)));
    let mut used = column_width(left);
    let mut start = 0;
    for (offset, cluster) in grapheme_indices(left) {
        if used <= left_budget {
            break;
        }
        used -= cluster_width(cluster);
        start = offset + cluster.len();
    }
    start..caret + clip_to_columns(right, columns - used).len()
}

fn editor_text(text: &str, caret: Option<usize>, columns: Option<usize>) -> String {
    let range = editor_window(text, caret, columns);
    if let Some(caret) = caret {
        format!(
            "{}{TEXT_FIELD_CURSOR}{}",
            &text[range.start..caret],
            &text[caret..range.end]
        )
    } else {
        text[range].to_owned()
    }
}

/// Decide the styled text for one `TextField` row (#312).
///
/// Shows `[value]` (bracketed, the same "this is a control" convention
/// `button_styled_content` uses), falling back to the placeholder when
/// `value` is empty. A disabled field dims to flat grey, mirroring
/// `button_styled_content`'s disabled treatment exactly. An invalid field
/// gets a trailing `*` — a marker that reads even without color (no-color
/// terminals, piped output), the documented console-native convention
/// for #312's `aria-invalid` equivalent, since this crate has no
/// theme/color-role system to hang a border-color change on the way
/// `mikui-web`/`mikui-graphics` do. A field in typed-input edit mode shows a
/// block cursor at `field.caret`'s actual byte position (#449) — not
/// always trailing, now that the edit loop supports mid-string movement —
/// splitting `value` at the (already char-boundary-clamped, per
/// `AppTree::set_text_field_value`) caret offset.
fn text_field_styled_content(
    field: &crate::components::ConsoleTextField,
    is_selected: bool,
    is_editing: bool,
    columns: Option<usize>,
) -> StyledContent<String> {
    let invalid_marker = if field.invalid { "*" } else { "" };
    let value = if field.value.is_empty() {
        &field.placeholder
    } else {
        &field.value
    };
    let shown = editor_text(
        value,
        is_editing.then_some(field.caret.min(field.value.len())),
        columns,
    );
    let text = format!("[{shown}]{invalid_marker}");

    if field.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_editing {
        return text.black().on_white().bold();
    }

    if field.invalid {
        return if is_selected {
            text.red().on_grey().bold()
        } else {
            text.red()
        };
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

const TEXT_FIELD_CURSOR: &str = "█";

fn text_field_selection_content(
    field: &crate::components::ConsoleTextField,
    props: Option<&TextFieldProps>,
    is_editing: bool,
    columns: Option<usize>,
) -> Option<[StyledContent<String>; 3]> {
    let props = props?;
    let anchor = props.anchor?;
    let caret = props.caret;
    if !is_editing || props.disabled || anchor == caret {
        return None;
    }
    let start = anchor.min(caret);
    let end = anchor.max(caret);
    props.value.get(start..end)?;
    let range = editor_window(&props.value, Some(caret), columns);
    let start = start.max(range.start);
    let end = end.min(range.end);
    let selected = &props.value[start..end];
    let left_cursor = if caret < anchor {
        TEXT_FIELD_CURSOR
    } else {
        ""
    };
    let right_cursor = if caret > anchor {
        TEXT_FIELD_CURSOR
    } else {
        ""
    };
    let invalid_marker = if field.invalid { "*" } else { "" };
    let style = |text: String| dim_if(text.black().on_white().bold(), field.dimmed);
    Some([
        style(format!(
            "[{}{left_cursor}",
            &props.value[range.start..start]
        )),
        style(selected.to_owned()).reverse(),
        style(format!(
            "{right_cursor}{}]{invalid_marker}",
            &props.value[end..range.end]
        )),
    ])
}

/// 0-based (line_index, column) of `byte_offset` within `value`, scanning
/// for `\n` — this crate's own render-time duplicate of the byte-offset
/// math `mikui_core::headless::TextareaEditState`'s private `column_of`
/// uses internally. That helper isn't public (and this crate can't reach
/// it anyway) — matches the "kept duplicated rather than shared"
/// precedent `TextEditState`/`TextareaEditState` already set for each
/// other's own char-boundary helpers.
fn line_and_column(value: &str, byte_offset: usize) -> (usize, usize) {
    let byte_offset = byte_offset.min(value.len());
    let mut line_index = 0;
    let mut line_start = 0;
    for (i, b) in value.bytes().enumerate() {
        if i >= byte_offset {
            break;
        }
        if b == b'\n' {
            line_index += 1;
            line_start = i + 1;
        }
    }
    let column = value[line_start..byte_offset].chars().count();
    (line_index, column)
}

/// The byte offset of `column` chars into `line`, clamped to its own
/// length — the inverse half `line_and_column` needs to place a caret
/// marker within whichever row of the box it currently lands on.
fn byte_at_column(line: &str, column: usize) -> usize {
    line.char_indices()
        .nth(column)
        .map(|(i, _)| i)
        .unwrap_or(line.len())
}

/// How many leading lines of `value` are scrolled out of view, so that
/// `caret`'s own line stays inside the fixed `rows`-tall window
/// [`textarea_styled_content`] paints — the console counterpart of
/// `mikui-graphics`'s own `components::textarea::scroll_offset_y` (#581
/// review round 4). Only while `is_editing`: an unselected/not-editing
/// box always shows from the top, same contract `scroll_offset_y`'s own
/// `caret: Option<usize>` (`None` never scrolls) gives on that backend.
/// Before this fix, a `Textarea` with more lines than `rows` always
/// rendered from line zero regardless of where the caret actually was —
/// confirmed via a four-line value in a three-row box showing only the
/// first three lines, with the caret (on the fourth) never painted at
/// all.
fn textarea_visible_line_offset(value: &str, caret: usize, rows: u32, is_editing: bool) -> usize {
    if !is_editing {
        return 0;
    }
    let (caret_line, _) = line_and_column(value, caret);
    let rows = rows.max(1) as usize;
    caret_line.saturating_sub(rows.saturating_sub(1))
}

/// Decide the styled text for one row of a `Textarea` box (#581) — the
/// multi-row counterpart of `text_field_styled_content`. A `Textarea`
/// reserves `field.rows` rows before pagination. While editing,
/// [`textarea_visible_line_offset`] scrolls within the visible rows,
/// keeping the caret's own line inside the fixed-height window the same
/// way `mikui-graphics`'s own Textarea paint module does (review round 4;
/// round 3 already fixed that backend's equivalent horizontal/vertical
/// scroll). The caret marker (the same block-cursor glyph
/// `text_field_styled_content` uses) only ever appears on whichever
/// single row its own line actually falls on once scrolled into view.
fn textarea_styled_content(
    field: &crate::components::ConsoleTextarea,
    row: u32,
    is_selected: bool,
    viewport: Option<std::ops::Range<u32>>,
    columns: Option<usize>,
) -> StyledContent<String> {
    let is_editing = viewport.is_some();
    let (row, rows) = match viewport {
        Some(visible) => (row - visible.start, visible.end - visible.start),
        None => (row, field.rows),
    };
    let line_index =
        row as usize + textarea_visible_line_offset(&field.value, field.caret, rows, is_editing);
    let content = if field.value.is_empty() && row == 0 {
        field.placeholder.as_str()
    } else {
        field.value.split('\n').nth(line_index).unwrap_or("")
    };
    let caret = if is_editing {
        let (line, column) = line_and_column(&field.value, field.caret);
        (line == line_index).then(|| byte_at_column(content, column))
    } else {
        None
    };
    let shown = editor_text(content, caret, columns);
    let text = format!("| {shown}");

    if field.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_editing {
        return text.black().on_white().bold();
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

/// Decide the styled text for one `InputOtp` row (#582).
///
/// Shows one space-separated character per slot, `_` for an unfilled
/// one — `[1 2 _ _]`, the same bracketed "this is a control" convention
/// [`text_field_styled_content`] uses, with no placeholder concept (an
/// OTP field has none). A field in typed-input edit mode shows a block
/// cursor in the first unfilled slot (there is no mid-string caret to
/// place — see `mikui_core::components::InputOtp`'s own doc for why the
/// active slot is always just `value.chars().count()`).
fn input_otp_styled_content(
    otp: &ConsoleInputOtp,
    is_selected: bool,
    is_editing: bool,
) -> StyledContent<String> {
    const CURSOR: &str = "\u{2588}";
    let filled: Vec<char> = otp.value.chars().collect();
    let mut slots = String::new();
    for i in 0..otp.length {
        if i > 0 {
            slots.push(' ');
        }
        match filled.get(i) {
            Some(ch) => slots.push(*ch),
            None if is_editing && i == filled.len() => slots.push_str(CURSOR),
            None => slots.push('_'),
        }
    }
    let text = format!("[{slots}]");

    if otp.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_editing {
        return text.black().on_white().bold();
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

/// Mirrors [`input_otp_styled_content`]'s own shape — a `[query...]`
/// box with a block cursor at the end of the typed text while editing,
/// the placeholder shown dimmed when `query` is empty and not editing.
fn command_query_styled_content(
    query: &ConsoleCommandQuery,
    is_selected: bool,
    is_editing: bool,
) -> StyledContent<String> {
    const CURSOR: &str = "\u{2588}";
    let shown = if query.query.is_empty() && !is_editing {
        query.placeholder.as_str()
    } else {
        query.query.as_str()
    };
    let text = if is_editing {
        format!("[{shown}{CURSOR}]")
    } else {
        format!("[{shown}]")
    };

    if query.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_editing {
        return text.black().on_white().bold();
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

/// Mirrors [`command_query_styled_content`]'s own bracketing/color
/// shape, swapping its editing-cursor glyph for an open/closed disclosure
/// marker (`▾`/`▸`, the same pair `mikui-web`'s chevron-rotation idiom
/// and `mikui-graphics`'s accordion caret both already use elsewhere in this
/// codebase for "this expands") — a trigger has no text content of its
/// own to show a caret inside, only a label and a binary open state.
fn context_menu_trigger_styled_content(
    trigger: &ConsoleContextMenuTrigger,
    is_selected: bool,
) -> StyledContent<String> {
    let marker = if trigger.open { "▾" } else { "▸" };
    let text = format!("[{marker} {}]", trigger.label);

    if trigger.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

/// `AlertDialog`'s own trigger row (#672 round 2) — same `[▾ ]`/`[▸ ]`
/// disclosure-marker shape as [`context_menu_trigger_styled_content`]
/// (Enter/Esc toggle this one too, same as a `ContextMenu` trigger), with
/// a `!` instead of a `▾`/`▸` prefix once open: a reminder this is the
/// one trigger row whose own open content isn't just more browsable
/// items — it's always asking the user to decide Cancel or Action
/// before anything else on the page can be reached again (the modal
/// restriction every backend's own input-handling enforces).
fn alert_dialog_trigger_styled_content(
    trigger: &ConsoleAlertDialogTrigger,
    is_selected: bool,
) -> StyledContent<String> {
    let marker = if trigger.open { "!" } else { "▸" };
    let text = format!("[{marker} {}]", trigger.label);

    if trigger.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

/// `HoverCard`'s own trigger row (#582) — parens rather than
/// `context_menu_trigger_styled_content`'s `[▾ ]`/`[▸ ]` brackets,
/// deliberately with no open/closed disclosure marker of its own: unlike
/// a `ContextMenu` trigger, this row's `open` is never toggled by a
/// keystroke on it (`crate::high_level::Mikui::sync_hover_cards`'s own
/// doc) — the content row showing or not, directly below this one the
/// instant it's selected, is the only cue needed.
fn hover_card_trigger_styled_content(
    trigger: &ConsoleHoverCardTrigger,
    is_selected: bool,
) -> StyledContent<String> {
    let text = format!("({})", trigger.label);

    if trigger.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

/// `Collapsible`/`AccordionItem`'s shared trigger row (#582 round 4) —
/// same `[▾ ]`/`[▸ ]` disclosure-marker shape as [`context_menu_trigger_
/// styled_content`] (Enter/Space toggles this one too), minus any
/// submenu-navigation color state — there is none here.
fn disclosure_trigger_styled_content(
    trigger: &ConsoleDisclosureTrigger,
    is_selected: bool,
) -> StyledContent<String> {
    let marker = if trigger.open { "▾" } else { "▸" };
    let text = format!("[{marker} {}]", trigger.label);

    if trigger.disabled {
        return if is_selected {
            text.dark_grey().underlined()
        } else {
            text.dark_grey()
        };
    }

    if is_selected {
        text.white().on_blue()
    } else {
        text.white()
    }
}

fn apply_color_roles(
    mut styled: StyledContent<String>,
    bg: Option<ColorRole>,
    fg: Option<ColorRole>,
) -> StyledContent<String> {
    if let Some(role) = fg {
        styled = styled.with(color_role_to_crossterm(role));
    }
    if let Some(role) = bg {
        styled = styled.on(color_role_to_crossterm(role));
    }
    styled
}

/// Map semantic colors to the console's fixed terminal palette.
fn color_role_to_crossterm(role: ColorRole) -> Color {
    match role {
        ColorRole::Card => Color::Grey,
        ColorRole::CardForeground | ColorRole::Foreground => Color::White,
        ColorRole::MutedForeground => Color::DarkGrey,
        // #352: `hover:bg-accent`/`hover:text-accent-foreground` (the
        // GitHub button's Ghost/Link hover feedback). Must not both fall
        // back to the shared `_ => Color::White` arm below — the renderer
        // applies `bg`/`fg` from the same role-to-color map, so a shared
        // fallback would paint white-on-white and erase the selected
        // button's label.
        ColorRole::Accent => Color::Blue,
        ColorRole::AccentForeground => Color::White,
        ColorRole::Destructive => Color::Red,
        ColorRole::Success => Color::Green,
        ColorRole::Warning => Color::Yellow,
        // `ColorRole` is `#[non_exhaustive]`.
        _ => Color::White,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Button as CoreButton, MenuList, Text, View};
    use mikui_core::headless::TextVariant;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// #562 follow-up: `activate_selected` (the real Enter/Space handler,
    /// not a copy of its body) must route a live *remote* action — one
    /// with no local Rust closure, the shape an FFI binding's own
    /// foreign-callback table uses — through the hook installed via
    /// `ActionRegistry::set_remote_hook`. Built directly on `AppTree`
    /// rather than the `Component` builder API since a remote action has
    /// no closure for `Button`'s builder to wrap.
    #[test]
    fn activate_selected_routes_a_remote_action_through_the_installed_hook() {
        let mut tree = mikui_runtime::AppTree::new();
        let root = tree.root();
        let action = tree.actions_mut().register_remote();
        tree.push_button(root, "Remote", ButtonVariant::Primary, "", Some(action))
            .unwrap();

        let fired = Rc::new(RefCell::new(false));
        let fired_in = Rc::clone(&fired);
        tree.actions_mut()
            .set_remote_hook(move |_live_tree, _id| *fired_in.borrow_mut() = true);

        let core = mikui_core::components::Mikui::with_tree(tree);
        let mut app = Mikui::from_core(core).expect("init mikui-console");
        app.build_layout();
        app.app.set_selected_index(0);

        app.activate_selected();

        assert!(
            *fired.borrow(),
            "activate_selected must route a remote action through the installed hook"
        );
    }

    #[test]
    fn build_layout_renders_a_realistic_showcase_tree() {
        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(
            View::new()
                .child(Text::new("Hello").variant(TextVariant::Heading1))
                .child(Text::new("subtitle").variant(TextVariant::Caption))
                .child(
                    View::new()
                        .child(CoreButton::new("Primary").variant(ButtonVariant::Primary))
                        .child(CoreButton::new("Ghost").variant(ButtonVariant::Ghost)),
                ),
        );

        app.build_layout();

        assert_eq!(app.selectables.len(), 2);
        assert_eq!(app.selectables[0].label(), "Primary");
        assert_eq!(app.selectables[1].label(), "Ghost");
        assert!(matches!(
            &app.selectables[0],
            Selectable::Button(b) if b.variant == ButtonVariant::Primary
        ));

        let button_lines: Vec<&Line> = app
            .layout
            .iter()
            .filter(|l| matches!(l, Line::Button(_)))
            .collect();
        assert_eq!(button_lines.len(), 2);

        assert!(app
            .layout
            .iter()
            .any(|l| matches!(l, Line::Heading(t) if t == "Hello")));
        assert!(app
            .layout
            .iter()
            .any(|l| matches!(l, Line::Muted(t) if t == "subtitle")));
    }

    /// Round-3 review on #189: prior tests only compared two separately-
    /// constructed *static* menus, so they never proved input could move
    /// the highlight on an already-rendered menu. This test drives one
    /// `Mikui` instance's actual navigation path — `ConsoleApp::select_next`/
    /// `select_prev`, exactly what `run()`'s key-event match arms call —
    /// and checks the SAME cursor `render()` reads from
    /// (`self.app.selected_index()` compared against each
    /// `Line::MenuListItem`'s index) moves with it, then confirms the
    /// highlighted item and checks the right index reached `on_select`.
    #[test]
    fn menu_list_input_moves_the_rendered_highlight_and_confirms() {
        let fired = Rc::new(RefCell::new(None));
        let fired_in = Rc::clone(&fired);

        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(
            MenuList::new()
                .item("New Game")
                .item("Continue")
                .item("Quit")
                .on_select(move |index| *fired_in.borrow_mut() = Some(index)),
        );

        app.build_layout();
        app.app.set_selected_index(0);

        // Helper: which global `Selectable` index does `render()` currently
        // treat as selected, per `Line::MenuListItem` order?
        fn highlighted_label(app: &Mikui) -> &str {
            let cursor = app.app.selected_index();
            app.selectables[cursor].label()
        }

        assert_eq!(highlighted_label(&app), "New Game");

        // Same key handling `run()`'s `KeyCode::Down` arm uses.
        app.app.select_next(app.selectables.len());
        assert_eq!(
            highlighted_label(&app),
            "Continue",
            "Down must move the rendered highlight to the next row"
        );

        app.app.select_next(app.selectables.len());
        assert_eq!(highlighted_label(&app), "Quit");

        app.app.select_next(app.selectables.len());
        assert_eq!(
            highlighted_label(&app),
            "New Game",
            "Down from the last row must wrap back to the first"
        );

        app.app.select_prev(app.selectables.len());
        assert_eq!(
            highlighted_label(&app),
            "Quit",
            "Up from the first row must wrap to the last"
        );

        // Land on "Continue" and confirm it — same lookup + fire sequence
        // as `run()`'s `KeyCode::Enter` arm.
        app.app.select_next(app.selectables.len());
        app.app.select_next(app.selectables.len());
        assert_eq!(highlighted_label(&app), "Continue");

        let selectable = &app.selectables[app.app.selected_index()];
        let action = selectable
            .on_activate()
            .expect("the highlighted item must have an action when on_select is set");
        let ctx = app.core.tree_mut().fire_action(action);
        assert!(ctx.is_dirty(), "confirming must mark the tree dirty (§7)");
        assert_eq!(
            *fired.borrow(),
            Some(1),
            "activating the highlighted row must fire on_select with THAT row's index, \
             not the construction-time default"
        );
    }

    /// Round-3 review: "a menu-only application renders once and exits."
    /// `run()` gates the interactive loop on `self.selectables.is_empty()`
    /// — this proves that gate is false for a `MenuList`-only tree (no
    /// `Button` anywhere), so such a tree takes the interactive path
    /// instead of the single-render early return.
    #[test]
    fn menu_only_tree_has_selectables_so_run_would_enter_the_interactive_loop() {
        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(MenuList::new().item("New Game").item("Quit"));

        app.build_layout();

        assert!(
            !app.selectables.is_empty(),
            "a MenuList-only tree must not hit run()'s empty-selectables \
             single-render early return"
        );
        assert_eq!(app.selectables.len(), 2);
    }

    /// The interactive loop seeds its cursor from a `MenuList`'s
    /// construction-time `selected_index` (not always 0) before the first
    /// render — this is the same `position(...).unwrap_or(0)` computation
    /// `run()` does right after its first `build_layout()`.
    #[test]
    fn initial_cursor_seed_honors_menu_lists_construction_time_selection() {
        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(
            MenuList::new()
                .item("New Game")
                .item("Continue")
                .item("Quit")
                .selected_index(1),
        );

        app.build_layout();

        let seed = app
            .selectables
            .iter()
            .position(|s| matches!(s, Selectable::MenuItem(item) if item.initial))
            .unwrap_or(0);
        assert_eq!(seed, 1, "the seed must land on \"Continue\", not row 0");
    }

    #[test]
    fn base_color_roles_apply_to_flattened_text_and_card_rows() {
        use mikui_core::components::Card;

        let mut app = Mikui::new().unwrap().child(
            Card::new()
                .class("bg-card text-card-foreground")
                .child(Text::new("card"))
                .child(
                    View::new()
                        .class("bg-accent text-accent-foreground")
                        .child(Text::new("accent"))
                        .child(Text::new("muted").class("text-muted-foreground"))
                        .child(Text::new("normal").class("text-foreground")),
                ),
        );
        app.build_layout();
        let rows: Vec<_> = app
            .layout
            .iter()
            .filter_map(simple_line_styled_content)
            .collect();
        let colors: Vec<_> = rows
            .iter()
            .map(|r| (r.style().background_color, r.style().foreground_color))
            .collect();
        assert_eq!(
            colors,
            [
                (Some(Color::Grey), Some(Color::White)),
                (Some(Color::Grey), Some(Color::White)),
                (Some(Color::Blue), Some(Color::White)),
                (Some(Color::Blue), Some(Color::DarkGrey)),
                (Some(Color::Blue), Some(Color::White)),
                (Some(Color::Grey), Some(Color::White)),
            ]
        );
    }

    #[test]
    fn button_state_colors_override_only_the_authored_channel() {
        let classes = "bg-card text-muted-foreground hover:bg-accent disabled:text-foreground";
        let mut app = Mikui::new()
            .unwrap()
            .child(CoreButton::new("Enabled").class(classes))
            .child(CoreButton::new("Disabled").class(classes).disabled(true));
        app.build_layout();
        let [Selectable::Button(enabled), Selectable::Button(disabled)] = &app.selectables[..]
        else {
            panic!("expected two button rows");
        };
        for (button, selected, background, foreground) in [
            (enabled, false, Color::Grey, Color::DarkGrey),
            (enabled, true, Color::Blue, Color::DarkGrey),
            (disabled, true, Color::Grey, Color::White),
        ] {
            let styled = button_styled_content(button, selected);
            assert_eq!(styled.style().background_color, Some(background));
            assert_eq!(styled.style().foreground_color, Some(foreground));
        }
    }

    #[test]
    fn disabled_primary_with_base_colors_has_an_independent_dim_attribute() {
        use crossterm::style::Attribute;

        let button = || {
            CoreButton::new("Save")
                .variant(ButtonVariant::Primary)
                .class("bg-card text-foreground")
        };
        let mut app = Mikui::new()
            .unwrap()
            .child(button())
            .child(button().disabled(true));
        app.build_layout();
        let [Selectable::Button(enabled), Selectable::Button(disabled)] = &app.selectables[..]
        else {
            panic!("expected two button rows");
        };
        let enabled = button_styled_content(enabled, false);
        assert_eq!(enabled.style().background_color, Some(Color::Grey));
        assert_eq!(enabled.style().foreground_color, Some(Color::White));
        assert!(!enabled.style().attributes.has(Attribute::Dim));
        for selected in [false, true] {
            let disabled = button_styled_content(disabled, selected);
            assert_eq!(
                disabled.style().background_color,
                enabled.style().background_color
            );
            assert_eq!(
                disabled.style().foreground_color,
                enabled.style().foreground_color
            );
            assert!(disabled.style().attributes.has(Attribute::Dim));
            assert_eq!(
                disabled.style().attributes.has(Attribute::Underlined),
                selected
            );
        }
    }

    /// #269 acceptance criterion: at least one state variant (`hover:`) is
    /// parsed and applied conditionally in at least one backend. Here,
    /// "applied conditionally" means the override only wins while the
    /// button is the current keyboard selection — console's hover
    /// equivalent — never when some other row is selected.
    #[test]
    fn hover_state_variant_overrides_color_only_while_selected() {
        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(
            CoreButton::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-card hover:text-foreground"),
        );
        app.build_layout();

        let Selectable::Button(button) = &app.selectables[0] else {
            panic!("expected a Button selectable")
        };

        let selected = button_styled_content(button, true);
        assert_eq!(
            selected.style().foreground_color,
            Some(color_role_to_crossterm(ColorRole::Foreground)),
            "hover: override must win while the row is selected"
        );
        assert_eq!(
            selected.style().background_color,
            Some(color_role_to_crossterm(ColorRole::Card)),
        );

        let not_selected = button_styled_content(button, false);
        assert_ne!(
            not_selected.style().background_color,
            Some(color_role_to_crossterm(ColorRole::Card)),
            "hover: override must not apply while a different row is selected"
        );
    }

    /// #352: `Accent`/`AccentForeground` must map to distinct colors.
    /// Both used to fall through the shared `_ => Color::White` arm before
    /// this issue added them to `ColorRole`, which would have made this
    /// combination paint white-on-white and erase the selected button's
    /// label the moment #352's two tokens stopped being dropped as unknown.
    #[test]
    fn accent_hover_variant_renders_distinct_from_its_own_foreground() {
        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(
            CoreButton::new("GitHub")
                .variant(ButtonVariant::Ghost)
                .class("hover:bg-accent hover:text-accent-foreground"),
        );
        app.build_layout();

        let Selectable::Button(button) = &app.selectables[0] else {
            panic!("expected a Button selectable")
        };

        let selected = button_styled_content(button, true);
        let style = selected.style();
        assert_eq!(
            style.background_color,
            Some(color_role_to_crossterm(ColorRole::Accent)),
        );
        assert_eq!(
            style.foreground_color,
            Some(color_role_to_crossterm(ColorRole::AccentForeground)),
        );
        assert_ne!(
            style.background_color, style.foreground_color,
            "accent background and foreground must not collide into an \
             unreadable same-color pair"
        );
    }

    /// #245: a disabled button renders dimmed regardless of variant or
    /// selection state, and never applies a `hover:` override.
    #[test]
    fn disabled_button_renders_dimmed_regardless_of_variant_or_selection() {
        use crossterm::style::Attribute;

        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(
            CoreButton::new("Save")
                .variant(ButtonVariant::Primary)
                .class("hover:bg-card")
                .disabled(true),
        );
        app.build_layout();

        let Selectable::Button(button) = &app.selectables[0] else {
            panic!("expected a Button selectable")
        };
        assert!(button.disabled);

        for selected in [true, false] {
            let styled = button_styled_content(button, selected);
            assert_eq!(styled.style().background_color, None);
            assert_eq!(styled.style().foreground_color, Some(Color::DarkGrey));
            assert!(!styled.style().attributes.has(Attribute::Dim));
        }

        // The keyboard cursor must still be visible while parked on a
        // disabled row — a selected disabled button must not render
        // pixel-identical to an unselected one.
        let selected = button_styled_content(button, true);
        let unselected = button_styled_content(button, false);
        assert_ne!(
            selected.style().attributes,
            unselected.style().attributes,
            "selected and unselected disabled rows must differ (the cursor cue)"
        );
    }

    /// #267 review follow-up: a `Button` whose node opacity composed below
    /// `1.0` must render dimmed through its own `ConsoleButton::dimmed`
    /// field and `dim_if`, same visible cue a faded `Text`/`Image` already
    /// got via `Line::Dimmed` — regardless of selection state, and without
    /// dropping the selected-row cue (bold/inverse-video) underneath it.
    #[test]
    fn dim_if_adds_the_dim_attribute_to_a_selected_buttons_styled_content_without_dropping_its_other_styling(
    ) {
        use crossterm::style::Attribute;

        let button = crate::components::ConsoleButton {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            label: "Save".to_string(),
            variant: ButtonVariant::Primary,
            on_press: None,
            style: mikui_runtime::ResolvedStyle::default(),
            disabled: false,
            dimmed: true,
            scroll_area: None,
        };

        let plain = button_styled_content(&button, true);
        assert!(!plain.style().attributes.has(Attribute::Dim));

        let content = dim_if(plain, button.dimmed);
        assert!(content.style().attributes.has(Attribute::Dim));
        assert!(
            content.style().attributes.has(Attribute::Bold),
            "dim_if must not drop the selected row's own styling"
        );
    }

    #[test]
    fn dim_if_is_a_no_op_when_not_dimmed() {
        let button = crate::components::ConsoleButton {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            label: "Save".to_string(),
            variant: ButtonVariant::Primary,
            on_press: None,
            style: mikui_runtime::ResolvedStyle::default(),
            disabled: false,
            dimmed: false,
            scroll_area: None,
        };
        let plain = button_styled_content(&button, false);
        let content = dim_if(plain.clone(), button.dimmed);
        assert_eq!(content.style().attributes, plain.style().attributes);
    }

    /// The terminal colours of the four states of the status icon (#1200).
    #[test]
    fn acceptance_1_status_icon_roles_map_to_green_yellow_red_and_the_muted_grey() {
        assert_eq!(color_role_to_crossterm(ColorRole::Success), Color::Green);
        assert_eq!(color_role_to_crossterm(ColorRole::Warning), Color::Yellow);
        assert_eq!(color_role_to_crossterm(ColorRole::Destructive), Color::Red);
        assert_eq!(
            color_role_to_crossterm(ColorRole::MutedForeground),
            Color::DarkGrey
        );
    }

    /// #294 acceptance criterion: `disabled:` is the state variant that
    /// gets a real backend consumer (mirroring #269's `hover:` console
    /// treatment) — a `disabled:*` class override wins over the flat grey
    /// while the button is disabled, in both selection states.
    #[test]
    fn disabled_state_variant_overrides_the_flat_grey() {
        use crossterm::style::Attribute;

        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(
            CoreButton::new("Save")
                .variant(ButtonVariant::Primary)
                .class("disabled:bg-card disabled:text-muted-foreground")
                .disabled(true),
        );
        app.build_layout();

        let Selectable::Button(button) = &app.selectables[0] else {
            panic!("expected a Button selectable")
        };

        for selected in [true, false] {
            let styled = button_styled_content(button, selected);
            assert_eq!(
                styled.style().background_color,
                Some(color_role_to_crossterm(ColorRole::Card)),
                "disabled: override must win over the flat grey"
            );
            assert_eq!(
                styled.style().foreground_color,
                Some(color_role_to_crossterm(ColorRole::MutedForeground)),
            );
            // Review round 3: a disabled override must still *read* as
            // disabled — the hover: path
            // unconditionally bolds, which is correct for hover emphasis
            // but would make a disabled row look bright/emphasized
            // instead of dimmed, directly against this function's own
            // documented disabled policy.
            assert!(
                !styled.style().attributes.has(Attribute::Bold),
                "a disabled: color override must not read as bold/emphasized"
            );
        }

        // The selection cursor cue (underline) must still distinguish a
        // selected disabled row from an unselected one, same as the flat-grey
        // path.
        let selected = button_styled_content(button, true);
        let unselected = button_styled_content(button, false);
        assert_ne!(
            selected.style().attributes,
            unselected.style().attributes,
            "selected and unselected disabled rows must differ (the cursor cue)"
        );
    }

    /// #270: the console's native card border primitive renders a
    /// top/bottom rule with matching corner glyphs.
    #[test]
    fn card_border_row_renders_matching_corners() {
        let top = card_border_row(true, CARD_BORDER_WIDTH);
        let bottom = card_border_row(false, CARD_BORDER_WIDTH);
        assert!(top.starts_with('┌') && top.ends_with('┐'));
        assert!(bottom.starts_with('└') && bottom.ends_with('┘'));
        assert_eq!(top.chars().count(), bottom.chars().count());
    }

    /// A button with no `hover:` class keeps today's variant-based look —
    /// the new branch in `button_styled_content` must be a pure addition,
    /// never a behavior change for existing showcase trees.
    #[test]
    fn button_without_hover_class_keeps_existing_variant_styling() {
        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(CoreButton::new("Primary").variant(ButtonVariant::Primary));
        app.build_layout();

        let Selectable::Button(button) = &app.selectables[0] else {
            panic!("expected a Button selectable")
        };

        assert_eq!(button.style.hover_colors(), None);
        let selected = button_styled_content(button, true);
        assert_eq!(selected.style().background_color, Some(Color::Blue));
    }

    // ---- #312: TextField typed-input edit mode ----

    #[test]
    fn text_field_shift_selection_round_trips_and_replaces_unicode() {
        use crossterm::style::Attribute;

        let mut app = Mikui::new()
            .unwrap()
            .child(mikui_core::components::TextField::new("aé界"));
        app.build_layout();

        app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
        app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        let props = app.text_field_props(field.node);
        assert_eq!((field.caret, props.unwrap().anchor), (1, Some(6)));
        let [before, selection, after] =
            text_field_selection_content(field, props, true, None).unwrap();
        assert_eq!(before.content(), "[a█");
        assert_eq!(selection.content(), "é界");
        assert!(selection.style().attributes.has(Attribute::Reverse));
        assert!(!after.style().attributes.has(Attribute::Reverse));
        assert_eq!(after.content(), "]");
        assert!(text_field_selection_content(field, props, false, None).is_none());

        app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::SHIFT));
        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        let props = app.text_field_props(field.node).unwrap();
        assert_eq!((&*field.value, field.caret, props.anchor), ("aX", 2, None));

        app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        app.apply_text_field_editing_key(KeyEvent::new(KeyCode::End, KeyModifiers::SHIFT));
        app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        let props = app.text_field_props(field.node).unwrap();
        assert_eq!((&*field.value, field.caret, props.anchor), ("", 0, None));
    }

    #[test]
    fn edit_selected_text_field_appends_and_backspaces_through_the_tree() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::TextField::new("ab"));
        app.build_layout();

        app.edit_selected_text_field(|state| state.insert_char('c'));

        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        assert_eq!(field.value, "abc");
        assert_eq!(field.caret, 3);

        app.edit_selected_text_field(|state| state.backspace());
        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        assert_eq!(field.value, "ab");
    }

    #[test]
    fn typing_reports_each_change_and_moving_the_caret_does_not() {
        let seen: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let log = seen.clone();
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::TextField::new("")
                .on_change(move |text| log.borrow_mut().push(text)),
        );
        app.build_layout();
        app.editing = true;
        for code in [
            KeyCode::Char('a'),
            KeyCode::Char('b'),
            KeyCode::Left,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::Backspace,
        ] {
            app.apply_text_field_editing_key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        assert_eq!(*seen.borrow(), ["a", "ab", "a"]);
    }

    #[test]
    fn edit_selected_input_otp_inserts_and_backspaces_through_the_tree() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::InputOtp::new(4));
        app.build_layout();

        app.edit_selected_input_otp(InputOtpKey::Insert('1'));
        app.edit_selected_input_otp(InputOtpKey::Insert('2'));

        let Selectable::InputOtp(otp) = &app.selectables[0] else {
            panic!("expected an InputOtp selectable")
        };
        assert_eq!(otp.value, "12");

        app.edit_selected_input_otp(InputOtpKey::Backspace);
        let Selectable::InputOtp(otp) = &app.selectables[0] else {
            panic!("expected an InputOtp selectable")
        };
        assert_eq!(otp.value, "1");
    }

    #[test]
    fn edit_selected_input_otp_fires_on_complete_exactly_once_when_the_value_fills() {
        let fired = Rc::new(Cell::new(0u32));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::InputOtp::new(2).on_complete(move || {
                fired_in.set(fired_in.get() + 1);
            }),
        );
        app.build_layout();

        app.edit_selected_input_otp(InputOtpKey::Insert('1'));
        assert_eq!(fired.get(), 0, "not complete after one digit");

        app.edit_selected_input_otp(InputOtpKey::Insert('2'));
        assert_eq!(fired.get(), 1, "on_complete fires once the value fills");
    }

    #[test]
    fn enter_on_an_input_otp_row_starts_editing_and_enter_again_ends_it() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::InputOtp::new(4));
        app.build_layout();
        assert!(!app.editing);

        app.handle_enter();
        assert!(
            app.editing,
            "handle_enter must start edit mode on an enabled InputOtp row"
        );

        app.edit_selected_input_otp(InputOtpKey::Insert('1'));
        let Selectable::InputOtp(otp) = &app.selectables[0] else {
            panic!("expected an InputOtp selectable")
        };
        assert_eq!(otp.value, "1");

        app.stop_editing();
        assert!(
            !app.editing,
            "stop_editing must be what run()'s Enter/Esc-while-editing arms call"
        );
    }

    #[test]
    fn handle_enter_on_a_button_activates_it_instead_of_starting_edit_mode() {
        let fired = Rc::new(Cell::new(0u32));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Button::new("Save").on_press(move || {
                fired_in.set(fired_in.get() + 1);
            }),
        );
        app.build_layout();

        app.handle_enter();

        assert!(!app.editing);
        assert_eq!(
            fired.get(),
            1,
            "handle_enter's fallback branch must actually activate the button"
        );
    }

    #[test]
    fn edit_selected_input_otp_moving_the_selection_away_rejects_a_stray_keystroke() {
        // Mirrors `edit_selected_text_field`'s own defensive guard test:
        // a stray keystroke against a selection that isn't (or is no
        // longer) an enabled `InputOtp` must be a no-op, not a panic.
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Button::new("Save").on_press(|| {}));
        app.build_layout();

        app.edit_selected_input_otp(InputOtpKey::Insert('1'));
        assert!(matches!(app.selectables[0], Selectable::Button(_)));
    }

    #[test]
    fn edit_selected_command_query_filters_as_it_types() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana"),
        );
        app.build_layout();

        app.edit_selected_command_query(CommandKey::Insert('b'));

        let visible: Vec<&str> = app
            .selectables
            .iter()
            .filter_map(|s| match s {
                Selectable::Button(b) if !b.dimmed => Some(b.label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(visible, vec!["Banana"]);
    }

    #[test]
    fn move_command_highlight_then_confirm_activates_the_second_item() {
        let picked = Rc::new(RefCell::new(None));
        let picked_in = Rc::clone(&picked);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana")
                .on_select(move |index| *picked_in.borrow_mut() = Some(index)),
        );
        app.build_layout();

        app.move_command_highlight(1);
        app.confirm_command();

        assert_eq!(*picked.borrow(), Some(1));
    }

    #[test]
    fn is_command_highlighted_follows_the_highlight_only_while_editing() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Command::new()
                .item("Apple")
                .item("Banana"),
        );
        app.build_layout();

        let button_node = |app: &Mikui, label: &str| -> mikui_runtime::NodeId {
            app.selectables
                .iter()
                .find_map(|s| match s {
                    Selectable::Button(b) if b.label == label => Some(b.node),
                    _ => None,
                })
                .unwrap()
        };
        let apple = button_node(&app, "Apple");
        let banana = button_node(&app, "Banana");

        // Not editing yet: neither item's Button row claims the highlight,
        // even though `highlighted` always defaults to index 0 internally.
        assert!(!app.is_item_highlighted(apple));

        app.handle_enter();
        assert!(app.is_item_highlighted(apple));
        assert!(!app.is_item_highlighted(banana));

        app.move_command_highlight(1);
        assert!(!app.is_item_highlighted(apple));
        assert!(app.is_item_highlighted(banana));

        app.stop_editing();
        assert!(!app.is_item_highlighted(banana));
    }

    #[test]
    fn enter_opens_a_context_menu_and_reveals_its_item_rows() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::ContextMenu::new("Open menu")
                .item("Copy")
                .item("Paste"),
        );
        app.build_layout();
        assert!(matches!(
            app.layout.as_slice(),
            [Line::ContextMenuTrigger(0)]
        ));

        app.handle_enter();

        assert!(matches!(
            app.layout.as_slice(),
            [
                Line::ContextMenuTrigger(0),
                Line::Button(1),
                Line::Button(2)
            ]
        ));
    }

    #[test]
    fn only_a_fresh_enter_confirms_the_open_context_menu() {
        let picked = Rc::new(RefCell::new(None));
        let picked_in = Rc::clone(&picked);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::ContextMenu::new("Open menu")
                .item("Copy")
                .item("Paste")
                .on_select(move |index| *picked_in.borrow_mut() = Some(index)),
        );
        app.build_layout();

        app.handle_context_menu_key(KeyCode::Enter, KeyEventKind::Press);
        app.handle_context_menu_key(KeyCode::Enter, KeyEventKind::Repeat);
        assert_eq!(*picked.borrow(), None);
        assert!(matches!(
            app.selectables.first(),
            Some(Selectable::ContextMenuTrigger(trigger)) if trigger.open
        ));

        app.handle_context_menu_key(KeyCode::Down, KeyEventKind::Press);
        app.handle_context_menu_key(KeyCode::Enter, KeyEventKind::Press);
        app.handle_context_menu_key(KeyCode::Enter, KeyEventKind::Repeat);

        assert_eq!(*picked.borrow(), Some(1));
        assert!(matches!(
            app.layout.as_slice(),
            [Line::ContextMenuTrigger(0)]
        ));
    }

    #[test]
    fn esc_on_an_open_context_menu_closes_it_without_firing_anything() {
        let picked = Rc::new(Cell::new(false));
        let picked_in = Rc::clone(&picked);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::ContextMenu::new("Open menu")
                .item("Copy")
                .on_select(move |_| picked_in.set(true)),
        );
        app.build_layout();

        app.handle_enter();
        app.close_selected_context_menu();

        assert!(!picked.get());
        assert!(matches!(
            app.layout.as_slice(),
            [Line::ContextMenuTrigger(0)]
        ));
    }

    // #672 round 2: `AlertDialog` console regression tests (finding #1
    // from the review — the component didn't exist at all).

    #[test]
    fn enter_opens_an_alert_dialog_and_reveals_its_content_rows() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::AlertDialog::new("Delete")
                .title("Are you sure?")
                .description("This cannot be undone."),
        );
        app.build_layout();
        assert!(matches!(
            app.layout.as_slice(),
            [Line::AlertDialogTrigger(0)]
        ));

        app.handle_enter();

        // Trigger, then title/description `Body` text (each followed by
        // its own `Spacer`, same mechanism every other `Text` sibling
        // gets), then Cancel/Action buttons — all ordinary siblings once
        // unhidden, same "no separate console-side visibility plumbing"
        // mechanism `Line::ContextMenuTrigger`'s own doc describes.
        assert_eq!(app.layout.len(), 7);
        assert!(matches!(app.layout[0], Line::AlertDialogTrigger(0)));
        assert!(matches!(app.layout[5], Line::Button(_)));
        assert!(matches!(app.layout[6], Line::Button(_)));
    }

    #[test]
    fn an_open_dialog_shows_its_icon_close_button_by_name() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Dialog::new("Open", "Title"));
        app.build_layout();
        app.handle_enter();
        assert!(app.selectables.iter().any(|selectable| matches!(
            selectable,
            Selectable::Button(button) if button.label == "Close"
        )));
    }

    #[test]
    fn down_then_enter_on_an_open_alert_dialog_fires_action_and_closes() {
        let fired = Rc::new(Cell::new(false));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::AlertDialog::new("Delete")
                .on_action(move || fired_in.set(true)),
        );
        app.build_layout();

        app.handle_enter();
        app.move_alert_dialog_highlight(1);
        app.confirm_alert_dialog();

        assert!(fired.get());
        assert!(matches!(
            app.layout.as_slice(),
            [Line::AlertDialogTrigger(0)]
        ));
    }

    #[test]
    fn enter_on_an_open_alert_dialog_without_moving_confirms_cancel() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::AlertDialog::new("Delete"));
        app.build_layout();

        app.handle_enter();
        app.confirm_alert_dialog();

        // Closes even with no caller-supplied `on_cancel` — see
        // `AlertDialog`'s own doc on why Cancel always carries an
        // `on_press`.
        assert!(matches!(
            app.layout.as_slice(),
            [Line::AlertDialogTrigger(0)]
        ));
    }

    #[test]
    fn esc_on_an_open_alert_dialog_closes_it_without_firing_anything() {
        let fired = Rc::new(Cell::new(false));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::AlertDialog::new("Delete")
                .on_action(move || fired_in.set(true)),
        );
        app.build_layout();

        app.handle_enter();
        app.close_selected_alert_dialog();

        assert!(!fired.get());
        assert!(matches!(
            app.layout.as_slice(),
            [Line::AlertDialogTrigger(0)]
        ));
    }

    #[test]
    fn move_alert_dialog_highlight_wraps_between_cancel_and_action() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::AlertDialog::new("Delete"));
        app.build_layout();
        app.handle_enter();

        let trigger_node = match app.selectables.first() {
            Some(Selectable::AlertDialogTrigger(trigger)) => trigger.node,
            other => panic!("expected an AlertDialogTrigger, got {other:?}"),
        };
        let cancel_id =
            mikui_core::components::alert_dialog::cancel_button_id(app.core.tree(), trigger_node);
        let action_id =
            mikui_core::components::alert_dialog::action_button_id(app.core.tree(), trigger_node);

        assert_eq!(
            mikui_core::components::alert_dialog::highlighted_button_id(
                app.core.tree(),
                trigger_node
            ),
            cancel_id
        );
        app.move_alert_dialog_highlight(1);
        assert_eq!(
            mikui_core::components::alert_dialog::highlighted_button_id(
                app.core.tree(),
                trigger_node
            ),
            action_id
        );
        app.move_alert_dialog_highlight(1);
        assert_eq!(
            mikui_core::components::alert_dialog::highlighted_button_id(
                app.core.tree(),
                trigger_node
            ),
            cancel_id,
            "must wrap back to Cancel"
        );
    }

    // #582 round 4: `Collapsible`/`Accordion` — regression tests for
    // finding #1 (the trigger had no console-side `Selectable`/`Line` at
    // all, so it fell into `walk_children`'s unrecognized-`Custom`
    // catch-all and was neither visible nor selectable).

    #[test]
    fn a_collapsible_trigger_is_selectable_and_enter_toggles_its_content_row() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Collapsible::new("Section")
                .child(mikui_core::components::Text::new("content")),
        );
        app.build_layout();
        assert!(matches!(
            app.layout.as_slice(),
            [Line::DisclosureTrigger(0)]
        ));

        app.handle_enter();
        assert!(matches!(
            app.layout.as_slice(),
            [Line::DisclosureTrigger(0), Line::Body(_), Line::Spacer]
        ));

        app.handle_enter();
        assert!(matches!(
            app.layout.as_slice(),
            [Line::DisclosureTrigger(0)]
        ));
    }

    #[test]
    fn selecting_the_second_accordion_item_in_single_mode_closes_the_first() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Accordion::new()
                .item(
                    mikui_core::components::AccordionItem::new("One")
                        .default_open(true)
                        .child(mikui_core::components::Text::new("1")),
                )
                .item(
                    mikui_core::components::AccordionItem::new("Two")
                        .child(mikui_core::components::Text::new("2")),
                ),
        );
        app.build_layout();
        assert!(matches!(
            app.layout.as_slice(),
            [
                Line::DisclosureTrigger(0),
                Line::Body(_),
                Line::Spacer,
                Line::DisclosureTrigger(1)
            ]
        ));

        app.app.set_selected_index(1);
        app.handle_enter();

        assert!(matches!(
            app.layout.as_slice(),
            [
                Line::DisclosureTrigger(0),
                Line::DisclosureTrigger(1),
                Line::Body(_),
                Line::Spacer
            ]
        ));
    }

    #[test]
    fn retained_cursor_moves_switch_previews_without_a_resize() {
        let mut app = Mikui::new()
            .unwrap()
            .child(mikui_core::components::HoverCard::new("One").content("First"))
            .child(mikui_core::components::HoverCard::new("Two").content("Second"))
            .child(
                mikui_core::components::HoverCard::new("Three")
                    .content("Hidden")
                    .disabled(true),
            );
        app.retained_layout = Some(RetainedLayout::default());
        app.build_layout();
        for expected in [Some("Second"), None, Some("First")] {
            app.app.select_next(app.selectables.len());
            app.sync_focused_scroll_area();
            let bodies: Vec<_> = app
                .layout
                .iter()
                .filter_map(|line| match line {
                    Line::Body(body) => Some(body.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(bodies, expected.as_slice());
        }
    }

    #[test]
    fn selecting_a_hover_card_trigger_opens_it_and_reveals_its_content_row() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app
            .child(mikui_core::components::Button::new("Elsewhere"))
            .child(
                mikui_core::components::HoverCard::new("Hover me").content("Here are the details"),
            );
        app.build_layout();
        // Selection seeds to the first row (the `Button`): the card
        // starts closed, so there's nothing yet to separate it from
        // with a `Spacer`.
        assert!(matches!(
            app.layout.as_slice(),
            [Line::Button(0), Line::HoverCardTrigger(1)]
        ));

        app.app.set_selected_index(1);
        app.build_layout();

        assert!(matches!(
            app.layout.as_slice(),
            [
                Line::Button(0),
                Line::HoverCardTrigger(1),
                Line::Body(_),
                Line::Spacer
            ]
        ));
    }

    #[test]
    fn moving_selection_away_from_a_hover_card_trigger_closes_it_immediately() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app
            .child(
                mikui_core::components::HoverCard::new("Hover me").content("Here are the details"),
            )
            .child(mikui_core::components::Button::new("Elsewhere"));
        app.build_layout();
        // Selection seeds to the trigger (row 0): already open. A
        // `Spacer` separates each top-level child, same as every other
        // row in this flattened layout.
        assert!(matches!(
            app.layout.as_slice(),
            [
                Line::HoverCardTrigger(0),
                Line::Body(_),
                Line::Spacer,
                Line::Button(1)
            ]
        ));

        // No delay on console (sync_hover_cards' own doc): moving away
        // closes it on this very `build_layout` call, not after a tick.
        // Index 2 — the `Button`'s own position while the card is still
        // open (trigger=0, its content Body=1, Button=2).
        app.app.set_selected_index(2);
        app.build_layout();
        assert!(matches!(
            app.layout.as_slice(),
            [Line::HoverCardTrigger(0), Line::Button(1)]
        ));
    }

    #[test]
    fn enter_on_a_command_query_row_starts_editing_and_esc_ends_it() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Command::new().item("Apple"));
        app.build_layout();
        assert!(!app.editing);

        app.handle_enter();
        assert!(app.editing);

        app.stop_editing();
        assert!(!app.editing);
    }

    #[test]
    fn edit_selected_command_query_moving_the_selection_away_rejects_a_stray_keystroke() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Button::new("Save").on_press(|| {}));
        app.build_layout();

        app.edit_selected_command_query(CommandKey::Insert('a'));
        assert!(matches!(app.selectables[0], Selectable::Button(_)));
    }

    #[test]
    fn edit_selected_text_field_moves_the_caret_mid_string_and_inserts_there() {
        // Regression for #449: the pre-#449 loop only ever appended at the
        // end — this exercises the actual "mid-string insert/delete, a
        // visible caret" gap #317/#449 closes.
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::TextField::new("ac"));
        app.build_layout();

        app.edit_selected_text_field(|state| state.move_left(false));
        app.edit_selected_text_field(|state| state.insert_char('b'));

        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        assert_eq!(field.value, "abc");
        assert_eq!(field.caret, 2);

        app.edit_selected_text_field(|state| state.move_home(false));
        app.edit_selected_text_field(|state| state.delete());
        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        assert_eq!(field.value, "bc");
        assert_eq!(field.caret, 0);
    }

    #[test]
    fn edit_selected_text_field_is_a_no_op_on_a_disabled_field() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::TextField::new("ab").disabled(true));
        app.build_layout();

        app.edit_selected_text_field(|state| state.insert_char('c'));

        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        assert_eq!(field.value, "ab", "a disabled field must not accept edits");
    }

    #[test]
    fn enter_on_a_text_field_does_not_fire_any_action() {
        // `on_activate` must stay `None` for a TextField — Enter toggling
        // edit mode is handled entirely in `run`'s match arms, never
        // through the `ActionRegistry` (unlike Button/MenuList).
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::TextField::new("ab"));
        app.build_layout();

        app.activate_selected(); // must not panic / must be a no-op
        let Selectable::TextField(field) = &app.selectables[0] else {
            panic!("expected a TextField selectable")
        };
        assert_eq!(field.value, "ab");
    }

    // ---- #581: Textarea typed-input edit mode ----

    #[test]
    fn edit_selected_textarea_inserts_at_the_caret_through_the_tree() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Textarea::new("ab"));
        app.build_layout();

        app.edit_selected_textarea(|state| state.insert_char('c'));

        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        assert_eq!(field.value, "abc");
        assert_eq!(field.caret, 3);
    }

    #[test]
    fn edit_selected_textarea_enter_inserts_a_newline_rather_than_ending_the_edit_session() {
        // #581: unlike a `TextField`, Enter on a `Textarea` is content,
        // not a mode toggle. This exercises the write-back
        // `insert_newline` drives directly; `apply_textarea_editing_key_
        // dispatches_enter_to_insert_newline_not_to_ending_edit_mode`
        // below exercises the actual key-dispatch method `run` calls.
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Textarea::new("ab"));
        app.build_layout();

        app.edit_selected_textarea(|state| state.insert_newline());

        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        assert_eq!(field.value, "ab\n");
        assert_eq!(field.caret, 3);
    }

    #[test]
    fn edit_selected_textarea_reaches_the_change_handler() {
        let seen: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let log = seen.clone();
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Textarea::new("ab")
                .on_change(move |text| log.borrow_mut().push(text)),
        );
        app.build_layout();

        app.edit_selected_textarea(|state| state.insert_newline());

        assert_eq!(*seen.borrow(), ["ab\n"]);
    }

    #[test]
    fn edit_selected_textarea_up_down_move_between_lines_with_a_sticky_column() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Textarea::new("abcd\nxy\nefgh"));
        app.build_layout();
        {
            let Selectable::Textarea(field) = &app.selectables[0] else {
                panic!("expected a Textarea selectable")
            };
            let node = field.node;
            mikui_core::components::textarea::edit(app.core.tree_mut(), node, |state| {
                *state =
                    mikui_core::headless::TextareaEditState::from_parts("abcd\nxy\nefgh", 3, None);
            });
            app.build_layout();
        }

        app.edit_selected_textarea(|state| state.move_down(false));
        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        // Line 1 ("xy") is shorter than column 3, so the caret clamps to
        // its own end (byte 7).
        assert_eq!(field.caret, 7);

        app.edit_selected_textarea(|state| state.move_down(false));
        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        // Back on a long-enough line, the remembered column (3) wins.
        assert_eq!(field.caret, 11);
    }

    #[test]
    fn edit_selected_textarea_is_a_no_op_on_a_disabled_field() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Textarea::new("ab").disabled(true));
        app.build_layout();

        app.edit_selected_textarea(|state| state.insert_char('c'));

        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        assert_eq!(
            field.value, "ab",
            "a disabled textarea must not accept edits"
        );
    }

    #[test]
    fn enter_on_a_textarea_does_not_fire_any_action() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Textarea::new("ab"));
        app.build_layout();

        app.activate_selected(); // must not panic / must be a no-op
        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        assert_eq!(field.value, "ab");
    }

    /// #581 review: exercises the actual key-dispatch method `run`'s own
    /// `Event::Key` match arm calls while editing a selected `Textarea` —
    /// `KeyCode::Enter` must insert a newline and leave `self.editing`
    /// set, never fall through to the generic `editing = false` a
    /// `TextField` row gets for the same key.
    #[test]
    fn apply_textarea_editing_key_dispatches_enter_to_insert_newline_not_to_ending_edit_mode() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Textarea::new("ab"));
        app.build_layout();
        app.editing = true;

        app.apply_textarea_editing_key(KeyCode::Enter);

        assert!(app.editing, "Enter must not end a Textarea's edit session");
        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        assert_eq!(field.value, "ab\n");

        app.apply_textarea_editing_key(KeyCode::Esc);
        assert!(!app.editing, "Esc must end a Textarea's edit session");
    }

    /// #581 review: an empty `Textarea`'s row 0 shows its placeholder —
    /// same "shows the placeholder only while empty" contract
    /// `text_field_styled_content`'s own doc gives for `TextField` — and
    /// a non-empty one must not show it at all.
    #[test]
    fn textarea_styled_content_shows_its_placeholder_only_when_the_value_is_empty() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Textarea::new(""));
        app.build_layout();
        let Selectable::Textarea(field) = &app.selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        let node = field.node;

        let empty = crate::components::ConsoleTextarea {
            node,
            value: String::new(),
            caret: 0,
            rows: 2,
            placeholder: "Type here".to_string(),
            disabled: false,
            dimmed: false,
            scroll_area: None,
        };
        let styled = textarea_styled_content(&empty, 0, false, None, None);
        assert!(styled.content().contains("Type here"));
        let styled_row_1 = textarea_styled_content(&empty, 1, false, None, None);
        assert!(!styled_row_1.content().contains("Type here"));

        let filled = crate::components::ConsoleTextarea {
            value: "hi".to_string(),
            ..empty
        };
        let styled = textarea_styled_content(&filled, 0, false, None, None);
        assert!(!styled.content().contains("Type here"));
    }

    /// #581 review round 4: a value with more lines than `rows` must
    /// scroll so the caret's own line stays visible and keeps showing
    /// the caret marker, instead of always rendering from line zero
    /// (the review's own repro: `"a\nb\nc\nd"` in a 3-row box showed only
    /// `a`/`b`/`c`, with the caret on `d` never painted at all). The
    /// caret here sits at the very start of `"d"` (byte offset 6, after
    /// `"a\nb\nc\n"`'s 6 bytes) — the fourth line.
    #[test]
    fn textarea_styled_content_scrolls_so_a_caret_past_the_last_visible_row_stays_in_view() {
        let value = "a\nb\nc\nd".to_string();
        let caret = value.len() - "d".len();
        let field = crate::components::ConsoleTextarea {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            value,
            caret,
            rows: 3,
            placeholder: String::new(),
            disabled: false,
            dimmed: false,
            scroll_area: None,
        };

        let row0 = textarea_styled_content(&field, 0, false, Some(0..field.rows), None);
        let row1 = textarea_styled_content(&field, 1, false, Some(0..field.rows), None);
        let row2 = textarea_styled_content(&field, 2, false, Some(0..field.rows), None);
        assert_eq!(
            row0.content(),
            "| b",
            "row 0 must scroll to show \"b\", not \"a\", once the caret's \
             own line (the fourth) has scrolled past the 3-row window"
        );
        assert_eq!(row1.content(), "| c");
        assert!(
            row2.content().contains('d') && row2.content().contains('\u{2588}'),
            "row 2 must show the caret's own line (\"d\") with the caret \
             marker painted on it, not an unrelated earlier line with no \
             caret at all: {:?}",
            row2.content()
        );

        // Not editing: always shows from the top, same contract an
        // unfocused `mikui-graphics` Textarea already has (`caret: None`
        // never scrolls there).
        let row0_idle = textarea_styled_content(&field, 0, false, None, None);
        assert_eq!(
            row0_idle.content(),
            "| a",
            "a non-editing box must always show from line zero, \
             regardless of where the caret happens to sit"
        );
    }

    #[test]
    fn toggle_group_arrows_skip_disabled_rows_and_activation_keeps_focus() {
        use mikui_core::components::{ToggleGroup, ToggleGroupItem};
        let mut app = Mikui::new().unwrap().child(
            ToggleGroup::multiple("Tools")
                .item(ToggleGroupItem::new("A").pressed(true))
                .item(ToggleGroupItem::new("B").disabled(true))
                .item(ToggleGroupItem::new("C").aria_label("Copy")),
        );
        app.build_layout();
        assert_eq!(app.selectables.len(), 2);
        assert!(app
            .layout
            .iter()
            .any(|line| matches!(line,Line::Muted(text) if text.contains("B (disabled)"))));
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(app.handle_toggle_key(key(KeyCode::Right)));
        assert_eq!(app.app.selected_index(), 1);
        assert_eq!(app.selectables[1].label(), "Copy");
        assert!(matches!(&app.selectables[1],Selectable::Toggle(t) if !t.checked));
        app.handle_enter();
        assert!(app
            .selectables
            .iter()
            .all(|row| matches!(row,Selectable::Toggle(t) if t.checked)));
        assert_eq!(app.app.selected_index(), 1);
        assert!(app.handle_toggle_key(key(KeyCode::Right)));
        assert_eq!(app.app.selected_index(), 0);
    }

    #[test]
    fn space_on_a_toggle_flips_it_and_fires_on_change() {
        // #580: `activate_selected`'s `Toggle` special case drives
        // `mikui_core::components::toggle::activate`, the single write-back
        // path every backend's activation handler calls — proving the
        // interaction logic isn't reimplemented here.
        let seen = Rc::new(RefCell::new(None));
        let seen_in = Rc::clone(&seen);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Toggle::new()
                .label("Airplane mode")
                .checked(false)
                .on_change(move |checked| *seen_in.borrow_mut() = Some(checked)),
        );
        app.build_layout();

        app.activate_selected();

        let Selectable::Toggle(toggle) = &app.selectables[0] else {
            panic!("expected a Toggle selectable")
        };
        assert!(toggle.checked, "Space/Enter must flip the toggle on");
        assert_eq!(*seen.borrow(), Some(true));

        app.activate_selected();
        let Selectable::Toggle(toggle) = &app.selectables[0] else {
            panic!("expected a Toggle selectable")
        };
        assert!(!toggle.checked, "a second activation must flip it back off");
        assert_eq!(*seen.borrow(), Some(false));
    }

    #[test]
    fn activate_selected_on_a_disabled_toggle_is_a_no_op() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Toggle::new()
                .checked(false)
                .disabled(true),
        );
        app.build_layout();

        app.activate_selected();

        let Selectable::Toggle(toggle) = &app.selectables[0] else {
            panic!("expected a Toggle selectable")
        };
        assert!(!toggle.checked, "a disabled toggle must not flip");
    }

    #[test]
    fn a_toggle_with_no_on_change_still_rebuilds_selectables_on_activation() {
        // #580 (advisor round): `mikui_core::components::toggle::activate`
        // returns `None` both when nothing flipped and when it flipped
        // but has no registered handler — `activate_selected` must not
        // collapse those into the same "skip the rebuild" behavior, or
        // `self.selectables`' own cached `ConsoleToggle::checked` (what
        // `render`'s `Line::Toggle` arm actually reads, not the live
        // tree) goes stale after a click with no `on_change`.
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Toggle::new().checked(false));
        app.build_layout();

        app.activate_selected();

        let Selectable::Toggle(toggle) = &app.selectables[0] else {
            panic!("expected a Toggle selectable")
        };
        assert!(
            toggle.checked,
            "the rebuilt selectable must reflect the flip even with no on_change"
        );
    }

    #[test]
    fn space_on_a_checkbox_flips_it_and_fires_on_change() {
        // #581: `activate_selected`'s `Checkbox` special case drives
        // `mikui_core::components::checkbox::activate`, mirroring the
        // `Toggle` special case right above.
        let seen = Rc::new(RefCell::new(None));
        let seen_in = Rc::clone(&seen);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Checkbox::new()
                .default_checked(false)
                .on_change(move |checked| *seen_in.borrow_mut() = Some(checked)),
        );
        app.build_layout();

        app.activate_selected();

        let Selectable::Checkbox(checkbox) = &app.selectables[0] else {
            panic!("expected a Checkbox selectable")
        };
        assert!(checkbox.checked, "Space must check the box");
        assert_eq!(*seen.borrow(), Some(true));

        app.activate_selected();
        let Selectable::Checkbox(checkbox) = &app.selectables[0] else {
            panic!("expected a Checkbox selectable")
        };
        assert!(
            !checkbox.checked,
            "a second activation must flip it back off"
        );
        assert_eq!(*seen.borrow(), Some(false));
    }

    #[test]
    fn activate_selected_on_a_disabled_checkbox_is_a_no_op() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Checkbox::new()
                .default_checked(false)
                .disabled(true),
        );
        app.build_layout();

        app.activate_selected();

        let Selectable::Checkbox(checkbox) = &app.selectables[0] else {
            panic!("expected a Checkbox selectable")
        };
        assert!(!checkbox.checked, "a disabled checkbox must not flip");
    }

    #[test]
    fn a_checkbox_with_no_on_change_still_rebuilds_selectables_on_activation() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(mikui_core::components::Checkbox::new().default_checked(false));
        app.build_layout();

        app.activate_selected();

        let Selectable::Checkbox(checkbox) = &app.selectables[0] else {
            panic!("expected a Checkbox selectable")
        };
        assert!(
            checkbox.checked,
            "the rebuilt selectable must reflect the flip even with no on_change"
        );
    }

    #[test]
    fn left_right_on_a_slider_adjusts_its_value_and_does_not_move_the_cursor() {
        // #580/#598: Left/Right are repurposed to adjust a Slider/
        // SegmentedSelect row instead of navigating, unlike every other
        // row where Left/Right duplicate Up/Down. `adjust_selected` must
        // leave `self.app`'s own selection cursor untouched.
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Slider::new()
                .min(0.0)
                .max(10.0)
                .step(1.0)
                .value(4.0),
        );
        app.build_layout();

        assert!(app.selected_is_adjustable());
        let cursor_before = app.app.selected_index();

        app.adjust_selected(true);
        let Selectable::Slider(slider) = &app.selectables[0] else {
            panic!("expected a Slider selectable")
        };
        assert_eq!(slider.value, 5.0, "Right must increment by one step");
        assert_eq!(
            app.app.selected_index(),
            cursor_before,
            "the cursor must not move"
        );

        app.adjust_selected(false);
        app.adjust_selected(false);
        let Selectable::Slider(slider) = &app.selectables[0] else {
            panic!("expected a Slider selectable")
        };
        assert_eq!(slider.value, 3.0, "two Lefts must decrement by two steps");
    }

    #[test]
    fn right_on_tabs_advances_the_selection_and_swaps_which_panel_renders() {
        // #581 review: every other Tabs test checks the tree mutation
        // (props/class strings) — this is the one that proves the
        // *visible* outcome too: that `adjust_selected`'s unconditional
        // `build_layout()` rebuild actually walks the tree again, sees
        // the panel classes `select_next`'s own write-back just flipped,
        // and the rendered `Line`s show tab 1's content, not tab 0's.
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Tabs::new()
                .tab(
                    "Account",
                    mikui_core::prelude::Text::new("account panel content"),
                )
                .tab(
                    "Password",
                    mikui_core::prelude::Text::new("password panel content"),
                )
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        app.build_layout();

        assert!(
            app.layout
                .iter()
                .any(|l| *l == Line::Body("account panel content".to_string())),
            "tab 0 is selected by default, its panel must render"
        );
        assert!(
            !app.layout
                .iter()
                .any(|l| *l == Line::Body("password panel content".to_string())),
            "tab 1's panel must not render while hidden"
        );

        app.adjust_selected(true);

        let Selectable::Tabs(tabs) = &app.selectables[0] else {
            panic!("expected a Tabs selectable")
        };
        assert_eq!(tabs.selected, 1);
        assert_eq!(*seen.borrow(), vec![1], "on_change must fire exactly once");
        assert!(
            !app.layout
                .iter()
                .any(|l| *l == Line::Body("account panel content".to_string())),
            "tab 0's panel must stop rendering once it's no longer selected"
        );
        assert!(
            app.layout
                .iter()
                .any(|l| *l == Line::Body("password panel content".to_string())),
            "tab 1's panel must render now that it's selected"
        );
    }

    #[test]
    fn native_select_keeps_one_cursor_and_confirms_only_enabled_options() {
        use mikui_core::components::{Select, SelectOption};
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);
        let mut app = Mikui::new()
            .unwrap()
            .child(
                Select::native("Fruit")
                    .placeholder("Choose")
                    .group(
                        "Fruit",
                        [
                            SelectOption::new("a", "Apple"),
                            SelectOption::new("b", "Banana").disabled(true),
                            SelectOption::new("c", "Cherry"),
                        ],
                    )
                    .on_change(move |index| record.borrow_mut().push(index)),
            )
            .child(Select::native("Disabled").option("None").disabled(true));
        app.build_layout();
        assert_eq!(app.selectables.len(), 1);
        assert_eq!(app.selectables[0].label(), "Choose");
        let press = |app: &mut Mikui, code| {
            assert!(app.handle_native_select_key(KeyEvent::new(code, KeyModifiers::NONE)))
        };
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Down);
        assert!(app.layout.contains(&Line::Heading("  Fruit".into())));
        assert!(app
            .layout
            .contains(&Line::Muted("    Banana (disabled)".into())));
        assert!(app.layout.contains(&Line::Body("  > Cherry".into())));
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.selectables[0].label(), "Choose");
        assert!(seen.borrow().is_empty());
        press(&mut app, KeyCode::Char(' '));
        press(&mut app, KeyCode::End);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.selectables[0].label(), "Cherry");
        for code in [KeyCode::Tab, KeyCode::PageDown] {
            press(&mut app, KeyCode::Enter);
            press(&mut app, KeyCode::Home);
            assert!(!app.handle_native_select_key(KeyEvent::new(code, KeyModifiers::NONE)));
            assert!(!app.layout.contains(&Line::Heading("  Fruit".into())));
            assert_eq!(app.selectables[0].label(), "Cherry");
        }
        assert_eq!(*seen.borrow(), [2]);
    }

    #[test]
    fn right_on_select_commits_the_next_option_directly() {
        // #581: Right opens no list — it cycles straight to the
        // next option and commits it, same as `RadioGroup`/
        // `SegmentedSelect`'s own Left/Right handling.
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::Select::new()
                .option("Light")
                .option("Dark")
                .option("System")
                .selected(0)
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        app.build_layout();

        assert_eq!(app.selectables[0].label(), "Light");

        app.adjust_selected(true);

        let Selectable::Select(select) = &app.selectables[0] else {
            panic!("expected a Select selectable")
        };
        assert_eq!(select.selected, 1);
        assert_eq!(*seen.borrow(), vec![1], "on_change must fire exactly once");
        assert_eq!(app.selectables[0].label(), "Dark");
    }

    #[test]
    fn left_right_on_a_button_still_moves_the_cursor() {
        // The generic `Left | Up`/`Right | Down` navigation arms must
        // still fire for every row that isn't `is_adjustable()` — the
        // guarded Slider/SegmentedSelect arms sit ahead of them in
        // `run()`'s match but must not shadow navigation for anything
        // else.
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app
            .child(mikui_core::components::Button::new("one"))
            .child(mikui_core::components::Button::new("two"));
        app.build_layout();

        assert!(!app.selected_is_adjustable());
        assert_eq!(app.app.selected_index(), 0);
        app.app.select_next(app.selectables.len());
        assert_eq!(
            app.app.selected_index(),
            1,
            "Right/Down must still move the cursor off a non-adjustable row"
        );
    }

    #[test]
    fn right_on_a_segmented_select_advances_the_selection_and_fires_on_change_once() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::SegmentedSelect::new()
                .option("A")
                .option("B")
                .option("C")
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        app.build_layout();

        app.adjust_selected(true);

        let Selectable::SegmentedSelect(select) = &app.selectables[0] else {
            panic!("expected a SegmentedSelect selectable")
        };
        assert_eq!(select.selected, 1);
        assert_eq!(*seen.borrow(), vec![1], "on_change must fire exactly once");
    }

    #[test]
    fn right_at_the_last_option_is_a_no_op_that_still_rebuilds() {
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::SegmentedSelect::new()
                .option("A")
                .option("B")
                .selected(1),
        );
        app.build_layout();

        // A no-op write-back still happens (mirrors Toggle's own
        // "always write back, caller always marks dirty" contract) —
        // this must not panic or leave `self.selectables` stale.
        app.adjust_selected(true);

        let Selectable::SegmentedSelect(select) = &app.selectables[0] else {
            panic!("expected a SegmentedSelect selectable")
        };
        assert_eq!(
            select.selected, 1,
            "already at the last option, clamps in place"
        );
    }

    #[test]
    fn right_on_a_radio_group_advances_the_selection_and_fires_on_change_once() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::RadioGroup::new()
                .option("A")
                .option("B")
                .option("C")
                .selected(0)
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        app.build_layout();

        app.adjust_selected(true);

        let Selectable::RadioGroup(group) = &app.selectables[0] else {
            panic!("expected a RadioGroup selectable")
        };
        assert_eq!(group.selected, Some(1));
        assert_eq!(*seen.borrow(), vec![1], "on_change must fire exactly once");
    }

    #[test]
    fn right_at_the_last_radio_option_wraps_to_the_first() {
        // #581: unlike `SegmentedSelect`'s clamp (see
        // `right_at_the_last_option_is_a_no_op_that_still_rebuilds`),
        // `RadioGroup` wraps — see `ConsoleRadioGroup`'s own doc.
        let app = Mikui::new().expect("init mikui-console");
        let mut app = app.child(
            mikui_core::components::RadioGroup::new()
                .option("A")
                .option("B")
                .selected(1),
        );
        app.build_layout();

        app.adjust_selected(true);

        let Selectable::RadioGroup(group) = &app.selectables[0] else {
            panic!("expected a RadioGroup selectable")
        };
        assert_eq!(
            group.selected,
            Some(0),
            "must wrap back to the first option"
        );
    }

    #[test]
    fn disabled_text_field_renders_dimmed_regardless_of_selection() {
        let field = crate::components::ConsoleTextField {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            value: "x".to_string(),
            caret: 1,
            placeholder: String::new(),
            disabled: true,
            invalid: false,
            dimmed: false,
            scroll_area: None,
        };
        for selected in [true, false] {
            let styled = text_field_styled_content(&field, selected, false, None);
            assert_eq!(styled.style().foreground_color, Some(Color::DarkGrey));
            assert_eq!(styled.style().background_color, None);
        }
    }

    #[test]
    fn invalid_text_field_gets_a_trailing_marker_and_distinct_color() {
        let field = crate::components::ConsoleTextField {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            value: "x".to_string(),
            caret: 1,
            placeholder: String::new(),
            disabled: false,
            invalid: true,
            dimmed: false,
            scroll_area: None,
        };
        let styled = text_field_styled_content(&field, false, false, None);
        assert!(
            styled.content().ends_with('*'),
            "an invalid field's content must carry a no-color-terminal-visible marker"
        );
        assert_eq!(styled.style().foreground_color, Some(Color::Red));
    }

    #[test]
    fn empty_text_field_shows_its_placeholder() {
        let field = crate::components::ConsoleTextField {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            value: String::new(),
            caret: 0,
            placeholder: "Email".to_string(),
            disabled: false,
            invalid: false,
            dimmed: false,
            scroll_area: None,
        };
        let styled = text_field_styled_content(&field, false, false, None);
        assert!(styled.content().contains("Email"));
    }

    #[test]
    fn editing_text_field_shows_a_block_cursor() {
        let field = crate::components::ConsoleTextField {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            value: "ab".to_string(),
            caret: 2,
            placeholder: String::new(),
            disabled: false,
            invalid: false,
            dimmed: false,
            scroll_area: None,
        };
        let editing = text_field_styled_content(&field, true, true, None);
        let not_editing = text_field_styled_content(&field, true, false, None);
        assert_ne!(editing.content(), not_editing.content());
        assert!(editing.content().contains('\u{2588}'));
    }

    #[test]
    fn editing_text_field_shows_the_block_cursor_at_the_caret_position() {
        // Regression for #449: the cursor glyph must land where `caret`
        // says, not always trail the value.
        let field = crate::components::ConsoleTextField {
            node: mikui_runtime::NodeId::from_raw(0, 0),
            value: "ac".to_string(),
            caret: 1,
            placeholder: String::new(),
            disabled: false,
            invalid: false,
            dimmed: false,
            scroll_area: None,
        };
        let editing = text_field_styled_content(&field, true, true, None);
        assert_eq!(editing.content(), "[a\u{2588}c]");
    }

    // ---- #337: ScrollArea pagination wiring ----

    fn scroll_indicator_total_pages(app: &Mikui) -> usize {
        app.layout
            .iter()
            .find_map(|l| {
                // #267 review follow-up: a faded ScrollArea's indicator
                // comes back wrapped in `Line::Dimmed` — see through it so
                // this helper still works for the dimmed tests below.
                let indicator = match l {
                    Line::Dimmed(inner) => inner.as_ref(),
                    other => other,
                };
                match indicator {
                    Line::ScrollIndicator { total_pages, .. } => Some(*total_pages),
                    _ => None,
                }
            })
            .expect("a ScrollArea must produce a ScrollIndicator line")
    }

    #[test]
    fn page_down_and_page_up_move_through_a_scroll_areas_pages() {
        let mut app = Mikui::new().expect("init mikui-console");
        let mut area = mikui_core::components::ScrollArea::new();
        for i in 0..25 {
            area = area.child(CoreButton::new(format!("Row {i}")));
        }
        app = app.child(area);
        app.build_layout();

        assert!(
            app.has_scroll_area(),
            "a tree with a ScrollArea must be detected as one"
        );
        assert!(
            scroll_indicator_total_pages(&app) > 1,
            "25 one-line rows must not fit on a single ~20-line page"
        );

        let first_page: Vec<String> = app.selectables.iter().map(|s| s.label().into()).collect();
        assert_eq!(first_page[0], "Row 0");

        app.app.scroll_page_down();
        app.build_layout();
        let second_page: Vec<String> = app.selectables.iter().map(|s| s.label().into()).collect();
        assert_ne!(
            first_page, second_page,
            "PageDown must move the window to a different set of rows"
        );

        app.app.scroll_page_up();
        app.build_layout();
        let back_to_first: Vec<String> = app.selectables.iter().map(|s| s.label().into()).collect();
        assert_eq!(
            back_to_first, first_page,
            "PageUp must return to exactly the first page"
        );
    }

    #[test]
    fn scroll_page_down_past_the_end_clamps_after_the_next_rebuild() {
        let mut app = Mikui::new().expect("init mikui-console");
        let mut area = mikui_core::components::ScrollArea::new();
        for i in 0..5 {
            area = area.child(CoreButton::new(format!("Row {i}")));
        }
        app = app.child(area);
        app.build_layout();

        for _ in 0..50 {
            app.app.scroll_page_down();
        }
        app.build_layout();

        let total_pages = scroll_indicator_total_pages(&app);
        assert_eq!(
            app.app.scroll_page(),
            total_pages - 1,
            "clamp_scroll_page (called from build_layout) must snap a runaway page \
             count back into range"
        );
    }

    #[test]
    fn a_tree_with_no_scroll_area_has_none_detected() {
        let mut app = Mikui::new().expect("init mikui-console");
        app = app.child(CoreButton::new("Save"));
        app.build_layout();
        assert!(!app.has_scroll_area());
    }

    /// #267 review follow-up: `has_scroll_area` used to scan `self.layout`
    /// for a bare `Line::ScrollIndicator`. `walk_children` wraps that same
    /// indicator in `Line::Dimmed` whenever the `ScrollArea` (or an
    /// ancestor) has opacity below `1.0` — a shape that scan never
    /// matched. The literal repro the review reported: a text-only scroll
    /// area faded to `0.5` made `run()` think there was no scroll area at
    /// all, take the "nothing to page through" early return, render only
    /// the first page, and exit — every later page became completely
    /// unreachable. `Text` children (not `Button`) deliberately, so this
    /// can't be confused with a case the selectables-aren't-empty branch
    /// already covers.
    #[test]
    fn a_dimmed_scroll_indicator_is_still_detected_as_a_scroll_area() {
        let mut app = Mikui::new().expect("init mikui-console");
        let mut area = mikui_core::components::ScrollArea::new();
        for i in 0..25 {
            area = area.child(Text::new(format!("Row {i}")));
        }
        app = app.child(area);
        app.build_layout();

        let root_id = app.core.tree().root();
        let area_id = app.core.tree().get(root_id).expect("root").children[0];
        assert!(app.core.tree_mut().set_opacity(area_id, 0.5));
        app.build_layout();

        assert!(
            app.layout.iter().any(|l| matches!(
                l,
                Line::Dimmed(inner) if matches!(inner.as_ref(), Line::ScrollIndicator { .. })
            )),
            "a faded ScrollArea's own indicator must come back wrapped in Line::Dimmed, \
             or this test isn't exercising the bug at all"
        );
        assert!(
            app.has_scroll_area(),
            "a faded ScrollArea must still be detected as a scroll area, not silently \
             dropped — or run() takes the no-scroll-area early return and later pages \
             become unreachable"
        );
        assert!(
            scroll_indicator_total_pages(&app) > 1,
            "25 one-line rows must not fit on a single ~20-line page"
        );
    }

    /// Round-2 review regression: `build_layout` used to clamp
    /// `ConsoleApp::scroll_page` against the rebuilt content's page count
    /// but never did the equivalent for `selected_index` against the
    /// rebuilt `selectables.len()`. Paging from a page with 20 controls
    /// (cursor parked on the last one, index 19) to a final page with only
    /// 5 left used to leave the cursor at 19 — nothing rendered as
    /// selected, and Enter/Space would silently no-op against a
    /// `selectables.get(19)` that was always `None`.
    #[test]
    fn selected_index_clamps_when_paging_to_a_page_with_fewer_controls() {
        let mut app = Mikui::new().expect("init mikui-console");
        let mut area = mikui_core::components::ScrollArea::new();
        for i in 0..25 {
            area = area.child(CoreButton::new(format!("Row {i}")));
        }
        app = app.child(area);
        app.build_layout();
        let first_page_len = app.selectables.len();
        assert!(
            first_page_len < 25,
            "the fallback 80x24 headless-test terminal must not fit all 25 \
             rows on one page"
        );

        app.app.set_selected_index(first_page_len - 1);
        app.app.scroll_page_down();
        app.build_layout();

        assert_eq!(
            app.selectables.len(),
            25 - first_page_len,
            "the second (and last) page must have only the remaining rows"
        );
        assert!(
            app.app.selected_index() < app.selectables.len(),
            "selected_index ({}) must be clamped into the new, shorter \
             selectables range (len {})",
            app.app.selected_index(),
            app.selectables.len()
        );
    }

    #[test]
    fn issue_275_console_pages_a_large_collection_without_building_the_probe_rows() {
        use mikui_core::components::ScrollArea;
        use std::{cell::Cell, num::NonZeroU32, rc::Rc};

        let built = Rc::new(Cell::new(0));
        let counter = Rc::clone(&built);
        let mut core = mikui_core::components::Mikui::new()
            .child(Text::new("Heading"))
            .child(ScrollArea::windowed(
                10_003,
                NonZeroU32::new(32).unwrap(),
                move |index| {
                    counter.set(counter.get() + 1);
                    Text::new(format!("Row {index}"))
                },
            ));
        let tree = core.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[1];
        let (first, _, stats) = build_layout_for_height(tree, &[], 24, 80, None);
        let mounted = tree.mounted_windowed_rows(area).len();
        let pages = 10_003_usize.div_ceil(mounted);
        assert!(mounted < 24);
        assert_eq!(built.get(), mounted);
        assert!(first.contains(&Line::Body("Row 0".into())));
        assert_eq!(stats.total_scroll_content_lines, 10_003);
        assert_eq!(stats.total_pages_per_area, [(area, pages)]);

        let (last, _, stats) = build_layout_for_height(tree, &[(area, usize::MAX)], 24, 80, None);
        let tail = tree.mounted_windowed_rows(area).len();
        assert_eq!(built.get(), mounted + tail);
        assert!(last.contains(&Line::Body("Row 10002".into())));
        assert_eq!(
            last.last(),
            Some(&Line::ScrollIndicator {
                page: pages,
                total_pages: pages,
                area
            })
        );
        assert_eq!(stats.total_pages_per_area, [(area, pages)]);
        println!(
            "#275 console count=10003 first_page={mounted} last_page={tail} total_pages={pages}"
        );
    }

    /// Round-2 review regression: `scroll_window_lines` used to compute a
    /// `ScrollArea`'s page size from the terminal's row count minus a flat
    /// margin alone, with no awareness of how many rows this frame's OTHER
    /// (non-`ScrollArea`) lines — a heading above it, say — actually
    /// consume. On a 24-row terminal, a 2-line heading followed by a
    /// `ScrollArea` with 25 one-line rows used to compute a 20-line page
    /// (as if the heading didn't exist), pushing total content to 2
    /// (margin) + 2 (heading) + 20 (page) + 1 (indicator) = 25 rows —
    /// one past the terminal's last row.
    #[test]
    fn page_budget_accounts_for_a_heading_above_the_scroll_area_so_nothing_overflows() {
        let mut area = mikui_core::components::ScrollArea::new();
        for i in 0..25 {
            area = area.child(CoreButton::new(format!("Row {i}")));
        }
        let mut app = Mikui::new().expect("init mikui-console").child(
            View::new()
                .child(Text::new("Heading").variant(TextVariant::Heading1))
                .child(area),
        );

        let height: u16 = 24;
        let (layout, _selectables, _stats) =
            build_layout_for_height(app.core.tree_mut(), &[], height, 80, None);

        // `render()` starts printing content at row 2 (the top margin);
        // every `Line` after that takes exactly one row (none of
        // Heading/Button/ScrollIndicator span more than one row).
        let content_rows = 2 + layout.len();
        assert!(
            content_rows <= height as usize,
            "content rows ({content_rows}) must not exceed the terminal's \
             {height} rows once the 2-line heading above the ScrollArea is \
             accounted for in its page budget"
        );
    }

    // ---- #345: per-area console scroll focus ----

    /// Every `Line::ScrollIndicator` in `app.layout`, in tree-walk order, as
    /// `(page, total_pages, focused)` — sees through `Line::Dimmed` the same
    /// way `scroll_indicator_total_pages` does. `focused` is computed the
    /// exact same way `render()`'s own dedicated `Line::ScrollIndicator`
    /// arm does: comparing the `Line`'s stable `area` ordinal against
    /// `app.app.focused_scroll_area()` live, on every call — never read
    /// from a cached flag on the `Line` itself. That's deliberate, not
    /// incidental: an earlier cut of #345 baked a `focused: bool` straight
    /// into `Line::ScrollIndicator` at walk time, which went stale the
    /// moment focus changed (Tab, or arrow-key focus-follow) without a
    /// `build_layout()` rebuild in between — exactly the bug this helper's
    /// own live comparison, mirroring `render()`'s, is built to catch if it
    /// ever regresses.
    fn scroll_indicators(app: &Mikui) -> Vec<(usize, usize, bool)> {
        let focused_area = app.app.focused_scroll_area();
        app.layout
            .iter()
            .filter_map(|l| {
                let indicator = match l {
                    Line::Dimmed(inner) => inner.as_ref(),
                    other => other,
                };
                match indicator {
                    Line::ScrollIndicator {
                        page,
                        total_pages,
                        area,
                    } => Some((*page, *total_pages, Some(*area) == focused_area)),
                    _ => None,
                }
            })
            .collect()
    }

    fn two_sibling_scroll_areas_with_25_rows_each() -> Mikui {
        let mut area_a = mikui_core::components::ScrollArea::new();
        let mut area_b = mikui_core::components::ScrollArea::new();
        for i in 0..25 {
            area_a = area_a.child(CoreButton::new(format!("A{i}")));
            area_b = area_b.child(CoreButton::new(format!("B{i}")));
        }
        Mikui::new()
            .expect("init mikui-console")
            .child(area_a)
            .child(area_b)
    }

    /// The exact asymmetric sizing from the bug report this regression
    /// test reproduces: 10 buttons in the first `ScrollArea`, 25 in the
    /// second — at the common 80x24 fallback terminal size this gives
    /// area A 2 pages (9 then 1 buttons) and area B 3 (9, 9, then 7), so
    /// paging A actually changes how many lines it contributes to the
    /// flattened list, exercising the bug rather than leaving A's single
    /// page unchanged.
    fn two_sibling_scroll_areas_with_10_and_25_buttons() -> Mikui {
        let mut area_a = mikui_core::components::ScrollArea::new();
        let mut area_b = mikui_core::components::ScrollArea::new();
        for i in 0..10 {
            area_a = area_a.child(CoreButton::new(format!("A{i}")));
        }
        for i in 0..25 {
            area_b = area_b.child(CoreButton::new(format!("B{i}")));
        }
        Mikui::new()
            .expect("init mikui-console")
            .child(area_a)
            .child(area_b)
    }

    #[test]
    fn page_down_only_advances_the_focused_top_level_scroll_area() {
        let mut app = two_sibling_scroll_areas_with_25_rows_each();
        app.build_layout();
        assert_eq!(
            app.scroll_area_count, 2,
            "both sibling ScrollAreas must be detected"
        );
        let area_b_id = find_scroll_area_node_id(app.core.tree(), "B0");

        let indicators = scroll_indicators(&app);
        assert_eq!(
            indicators
                .iter()
                .map(|(page, ..)| *page)
                .collect::<Vec<_>>(),
            vec![1, 1],
            "both areas start on their own page 1"
        );
        assert_eq!(
            indicators
                .iter()
                .map(|(.., focused)| *focused)
                .collect::<Vec<_>>(),
            vec![true, false],
            "scroll focus defaults to the first top-level ScrollArea (ordinal 0), \
             matching #337's old single-area assumption"
        );

        let area_b_labels_before: Vec<String> = app
            .selectables
            .iter()
            .filter(|s| s.scroll_area() == Some(area_b_id))
            .map(|s| s.label().to_string())
            .collect();

        // PageDown with no selection change: focus is still on area 0, so
        // only its page must move — area 1's own page (and content) must
        // stay exactly where it was, the whole point of #345 over #337's
        // lockstep paging.
        app.app.scroll_page_down();
        app.build_layout();
        let indicators = scroll_indicators(&app);
        assert_eq!(
            indicators
                .iter()
                .map(|(page, ..)| *page)
                .collect::<Vec<_>>(),
            vec![2, 1],
            "PageDown must advance only the focused area's page"
        );
        let area_b_labels_after: Vec<String> = app
            .selectables
            .iter()
            .filter(|s| s.scroll_area() == Some(area_b_id))
            .map(|s| s.label().to_string())
            .collect();
        assert_eq!(
            area_b_labels_before, area_b_labels_after,
            "the non-focused sibling area's own content must not have paged at all"
        );
    }

    #[test]
    fn tab_and_shift_tab_cycle_scroll_focus_and_page_down_follows_it() {
        let mut app = two_sibling_scroll_areas_with_25_rows_each();
        app.build_layout();

        // No `build_layout()` after `focus_next_scroll_area` below —
        // `Mikui::run`'s own `KeyCode::Tab` arm doesn't call one either
        // (see its own doc comment), and the marker must still be correct:
        // this is the regression test for the exact bug report this fix
        // addresses (focus moved, but the displayed `>` marker stayed on
        // the old area until the next unrelated rebuild).
        app.app.focus_next_scroll_area(&app.scroll_area_ids);
        assert_eq!(
            scroll_indicators(&app)
                .iter()
                .map(|(.., focused)| *focused)
                .collect::<Vec<_>>(),
            vec![false, true],
            "Tab must move scroll focus to the next top-level ScrollArea, and the \
             displayed marker must reflect it immediately, with no rebuild in between"
        );

        // With focus now on area 1, PageDown must advance *its* page, not
        // area 0's (which stays parked on page 1 the whole test). This
        // *does* need `build_layout()` — unlike scroll focus, page content
        // really is cached in `self.layout`.
        app.app.scroll_page_down();
        app.build_layout();
        assert_eq!(
            scroll_indicators(&app)
                .iter()
                .map(|(page, ..)| *page)
                .collect::<Vec<_>>(),
            vec![1, 2],
            "PageDown must follow Tab's focus change onto area 1"
        );

        app.app.focus_prev_scroll_area(&app.scroll_area_ids);
        assert_eq!(
            scroll_indicators(&app)
                .iter()
                .map(|(.., focused)| *focused)
                .collect::<Vec<_>>(),
            vec![true, false],
            "Shift-Tab must move scroll focus back, immediately, with no rebuild"
        );
    }

    #[test]
    fn moving_the_selection_cursor_into_a_different_scroll_area_moves_focus_there_too() {
        // Small enough that every control fits on one page — this test is
        // about cursor-driven focus-follow, not pagination.
        let app = Mikui::new()
            .expect("init mikui-console")
            .child(mikui_core::components::ScrollArea::new().child(CoreButton::new("A")));
        let mut app =
            app.child(mikui_core::components::ScrollArea::new().child(CoreButton::new("B")));
        app.build_layout();
        assert_eq!(app.selectables.len(), 2, "one Button per ScrollArea");
        let area_a_id = find_scroll_area_node_id(app.core.tree(), "A");
        let area_b_id = find_scroll_area_node_id(app.core.tree(), "B");
        assert_eq!(
            app.app.focused_scroll_area(),
            Some(area_a_id),
            "starts on area 0's default"
        );

        // Reproduces the bug report verbatim: `Mikui::run`'s own Up/Down/
        // Left/Right arms call `sync_focused_scroll_area` but never
        // `build_layout()` afterwards (arrow-key navigation never needed
        // to rebuild `self.layout` before #345 either), so the fix must
        // hold with no rebuild between the cursor move and reading the
        // marker — not just after one, which an earlier cut of #345
        // happened to get right only by accident whenever some *other*
        // handler coincidentally rebuilt afterwards.
        app.app.set_selected_index(1);
        app.sync_focused_scroll_area();
        assert_eq!(
            app.app.focused_scroll_area(),
            Some(area_b_id),
            "moving the cursor onto area 1's own Button must move scroll focus there"
        );
        assert_eq!(
            scroll_indicators(&app)
                .iter()
                .map(|(.., focused)| *focused)
                .collect::<Vec<_>>(),
            vec![false, true],
            "the displayed '>' marker must move onto area 1 immediately, with no \
             rebuild between the cursor move and this read"
        );

        app.app.set_selected_index(0);
        app.sync_focused_scroll_area();
        assert_eq!(
            app.app.focused_scroll_area(),
            Some(area_a_id),
            "moving back onto area 0's Button must move focus back"
        );
        assert_eq!(
            scroll_indicators(&app)
                .iter()
                .map(|(.., focused)| *focused)
                .collect::<Vec<_>>(),
            vec![true, false],
            "and the marker must move back with it, still with no rebuild"
        );
    }

    /// The other half of the bug report: `Mikui::run`'s own seed sequence
    /// (`build_layout()`, then `set_selected_index(seed)` +
    /// `sync_focused_scroll_area()`, *before* entering the alt screen and
    /// rendering for the first time — see `run`'s own comment) must show
    /// the right marker on that very first render, with no second
    /// `build_layout()` call in between. Reproduced verbatim here rather
    /// than via `run()` itself, which blocks on a real terminal event loop
    /// and has no capturing seam to test against (same constraint
    /// `simple_line_styled_content`'s own tests document).
    #[test]
    fn seeding_initial_focus_into_a_non_first_scroll_area_sets_its_marker_with_no_second_rebuild() {
        let mut app = Mikui::new().expect("init mikui-console").child(
            mikui_core::components::ScrollArea::new().child(CoreButton::new("outside the menu")),
        );
        app = app.child(
            mikui_core::components::ScrollArea::new().child(
                MenuList::new()
                    .item("First")
                    .item("Second")
                    .selected_index(1),
            ),
        );
        app.build_layout();

        let seed = app
            .selectables
            .iter()
            .position(|s| matches!(s, Selectable::MenuItem(item) if item.initial))
            .expect("the MenuList's selected_index(1) item must be marked initial");
        let menu_area_id = app.selectables[seed]
            .scroll_area()
            .expect("the seeded MenuItem must be inside a ScrollArea");
        app.app.set_selected_index(seed);
        app.sync_focused_scroll_area();

        assert_eq!(
            app.app.focused_scroll_area(),
            Some(menu_area_id),
            "the seeded selection lands in area 1 (the MenuList's own ScrollArea)"
        );
        assert_eq!(
            scroll_indicators(&app)
                .iter()
                .map(|(.., focused)| *focused)
                .collect::<Vec<_>>(),
            vec![false, true],
            "the marker must already show area 1 focused on the very first render, \
             with no build_layout() call between seeding and this read"
        );
    }

    #[test]
    fn a_control_outside_every_scroll_area_leaves_scroll_focus_where_it_was() {
        let app = Mikui::new()
            .expect("init mikui-console")
            .child(mikui_core::components::ScrollArea::new().child(CoreButton::new("Inside")));
        let mut app = app.child(CoreButton::new("Outside"));
        app.build_layout();

        let outside_index = app
            .selectables
            .iter()
            .position(|s| s.label() == "Outside")
            .expect("the outside Button must be a selectable");
        assert_eq!(
            app.selectables[outside_index].scroll_area(),
            None,
            "a Button outside every ScrollArea must not be tagged with one"
        );

        let inside_area_id = find_scroll_area_node_id(app.core.tree(), "Inside");
        app.app.set_focused_scroll_area(inside_area_id);
        app.app.set_selected_index(outside_index);
        app.sync_focused_scroll_area();
        assert_eq!(
            app.app.focused_scroll_area(),
            Some(inside_area_id),
            "landing on a control outside every ScrollArea must not reset scroll \
             focus — it has nowhere sensible to reset it to"
        );
    }

    /// Review (PR #672 round 3): `push_scroll_area_lines`'s own remap
    /// `match` fell through to the catch-all `other.clone()` for these
    /// five `Line` variants — each kept the *local* `scoped_selectables`
    /// index it was built with, and nothing of theirs was ever copied
    /// into the caller's real `selectables` (the only place `Mikui`'s
    /// unified cursor, and `remap_selectable`'s own global-index
    /// bookkeeping, ever look). An `InputOtp`/`Command`/`ContextMenu`/
    /// `HoverCard`/`AlertDialog` trigger inside a `ScrollArea` was
    /// therefore both unreachable by Up/Down and a landmine: the
    /// `Line::*(i)` kept in `layout` still carried that stale local
    /// index, which `render()` would read straight back out of the
    /// *real* `selectables` — pointing at whatever unrelated entry
    /// happened to sit at `i`, or past the list's end. A plain anchor
    /// `Button` is included purely so `find_scroll_area_node_id` has a
    /// label to search for, same convention every other scroll-area
    /// test in this file already uses.
    #[test]
    fn input_otp_command_context_menu_hover_card_and_alert_dialog_remain_selectable_inside_a_scroll_area(
    ) {
        let mut app = Mikui::new().expect("init mikui-console").child(
            mikui_core::components::ScrollArea::new()
                .child(CoreButton::new("Anchor"))
                .child(mikui_core::components::InputOtp::new(4))
                .child(mikui_core::components::Command::new())
                .child(mikui_core::components::ContextMenu::new("Open menu").item("Copy"))
                .child(mikui_core::components::HoverCard::new("Hover me").content("Details"))
                .child(mikui_core::components::AlertDialog::new("Delete")),
        );
        app.build_layout();

        let area_id = find_scroll_area_node_id(app.core.tree(), "Anchor");

        let kinds: Vec<&str> = app
            .selectables
            .iter()
            .map(|s| match s {
                Selectable::Button(_) => "button",
                Selectable::InputOtp(_) => "input_otp",
                Selectable::CommandQuery(_) => "command_query",
                Selectable::ContextMenuTrigger(_) => "context_menu_trigger",
                Selectable::HoverCardTrigger(_) => "hover_card_trigger",
                Selectable::AlertDialogTrigger(_) => "alert_dialog_trigger",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                "button",
                "input_otp",
                "command_query",
                "context_menu_trigger",
                "hover_card_trigger",
                "alert_dialog_trigger",
            ],
            "all six controls must be real, ordered entries in the global \
             selection list — not silently dropped by push_scroll_area_\
             lines's own remap"
        );

        for selectable in &app.selectables {
            assert_eq!(
                selectable.scroll_area(),
                Some(area_id),
                "every control here is inside the one ScrollArea and must \
                 be tagged with it, so Page Up/Down follows whichever one \
                 is selected (review: these five Console* structs had no \
                 scroll_area field of their own at all until now)"
            );
        }

        // Every selected index must actually resolve — the layout's own
        // `Line::*(i)` indices must agree with `selectables`'s real
        // length, not just happen to not panic in this particular test's
        // own control count.
        for line in &app.layout {
            let referenced_index = match line {
                Line::Button(i)
                | Line::InputOtp(i)
                | Line::CommandQuery(i)
                | Line::ContextMenuTrigger(i)
                | Line::HoverCardTrigger(i)
                | Line::AlertDialogTrigger(i) => Some(*i),
                _ => None,
            };
            if let Some(i) = referenced_index {
                assert!(
                    i < app.selectables.len(),
                    "Line index {i} must be in bounds of the real selectables list"
                );
            }
        }
    }

    /// #582 round 4: same bug the review comment just above this test
    /// documents, for the one `Line`/`Selectable` pair that didn't exist
    /// yet when that fix landed — `push_scroll_area_lines`'s remap match
    /// falls through to the untouched `other.clone()` catch-all for any
    /// variant missing its own explicit arm, silently keeping a stale
    /// local index baked into the `Line` kept in the real `layout`.
    #[test]
    fn disclosure_trigger_remains_selectable_inside_a_scroll_area() {
        let mut app = Mikui::new().expect("init mikui-console").child(
            mikui_core::components::ScrollArea::new()
                .child(CoreButton::new("Anchor"))
                .child(
                    mikui_core::components::Collapsible::new("Section")
                        .child(mikui_core::components::Text::new("content")),
                ),
        );
        app.build_layout();

        let area_id = find_scroll_area_node_id(app.core.tree(), "Anchor");

        let trigger_index = app
            .selectables
            .iter()
            .position(|s| matches!(s, Selectable::DisclosureTrigger(_)))
            .expect("the disclosure trigger must be a real entry in the global selection list");
        assert_eq!(app.selectables[trigger_index].scroll_area(), Some(area_id));

        assert!(
            app.layout.contains(&Line::DisclosureTrigger(trigger_index)),
            "the kept Line must reference the trigger's real, remapped global index"
        );

        app.app.set_selected_index(trigger_index);
        app.handle_enter();
        assert!(
            mikui_core::components::disclosure::is_disclosure_open(
                app.core.tree(),
                match &app.selectables[trigger_index] {
                    Selectable::DisclosureTrigger(trigger) => trigger.node,
                    _ => unreachable!(),
                }
            ),
            "toggling through the remapped index must still reach the real tree node"
        );
    }

    /// Review follow-up to #345: the exact bug report, reproduced
    /// directly. 10 buttons in area A (the first, earlier `ScrollArea`),
    /// 25 in area B (the second) — at the common 80x24 fallback terminal
    /// size this gives area A 2 pages (9 then 1 button) and area B 3 (9,
    /// 9, then 7), so paging A really does change how many lines/controls
    /// it contributes to the flattened `Vec<Selectable>`.
    ///
    /// Select B0 (area B's first button), Shift-Tab to move scroll focus
    /// onto area A, then PageDown — paging A, not B. B0 never scrolled
    /// and remains fully visible throughout. Before this fix,
    /// `build_layout`'s rebuild just clamped the old *positional* index
    /// back into range, which silently pointed it at a different control
    /// several rows away (`B8`, in the reviewer's own repro) purely
    /// because area A's shrinking page shifted where area B's own segment
    /// starts in the flattened list — selection must instead still point
    /// at B0, by identity, since B0 itself is unaffected.
    #[test]
    fn paging_a_different_earlier_scroll_area_does_not_move_the_selection_off_the_actually_selected_control(
    ) {
        let mut app = two_sibling_scroll_areas_with_10_and_25_buttons();
        app.build_layout();

        let area_a_id = find_scroll_area_node_id(app.core.tree(), "A0");
        let b0_index = app
            .selectables
            .iter()
            .position(|s| s.label() == "B0")
            .expect("B0 must be a selectable on area B's first page");
        let area_b_id = app.selectables[b0_index]
            .scroll_area()
            .expect("B0 must be inside a ScrollArea");
        app.app.set_selected_index(b0_index);
        app.sync_focused_scroll_area();
        assert_eq!(
            app.app.focused_scroll_area(),
            Some(area_b_id),
            "selecting a B control must move scroll focus onto area B"
        );

        // Shift-Tab back onto area A — scroll focus only, must not itself
        // move the selection cursor (see `run`'s own Tab/BackTab arms).
        app.app.focus_prev_scroll_area(&app.scroll_area_ids);
        assert_eq!(app.app.focused_scroll_area(), Some(area_a_id));
        assert_eq!(
            app.selectables[app.app.selected_index()].label(),
            "B0",
            "Shift-Tab changes scroll focus only — the selection cursor must stay on B0"
        );

        // PageDown now pages area A (the focused one, not B) — this is
        // what actually changes area A's own contribution to the
        // flattened list and exercises the bug.
        app.app.scroll_page_down();
        app.build_layout();

        assert_eq!(
            app.selectables[app.app.selected_index()].label(),
            "B0",
            "B0 is still fully visible — area B never paged — so the selection \
             must still point at it, not silently jump to a different control \
             several rows away just because area A's own page (and thus its \
             contribution to the flattened selectables list) changed size"
        );
    }

    /// Review follow-up to #345, round 3. The same-area fallback above
    /// only has a previously-selected `SelectableId` to fall back *from*
    /// — when the selected control pages *itself* out of view,
    /// `build_layout` used to fall straight through to a plain
    /// positional clamp, which has no notion of *which* area the old
    /// index pointed into. Reproduced directly: 10 buttons in area A, 25
    /// in area B, selecting A8 (area A's own last button on its first
    /// page) and then PageDown on area A itself (not B) used to silently
    /// move the selection into area B entirely (`B7` in the reviewer's
    /// own repro), even though area A still has a perfectly good visible
    /// control (`A9`) to land on instead. The fix: when the exact control
    /// is gone, prefer any visible control still inside the *same*
    /// `ScrollArea` over falling through to a plain clamp.
    #[test]
    fn paging_the_selected_controls_own_area_lands_on_a_replacement_within_that_same_area() {
        let mut app = two_sibling_scroll_areas_with_10_and_25_buttons();
        app.build_layout();

        let a8_index = app
            .selectables
            .iter()
            .position(|s| s.label() == "A8")
            .expect("A8 must be a selectable on area A's first page");
        let area_a_id = app.selectables[a8_index]
            .scroll_area()
            .expect("A8 must be inside a ScrollArea");
        app.app.set_selected_index(a8_index);
        app.sync_focused_scroll_area();
        assert_eq!(
            app.app.focused_scroll_area(),
            Some(area_a_id),
            "selecting an A control must move scroll focus onto area A"
        );

        // PageDown pages area A itself (the focused one) — A8 scrolls
        // out of view; only A9 remains visible on area A's new (and
        // last) page.
        app.app.scroll_page_down();
        app.build_layout();

        let selected = &app.selectables[app.app.selected_index()];
        assert_eq!(
            selected.scroll_area(),
            Some(area_a_id),
            "the selection must land on a control still inside area A, not \
             silently jump into a different, unrelated area"
        );
        assert_eq!(
            selected.label(),
            "A9",
            "A9 is the only control left visible on area A's new page"
        );
    }

    fn three_sibling_scroll_areas_with_10_buttons_each() -> Mikui {
        let mut area_a = mikui_core::components::ScrollArea::new();
        let mut area_b = mikui_core::components::ScrollArea::new();
        let mut area_c = mikui_core::components::ScrollArea::new();
        for i in 0..10 {
            area_a = area_a.child(CoreButton::new(format!("A{i}")));
            area_b = area_b.child(CoreButton::new(format!("B{i}")));
            area_c = area_c.child(CoreButton::new(format!("C{i}")));
        }
        Mikui::new()
            .expect("init mikui-console")
            .child(area_a)
            .child(area_b)
            .child(area_c)
    }

    /// Review follow-up to #345, round 3. Per-area scroll state
    /// (`ConsoleApp::scroll_pages`/`focused_scroll_area`) used to be
    /// tracked by ordinal tree-walk position rather than by each area's
    /// own identity — the same class of bug `SelectableId` fixed for
    /// control selection, just on the scroll-focus side. Reproduced
    /// directly: three sibling `ScrollArea`s A/B/C, focus B and advance
    /// it to its own page 2, then remove area A from the tree entirely.
    /// Under the ordinal-indexed bug, B's page silently reset to 1 (it
    /// inherited area A's old, untouched slot 0) while C silently
    /// inherited B's old page-2-and-focus state (it now occupied B's old
    /// ordinal slot 1) — neither area's own state had anything to do
    /// with the one it ended up reading back. Keying by each area's own
    /// `NodeId` means removing an unrelated sibling must not touch
    /// either B's or C's own independently-tracked state at all.
    #[test]
    fn removing_a_sibling_scroll_area_preserves_every_other_areas_own_page_and_focus() {
        let mut app = three_sibling_scroll_areas_with_10_buttons_each();
        app.build_layout();
        assert_eq!(app.scroll_area_count, 3);

        let area_b_id = find_scroll_area_node_id(app.core.tree(), "B0");
        let area_c_id = find_scroll_area_node_id(app.core.tree(), "C0");

        app.app.set_focused_scroll_area(area_b_id);
        app.app.scroll_page_down();
        app.build_layout();
        assert_eq!(
            app.app
                .scroll_pages()
                .iter()
                .find(|(id, _)| *id == area_b_id),
            Some(&(area_b_id, 1)),
            "area B must have advanced to its own page 2 (0-indexed page 1)"
        );

        // Remove area A entirely — a sibling wholly unrelated to B or C.
        let area_a_id = find_scroll_area_node_id(app.core.tree(), "A0");
        app.core
            .tree_mut()
            .remove_node(area_a_id)
            .expect("area A must exist in the tree to be removed");
        app.build_layout();

        assert_eq!(
            app.app.focused_scroll_area(),
            Some(area_b_id),
            "scroll focus must stay on area B — it was never removed, so \
             removing an unrelated sibling must not move focus off it"
        );
        let b_page = app
            .layout
            .iter()
            .filter_map(|l| match l {
                Line::ScrollIndicator { page, area, .. } if *area == area_b_id => Some(*page),
                Line::Dimmed(inner) => match inner.as_ref() {
                    Line::ScrollIndicator { page, area, .. } if *area == area_b_id => Some(*page),
                    _ => None,
                },
                _ => None,
            })
            .next();
        assert_eq!(
            b_page,
            Some(2),
            "area B must still show its own page 2, not reset to page 1 just \
             because an unrelated sibling was removed"
        );

        let c_page = app
            .layout
            .iter()
            .filter_map(|l| match l {
                Line::ScrollIndicator { page, area, .. } if *area == area_c_id => Some(*page),
                Line::Dimmed(inner) => match inner.as_ref() {
                    Line::ScrollIndicator { page, area, .. } if *area == area_c_id => Some(*page),
                    _ => None,
                },
                _ => None,
            })
            .next();
        assert_eq!(
            c_page,
            Some(1),
            "area C was never touched and must still show its own page 1, \
             not inherit area B's advanced page or focus"
        );
    }

    /// Review follow-up to #345, round 3, covering the same NodeId-keyed
    /// fix as the removal test above, but for a sibling *reordering*
    /// (`AppTree::reorder_children`) rather than a removal — the clearer
    /// way to show state survives any ordinal shift, not just the
    /// shrinking-count case removal exercises. Three sibling
    /// `ScrollArea`s A/B/C, focus B and advance it to its own page 2,
    /// then reorder root's children from `[A, B, C]` to `[C, A, B]` —
    /// B's own ordinal position moves from 1 to 2, with neither its
    /// content nor its `NodeId` touched at all. Under the ordinal-indexed
    /// bug this would have reassigned B's tracked page/focus to whichever
    /// area now occupies slot 1 (A); keying by `NodeId` means a pure
    /// position change carries no state with it.
    #[test]
    fn reordering_sibling_scroll_areas_preserves_each_areas_own_page_and_focus() {
        let mut app = three_sibling_scroll_areas_with_10_buttons_each();
        app.build_layout();

        let area_a_id = find_scroll_area_node_id(app.core.tree(), "A0");
        let area_b_id = find_scroll_area_node_id(app.core.tree(), "B0");
        let area_c_id = find_scroll_area_node_id(app.core.tree(), "C0");

        app.app.set_focused_scroll_area(area_b_id);
        app.app.scroll_page_down();
        app.build_layout();
        assert_eq!(
            app.app
                .scroll_pages()
                .iter()
                .find(|(id, _)| *id == area_b_id),
            Some(&(area_b_id, 1)),
            "area B must have advanced to its own page 2 (0-indexed page 1)"
        );

        let root = app.core.tree().root();
        let reordered = app
            .core
            .tree_mut()
            .reorder_children(root, &[area_c_id, area_a_id, area_b_id]);
        assert!(
            reordered,
            "reorder_children must accept a permutation of root's own children"
        );
        app.build_layout();

        assert_eq!(
            app.app.focused_scroll_area(),
            Some(area_b_id),
            "scroll focus must stay on area B across a pure reorder — its \
             NodeId never changed, only its position among its siblings"
        );
        assert_eq!(
            app.app
                .scroll_pages()
                .iter()
                .find(|(id, _)| *id == area_b_id),
            Some(&(area_b_id, 1)),
            "area B must still show its own advanced page after the reorder"
        );
        assert_eq!(
            app.app
                .scroll_pages()
                .iter()
                .find(|(id, _)| *id == area_a_id)
                .map(|(_, page)| *page),
            None,
            "area A was never focused or paged and must have no tracked \
             page at all — it must not have inherited B's advanced page \
             just because B moved into its old ordinal slot"
        );
    }

    /// Depth-first search of `tree` for a `Button` node with this exact
    /// `label`, returning its `NodeId` — a test-only way to reach a node
    /// the test never captured an id for at construction time (the
    /// `mikui_core::components` builder API hands back the modified
    /// parent, not each child's own id).
    fn find_button_node_id(tree: &mikui_runtime::AppTree, label: &str) -> mikui_runtime::NodeId {
        fn walk(
            tree: &mikui_runtime::AppTree,
            id: mikui_runtime::NodeId,
            label: &str,
        ) -> Option<mikui_runtime::NodeId> {
            let node = tree.get(id)?;
            if let mikui_runtime::NodeKind::Button(b) = &node.kind {
                if b.label == label {
                    return Some(id);
                }
            }
            node.children
                .iter()
                .find_map(|&child| walk(tree, child, label))
        }
        walk(tree, tree.root(), label)
            .unwrap_or_else(|| panic!("no Button labeled {label:?} found in the tree"))
    }

    /// Depth-first search of `tree` for the `ScrollArea` node that
    /// contains a `Button` labeled `button_label` anywhere in its
    /// subtree, returning that `ScrollArea`'s own `NodeId` — the
    /// test-only equivalent of [`find_button_node_id`] for identifying a
    /// *ScrollArea* rather than a control inside one, needed now that
    /// `Selectable::scroll_area`/`ConsoleApp::focused_scroll_area` carry
    /// a real `NodeId` rather than an ordinal a test could just spell as
    /// a literal `0`/`1`.
    fn find_scroll_area_node_id(
        tree: &mikui_runtime::AppTree,
        button_label: &str,
    ) -> mikui_runtime::NodeId {
        fn contains_label(
            tree: &mikui_runtime::AppTree,
            id: mikui_runtime::NodeId,
            label: &str,
        ) -> bool {
            let Some(node) = tree.get(id) else {
                return false;
            };
            if let mikui_runtime::NodeKind::Button(b) = &node.kind {
                if b.label == label {
                    return true;
                }
            }
            node.children
                .iter()
                .any(|&child| contains_label(tree, child, label))
        }
        fn walk(
            tree: &mikui_runtime::AppTree,
            id: mikui_runtime::NodeId,
            label: &str,
        ) -> Option<mikui_runtime::NodeId> {
            let node = tree.get(id)?;
            if matches!(node.kind, mikui_runtime::NodeKind::ScrollArea(_))
                && contains_label(tree, id, label)
            {
                return Some(id);
            }
            node.children
                .iter()
                .find_map(|&child| walk(tree, child, label))
        }
        walk(tree, tree.root(), button_label).unwrap_or_else(|| {
            panic!("no ScrollArea containing a Button labeled {button_label:?} found")
        })
    }

    /// Review follow-up to #345, round 2. The first fix for the cross-area
    /// paging bug above replaced the raw positional index with a
    /// *recomputed traversal ordinal* (`stable_order`, since replaced by
    /// `SelectableId`'s persistent `NodeId`) — which drifted too, just
    /// under a different trigger: reassigning that ordinal to every
    /// control from a single running counter means removing *any*
    /// control anywhere in the tree, even one on a hidden page of a
    /// completely different area that was never visible, shifts every
    /// later control's ordinal. Same root cause as the paging bug
    /// (identity recomputed from the current tree/layout shape) hit a
    /// different way, not a new one.
    ///
    /// Reproduced directly: two sibling `ScrollArea`s of 25 buttons each,
    /// select B1, then remove A24 — hidden, off area A's own current
    /// page — from the tree entirely (as a host's own callback mutating
    /// the tree in response to some action might). Area B's own visible
    /// list never changed at all, so the selection must still point at
    /// B1.
    #[test]
    fn removing_a_hidden_button_in_a_different_scroll_area_does_not_move_the_selection() {
        let mut app = two_sibling_scroll_areas_with_25_rows_each();
        app.build_layout();

        let b1_index = app
            .selectables
            .iter()
            .position(|s| s.label() == "B1")
            .expect("B1 must be a selectable on area B's first page");
        app.app.set_selected_index(b1_index);

        let a24 = find_button_node_id(app.core.tree(), "A24");
        app.core
            .tree_mut()
            .remove_node(a24)
            .expect("A24 must exist in the tree to be removed");
        app.build_layout();

        assert_eq!(
            app.selectables[app.app.selected_index()].label(),
            "B1",
            "removing an unrelated, hidden button in a different ScrollArea \
             must not move the selection off B1 — area B's own visible list \
             never changed at all"
        );
    }

    /// Round-3 review regression: `handle_resize`'s rebuild can shift
    /// *which* field occupies `selected_index` (a different page budget
    /// can leave the same index pointing at a different row), even though
    /// `clamp_selected_index` (round 2) already guarantees that index
    /// stays in-bounds. If `editing` survived a resize, a later keystroke
    /// would silently edit whatever field now sits there instead of the
    /// one the user was actually editing before the resize. Reproduces
    /// the reviewer's own scenario: many `TextField`s in a `ScrollArea`,
    /// editing the last control on a page, then a resize.
    #[test]
    fn resizing_mid_edit_exits_edit_mode_so_a_later_keystroke_cant_land_on_a_different_field() {
        let mut app = Mikui::new().expect("init mikui-console");
        let mut area = mikui_core::components::ScrollArea::new();
        for i in 0..40 {
            area = area.child(mikui_core::components::TextField::new(format!("field-{i}")));
        }
        app = app.child(area);
        app.build_layout();

        // Land on, and start "editing" (Enter's own effect in `run()`),
        // the last control on the first page — the row most exposed to a
        // page-boundary shift.
        let first_page_len = app.selectables.len();
        assert!(
            first_page_len < 40,
            "40 one-line TextFields must not all fit on one ~20-line page"
        );
        app.app.set_selected_index(first_page_len - 1);
        app.editing = true;

        // A resize that changes the page budget (#337 round 2's probe/
        // budget logic) — the reviewer's repro used a 24 -> 25 row change.
        app.handle_resize((100, 25));

        assert!(
            !app.editing,
            "a resize must exit typed-input edit mode, regardless of \
             whether the field at the old index is still the same one — \
             otherwise a later keystroke could silently edit a different \
             field than the one being edited before the resize"
        );
    }

    /// #267: `Line::Dimmed` must chain `Attribute::Dim` onto whatever
    /// styling the wrapped line would otherwise get, on top of (not instead
    /// of) that styling — a dimmed heading is still bold, just also dim.
    #[test]
    fn dimmed_line_adds_the_dim_attribute_on_top_of_the_inner_styling() {
        use crossterm::style::Attribute;

        let plain = simple_line_styled_content(&Line::Heading("hp: 100".into()))
            .expect("Heading has styled content");
        assert!(!plain.style().attributes.has(Attribute::Dim));
        assert!(plain.style().attributes.has(Attribute::Bold));

        let dimmed = simple_line_styled_content(&Line::Heading("hp: 100".into()))
            .expect("Heading has styled content")
            .dim();
        assert!(dimmed.style().attributes.has(Attribute::Dim));
        assert!(
            dimmed.style().attributes.has(Attribute::Bold),
            "dimming must not drop the inner line's own styling"
        );
    }

    /// The interactive, `Selectable`-indexed variants, plus
    /// `Line::ScrollIndicator` (#345), have no position-independent styled
    /// content to hand back — `render()`'s own `Line::Dimmed` arm relies on
    /// exactly this to know it can never receive one of these nested inside
    /// a `Line::Dimmed` in practice (`walk_children` never wraps one; the
    /// `Selectable`-indexed ones dim through their own struct's
    /// `dimmed` field and `dim_if` instead — see
    /// [`crate::components::ConsoleButton::dimmed`]'s doc — and
    /// `ScrollIndicator` gets its own matching special case in that arm,
    /// see `render`'s own doc comment there).
    #[test]
    fn simple_line_styled_content_has_no_answer_for_interactive_or_spacer_lines() {
        assert!(simple_line_styled_content(&Line::Spacer).is_none());
        assert!(simple_line_styled_content(&Line::Button(0)).is_none());
        assert!(simple_line_styled_content(&Line::MenuListItem(0)).is_none());
        assert!(simple_line_styled_content(&Line::TextField(0)).is_none());
        assert!(simple_line_styled_content(&Line::Toggle(0)).is_none());
        assert!(simple_line_styled_content(&Line::Checkbox(0)).is_none());
        assert!(simple_line_styled_content(&Line::Slider(0)).is_none());
        assert!(simple_line_styled_content(&Line::SegmentedSelect(0)).is_none());
        assert!(simple_line_styled_content(&Line::RadioGroup(0)).is_none());
        assert!(simple_line_styled_content(&Line::ScrollIndicator {
            page: 1,
            total_pages: 1,
            area: mikui_runtime::NodeId::from_raw(0, 0),
        })
        .is_none());
        assert!(simple_line_styled_content(&Line::Dimmed(Box::new(Line::Spacer))).is_none());
    }

    /// #345: the leading marker is the only thing `focused` changes — same
    /// no-color-terminal-legible convention as `Line::MenuListItem`'s own
    /// "> "/"  " cue.
    #[test]
    fn scroll_indicator_styled_content_shows_a_marker_only_when_focused() {
        let focused = scroll_indicator_styled_content(2, 5, true);
        assert_eq!(focused.content(), "> [2/5]");

        let not_focused = scroll_indicator_styled_content(2, 5, false);
        assert_eq!(not_focused.content(), "  [2/5]");
    }

    // ---- review follow-up to #345: footer must stay width-aware ----

    /// The exact bug report, reproduced directly: two top-level
    /// `ScrollArea`s active (so `"Tab: Switch area"` is a candidate hint)
    /// on an 80-column terminal, the common default `ConsoleRenderer::size`
    /// itself falls back to. Before this fix, splicing the hint in
    /// unconditionally grew the line to 96 columns — wider than the
    /// terminal — which wraps onto a second row and, printed on the bottom
    /// row every redraw, scrolls the whole screen up by one line each
    /// time. The fixed line must never exceed the terminal's width.
    #[test]
    fn footer_instructions_at_80_columns_with_the_switch_area_hint_present_never_overflows() {
        // editing=false, selected_is_textarea=false, has_selectables=true,
        // selected_is_adjustable=false, has_scroll_area=true,
        // scroll_area_count=2, width=80.
        let instructions = footer_instructions(false, false, true, false, true, 2, 80);
        assert!(
            instructions.chars().count() < 80,
            "footer line {:?} ({} columns) must fit an 80-column terminal, \
             with room to spare so it never touches the last column either",
            instructions,
            instructions.chars().count()
        );
    }

    /// The hint is only ever omitted because it doesn't fit — on a wide
    /// enough terminal it must still show up, so a user who actually has
    /// the screen real estate for it isn't silently denied the feature.
    #[test]
    fn footer_instructions_includes_the_switch_area_hint_when_it_fits() {
        let instructions = footer_instructions(false, false, true, false, true, 2, 120);
        assert!(
            instructions.contains("Tab: Switch area"),
            "a 120-column terminal has ample room for the hint: {instructions:?}"
        );
        assert!(instructions.chars().count() < 120);
    }

    /// A single `ScrollArea` (or none at all) never needed this hint even
    /// before #345's own per-area focus concept existed — Tab has nothing
    /// to cycle between — so width pressure is irrelevant here; the hint
    /// must stay absent regardless of how wide the terminal is.
    #[test]
    fn footer_instructions_omits_the_switch_area_hint_with_at_most_one_scroll_area() {
        let instructions = footer_instructions(false, false, true, false, true, 1, 200);
        assert!(!instructions.contains("Tab: Switch area"));

        let instructions_none = footer_instructions(false, false, true, false, false, 0, 200);
        assert!(!instructions_none.contains("Tab: Switch area"));
    }

    /// Last-resort safety net: even if the base hints alone (navigation,
    /// scrolling, quit — none of them optional) somehow don't fit a given
    /// width, the line must still never exceed it, rather than this
    /// function silently trusting its own base case the way the review's
    /// bug trusted `"Tab: Switch area"` always fitting.
    #[test]
    fn footer_instructions_hard_truncates_rather_than_ever_exceeding_width() {
        let instructions = footer_instructions(false, false, true, true, true, 2, 10);
        assert!(
            instructions.chars().count() <= 9,
            "{instructions:?} must fit within width 10, one column of margin included"
        );
    }

    /// `editing` mode's own short hint is a fixed string today, well under
    /// any real terminal width — this just pins that the width-aware path
    /// doesn't accidentally touch it.
    #[test]
    fn footer_instructions_editing_hint_is_unaffected_by_width() {
        assert_eq!(
            footer_instructions(true, false, true, false, true, 2, 80),
            "Type to edit | Enter/Esc: Done editing"
        );
    }

    /// #581 review: a selected `Textarea` row's own edit-mode hint says
    /// "Enter: Newline" rather than folding Enter into the same "done
    /// editing" key as every other editable row — see
    /// `selected_is_textarea`'s own doc for why.
    #[test]
    fn footer_instructions_editing_hint_names_newline_for_a_selected_textarea() {
        assert_eq!(
            footer_instructions(true, true, true, false, true, 2, 80),
            "Type to edit | Enter: Newline | Esc: Done editing"
        );
    }

    /// #267 review follow-up: `render()`'s `Line::Dimmed(inner)` arm calls
    /// `simple_line_styled_content(inner)` — passing the *unwrapped* inner
    /// line, exactly like this test does — then chains `.dim()` onto
    /// whatever comes back. For `inner = Line::Badge { .. }` that used to
    /// return `None`, which made `render()`'s `if let Some(styled)` skip
    /// *both* the print and the `current_row` advance for that line — the
    /// badge didn't just render undimmed, it vanished entirely and shifted
    /// every line below it up by one row. Checked at this level (not
    /// `render()`'s own, which writes straight to `stdout` via
    /// `ConsoleRenderer` with no capturing seam to test against) since
    /// this is the exact call `render()`'s `Line::Dimmed` arm makes.
    #[test]
    fn a_dimmed_badge_still_has_styled_content_so_render_does_not_skip_its_row() {
        use crossterm::style::Attribute;

        let badge = Line::Badge {
            label: "v1.0".to_string(),
            variant: ConsoleBadgeVariant::Default,
        };
        let styled = simple_line_styled_content(&badge)
            .expect("a badge must have styled content, or render()'s Line::Dimmed arm would skip both printing it and advancing current_row");
        assert!(!styled.style().attributes.has(Attribute::Dim));

        let dimmed = simple_line_styled_content(&badge)
            .expect("same content, about to be dimmed")
            .dim();
        assert!(
            dimmed.style().attributes.has(Attribute::Dim),
            "render()'s Line::Dimmed arm chains .dim() onto this exact result"
        );
    }

    /// End-to-end repro of the review's own report: a `Badge` nested under
    /// a faded ancestor must come back from `walk_tree` as a
    /// `Line::Dimmed(Line::Badge)` that `simple_line_styled_content` can
    /// still style — proving the whole pipeline `render()` actually walks
    /// (`walk_tree` wraps, then `render()` styles) works end to end, not
    /// just the wrapping half `walk_tree_dims_every_supported_node_kind_
    /// under_a_faded_root` above already covered.
    #[test]
    fn a_badge_under_a_faded_ancestor_renders_dimmed_instead_of_vanishing() {
        use mikui_core::components::Badge;

        let mut core =
            mikui_core::components::Mikui::new().child(View::new().child(Badge::new("v1.0")));
        let root_id = core.tree().root();
        let view_id = core.tree().get(root_id).expect("root").children[0];
        assert!(core.tree_mut().set_opacity(view_id, 0.25));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        // #274 review round 7: exercises the preserved four-argument
        // `walk_tree` entry point directly — this tree renders no
        // `Table`, so it has no `term_width` to give at all.
        crate::components::walk_tree(
            core.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let inner = layout
            .iter()
            .find_map(|line| match line {
                Line::Dimmed(inner) if matches!(inner.as_ref(), Line::Badge { .. }) => {
                    Some(inner.as_ref())
                }
                _ => None,
            })
            .expect("the badge under the faded View must be wrapped in Line::Dimmed");
        assert!(
            simple_line_styled_content(inner).is_some(),
            "the dimmed badge's inner line must still have styled content — this is \
             exactly what render()'s Line::Dimmed arm calls before chaining .dim() — \
             or render() would skip both printing it and advancing current_row, \
             making it vanish and shifting every subsequent line upward"
        );
    }
}
