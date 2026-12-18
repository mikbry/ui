//! Foreground-only driver. All work goes through the interactive event loop.
use mikui_core::error::MikuiError;
use mikui_graphics::appkit::AppKitTextWindow;
use mikui_native::appkit::{AppKitEvent, AppKitInput, AppKitWake, AppKitWindow};
use mikui_runtime::NodeKind;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) struct Proof {
    wake: AppKitWake,
    start: Instant,
    stage: u8,
    frames: usize,
    skips: u8,
    idle: Option<std::thread::JoinHandle<Instant>>,
    watchdog: mpsc::Sender<()>,
}

impl Proof {
    pub fn new(wake: AppKitWake) -> Self {
        let start = Instant::now();
        let (watchdog, done) = mpsc::channel();
        let timeout = wake.clone();
        std::thread::spawn(move || {
            if matches!(
                done.recv_timeout(Duration::from_secs(15)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                timeout.request_redraw();
                if matches!(
                    done.recv_timeout(Duration::from_secs(5)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    eprintln!("native-window AppKit smoke failed to stop");
                    std::process::exit(1);
                }
            }
        });
        Self {
            wake,
            start,
            stage: 0,
            frames: 0,
            skips: 0,
            idle: None,
            watchdog,
        }
    }

    pub fn handle(
        &mut self,
        window: &AppKitWindow,
        host: &mut AppKitTextWindow<'_>,
        event: AppKitEvent<'_>,
    ) -> Result<bool, MikuiError> {
        if self.stage == 6 && matches!(event, AppKitEvent::BeforeWaiting) {
            let hits = host.hit_test_entries().to_vec();
            assert!(host.__debug_skip_draw()?);
            assert!(host.__debug_drawable_timeout_enabled());
            assert_eq!(host.hit_test_entries(), hits);
            assert!(hits[0].rect.size.width < 427.0);
            self.skips += 1;
            match self.skips {
                1 => {} // Only the retry source can request the next attempt.
                2 => {
                    // The worker redraw exhausted its retry. Resizing must
                    // give the next failed frame a new retry of its own.
                    assert!(!host.__debug_skip_draw()?);
                    window.set_content_size([731.0, 405.0]);
                }
                3 => {
                    let metrics = window.content_view().metrics();
                    assert_eq!(metrics.logical_size, [731.0, 405.0]);
                    let [w, h] = metrics.backing_size.map(|size| size.round() as u32);
                    assert_eq!(host.surface_size(), Some((w, h)));
                    self.stage += 1;
                }
                _ => unreachable!(),
            }
            return Ok(false);
        }
        if let (9 | 10, AppKitEvent::BeforeDispatch(native)) = (self.stage, &event) {
            let input = native.snapshot(&window.input_session()).map(|s| s.input());
            if let Some(AppKitInput::PointerButton {
                button: 0, pressed, ..
            }) = input
            {
                let presented = host.handle(event)?;
                if self.stage == 9 {
                    assert!(pressed);
                    // Deliver the real resignation fence between native
                    // events, as if the window lost and regained key.
                    host.handle(AppKitEvent::ResignedKey)?;
                    assert_eq!(host.tree().focused_text_field(), None);
                    window.__debug_post_key(48, "\t");
                    window.__debug_post_mouse(2, 8.0, 8.0);
                } else {
                    assert!(!pressed);
                    assert_eq!(
                        host.tree().focused_text_field(),
                        Some(host.hit_test_entries()[0].node)
                    );
                    window.__debug_post_key(7, "x");
                }
                self.stage += 1;
                return Ok(presented);
            }
        }
        host.handle(event)
    }

    pub fn observe(&mut self, window: &AppKitWindow, host: &AppKitTextWindow<'_>, presented: bool) {
        assert!(
            self.start.elapsed() < Duration::from_secs(15),
            "AppKit smoke stalled at stage {}",
            self.stage
        );
        if !presented {
            return;
        }
        host.wait_for_gpu().unwrap();
        assert!(host.__debug_drawable_timeout_enabled());
        self.frames += 1;
        let metrics = window.content_view().metrics();
        let [w, h] = metrics.backing_size.map(|size| size.round() as u32);
        assert_eq!(host.surface_size(), Some((w, h)));
        let hits = host.hit_test_entries();
        assert_eq!(hits.len(), 2);
        let focus = host.tree().focused_text_field();
        println!("native-window AppKit frame={} stage={} points={:?} backing={:?} scale={} key={} focus={focus:?} presented GPU-complete",
            self.frames, self.stage, metrics.logical_size, metrics.backing_size, metrics.scale_factor, window.is_key());
        match self.stage {
            0 if window.is_key() => {
                let rect = hits[0].rect;
                let x = (rect.origin.x + 12.0).into();
                let y = (rect.origin.y + rect.size.height / 2.0).into();
                window.__debug_post_mouse(1, x, y);
                window.__debug_post_mouse(6, -8.0, y);
                window.__debug_post_mouse(6, x, y);
                window.__debug_post_mouse(2, x, y);
            }
            1 if focus == Some(hits[0].node) => window.__debug_post_key(7, "x"),
            2 => {
                let NodeKind::TextField(field) = &host.tree().get(hits[0].node).unwrap().kind
                else {
                    unreachable!()
                };
                assert_eq!(field.value, "x");
                window.__debug_post_key(51, "\u{7f}");
            }
            3 => {
                let NodeKind::TextField(field) = &host.tree().get(hits[0].node).unwrap().kind
                else {
                    unreachable!()
                };
                assert_eq!(field.value, "");
                // Transfer focus while holding a background press.
                window.__debug_post_mouse(1, 8.0, 8.0);
                window.__debug_post_key(48, "\t");
                window.__debug_post_mouse(2, 8.0, 8.0);
                window.__debug_post_mouse(2, 8.0, 8.0);
            }
            4 if focus == Some(hits[1].node) => window.set_content_size([427.0, 269.0]),
            5 if metrics.logical_size == [427.0, 269.0] => {
                assert_eq!(focus, Some(hits[1].node));
                assert!(hits[0].rect.size.width < 427.0);
                assert!(self.wake.request_redraw());
            }
            7 if metrics.logical_size == [731.0, 405.0] => {
                assert_eq!(focus, Some(hits[1].node));
                assert!(hits[0].rect.size.width > 427.0);
                assert!(self.wake.request_redraw());
            }
            8 => {
                window.__debug_post_mouse(1, 8.0, 8.0);
            }
            11 => {
                let NodeKind::TextField(field) = &host.tree().get(hits[0].node).unwrap().kind
                else {
                    unreachable!()
                };
                if field.value.is_empty() {
                    return;
                }
                assert_eq!(field.value, "x");
                window.__debug_post_click(8.0, 8.0);
            }
            12 if focus.is_none() => window.__debug_post_key(48, "\t"),
            13 if focus.is_some() => window.__debug_post_key(53, "\u{1b}"),
            14 if focus.is_none() => {
                let wake = self.wake.clone();
                self.idle = Some(std::thread::spawn(move || {
                    let start = Instant::now();
                    while !wake.__debug_is_waiting() {
                        assert!(start.elapsed() < Duration::from_secs(3));
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    std::thread::sleep(Duration::from_millis(200));
                    let resumed = Instant::now();
                    assert!(wake.request_redraw());
                    resumed
                }));
            }
            15 => {
                let idle = self.idle.take().unwrap();
                let presented = Instant::now();
                assert!(idle.join().unwrap() <= presented, "unexpected idle frame");
                window.close();
            }
            _ => return,
        }
        self.stage += 1;
    }

    pub fn finish(self) {
        self.watchdog.send(()).unwrap();
        assert_eq!(self.stage, 16);
        assert_eq!(self.skips, 3);
        assert!(!self.wake.request_redraw());
        println!(
            "native-window AppKit passed: {} frames, Metal timeout enabled, 3 injected skips, retry, stale release, focus, edit, resize, idle wake, teardown",
            self.frames
        );
    }
}
