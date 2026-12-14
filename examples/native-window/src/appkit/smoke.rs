//! Foreground-only driver. All work goes through the interactive event loop.
use mikui_native::appkit::{AppKitWake, AppKitWindow};
use mikui_runtime::NodeKind;
use mikui_wgpu::appkit::AppKitTextWindow;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) struct Proof {
    wake: AppKitWake,
    start: Instant,
    stage: u8,
    frames: usize,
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
            idle: None,
            watchdog,
        }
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
                window.__debug_post_click(
                    (rect.origin.x + 12.0).into(),
                    (rect.origin.y + rect.size.height / 2.0).into(),
                );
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
                window.__debug_post_key(48, "\t");
            }
            4 if focus == Some(hits[1].node) => window.set_content_size([427.0, 269.0]),
            5 if metrics.logical_size == [427.0, 269.0] => {
                assert_eq!(focus, Some(hits[1].node));
                assert!(hits[0].rect.size.width < 427.0);
                window.set_content_size([731.0, 405.0]);
            }
            6 if metrics.logical_size == [731.0, 405.0] => {
                assert!(hits[0].rect.size.width > 427.0);
                window.__debug_post_key(53, "\u{1b}");
            }
            7 if focus.is_none() => {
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
            8 => {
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
        assert_eq!(self.stage, 9);
        assert!(!self.wake.request_redraw());
        println!(
            "native-window AppKit passed: {} frames, focus, edit, resize, idle wake, teardown",
            self.frames
        );
    }
}
