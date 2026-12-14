//! Terminal modes owned by one interactive high-level run.
use super::{prepare_screen, restore_terminal};
use crossterm::{
    event::{DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, is_raw_mode_enabled},
    Command,
};
use std::io::{self, stdout, Write};

pub(crate) struct TerminalSession {
    active: bool,
    owns_raw: bool,
    reporting: Reporting,
}

impl TerminalSession {
    pub(crate) fn enter() -> io::Result<Self> {
        let owns_raw = !is_raw_mode_enabled()?;
        if owns_raw {
            enable_raw_mode()?;
        }
        // Guard raw mode before the first fallible screen write.
        let session = Self {
            active: true,
            owns_raw,
            reporting: Reporting::default(),
        };
        prepare_screen()?;
        Ok(session)
    }

    pub(crate) fn set_reporting(&mut self, focus: bool, mouse: bool) -> io::Result<()> {
        self.reporting.set(&mut stdout(), focus, mouse)
    }

    // Explicit exit reports I/O errors. Drop covers a callback unwinding
    // through the loop without running a successful teardown twice.
    pub(crate) fn finish(&mut self) -> io::Result<()> {
        if !self.active {
            return Ok(());
        }
        let reporting = self.set_reporting(false, false);
        let screen = restore_terminal(&mut stdout(), || {
            if self.owns_raw {
                disable_raw_mode()?;
                self.owns_raw = false;
            }
            Ok(())
        });
        self.active = reporting.is_err() || screen.is_err();
        reporting.and(screen)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[derive(Default)]
struct Reporting {
    focus: bool,
    mouse: bool,
}

impl Reporting {
    fn set(&mut self, output: &mut impl Write, focus: bool, mouse: bool) -> io::Result<()> {
        // Acquire focus first. On exit attempt both releases independently.
        if focus {
            set_mode(
                output,
                &mut self.focus,
                true,
                EnableFocusChange,
                DisableFocusChange,
            )?;
        }
        let result = set_mode(
            output,
            &mut self.mouse,
            mouse,
            EnableMouseCapture,
            DisableMouseCapture,
        );
        if focus {
            result
        } else {
            result.and(set_mode(
                output,
                &mut self.focus,
                false,
                EnableFocusChange,
                DisableFocusChange,
            ))
        }
    }
}

fn set_mode(
    output: &mut impl Write,
    owned: &mut bool,
    requested: bool,
    enable: impl Command,
    disable: impl Command,
) -> io::Result<()> {
    if *owned == requested {
        return Ok(());
    }
    if requested {
        if let Err(error) = execute!(output, enable) {
            // A partial write or failed flush may already have reached the tty.
            // Keep the mode marked for teardown until a disable succeeds.
            *owned = execute!(output, disable).is_err();
            return Err(error);
        }
    } else {
        execute!(output, disable)?;
    }
    *owned = requested;
    Ok(())
}

// On Windows mouse capture uses the console API instead of the writer.
#[cfg(all(test, unix))]
mod tests {
    use super::{super::tests::FailingOutput, DisableFocusChange, DisableMouseCapture, Reporting};
    use std::io::{self, Write};

    #[test]
    fn failed_focus_flush_preserves_enable_error_and_skips_mouse() {
        // The entire focus command reaches the tty. Its flush fails, then
        // the exhausted slice rejects the rollback with WriteZero.
        struct FailFlush<'a>(&'a mut [u8]);

        impl Write for FailFlush<'_> {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.write(bytes)
            }

            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::other("enable flush"))
            }
        }

        let mut reporting = Reporting::default();
        let mut bytes = [0; 8];
        let error = reporting
            .set(&mut FailFlush(&mut bytes), true, true)
            .unwrap_err();
        assert_eq!(error.to_string(), "enable flush");
        assert_eq!(&bytes, b"\x1b[?1004h");
        assert!(reporting.focus && !reporting.mouse);

        let mut recovered = Vec::new();
        reporting.set(&mut recovered, false, false).unwrap();
        assert_eq!(recovered, b"\x1b[?1004l");
    }

    #[test]
    fn teardown_retries_partial_enable_after_failed_rollback() {
        for (focus, mouse, prefix) in [
            (true, false, "\x1b[?1004"),
            (false, true, "\x1b[?1000h"),
            (true, true, "\x1b[?1004h\x1b[?1000h"),
        ] {
            let mut reporting = Reporting::default();
            // Exhaust the writer mid-enable, leaving no room for rollback.
            let mut output = vec![0; prefix.len()];
            let error = reporting
                .set(&mut output.as_mut_slice(), focus, mouse)
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::WriteZero);
            assert_eq!(output, prefix.as_bytes());
            assert_eq!((reporting.focus, reporting.mouse), (focus, mouse));

            let mut teardown = Vec::new();
            if mouse {
                crossterm::execute!(teardown, DisableMouseCapture).unwrap();
            }
            if focus {
                crossterm::execute!(teardown, DisableFocusChange).unwrap();
            }
            output.clear();
            reporting.set(&mut output, false, false).unwrap();
            assert_eq!(output, teardown);
            assert!(!reporting.focus && !reporting.mouse);
            output.clear();
            reporting.set(&mut output, false, false).unwrap();
            assert!(output.is_empty());
        }
    }

    #[test]
    fn failed_enable_rolls_back_only_the_attempted_mode() {
        for failed in [0, 1] {
            let mut output = FailingOutput {
                fail_flush: Some(failed),
                ..Default::default()
            };
            let mut reporting = Reporting::default();
            reporting.set(&mut output, true, true).unwrap_err();
            assert_eq!(reporting.focus, failed == 1);
            assert!(!reporting.mouse);
            assert_eq!(output.flushes, failed + 2); // Includes compensation.
            reporting.set(&mut output, false, false).unwrap();
            assert_eq!(output.flushes, 2 * (failed + 1));
        }
    }

    #[test]
    fn failed_release_does_not_skip_other_mode_or_repeat_successful_release() {
        for failed in [2, 3] {
            let mut output = FailingOutput {
                fail_flush: Some(failed),
                ..Default::default()
            };
            let mut reporting = Reporting::default();
            reporting.set(&mut output, true, true).unwrap();
            reporting.set(&mut output, true, true).unwrap();
            assert_eq!(output.flushes, 2);
            reporting.set(&mut output, false, false).unwrap_err();
            assert_eq!(output.flushes, 4);
            assert_eq!(reporting.mouse, failed == 2);
            assert_eq!(reporting.focus, failed == 3);
            reporting.set(&mut output, false, false).unwrap();
            assert_eq!(output.flushes, 5);
        }
    }
}
