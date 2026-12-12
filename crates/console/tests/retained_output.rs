use crossterm::style::{ContentStyle, StyledContent, Stylize};
use mikui_console::renderer::{ConsoleRenderer, RetainedPresenter};
use std::io::{self, Write};
use std::{cell::Cell, rc::Rc};

#[derive(Debug, Default)]
struct Sink {
    bytes: Vec<u8>,
    flushes: usize,
    fail_after: Rc<Cell<Option<usize>>>,
    fail_flush: Rc<Cell<bool>>,
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self
            .fail_after
            .get()
            .is_some_and(|limit| self.bytes.len() >= limit)
        {
            return Err(io::Error::other("write failed"));
        }
        let count = self.fail_after.get().map_or(bytes.len(), |limit| {
            bytes.len().min(limit - self.bytes.len())
        });
        self.bytes.extend_from_slice(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        if self.fail_flush.get() {
            Err(io::Error::other("flush failed"))
        } else {
            Ok(())
        }
    }
}

fn plain(text: &str) -> StyledContent<String> {
    ContentStyle::new().apply(text.to_owned())
}

fn output_since(presenter: &RetainedPresenter<Sink>, start: usize) -> String {
    String::from_utf8(presenter.get_ref().bytes[start..].to_vec()).unwrap()
}

#[test]
fn old_unit_renderer_construction_and_default_remain_source_compatible() {
    let _: ConsoleRenderer = ConsoleRenderer;
    let _: ConsoleRenderer = Default::default();
    let _: ConsoleRenderer = ConsoleRenderer::new();
}

#[test]
fn changed_row_reuses_unrelated_output_and_unchanged_frame_is_silent() {
    let mut presenter = RetainedPresenter::new(Sink::default());
    let mut rows = vec![plain("left"), plain("pending"), plain("right")];
    assert_eq!(presenter.present((40, 10), &rows).unwrap(), 3);
    let start = presenter.get_ref().bytes.len();
    rows[1] = plain("ready");
    assert_eq!(presenter.present((40, 10), &rows).unwrap(), 1);
    let patch = output_since(&presenter, start);
    assert!(patch.contains("ready"));
    assert!(patch.contains("\x1b[2;1H"));
    assert!(!patch.contains("left") && !patch.contains("right"));
    assert!(!patch.contains("\x1b[2J"));
    let start = presenter.get_ref().bytes.len();
    let flushes = presenter.get_ref().flushes;
    assert_eq!(presenter.present((40, 10), &rows).unwrap(), 0);
    assert_eq!(presenter.get_ref().bytes.len(), start);
    assert_eq!(presenter.get_ref().flushes, flushes);
}

#[test]
fn selection_style_changes_repaint_both_old_and_new_rows() {
    let mut presenter = RetainedPresenter::new(Sink::default());
    let rows = ["first".to_owned().blue(), plain("second"), plain("sibling")];
    presenter.present((40, 10), &rows).unwrap();
    let start = presenter.get_ref().bytes.len();
    let rows = [plain("first"), "second".to_owned().blue(), plain("sibling")];
    assert_eq!(presenter.present((40, 10), &rows).unwrap(), 2);
    let patch = output_since(&presenter, start);
    assert!(patch.contains("first") && patch.contains("second"));
    assert!(!patch.contains("sibling"));
}

#[test]
fn reorder_keeps_selection_identity_and_reuses_stationary_sibling_output() {
    use mikui_console::components::{walk_tree, ScrollWindow};
    use mikui_core::components::{Button, Mikui};

    let mut app = Mikui::new()
        .child(Button::new("first").on_press(|| {}))
        .child(Button::new("selected").on_press(|| {}))
        .child(Button::new("unrelated").on_press(|| {}));
    let children = app.tree().get(app.tree().root()).unwrap().children.clone();
    let mut lines = Vec::new();
    let mut controls = Vec::new();
    walk_tree(
        app.tree(),
        &mut lines,
        &mut controls,
        ScrollWindow::default(),
    );
    let selected_id = controls[1].id();
    let project = |controls: &[mikui_console::components::Selectable]| {
        controls
            .iter()
            .map(|control| {
                let row = plain(control.label());
                if control.id() == selected_id {
                    row.blue()
                } else {
                    row
                }
            })
            .collect::<Vec<_>>()
    };
    let mut presenter = RetainedPresenter::new(Sink::default());
    presenter.present((40, 10), &project(&controls)).unwrap();
    let start = presenter.get_ref().bytes.len();
    let root = app.tree().root();
    app.tree_mut()
        .reorder_children(root, &[children[1], children[0], children[2]]);
    lines.clear();
    controls.clear();
    walk_tree(
        app.tree(),
        &mut lines,
        &mut controls,
        ScrollWindow::default(),
    );
    assert_eq!(controls[0].id(), selected_id);
    let rows = project(&controls);
    assert_eq!(rows[0].style(), &ContentStyle::new().blue());
    assert_eq!(presenter.present((40, 10), &rows).unwrap(), 2);
    assert!(!output_since(&presenter, start).contains("unrelated"));
}

#[test]
fn shortening_and_removal_clear_stale_text_and_attributes() {
    let mut presenter = RetainedPresenter::new(Sink::default());
    presenter
        .present(
            (40, 10),
            &[
                "long highlighted text".to_owned().reverse(),
                plain("removed"),
            ],
        )
        .unwrap();
    let start = presenter.get_ref().bytes.len();
    assert_eq!(presenter.present((40, 10), &[plain("short")]).unwrap(), 2);
    let patch = output_since(&presenter, start);
    assert_eq!(patch.matches("\x1b[2K").count(), 2);
    assert!(patch.contains("\x1b[2;1H"));
    assert!(patch.contains("\x1b[0m"));
    assert!(!patch.contains("removed"));
}

#[test]
fn clipping_respects_graphemes_controls_viewport_and_autowrap_margin() {
    let mut presenter = RetainedPresenter::new(Sink::default());
    presenter
        .present(
            (5, 2),
            &[plain("👩‍💻界x"), plain("e\u{301}\n\t\x1bX"), plain("hidden")],
        )
        .unwrap();
    let output = output_since(&presenter, 0);
    assert!(output.contains("👩‍💻界"));
    assert!(!output.contains('x'));
    assert!(output.contains("e\u{301}   "));
    assert!(!output.contains('X') && !output.contains("hidden"));
    let start = presenter.get_ref().bytes.len();
    // Changes entirely outside the viewport or beyond clipped text are silent.
    assert_eq!(
        presenter
            .present(
                (5, 2),
                &[plain("👩‍💻界y"), plain("e\u{301}\n\t\x1bY"), plain("other")]
            )
            .unwrap(),
        0
    );
    assert_eq!(presenter.get_ref().bytes.len(), start);
}

#[test]
fn resize_invalidation_and_external_writes_force_full_paint_only_on_owned_sink() {
    let mut a = RetainedPresenter::new(Sink::default());
    let mut b = RetainedPresenter::new(Sink::default());
    let rows = [plain("frame")];
    a.present((40, 10), &rows).unwrap();
    assert!(b.get_ref().bytes.is_empty());
    b.present((40, 10), &rows).unwrap();
    for size in [(20, 5), (40, 10)] {
        let start = a.get_ref().bytes.len();
        a.present(size, &rows).unwrap();
        assert!(output_since(&a, start).contains("\x1b[2J"));
    }
    a.get_mut().write_all(b"external").unwrap();
    let start = a.get_ref().bytes.len();
    a.present((40, 10), &rows).unwrap();
    assert!(output_since(&a, start).contains("\x1b[2J"));
    assert_eq!(b.present((40, 10), &rows).unwrap(), 0);
    a.invalidate();
    assert_eq!(a.present((40, 10), &rows).unwrap(), 1);
    assert!(!a.into_inner().bytes.is_empty());
}

#[test]
fn partial_write_and_flush_failures_retry_the_identical_frame_in_full() {
    for fail_flush in [false, true] {
        let sink = Sink::default();
        let write_failure = Rc::clone(&sink.fail_after);
        let flush_failure = Rc::clone(&sink.fail_flush);
        let mut presenter = RetainedPresenter::new(sink);
        presenter.present((40, 10), &[plain("before")]).unwrap();
        flush_failure.set(fail_flush);
        write_failure.set((!fail_flush).then_some(presenter.get_ref().bytes.len() + 4));
        assert!(presenter.present((40, 10), &[plain("retry")]).is_err());
        write_failure.set(None);
        flush_failure.set(false);
        let start = presenter.get_ref().bytes.len();
        assert_eq!(presenter.present((40, 10), &[plain("retry")]).unwrap(), 1);
        assert!(output_since(&presenter, start).contains("\x1b[2J"));
        // Even the old acknowledged frame needs repaint after a partial update.
        write_failure.set(Some(presenter.get_ref().bytes.len() + 4));
        assert!(presenter.present((40, 10), &[plain("partial")]).is_err());
        write_failure.set(None);
        let start = presenter.get_ref().bytes.len();
        assert_eq!(presenter.present((40, 10), &[plain("retry")]).unwrap(), 1);
        assert!(output_since(&presenter, start).contains("\x1b[2J"));
    }
}

#[test]
fn empty_and_zero_sized_viewports_do_not_leave_a_stale_cache() {
    let mut presenter = RetainedPresenter::new(Sink::default());
    presenter.present((10, 4), &[plain("old")]).unwrap();
    assert_eq!(presenter.present((10, 4), &[]).unwrap(), 1);
    assert_eq!(presenter.present((10, 4), &[]).unwrap(), 0);
    let start = presenter.get_ref().bytes.len();
    presenter.present((0, 4), &[plain("hidden")]).unwrap();
    presenter.present((4, 0), &[plain("hidden")]).unwrap();
    assert_eq!(presenter.get_ref().bytes.len(), start);
    presenter.present((10, 4), &[]).unwrap();
    assert!(output_since(&presenter, start).contains("\x1b[2J"));
}
