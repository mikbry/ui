//! Opt-in row retention for hosts that already project their own console frames.

use crossterm::{
    cursor::MoveTo,
    style::{
        ResetColor, SetAttributes, SetBackgroundColor, SetForegroundColor, SetUnderlineColor,
        StyledContent,
    },
    terminal::{Clear, ClearType},
    Command,
};
use std::io::{self, Write};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Presents styled rows to one exclusively owned terminal output sink.
///
/// `present` accepts a complete viewport, with one style per row, and writes
/// only rows whose visible text or style changed since the last successful
/// flush. It does not own application selection, layout, raw mode, or cursor
/// visibility. Resolve selection styling from the current stable control
/// identity before passing rows here. The existing [`super::ConsoleRenderer`]
/// and high-level run loop keep their existing behavior.
///
/// Rows are clipped at grapheme boundaries to `columns - 1` cells, reserving
/// the final column to avoid terminal autowrap/scrolling. Controls are replaced
/// with spaces; styling must use `StyledContent`, rather than embedded ANSI.
/// Rows past the viewport height are ignored. The presenter owns the whole
/// viewport: its first frame, a resize, or an invalidation clears the screen.
/// Use only with a terminal/ANSI-capable sink; it does not detect redirection.
///
/// A separate presenter is required for each sink. External terminal writes,
/// screen switches, or suspend/resume require [`Self::invalidate`]. Failed
/// writes/flushes invalidate retention so the next call repaints in full.
///
/// ```
/// use crossterm::style::Stylize;
/// use mikui_console::renderer::RetainedPresenter;
///
/// let mut output = RetainedPresenter::new(Vec::<u8>::new());
/// let mut rows = vec!["pending".to_owned().white(), "sibling".to_owned().white()];
/// assert_eq!(output.present((80, 24), &rows)?, 2);
/// rows[0] = "ready".to_owned().white();
/// assert_eq!(output.present((80, 24), &rows)?, 1);
/// assert_eq!(output.present((80, 24), &rows)?, 0);
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Debug)]
pub struct RetainedPresenter<W> {
    writer: W,
    previous: Option<Frame>,
}

#[derive(Debug)]
struct Frame {
    size: (u16, u16),
    rows: Vec<StyledContent<String>>,
}

impl<W: Write> RetainedPresenter<W> {
    /// Create an unpainted presenter without performing any I/O.
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            previous: None,
        }
    }

    /// Forget the last frame after the terminal contents may have changed.
    pub fn invalidate(&mut self) {
        self.previous = None;
    }

    /// Inspect the sink without invalidating the retained frame.
    pub fn get_ref(&self) -> &W {
        &self.writer
    }

    /// Access the sink for external writes, invalidating the retained frame.
    pub fn get_mut(&mut self) -> &mut W {
        self.invalidate();
        &mut self.writer
    }

    /// Return the owned sink without additional I/O.
    pub fn into_inner(self) -> W {
        self.writer
    }

    /// Present a complete frame and return the number of rows rewritten.
    ///
    /// An unchanged frame performs no writes or flush. A zero-sized viewport
    /// performs no I/O and invalidates the previous frame. Success acknowledges
    /// output to the sink, not physical terminal presentation or tree dirtiness.
    pub fn present(
        &mut self,
        size: (u16, u16),
        rows: &[StyledContent<String>],
    ) -> io::Result<usize> {
        if size.0 == 0 || size.1 == 0 {
            self.invalidate();
            return Ok(0);
        }
        let next = Frame {
            size,
            rows: rows
                .iter()
                .take(usize::from(size.1))
                .map(|row| row.style().apply(visible_text(row.content(), size.0 - 1)))
                .collect(),
        };
        // Take before I/O: even a partially written command or failed flush
        // leaves terminal contents unknown and must force a complete retry.
        let previous = self.previous.take();
        let full = previous.as_ref().is_none_or(|frame| frame.size != size);
        let old_rows = previous.as_ref().map_or(&[][..], |frame| &frame.rows);
        let count = if full {
            next.rows.len()
        } else {
            old_rows.len().max(next.rows.len())
        };
        let mut changed = 0;
        let mut output = String::new();
        if full {
            append_command(&mut output, ResetColor);
            append_command(&mut output, Clear(ClearType::All));
        }
        for row in 0..count {
            if !full && old_rows.get(row) == next.rows.get(row) {
                continue;
            }
            append_command(&mut output, MoveTo(0, row as u16));
            append_command(&mut output, ResetColor);
            append_command(&mut output, Clear(ClearType::CurrentLine));
            if let Some(content) = next.rows.get(row) {
                let style = content.style();
                if let Some(color) = style.background_color {
                    append_command(&mut output, SetBackgroundColor(color));
                }
                if let Some(color) = style.foreground_color {
                    append_command(&mut output, SetForegroundColor(color));
                }
                if let Some(color) = style.underline_color {
                    append_command(&mut output, SetUnderlineColor(color));
                }
                append_command(&mut output, SetAttributes(style.attributes));
                output.push_str(content.content());
            }
            append_command(&mut output, ResetColor);
            changed += 1;
        }
        if full || changed > 0 {
            self.writer.write_all(output.as_bytes())?;
            self.writer.flush()?;
        }
        self.previous = Some(next);
        Ok(changed)
    }
}

fn append_command(output: &mut String, command: impl Command) {
    // Explicit ANSI encoding is deliberate: queue!/Display can fall back to
    // process-global WinAPI console operations on Windows. Every byte here
    // must target the owned sink, including when it is an in-memory writer.
    command
        .write_ansi(output)
        .expect("encoding a terminal command into a String cannot fail");
}

fn visible_text(text: &str, columns: u16) -> String {
    let sanitized: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let mut remaining = usize::from(columns);
    let mut result = String::new();
    for grapheme in sanitized.graphemes(true) {
        let width = UnicodeWidthStr::width(grapheme);
        if width > remaining {
            break;
        }
        // A leading combining mark could modify a cell outside this row's
        // own text. Ignore zero-width clusters until a base has been written.
        if width == 0 && result.is_empty() {
            continue;
        }
        result.push_str(grapheme);
        remaining -= width;
    }
    result
}
