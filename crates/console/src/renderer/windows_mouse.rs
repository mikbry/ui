//! Crossterm 0.28 remembers only the first Windows input mode in the
//! process. Keep the handle and mode together for each period of capture.

use std::io;

const ENABLE_WINDOW_INPUT: u32 = 0x0008;
const ENABLE_MOUSE_INPUT: u32 = 0x0010;
const ENABLE_QUICK_EDIT_MODE: u32 = 0x0040;
const ENABLE_EXTENDED_FLAGS: u32 = 0x0080;

pub(crate) trait ConsoleInput {
    fn mode(&self) -> io::Result<u32>;
    fn set_mode(&self, mode: u32) -> io::Result<()>;
}

pub(crate) struct Capture<I: ConsoleInput> {
    saved: Option<(I, u32)>,
}

impl<I: ConsoleInput> Default for Capture<I> {
    fn default() -> Self {
        Self { saved: None }
    }
}

impl<I: ConsoleInput> Capture<I> {
    fn set_with(&mut self, enabled: bool, open: impl FnOnce() -> io::Result<I>) -> io::Result<()> {
        if !enabled {
            return self.restore();
        }
        if self.saved.is_some() {
            return Ok(());
        }

        let input = open()?;
        let original = input.mode()?;
        // Arm cleanup before the first write, but never on open/read failure.
        let (input, _) = self.saved.insert((input, original));
        // Quick Edit consumes clicks. EXTENDED_FLAGS makes its change effective.
        let mode = (original | ENABLE_WINDOW_INPUT | ENABLE_MOUSE_INPUT | ENABLE_EXTENDED_FLAGS)
            & !ENABLE_QUICK_EDIT_MODE;
        input.set_mode(mode)
    }

    fn restore(&mut self) -> io::Result<()> {
        if let Some((input, original)) = &self.saved {
            input.set_mode(*original)?;
            self.saved = None;
        }
        Ok(())
    }
}

impl<I: ConsoleInput> Drop for Capture<I> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win32 {
    use super::{io, Capture, ConsoleInput};
    use std::fs::File;
    use std::os::windows::io::{AsRawHandle, RawHandle};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(input: RawHandle, mode: *mut u32) -> i32;
        fn SetConsoleMode(input: RawHandle, mode: u32) -> i32;
    }

    impl ConsoleInput for File {
        fn mode(&self) -> io::Result<u32> {
            let mut mode = 0;
            // SAFETY: File keeps the handle live and mode is a writable DWORD.
            if unsafe { GetConsoleMode(self.as_raw_handle(), &mut mode) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(mode)
        }

        fn set_mode(&self, mode: u32) -> io::Result<()> {
            // SAFETY: The borrowed File owns the handle throughout the call.
            if unsafe { SetConsoleMode(self.as_raw_handle(), mode) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    // Match Crossterm's raw mode and event reader even with redirected stdin.
    fn open_input() -> io::Result<File> {
        File::options().read(true).write(true).open("CONIN$")
    }

    impl Capture<File> {
        pub(crate) fn set(&mut self, enabled: bool) -> io::Result<()> {
            self.set_with(enabled, open_input)
        }
    }

    #[test]
    fn attached_console_restores_quick_edit_and_mouse_across_sessions() -> io::Result<()> {
        use super::{ENABLE_EXTENDED_FLAGS, ENABLE_MOUSE_INPUT, ENABLE_QUICK_EDIT_MODE};
        use std::io::IsTerminal;

        if !io::stdin().is_terminal() {
            return Ok(());
        }
        let input = open_input()?;
        let original = input.mode()?;
        // Restore the test runner's own mode even if an assertion fails.
        let _guard = Capture {
            saved: Some((input.try_clone()?, original)),
        };
        let base =
            (original | ENABLE_EXTENDED_FLAGS) & !(ENABLE_MOUSE_INPUT | ENABLE_QUICK_EDIT_MODE);
        for initial in [base | ENABLE_QUICK_EDIT_MODE, base | ENABLE_MOUSE_INPUT] {
            input.set_mode(initial)?;
            let mut mouse = Capture::default();
            mouse.set(true)?;
            assert_ne!(input.mode()? & ENABLE_MOUSE_INPUT, 0);
            assert_eq!(input.mode()? & ENABLE_QUICK_EDIT_MODE, 0);
            mouse.set(false)?;
            assert_eq!(input.mode()?, initial);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Input {
        mode: Cell<u32>,
        writes: RefCell<Vec<u32>>,
        fail_read: Cell<bool>,
        fail_next_write: Cell<bool>,
    }

    impl ConsoleInput for &Input {
        fn mode(&self) -> io::Result<u32> {
            if self.fail_read.get() {
                return Err(io::Error::other("read"));
            }
            Ok(self.mode.get())
        }

        fn set_mode(&self, mode: u32) -> io::Result<()> {
            self.writes.borrow_mut().push(mode);
            // Simulate a failure after the console has already changed.
            self.mode.set(mode);
            if self.fail_next_write.replace(false) {
                return Err(io::Error::other("write"));
            }
            Ok(())
        }
    }

    #[test]
    fn successive_sessions_restore_their_own_modes() {
        let input = Input::default();
        // Keep insert and virtual terminal flags, with opposite initial
        // settings for Quick Edit, mouse input and resize reporting.
        for (original, captured) in [(0x01e0, 0x01b8), (0x0018, 0x0098)] {
            input.mode.set(original);
            input.writes.borrow_mut().clear();
            {
                let mut mouse = Capture::default();
                mouse.set_with(false, || panic!("no Menubar")).unwrap();
                mouse.set_with(true, || Ok(&input)).unwrap();
                mouse.set_with(true, || panic!("already enabled")).unwrap();
                assert_eq!(input.mode.get(), captured);
                mouse
                    .set_with(false, || panic!("must reuse handle"))
                    .unwrap();
                mouse
                    .set_with(false, || panic!("already released"))
                    .unwrap();
            }
            assert_eq!(input.mode.get(), original);
            assert_eq!(*input.writes.borrow(), [captured, original]);
        }
    }

    #[test]
    fn failed_acquisition_never_writes_a_mode() {
        let input = Input::default();
        input.fail_read.set(true);
        let mut mouse = Capture::default();
        assert!(mouse
            .set_with(true, || Err(io::Error::other("open")))
            .is_err());
        mouse.restore().unwrap();
        assert!(mouse.set_with(true, || Ok(&input)).is_err());
        mouse.restore().unwrap();
        drop(mouse);
        assert!(input.writes.borrow().is_empty());
    }

    #[test]
    fn partial_enable_and_failed_release_keep_the_original_for_cleanup() {
        let input = Input::default();
        input.mode.set(ENABLE_QUICK_EDIT_MODE);
        input.fail_next_write.set(true);
        let mut mouse = Capture::default();
        assert!(mouse.set_with(true, || Ok(&input)).is_err());
        assert_ne!(input.mode.get(), ENABLE_QUICK_EDIT_MODE);
        input.fail_next_write.set(true);
        assert!(mouse.restore().is_err());
        drop(mouse);
        assert_eq!(
            *input.writes.borrow(),
            [0x0098, ENABLE_QUICK_EDIT_MODE, ENABLE_QUICK_EDIT_MODE]
        );
    }

    #[test]
    fn unwind_restores_the_latest_capture_after_reentry() {
        let input = Input::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut mouse = Capture::default();
            mouse.set_with(true, || Ok(&input)).unwrap();
            mouse.restore().unwrap();
            input.mode.set(ENABLE_QUICK_EDIT_MODE);
            mouse.set_with(true, || Ok(&input)).unwrap();
            panic!("session callback");
        }));
        assert!(result.is_err());
        assert_eq!(
            *input.writes.borrow(),
            [0x0098, 0, 0x0098, ENABLE_QUICK_EDIT_MODE]
        );
    }
}
