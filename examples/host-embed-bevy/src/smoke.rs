//! Engine-independent state machine and artifact check for the headless
//! screenshot smoke mode, so the "exit success only after a confirmed,
//! saved capture" rule is unit-testable without Bevy or a GPU.

use std::path::Path;

/// Frames to render before requesting the capture.
pub const WARMUP_FRAMES: u32 = 30;
/// Frames to wait for the asynchronous capture to be saved before failing.
pub const CAPTURE_TIMEOUT_FRAMES: u32 = 600;

/// Result of the asynchronous capture/save, reported by the capture observer.
pub type CaptureOutcome = Result<(), String>;

/// What the host should do this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum SmokeAction {
    Wait,
    RequestCapture,
    Exit(Result<(), String>),
}

/// Frame-counting driver: warm up, request one capture, then exit only on a
/// confirmed outcome or a timeout (an error, never a silent success).
#[derive(Default)]
pub struct Smoke {
    frames: u32,
    requested_at: Option<u32>,
}

impl Smoke {
    pub fn step(&mut self, outcome: Option<&CaptureOutcome>) -> SmokeAction {
        self.frames += 1;
        let Some(at) = self.requested_at else {
            if self.frames >= WARMUP_FRAMES {
                self.requested_at = Some(self.frames);
                return SmokeAction::RequestCapture;
            }
            return SmokeAction::Wait;
        };
        match outcome {
            Some(result) => SmokeAction::Exit(result.clone()),
            None if self.frames - at >= CAPTURE_TIMEOUT_FRAMES => SmokeAction::Exit(Err(format!(
                "screenshot not saved within {CAPTURE_TIMEOUT_FRAMES} frames"
            ))),
            None => SmokeAction::Wait,
        }
    }
}

/// Confirm the screenshot artifact really exists and is non-empty.
pub fn verify_artifact(path: &Path) -> CaptureOutcome {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() > 0 => Ok(()),
        Ok(_) => Err(format!("{} is empty or not a file", path.display())),
        Err(e) => Err(format!("{} not written: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_until_action(smoke: &mut Smoke, outcome: Option<&CaptureOutcome>) -> SmokeAction {
        loop {
            match smoke.step(outcome) {
                SmokeAction::Wait => {}
                a => return a,
            }
        }
    }

    #[test]
    fn never_exits_before_capture_is_confirmed() {
        let mut s = Smoke::default();
        assert_eq!(run_until_action(&mut s, None), SmokeAction::RequestCapture);
        // Old behaviour exited successfully at frame 90 regardless.
        for _ in 0..90 {
            assert_eq!(s.step(None), SmokeAction::Wait);
        }
    }

    #[test]
    fn exits_success_only_after_saved() {
        let mut s = Smoke::default();
        run_until_action(&mut s, None);
        assert_eq!(s.step(Some(&Ok(()))), SmokeAction::Exit(Ok(())));
    }

    #[test]
    fn save_failure_propagates_as_error() {
        let mut s = Smoke::default();
        run_until_action(&mut s, None);
        let err: CaptureOutcome = Err("disk full".into());
        assert_eq!(s.step(Some(&err)), SmokeAction::Exit(err));
    }

    #[test]
    fn timeout_without_capture_is_error() {
        let mut s = Smoke::default();
        run_until_action(&mut s, None);
        let action = run_until_action(&mut s, None);
        assert!(matches!(action, SmokeAction::Exit(Err(_))), "{action:?}");
    }

    #[test]
    fn verify_artifact_rejects_missing_and_empty() {
        let dir = std::env::temp_dir().join(format!("mikui-smoke-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(verify_artifact(&dir.join("missing.png")).is_err());
        let empty = dir.join("empty.png");
        std::fs::write(&empty, b"").unwrap();
        assert!(verify_artifact(&empty).is_err());
        let ok = dir.join("ok.png");
        std::fs::write(&ok, b"png").unwrap();
        assert!(verify_artifact(&ok).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }
}
