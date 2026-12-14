//! Own the Windows input mode for one interactive session. Crossterm 0.28
//! caches the first mouse mode process-wide and unconditionally enables
//! processed, line and echo input on raw-mode exit.

use std::io;

// Match Crossterm's raw mode (processed, line and echo input off).
const ENABLE_LINE_INPUT: u32 = 0x0002;
const ENABLE_ECHO_INPUT: u32 = 0x0004;
const COOKED_INPUT: u32 = 0x0001 | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT;
const ENABLE_WINDOW_INPUT: u32 = 0x0008;
const ENABLE_MOUSE_INPUT: u32 = 0x0010;
const ENABLE_QUICK_EDIT_MODE: u32 = 0x0040;
const ENABLE_EXTENDED_FLAGS: u32 = 0x0080;
const ERROR_INVALID_PARAMETER: i32 = 87;

pub(crate) trait ConsoleInput {
    fn mode(&self) -> io::Result<u32>;
    fn set_mode(&self, mode: u32) -> io::Result<()>;

    fn restore_mode(&self, saved: u32) -> io::Result<()> {
        // Conhost can apply echo without line input before reporting an
        // invalid parameter. Only an exact readback confirms success.
        let Err(error) = self.set_mode(saved) else {
            return Ok(());
        };
        if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER)
            && saved & (ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT) == ENABLE_ECHO_INPUT
            && self.mode().ok() == Some(saved)
        {
            return Ok(());
        }
        Err(error)
    }
}

pub(crate) struct Capture<I: ConsoleInput> {
    input: I,
    original: u32,
    current: u32,
    active: bool,
}

impl<I: ConsoleInput> Capture<I> {
    fn enter_with(input: I) -> io::Result<Self> {
        let original = input.mode()?;
        // Arm cleanup before the first write, but never on open/read failure.
        let mut session = Self {
            input,
            original,
            current: original,
            active: true,
        };
        session.apply(original & !COOKED_INPUT)?;
        Ok(session)
    }

    fn apply(&mut self, mode: u32) -> io::Result<()> {
        if self.current != mode {
            self.input.set_mode(mode)?;
            self.current = mode;
        }
        Ok(())
    }

    pub(crate) fn watches_resize(&self) -> bool {
        self.current & ENABLE_WINDOW_INPUT != 0
    }

    // Resize must keep waking the blocking reader even while the bar is
    // clipped and native selection has been returned to the user.
    pub(crate) fn watch_resize(&mut self) -> io::Result<()> {
        self.apply(self.current | ENABLE_WINDOW_INPUT)
    }

    pub(crate) fn set_mouse(&mut self, enabled: bool) -> io::Result<()> {
        let mut mode = (self.original & !COOKED_INPUT) | (self.current & ENABLE_WINDOW_INPUT);
        if enabled {
            mode |= ENABLE_MOUSE_INPUT | ENABLE_WINDOW_INPUT;
            // Without EXTENDED_FLAGS conhost hides Quick Edit and Insert.
            // Never opt into writing those settings if we cannot restore them.
            if mode & ENABLE_EXTENDED_FLAGS != 0 {
                mode &= !ENABLE_QUICK_EDIT_MODE;
            }
        }
        self.apply(mode)
    }

    pub(crate) fn restore(&mut self) -> io::Result<()> {
        if self.active {
            self.input.restore_mode(self.original)?;
            self.active = false;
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
        pub(crate) fn enter() -> io::Result<Self> {
            Self::enter_with(open_input()?)
        }
    }

    #[test]
    fn attached_console_restores_input_across_sessions() -> io::Result<()> {
        use super::{
            ENABLE_EXTENDED_FLAGS, ENABLE_MOUSE_INPUT, ENABLE_QUICK_EDIT_MODE, ENABLE_WINDOW_INPUT,
        };
        use std::io::IsTerminal;

        if !io::stdin().is_terminal() {
            return Ok(());
        }
        let input = open_input()?;
        let original = input.mode()?;
        // Do not seed private settings on a runner that hides their values.
        let mut modes = vec![original];
        if original & ENABLE_EXTENDED_FLAGS != 0 {
            let base =
                original & !(ENABLE_MOUSE_INPUT | ENABLE_QUICK_EDIT_MODE | ENABLE_WINDOW_INPUT);
            modes.extend([base | ENABLE_QUICK_EDIT_MODE, base | ENABLE_MOUSE_INPUT]);
        }
        let _guard = Capture::enter_with(input.try_clone()?)?;
        for initial in modes {
            input.restore_mode(initial)?;
            let mut session = Capture::enter()?;
            session.watch_resize()?;
            session.set_mouse(true)?;
            assert_ne!(input.mode()? & ENABLE_MOUSE_INPUT, 0);
            assert_eq!(input.mode()? & ENABLE_QUICK_EDIT_MODE, 0);
            session.set_mouse(false)?;
            assert_ne!(input.mode()? & ENABLE_WINDOW_INPUT, 0);
            session.restore()?;
            assert_eq!(input.mode()?, initial);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const INSERT: u32 = 0x0020;
    const AUTO_POSITION: u32 = 0x0100;
    const VT_INPUT: u32 = 0x0200;
    const PRIVATE: u32 = ENABLE_QUICK_EDIT_MODE | INSERT | AUTO_POSITION;

    #[derive(Default)]
    struct Input {
        public: Cell<u32>,
        private: Cell<u32>,
        writes: RefCell<Vec<u32>>,
        fail_read: Cell<bool>,
        fail_next_write: Cell<bool>,
        omit_next_flags: Cell<u32>,
    }

    impl Input {
        fn new(mode: u32) -> Self {
            Self {
                public: Cell::new(mode & !PRIVATE),
                private: Cell::new(mode & PRIVATE),
                ..Self::default()
            }
        }

        // Without WINDOW_INPUT a resize cannot wake ReadConsoleInput.
        fn resize(&self, width: u16, height: u16) -> Option<crossterm::event::Event> {
            (self.public.get() & ENABLE_WINDOW_INPUT != 0)
                .then_some(crossterm::event::Event::Resize(width, height))
        }
    }

    impl ConsoleInput for &Input {
        fn mode(&self) -> io::Result<u32> {
            if self.fail_read.get() {
                return Err(io::Error::other("read"));
            }
            let mode = self.public.get();
            Ok(if mode & ENABLE_EXTENDED_FLAGS != 0 {
                mode | self.private.get()
            } else {
                mode
            })
        }

        fn set_mode(&self, mode: u32) -> io::Result<()> {
            self.writes.borrow_mut().push(mode);
            let mode = mode & !self.omit_next_flags.replace(0);
            // Conhost retains private settings when none of the private
            // flags are supplied. A later GetConsoleMode hides them.
            self.public.set(mode & !(PRIVATE | ENABLE_EXTENDED_FLAGS));
            if mode & (PRIVATE | ENABLE_EXTENDED_FLAGS) != 0 {
                self.public.set(self.public.get() | ENABLE_EXTENDED_FLAGS);
                self.private.set(mode & PRIVATE);
            }
            if self.fail_next_write.replace(false) {
                return Err(io::Error::other("write"));
            }
            // Conhost can validate the echo/line combination after applying it.
            if mode & ENABLE_ECHO_INPUT != 0 && mode & ENABLE_LINE_INPUT == 0 {
                return Err(io::Error::from_raw_os_error(ERROR_INVALID_PARAMETER));
            }
            Ok(())
        }
    }

    #[test]
    fn echo_without_line_restores_once_when_conhost_applies_the_saved_mode() {
        let original = ENABLE_EXTENDED_FLAGS | PRIVATE | ENABLE_ECHO_INPUT;
        let input = Input::new(original);
        let mut session = Capture::enter_with(&input).unwrap();
        session.set_mouse(true).unwrap();
        session.restore().unwrap();
        assert_eq!((&input).mode().unwrap(), original);
        drop(session);
        assert_eq!(input.writes.borrow().len(), 3); // raw, mouse, restore
    }

    #[test]
    fn mismatched_or_unreadable_restore_preserves_the_error_and_retries_on_drop() {
        let original = ENABLE_ECHO_INPUT | VT_INPUT;
        for fail_read in [false, true] {
            let input = Input::new(original);
            let mut session = Capture::enter_with(&input).unwrap();
            // Even when echo and line match, losing another flag is a failure.
            if !fail_read {
                input.omit_next_flags.set(VT_INPUT);
            }
            input.fail_read.set(fail_read);
            let error = session.restore().unwrap_err();
            assert_eq!(error.raw_os_error(), Some(ERROR_INVALID_PARAMETER));
            input.fail_read.set(false);
            drop(session);
            assert_eq!(*input.writes.borrow(), [VT_INPUT, original, original]);
            assert_eq!((&input).mode().unwrap(), original);
        }
    }

    #[test]
    fn hidden_settings_survive_every_write_including_clipping_and_exit() {
        for hidden in [0, INSERT, ENABLE_QUICK_EDIT_MODE, PRIVATE] {
            let input = Input::new(VT_INPUT | COOKED_INPUT | hidden);
            let original = (&input).mode().unwrap();
            assert_eq!(original, VT_INPUT | COOKED_INPUT);
            let mut session = Capture::enter_with(&input).unwrap();
            session.watch_resize().unwrap();
            for enabled in [true, false, true] {
                session.set_mouse(enabled).unwrap();
                assert_eq!(input.private.get(), hidden);
                assert_eq!(input.public.get() & ENABLE_MOUSE_INPUT != 0, enabled);
            }
            session.restore().unwrap();
            assert_eq!(input.private.get(), hidden);
            assert_eq!((&input).mode().unwrap(), original);
            assert!(input
                .writes
                .borrow()
                .iter()
                .all(|mode| mode & (PRIVATE | ENABLE_EXTENDED_FLAGS) == 0));
        }
    }

    #[test]
    fn resize_alone_recovers_a_clipped_bar_and_reacquires_mouse() {
        use crossterm::event::Event;
        let original = ENABLE_EXTENDED_FLAGS | PRIVATE | 0x0001;
        let input = Input::new(original);
        assert!(input.resize(80, 12).is_none());
        let mut session = Capture::enter_with(&input).unwrap();
        // The first frame has no bar. An update mounts one while clipped.
        session.set_mouse(false).unwrap();
        assert!(!session.watches_resize());
        assert!(input.resize(80, 12).is_none());
        let clipped = ENABLE_EXTENDED_FLAGS | PRIVATE | ENABLE_WINDOW_INPUT;
        let visible = (clipped | ENABLE_MOUSE_INPUT) & !ENABLE_QUICK_EDIT_MODE;
        session.watch_resize().unwrap();
        session.set_mouse(false).unwrap();
        assert!(session.watches_resize());
        assert_eq!((&input).mode().unwrap(), clipped);
        // Grow, shrink and grow without a key or click.
        for rows in [12, 4, 12] {
            let Some(Event::Resize(_, height)) = input.resize(80, rows) else {
                panic!("blocked waiting for resize");
            };
            session.watch_resize().unwrap();
            session.set_mouse(height >= 6).unwrap();
            assert_eq!(
                (&input).mode().unwrap(),
                if rows >= 6 { visible } else { clipped }
            );
        }
        session.restore().unwrap();
        assert_eq!((&input).mode().unwrap(), original);
        assert!(input.resize(80, 4).is_none());
    }

    #[test]
    fn successive_sessions_restore_their_own_modes() {
        let input = Input::default();
        for original in [
            ENABLE_EXTENDED_FLAGS | PRIVATE | COOKED_INPUT,
            ENABLE_MOUSE_INPUT | ENABLE_WINDOW_INPUT,
        ] {
            (&input).set_mode(original).unwrap();
            let mut session = Capture::enter_with(&input).unwrap();
            session.watch_resize().unwrap();
            session.set_mouse(true).unwrap();
            let writes = input.writes.borrow().len();
            session.watch_resize().unwrap();
            session.set_mouse(true).unwrap();
            assert_eq!(input.writes.borrow().len(), writes);
            session.set_mouse(false).unwrap();
            assert_eq!(
                (&input).mode().unwrap(),
                (original & !COOKED_INPUT) | ENABLE_WINDOW_INPUT
            );
            drop(session);
            assert_eq!((&input).mode().unwrap(), original);
        }
    }

    #[test]
    fn sessions_without_menubar_only_toggle_raw_input() {
        let input = Input::new(ENABLE_EXTENDED_FLAGS | PRIVATE | COOKED_INPUT);
        let original = (&input).mode().unwrap();
        let mut session = Capture::enter_with(&input).unwrap();
        session.set_mouse(false).unwrap();
        drop(session);
        assert_eq!(*input.writes.borrow(), [original & !COOKED_INPUT, original]);
    }

    #[test]
    fn failed_read_never_writes_and_partial_entry_restores_on_drop() {
        let input = Input::new(COOKED_INPUT);
        input.fail_read.set(true);
        assert!(Capture::enter_with(&input).is_err());
        assert!(input.writes.borrow().is_empty());
        input.fail_read.set(false);
        input.fail_next_write.set(true);
        assert!(Capture::enter_with(&input).is_err());
        assert_eq!(*input.writes.borrow(), [0, COOKED_INPUT]);
    }

    #[test]
    fn partial_enable_and_failed_release_keep_the_original_for_cleanup() {
        let original = ENABLE_EXTENDED_FLAGS | ENABLE_QUICK_EDIT_MODE;
        let input = Input::new(original);
        let mut session = Capture::enter_with(&input).unwrap();
        input.fail_next_write.set(true);
        assert!(session.set_mouse(true).is_err());
        assert_ne!((&input).mode().unwrap(), original);
        input.fail_next_write.set(true);
        assert!(session.restore().is_err());
        drop(session);
        assert_eq!(
            *input.writes.borrow(),
            [
                ENABLE_EXTENDED_FLAGS | ENABLE_MOUSE_INPUT | ENABLE_WINDOW_INPUT,
                original,
                original
            ]
        );
    }

    #[test]
    fn unwind_restores_input_while_clipped_or_capturing() {
        let original = COOKED_INPUT | ENABLE_EXTENDED_FLAGS | PRIVATE;
        let input = Input::new(original);
        for clipped in [true, false] {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut session = Capture::enter_with(&input).unwrap();
                session.watch_resize().unwrap();
                session.set_mouse(true).unwrap();
                if clipped {
                    session.set_mouse(false).unwrap();
                }
                panic!("session callback");
            }));
            assert!(result.is_err());
            assert_eq!((&input).mode().unwrap(), original);
        }
    }
}
