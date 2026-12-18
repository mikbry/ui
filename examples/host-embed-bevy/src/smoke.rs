//! Engine-independent state machine and artifact check for the headless
//! screenshot smoke mode, so the "exit success only after a confirmed,
//! saved capture" rule is unit-testable without Bevy or a GPU.

use std::path::Path;

use mikui_graphics::Size;

use crate::hud::HudLayout;

/// Minimum frames to render before the first capture attempt.
pub const WARMUP_FRAMES: u32 = 30;
/// Frames to wait for one asynchronous capture to come back before failing.
pub const CAPTURE_TIMEOUT_FRAMES: u32 = 600;
/// Frames between a capture that lacked the 3D scene and the next attempt.
pub const RETRY_INTERVAL_FRAMES: u32 = 10;
/// Overall bound (from the first attempt) for the scene to show up in a
/// capture; Bevy compiles render pipelines asynchronously, so a cold GPU can
/// take many frames before the first scene pixels land.
pub const SCENE_READY_TIMEOUT_FRAMES: u32 = 1800;

/// What a completed capture contained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// The 3D scene is visible in the capture; it was saved.
    Ready,
    /// Only the clear colour / HUD so far (pipelines still compiling); not saved.
    SceneMissing,
    /// The 3D scene rendered but the mikui overlay is absent from the capture;
    /// not saved. Retried (the overlay pass may trail the first scene frame),
    /// then a timeout error, never success.
    HudMissing,
}

/// Result of the asynchronous capture/save, reported by the capture observer.
pub type CaptureOutcome = Result<Frame, String>;

/// What the host should do this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum SmokeAction {
    Wait,
    RequestCapture,
    Exit(Result<(), String>),
}

/// Frame-counting driver: warm up, capture, and exit successfully only once a
/// capture that actually contains the 3D scene has been saved. Captures
/// without the scene are retried; everything is bounded by timeouts that exit
/// with an error, never a silent success.
#[derive(Default)]
pub struct Smoke {
    frames: u32,
    first_request: Option<u32>,
    /// Frame at which the in-flight capture was requested.
    in_flight: Option<u32>,
    retry_at: u32,
    /// Why the most recent completed capture was rejected, for the timeout error.
    last_missing: Option<Frame>,
}

impl Smoke {
    pub fn step(&mut self, outcome: Option<&CaptureOutcome>) -> SmokeAction {
        self.frames += 1;
        if let Some(first) = self.first_request {
            if self.frames - first >= SCENE_READY_TIMEOUT_FRAMES {
                let what = match self.last_missing {
                    Some(Frame::HudMissing) => "mikui overlay missing from every capture",
                    _ => "3D scene not visible in a capture",
                };
                return SmokeAction::Exit(Err(format!(
                    "{what} within {SCENE_READY_TIMEOUT_FRAMES} frames"
                )));
            }
        }
        let Some(at) = self.in_flight else {
            if self.frames >= WARMUP_FRAMES.max(self.retry_at) {
                self.first_request.get_or_insert(self.frames);
                self.in_flight = Some(self.frames);
                return SmokeAction::RequestCapture;
            }
            return SmokeAction::Wait;
        };
        match outcome {
            Some(Ok(Frame::Ready)) => SmokeAction::Exit(Ok(())),
            Some(Ok(missing @ (Frame::SceneMissing | Frame::HudMissing))) => {
                self.last_missing = Some(*missing);
                self.in_flight = None;
                self.retry_at = self.frames + RETRY_INTERVAL_FRAMES;
                SmokeAction::Wait
            }
            Some(Err(e)) => SmokeAction::Exit(Err(e.clone())),
            None if self.frames - at >= CAPTURE_TIMEOUT_FRAMES => SmokeAction::Exit(Err(format!(
                "screenshot not saved within {CAPTURE_TIMEOUT_FRAMES} frames"
            ))),
            None => SmokeAction::Wait,
        }
    }
}

/// Whether a captured RGBA8 frame contains the 3D scene rather than only the
/// clear colour. The camera frames the light-blue sphere at the horizontal centre, 3/8 down
/// the frame; before its pipelines are ready that patch is the neutral clear
/// colour (or at most the grey-blue floor), and the HUD never covers it, so
/// the HUD alone can't satisfy it.
pub fn scene_rendered(rgba: &[u8], width: u32, height: u32) -> bool {
    // Upper-centre of the sphere (the lit side), a fixed fraction of the frame.
    let Some(patch) = sample_patch(
        rgba,
        width,
        height,
        width / 2,
        (u64::from(height) * 3 / 8) as u32,
    ) else {
        return false;
    };
    let (mut r, mut b, mut n) = (0u64, 0u64, 0u64);
    for i in patch {
        r += u64::from(rgba[i]);
        b += u64::from(rgba[i + 2]);
        n += 1;
    }
    // The lit sphere is strongly blue-dominant; clear colour and floor are not.
    n > 0 && b / n >= r / n + SCENE_BLUE_MARGIN
}

/// Half-size of the square sample patches.
const HALF: u32 = 8;

/// Byte offsets of the first channel of every pixel in the `2*HALF` square
/// centred on `(cx, cy)`, or `None` unless the whole square lies inside a
/// `width` x `height` frame and `rgba` really holds that many bytes. Every
/// subtraction and index is checked, so any capture size is safe.
fn sample_patch(
    rgba: &[u8],
    width: u32,
    height: u32,
    cx: u32,
    cy: u32,
) -> Option<impl Iterator<Item = usize>> {
    let (x0, y0) = (cx.checked_sub(HALF)?, cy.checked_sub(HALF)?);
    let (x1, y1) = (cx.checked_add(HALF)?, cy.checked_add(HALF)?);
    if x1 > width || y1 > height {
        return None;
    }
    let needed = u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(4)?;
    if (rgba.len() as u64) < needed {
        return None;
    }
    let w = width as usize;
    Some((y0..y1).flat_map(move |y| (x0..x1).map(move |x| (y as usize * w + x as usize) * 4)))
}

/// Whether the mikui overlay is present in a captured RGBA8 frame: a patch in
/// an empty corner of the HUD panel (right of the title, clear of every row)
/// must be the panel's near-white fill. No 3D content is that bright and
/// neutral (the floor is grey-blue, the clear colour dark), so this fails
/// when `mikui_overlay` is not drawn at all.
pub fn hud_rendered(rgba: &[u8], width: u32, height: u32) -> bool {
    let panel = HudLayout::new(Size::new(width as f32, height as f32)).panel;
    // Float -> int casts saturate (negative/NaN -> 0), and the patch check
    // below rejects anything that does not fit the frame.
    let (cx, cy) = (
        (panel.width_end() - 40.0).max(0.0) as u32,
        (panel.origin.y + 30.0).max(0.0) as u32,
    );
    let Some(patch) = sample_patch(rgba, width, height, cx, cy) else {
        return false;
    };
    for i in patch {
        let px = &rgba[i..i + 3];
        let (lo, hi) = (*px.iter().min().unwrap(), *px.iter().max().unwrap());
        if lo < HUD_MIN_CHANNEL || hi - lo > HUD_MAX_SPREAD {
            return false;
        }
    }
    true
}

/// Every channel of the panel fill must be at least this bright...
pub const HUD_MIN_CHANNEL: u8 = 225;
/// ...and the colour at most this far from neutral grey.
pub const HUD_MAX_SPREAD: u8 = 12;

/// Minimum mean (blue - red) over the centre patch that counts as "scene".
pub const SCENE_BLUE_MARGIN: u64 = 50;

/// Confirm the screenshot artifact really exists and is non-empty.
pub fn verify_artifact(path: &Path) -> Result<(), String> {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() > 0 => Ok(()),
        Ok(_) => Err(format!("{} is empty or not a file", path.display())),
        Err(e) => Err(format!("{} not written: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: CaptureOutcome = Ok(Frame::Ready);
    const MISSING: CaptureOutcome = Ok(Frame::SceneMissing);

    fn run_until_action(smoke: &mut Smoke, outcome: Option<&CaptureOutcome>) -> SmokeAction {
        loop {
            match smoke.step(outcome) {
                SmokeAction::Wait => {}
                a => return a,
            }
        }
    }

    fn patch(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
        (0..width * height)
            .flat_map(|_| [rgb[0], rgb[1], rgb[2], 255])
            .collect()
    }

    #[test]
    fn never_exits_before_capture_is_confirmed() {
        let mut s = Smoke::default();
        assert_eq!(run_until_action(&mut s, None), SmokeAction::RequestCapture);
        for _ in 0..90 {
            assert_eq!(s.step(None), SmokeAction::Wait);
        }
    }

    #[test]
    fn exits_success_only_after_scene_saved() {
        let mut s = Smoke::default();
        run_until_action(&mut s, None);
        assert_eq!(s.step(Some(&READY)), SmokeAction::Exit(Ok(())));
    }

    #[test]
    fn capture_without_scene_is_not_success_and_retries() {
        let mut s = Smoke::default();
        run_until_action(&mut s, None);
        // HUD/background-only capture: must not exit; must ask again later.
        assert_eq!(s.step(Some(&MISSING)), SmokeAction::Wait);
        assert_eq!(run_until_action(&mut s, None), SmokeAction::RequestCapture);
        assert_eq!(s.step(Some(&READY)), SmokeAction::Exit(Ok(())));
    }

    #[test]
    fn scene_that_never_appears_times_out_with_error() {
        let mut s = Smoke::default();
        let mut requests = 0;
        let action = loop {
            match s.step(Some(&MISSING)) {
                SmokeAction::RequestCapture => requests += 1,
                SmokeAction::Wait => {}
                a => break a,
            }
        };
        assert!(requests > 1, "should retry, got {requests}");
        assert!(matches!(action, SmokeAction::Exit(Err(_))), "{action:?}");
    }

    #[test]
    fn save_failure_propagates_as_error() {
        let mut s = Smoke::default();
        run_until_action(&mut s, None);
        let err: Result<(), String> = Err("disk full".into());
        let outcome: CaptureOutcome = err.clone().map(|()| Frame::Ready);
        assert_eq!(s.step(Some(&outcome)), SmokeAction::Exit(err));
    }

    #[test]
    fn timeout_without_capture_is_error() {
        let mut s = Smoke::default();
        run_until_action(&mut s, None);
        let action = run_until_action(&mut s, None);
        assert!(matches!(action, SmokeAction::Exit(Err(_))), "{action:?}");
    }

    #[test]
    fn clear_colour_only_frame_is_not_a_rendered_scene() {
        assert!(!scene_rendered(&patch(64, 64, [43, 44, 47]), 64, 64));
        assert!(!scene_rendered(&patch(4, 4, [0, 0, 255]), 4, 4));
        assert!(!scene_rendered(&[], 64, 64));
    }

    #[test]
    fn floor_without_sphere_is_not_a_rendered_scene() {
        // Grey-blue floor (sampled from a real capture) must not pass alone.
        assert!(!scene_rendered(&patch(64, 64, [118, 126, 140]), 64, 64));
    }

    #[test]
    fn lit_sphere_frame_is_a_rendered_scene() {
        assert!(scene_rendered(&patch(64, 64, [70, 160, 220]), 64, 64));
    }

    /// A 1280x720 frame: grey-blue floor everywhere, with the HUD panel's
    /// near-white fill painted over its rect when `hud` is set.
    fn frame_with(hud: bool) -> Vec<u8> {
        let (w, h) = (1280u32, 720u32);
        let panel = HudLayout::new(Size::new(w as f32, h as f32)).panel;
        let mut px = patch(w, h, [113, 123, 137]);
        if hud {
            for y in panel.origin.y as u32..panel.height_end() as u32 {
                for x in panel.origin.x as u32..panel.width_end() as u32 {
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 3].copy_from_slice(&[247, 247, 245]);
                }
            }
        }
        px
    }

    #[test]
    fn frame_with_hud_panel_is_a_rendered_hud() {
        assert!(hud_rendered(&frame_with(true), 1280, 720));
    }

    #[test]
    fn scene_only_frame_without_the_overlay_is_not_a_rendered_hud() {
        // What a build with `mikui_overlay` disabled produces: floor only.
        assert!(!hud_rendered(&frame_with(false), 1280, 720));
        assert!(!hud_rendered(&[], 1280, 720));
        assert!(!hud_rendered(&patch(4, 4, [247, 247, 245]), 4, 4));
    }

    #[test]
    fn missing_overlay_times_out_with_a_hud_specific_error() {
        let mut s = Smoke::default();
        let outcome: CaptureOutcome = Ok(Frame::HudMissing);
        let result = loop {
            if let SmokeAction::Exit(r) = s.step(Some(&outcome)) {
                break r;
            }
        };
        assert!(result.unwrap_err().contains("overlay missing"));
    }

    #[test]
    fn verifiers_never_panic_for_any_capture_size() {
        // Regression: heights 16..=21 passed the old size check but made
        // `cy - HALF` underflow. Sweep a wide grid, including degenerate and
        // truncated buffers; both verifiers must just return a bool.
        for w in (0..=40).chain([63, 64, 300, 1279, 1280]) {
            for h in (0..=40).chain([63, 64, 719, 720]) {
                let full = patch(w, h, [247, 247, 245]);
                let blue = patch(w, h, [70, 160, 220]);
                for buf in [&full[..], &blue[..], &full[..full.len() / 2], &[]] {
                    let _ = scene_rendered(buf, w, h);
                    let _ = hud_rendered(buf, w, h);
                }
            }
        }
        assert!(!scene_rendered(&patch(64, 18, [70, 160, 220]), 64, 18));
        assert!(!scene_rendered(&patch(64, 21, [70, 160, 220]), 64, 21));
        // Overflowing dimensions are rejected, not wrapped.
        assert!(!scene_rendered(&[0; 16], u32::MAX, u32::MAX));
        assert!(!hud_rendered(&[0; 16], u32::MAX, u32::MAX));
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
