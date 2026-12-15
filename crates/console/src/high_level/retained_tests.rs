use super::*;
mod checkbox;
mod combobox;
mod insertion;
mod layout;
mod removal;
mod resizable;
mod toast;
mod views;
use mikui_core::components::{Button, ScrollArea, Text, TextField, Toggle};
use std::{
    cell::Cell,
    io::{self, Write},
    rc::Rc,
};

#[derive(Default)]
struct Sink {
    bytes: Vec<u8>,
    flushes: usize,
    fail_write: Rc<Cell<bool>>,
    fail_flush: Rc<Cell<bool>>,
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.fail_write.replace(false) {
            // Leave a partial ANSI command on the terminal before failure.
            self.bytes.extend_from_slice(&bytes[..bytes.len().min(3)]);
            return Err(io::Error::other("partial write"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        if self.fail_flush.get() {
            Err(io::Error::other("flush"))
        } else {
            Ok(())
        }
    }
}

fn patch(output: &RetainedPresenter<Sink>, start: usize) -> String {
    String::from_utf8(output.get_ref().bytes[start..].to_vec()).unwrap()
}

fn frame(app: &Mikui, size: (u16, u16)) -> StyledFrame {
    let mut frame = StyledFrame::new(size);
    app.render_content(true, size, &mut frame).unwrap();
    frame
}

fn retained_app() -> io::Result<Mikui> {
    let mut app = Mikui::new()?;
    app.retained_layout = Some(RetainedLayout::default());
    Ok(app)
}

#[test]
fn retained_action_update_reuses_siblings_and_unchanged_frame_writes_and_flushes_nothing() {
    let mut app = retained_app()
        .unwrap()
        .child(Toggle::new().label("switch"))
        .child(Text::new("stationary"));
    app.handle_resize((80, 24));
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, (80, 24)).unwrap();
    let start = output.get_ref().bytes.len();
    let flushes = output.get_ref().flushes;
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 0);
    assert_eq!(output.get_ref().bytes.len(), start);
    assert_eq!(output.get_ref().flushes, flushes);

    let identity = app.selectables[0].id();
    app.activate_selected(); // The real Enter/Space tree mutation + rebuild route.
    assert_eq!(app.selectables[0].id(), identity);
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 1);
    let update = patch(&output, start);
    assert!(update.contains("switch"));
    assert!(!update.contains("stationary") && !update.contains("\x1b[2J"));
    assert!(!update.contains("Quit"));
}

#[test]
fn retained_reorder_and_selection_changes_keep_runtime_identity_and_stationary_output() {
    let mut app = retained_app()
        .unwrap()
        .child(Button::new("first"))
        .child(Button::new("selected"))
        .child(Button::new("stationary"));
    app.handle_resize((80, 24));
    app.app.set_selected_index(1);
    let selected = app.selectables[1].id();
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, (80, 24)).unwrap();
    let start = output.get_ref().bytes.len();
    let root = app.core.tree().root();
    let children = app.core.tree().get(root).unwrap().children.clone();
    assert!(app
        .core
        .tree_mut()
        .reorder_children(root, &[children[1], children[0], children[2]]));
    app.build_layout();
    assert_eq!(app.selectables[app.app.selected_index()].id(), selected);
    assert_eq!(app.app.selected_index(), 0);
    let projected = frame(&app, (80, 24));
    assert_eq!(
        projected.rows[2][1].style().background_color,
        Some(Color::Blue)
    );
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 2);
    assert!(!patch(&output, start).contains("stationary"));
    let start = output.get_ref().bytes.len();
    app.app.select_next(app.selectables.len());
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 2);
    assert!(!patch(&output, start).contains("stationary"));
}

#[test]
fn retained_partial_write_and_flush_errors_retry_identical_or_acknowledged_frame_in_full() {
    for flush in [false, true] {
        let mut app = retained_app().unwrap().child(Toggle::new().label("switch"));
        app.handle_resize((80, 24));
        let sink = Sink::default();
        let fail_write = sink.fail_write.clone();
        let fail_flush = sink.fail_flush.clone();
        let mut output = RetainedPresenter::new(sink);
        app.render_retained(&mut output, (80, 24)).unwrap();
        app.activate_selected();
        fail_write.set(!flush);
        fail_flush.set(flush);
        assert!(app.render_retained(&mut output, (80, 24)).is_err());
        fail_flush.set(false);
        let start = output.get_ref().bytes.len();
        app.render_retained(&mut output, (80, 24)).unwrap();
        assert!(patch(&output, start).contains("\x1b[2J"));
        app.activate_selected();
        fail_write.set(true);
        assert!(app.render_retained(&mut output, (80, 24)).is_err());
        app.activate_selected(); // Retry the last acknowledged frame instead.
        let start = output.get_ref().bytes.len();
        app.render_retained(&mut output, (80, 24)).unwrap();
        assert!(patch(&output, start).contains("\x1b[2J"));
    }
}

#[test]
fn retained_resize_rebuilds_page_budget_exits_editing_and_invalidates_output() {
    let mut area = ScrollArea::new();
    for _ in 0..40 {
        area = area.child(TextField::new("field"));
    }
    let mut app = retained_app().unwrap().child(area);
    app.handle_resize((80, 24));
    let old_count = app.selectables.len();
    app.editing = true;
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, (80, 24)).unwrap();
    for size in [(32, 12), (80, 24), (1, 1), (0, 0), (80, 24)] {
        let start = output.get_ref().bytes.len();
        app.handle_resize(size);
        assert!(!app.editing);
        if size == (32, 12) {
            assert!(app.selectables.len() < old_count);
        }
        app.render_retained(&mut output, size).unwrap();
        if size == (0, 0) {
            assert_eq!(output.get_ref().bytes.len(), start);
        } else {
            assert!(patch(&output, start).contains("\x1b[2J"));
        }
    }
}

#[test]
fn retained_projection_keeps_margins_empty_rows_footer_and_multistyle_editing() {
    use crossterm::style::Attribute;
    let mut app = retained_app().unwrap().child(TextField::new("aé界"));
    app.handle_resize((80, 24));
    app.handle_enter();
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    let rows = frame(&app, (80, 24)).rows;
    assert!(rows[0].is_empty() && rows[1].is_empty());
    assert_eq!(rows[2][0].content(), "    ");
    assert_eq!(rows[2][2].content(), "é界");
    assert!(rows[2][2].style().attributes.has(Attribute::Reverse));
    assert!(!rows[2][3].style().attributes.has(Attribute::Reverse));
    assert!(rows[3].is_empty() && rows[4].is_empty());
    assert!(rows[5]
        .iter()
        .any(|span| span.content().contains("Type to edit")));
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, (80, 24)).unwrap();
    let start = output.get_ref().bytes.len();
    app.stop_editing();
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 2);
    assert!(patch(&output, start).contains("é界"));
}

#[test]
fn retained_scroll_focus_and_same_area_selection_fallback_remain_live() {
    let mut a = ScrollArea::new();
    let mut b = ScrollArea::new();
    for i in 0..25 {
        a = a.child(Button::new(format!("A{i}")));
        b = b.child(Button::new(format!("B{i}")));
    }
    let mut app = retained_app().unwrap().child(a).child(b);
    app.handle_resize((120, 24));
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, (120, 24)).unwrap();
    let start = output.get_ref().bytes.len();
    app.app.focus_next_scroll_area(&app.scroll_area_ids);
    assert_eq!(app.render_retained(&mut output, (120, 24)).unwrap(), 2);
    assert!(!patch(&output, start).contains("\x1b[2J"));
    let area = app.app.focused_scroll_area().unwrap();
    app.app.set_selected_index(
        app.selectables
            .iter()
            .position(|s| s.scroll_area() == Some(area))
            .unwrap(),
    );
    app.app.scroll_page_down();
    app.build_layout();
    assert_eq!(
        app.selectables[app.app.selected_index()].scroll_area(),
        Some(area)
    );
    app.render_retained(&mut output, (120, 24)).unwrap();
}

#[test]
fn retained_menu_and_command_highlights_patch_only_the_changed_rows() {
    use mikui_core::components::{Command, MenuList};
    for command in [false, true] {
        let app = retained_app().unwrap();
        let mut app = if command {
            app.child(Command::new().item("Apple").item("Banana"))
        } else {
            app.child(MenuList::new().item("Apple").item("Banana"))
        }
        .child(Text::new("stationary"));
        app.handle_resize((80, 24));
        if command {
            app.handle_enter();
        }
        let mut output = RetainedPresenter::new(Sink::default());
        app.render_retained(&mut output, (80, 24)).unwrap();
        let start = output.get_ref().bytes.len();
        if command {
            app.move_command_highlight(1);
        } else {
            app.app.select_next(app.selectables.len());
        }
        assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 2);
        let update = patch(&output, start);
        assert!(update.contains("Apple") && update.contains("Banana"));
        assert!(!update.contains("stationary") && !update.contains("\x1b[2J"));
    }
}

#[test]
fn input_group_keeps_selection_spans_and_tabs_across_enabled_controls() {
    use crossterm::style::Attribute;
    use mikui_core::components::{InputGroup, InputGroupAlign::*, Textarea};

    let calls = Rc::new(Cell::new(0));
    let presses = calls.clone();
    let mut app = retained_app()
        .unwrap()
        .child(
            InputGroup::new(TextField::new("aé"))
                .addon(InlineStart, "@")
                .addon(InlineEnd, ".dev")
                .action(
                    InlineEnd,
                    Button::new("Skip").disabled(true).on_press(|| panic!()),
                )
                .action(
                    InlineEnd,
                    Button::new("Check").on_press(move || presses.set(presses.get() + 1)),
                ),
        )
        .child(
            InputGroup::textarea(Textarea::new("").placeholder("Message"))
                .addon(BlockStart, "Draft")
                .addon(BlockEnd, "Plain text"),
        )
        .child(InputGroup::new(TextField::new("locked")).disabled(true));
    app.handle_resize((80, 24));
    assert_eq!(app.selectables.len(), 5);
    app.handle_enter();
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    let rows = frame(&app, (80, 24)).rows;
    assert_eq!(rows[2][1].content(), "@");
    assert_eq!(rows[2][3].content(), "é");
    assert!(rows[2][3].style().attributes.has(Attribute::Reverse));
    assert_eq!(rows[2].last().unwrap().content(), ".dev");
    assert!(app.tab_input_group(false));
    assert!(!app.editing);
    assert_eq!(app.app.selected_index(), 2);
    app.handle_enter();
    assert_eq!(calls.get(), 1);
    assert!(app.tab_input_group(false));
    app.handle_enter();
    app.apply_textarea_editing_key(KeyCode::Char('A'));
    app.apply_textarea_editing_key(KeyCode::Enter);
    app.apply_textarea_editing_key(KeyCode::Char('B'));
    assert_eq!(app.selectables[3].label(), "A\nB");
    assert!(app.tab_input_group(false));
    assert_eq!(app.app.selected_index(), 0);
    assert!(app.tab_input_group(true));
    assert_eq!(app.app.selected_index(), 3);
    let mut output = RetainedPresenter::new(Sink::default());
    app.render_retained(&mut output, (80, 24)).unwrap();
    assert_eq!(app.render_retained(&mut output, (80, 24)).unwrap(), 0);
}

#[test]
fn input_group_scrolls_by_cells_and_preserves_selection_and_value() {
    use crossterm::style::Attribute;
    use mikui_core::components::{InputGroup, InputGroupAlign::*};

    let value = "abcdefghijklmnopqrstuv界e\u{301}👩‍💻";
    let mut app = retained_app().unwrap().child(
        InputGroup::new(TextField::new(value).invalid(true))
            .addon(InlineStart, "界")
            .addon(InlineEnd, ".dev")
            .action(InlineEnd, Button::new("Check").on_press(|| {})),
    );
    let size = (20, 12);
    app.handle_resize(size);
    app.handle_enter();
    let check = |app: &Mikui, expected: &str, selected: Option<&str>| {
        let rows = frame(app, size).rows;
        let row = &rows[2];
        let text: String = row.iter().map(|s| s.content().as_str()).collect();
        assert_eq!(text, expected);
        assert!(column_width(&text) < usize::from(size.0));
        assert_eq!(
            row.iter()
                .find(|s| s.style().attributes.has(Attribute::Reverse))
                .map(|s| s.content().as_str()),
            selected
        );
        assert!(rows[3].iter().any(|span| span.content().contains("Check")));
    };
    check(&app, "    界[界e\u{301}👩‍💻█]*.dev", None);
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Home, KeyModifiers::SHIFT));
    check(&app, "    界[█abcde]*.dev", Some("abcde"));
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::End, KeyModifiers::SHIFT));
    check(&app, "    界[界e\u{301}👩‍💻█]*.dev", Some("界e\u{301}👩‍💻"));
    app.apply_text_field_editing_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE));
    check(&app, "    界[X█]*.dev", None);
    assert_eq!(app.selectables[0].label(), "X");
}

#[test]
fn input_group_textarea_scrolls_vertically_and_horizontally() {
    use mikui_core::components::{InputGroup, InputGroupAlign::*, Textarea};
    let mut app = retained_app().unwrap().child(
        InputGroup::textarea(Textarea::new("hidden\n0123456789\nabcdefghijk界").rows(2))
            .addon(InlineStart, "@")
            .addon(InlineEnd, "!"),
    );
    let size = (16, 12);
    app.handle_resize(size);
    app.handle_enter();
    let lines = |app: &Mikui| {
        frame(app, size).rows[2..4]
            .iter()
            .map(|row| row.iter().map(|s| s.content().as_str()).collect::<String>())
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(&app), ["    @| 0123456!", "    | fghijk界█"]);
    app.apply_textarea_editing_key(KeyCode::Up);
    assert_eq!(lines(&app), ["    @| hidden!", "    | 23456789█"]);
}

#[test]
fn input_group_budgets_for_its_pane_and_keeps_standalone_projection() {
    use mikui_core::components::{InputGroup, InputGroupAlign::*};
    let value = "abcdefghijklmnopqrstuvwxyz";
    let mut app = retained_app()
        .unwrap()
        .child(
            InputGroup::new(TextField::new(value))
                .addon(InlineStart, "@")
                .addon(InlineEnd, ".dev"),
        )
        .child(TextField::new(value));
    app.handle_resize((80, 12));
    let mut spans = Vec::new();
    app.render_resize_pane(app.layout.first(), 14, &mut spans)
        .unwrap();
    let text = |spans: &[StyledContent<String>]| {
        spans
            .iter()
            .map(|s| s.content().as_str())
            .collect::<String>()
    };
    assert_eq!(text(&spans), "  @[abcde].dev");
    app.handle_enter();
    spans.clear();
    app.render_resize_pane(app.layout.first(), 14, &mut spans)
        .unwrap();
    assert_eq!(text(&spans), "  @[wxyz█].dev");
    let rows = frame(&app, (14, 12)).rows;
    assert_eq!(text(&rows[2]), "    @[z█].dev");
    assert_eq!(text(&rows[3]), format!("    [{value}]"));
}
