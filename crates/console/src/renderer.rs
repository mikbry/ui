//! Terminal renderer used by the console backend.
//!
//! [`ConsoleRenderer`] is the console counterpart of `mikui_web::renderer::WebRenderer`
//! and `mikui_wgpu::renderer::WgpuRenderer`: it owns the output surface
//! (`stdout` here) and exposes a small set of operations the higher-level
//! [`crate::high_level::Mikui`] composes against.
//!
//! Keeping the terminal I/O behind this type lets the rest of the crate
//! describe *what* should appear without caring about ANSI escapes,
//! cursor positioning, or raw-mode toggles.

#[cfg(not(windows))]
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    execute,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal::{disable_raw_mode, enable_raw_mode, size, Clear, ClearType},
};
use std::io::{self, stdout, Write};

pub(crate) mod frame;
mod retained;
#[cfg(any(windows, test))]
mod windows_mouse;
pub(crate) use retained::visible_spans;
pub use retained::RetainedPresenter;

/// Console output surface.
///
/// Wraps the small slice of `crossterm` the backend needs (raw-mode
/// toggling, cursor visibility, screen clears, byte writes) so the rest of
/// the crate can move data through a single seam.
#[derive(Debug, Default)]
pub struct ConsoleRenderer;

/// Restore the terminal on unwind as well as on a normal or failed return.
pub(crate) struct TerminalSession {
    pub(crate) input: InputMode,
    active: bool,
}

impl TerminalSession {
    pub(crate) fn leave(&mut self) -> io::Result<()> {
        self.active = false;
        #[cfg(windows)]
        {
            restore_terminal(&mut stdout(), || self.input.restore())
        }
        #[cfg(not(windows))]
        {
            self.input
                .set_mouse(false)
                .and(ConsoleRenderer.leave_alt_screen())
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if self.active {
            let _ = self.leave();
        }
    }
}

#[cfg(windows)]
pub(crate) type InputMode = windows_mouse::Capture<std::fs::File>;

/// Owned by one interactive session. Most Console trees never request mouse
/// reports, so their terminal modes and native text selection stay untouched.
#[cfg(not(windows))]
#[derive(Default)]
pub(crate) struct InputMode {
    enabled: bool,
}

#[cfg(not(windows))]
impl InputMode {
    pub(crate) fn set_mouse(&mut self, enabled: bool) -> io::Result<()> {
        self.set_with(&mut stdout(), enabled)
    }

    fn set_with(&mut self, output: &mut impl Write, enabled: bool) -> io::Result<()> {
        if self.enabled == enabled {
            return Ok(());
        }
        // Even a partial enable needs a matching disable on the error path.
        if enabled {
            self.enabled = true;
            execute!(output, EnableMouseCapture)?;
        } else {
            execute!(output, DisableMouseCapture)?;
            self.enabled = false;
        }
        Ok(())
    }
}

impl ConsoleRenderer {
    pub fn new() -> Self {
        Self
    }

    /// Current terminal size in `(columns, rows)`. Returns `(80, 24)` if
    /// the platform refuses to answer.
    pub fn size(&self) -> (u16, u16) {
        size().unwrap_or((80, 24))
    }

    pub(crate) fn enter_session(&self) -> io::Result<TerminalSession> {
        #[cfg(windows)]
        let input = InputMode::enter()?;
        #[cfg(not(windows))]
        let input = {
            enable_raw_mode()?;
            InputMode::default()
        };
        let session = TerminalSession {
            input,
            active: true,
        };
        // The session guard also owns cleanup if writing the screen fails.
        self.prepare_screen()?;
        Ok(session)
    }

    fn prepare_screen(&self) -> io::Result<()> {
        execute!(stdout(), Hide, Clear(ClearType::All))
    }

    pub fn enter_alt_screen(&self) -> io::Result<()> {
        enable_raw_mode()?;
        let result = self.prepare_screen();
        if result.is_err() {
            // Entry can fail after raw mode has already been enabled.
            let _ = self.leave_alt_screen();
        }
        result
    }

    pub fn leave_alt_screen(&self) -> io::Result<()> {
        restore_terminal(&mut stdout(), disable_raw_mode)
    }

    pub fn clear_all(&self) -> io::Result<()> {
        execute!(stdout(), Clear(ClearType::All), Clear(ClearType::Purge))?;
        Ok(())
    }

    pub fn move_to(&self, col: u16, row: u16) -> io::Result<()> {
        execute!(stdout(), MoveTo(col, row))?;
        Ok(())
    }

    /// Write a stylised string at `(col, row)` using crossterm's
    /// `StyledContent` (any `Display` works, e.g. `text.white().bold()`).
    pub fn print_styled<D: std::fmt::Display>(
        &self,
        col: u16,
        row: u16,
        content: D,
    ) -> io::Result<()> {
        execute!(stdout(), MoveTo(col, row))?;
        write!(stdout(), "{}", content)?;
        Ok(())
    }

    pub fn print_footer(&self, row: u16, text: &str) -> io::Result<()> {
        execute!(
            stdout(),
            MoveTo(0, row),
            SetForegroundColor(Color::DarkGrey),
            Print(text),
            ResetColor
        )?;
        Ok(())
    }

    /// Paint a `clear_width × clear_height` rectangle of spaces starting at
    /// the origin. Used between frames to overwrite stale glyphs when the
    /// terminal size changes between renders.
    pub fn paint_blank(&self, clear_width: usize, clear_height: usize) -> io::Result<()> {
        for row in 0..clear_height {
            execute!(
                stdout(),
                MoveTo(0, row as u16),
                Print(" ".repeat(clear_width))
            )?;
        }
        execute!(stdout(), MoveTo(0, 0))?;
        Ok(())
    }

    pub fn flush(&self) -> io::Result<()> {
        stdout().flush()
    }
}

// Attempt every restoration step, even if stdout is broken. In particular,
// restoring cooked input must never depend on successfully writing output.
// Keep the first error, matching the public methods' existing error priority.
fn restore_terminal(
    output: &mut impl Write,
    disable_raw: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let cursor = execute!(output, Show);
    let clear = execute!(output, Clear(ClearType::All));
    let style = execute!(output, ResetColor);
    let raw = disable_raw();
    cursor.and(clear).and(style).and(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FailingOutput {
        writes: usize,
        flushes: usize,
        fail_flush: Option<usize>,
        fail_write: bool,
    }

    impl Write for FailingOutput {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.writes += 1;
            if self.fail_write {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "write"))
            } else {
                Ok(bytes.len())
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            let index = self.flushes;
            self.flushes += 1;
            if self.fail_flush == Some(index) {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "flush"))
            } else {
                Ok(())
            }
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn mouse_capture_is_scoped_and_recovers_from_partial_entry() {
        let mut capture = InputMode::default();
        let mut output = Vec::new();
        capture.set_with(&mut output, false).unwrap();
        assert!(output.is_empty());
        let mut broken = FailingOutput {
            fail_flush: Some(0),
            ..Default::default()
        };
        assert!(capture.set_with(&mut broken, true).is_err());
        capture.set_with(&mut output, false).unwrap();
        let mut expected = Vec::new();
        execute!(expected, DisableMouseCapture).unwrap();
        assert_eq!(output, expected);
        for enabled in [true, true, false, false] {
            capture.set_with(&mut output, enabled).unwrap();
        }
        execute!(expected, EnableMouseCapture, DisableMouseCapture).unwrap();
        assert_eq!(output, expected);
    }

    #[test]
    fn restoration_attempts_every_command_and_raw_mode_after_output_errors() {
        for fail_flush in 0..3 {
            let mut output = FailingOutput {
                fail_flush: Some(fail_flush),
                ..Default::default()
            };
            let mut restored = false;
            let error = restore_terminal(&mut output, || {
                restored = true;
                Err(io::Error::other("raw"))
            })
            .unwrap_err();
            assert!(restored);
            assert_eq!(output.flushes, 3);
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
            assert_eq!(error.to_string(), "flush");
        }

        let mut output = FailingOutput {
            fail_write: true,
            ..Default::default()
        };
        let mut restored = false;
        let error = restore_terminal(&mut output, || {
            restored = true;
            Ok(())
        })
        .unwrap_err();
        assert!(restored);
        assert_eq!(output.writes, 3, "all commands must attempt a write");
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn restoration_returns_raw_mode_error_when_output_succeeds() {
        let error = restore_terminal(&mut Vec::new(), || Err(io::Error::other("raw"))).unwrap_err();
        assert_eq!(error.to_string(), "raw");
    }

    #[test]
    fn renderer_constructs_without_io() {
        let _ = ConsoleRenderer::new();
    }

    #[test]
    fn renderer_size_returns_a_sensible_fallback() {
        let r = ConsoleRenderer::new();
        let (cols, rows) = r.size();
        assert!(cols >= 1 && rows >= 1, "size fallback must be non-zero");
    }
}
