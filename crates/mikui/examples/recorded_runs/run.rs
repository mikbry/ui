//! The recorder. What it measures is in the report; what an application would
//! write is in `large_data.rs` and `live_table.rs`.

use crate::large_data::{self, Note};
use mikui::prelude::*;
use mikui_graphics::{DebugInput, Delivered, FrameOutcome};
use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fmt::Write as _;
use std::process::{Command, ExitCode};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

#[path = "../../../../examples/performance-baseline/footprint.rs"]
mod footprint;
#[path = "../live_table.rs"]
#[allow(dead_code)]
mod live_table;

type Failure = Box<dyn Error>;

/// No event may keep the interface thread busy longer than this.
const LIMIT: Duration = Duration::from_millis(16);
/// Events before this are the start of the window, not the run at rest.
const SETTLE: Duration = Duration::from_secs(5);
/// Processor time at rest is counted from this long after the first event: a
/// new AppKit window keeps its loop turning for about 9 s after it is shown,
/// also without any code of ours.
const REST: Duration = Duration::from_secs(10);
/// The longest the large-data run streams before the window is closed.
const STREAM: u64 = 30;
/// Memory that must be free for the large data.
const NEEDED: u64 = 8 << 30;
const KINDS: [&str; 10] = [
    "started", "wake", "waiting", "timer", "redraw", "resized", "input", "close", "native", "other",
];
/// Histogram steps of 0.05 ms up to 50 ms; the last one holds what is longer.
const BUCKETS: usize = 1001;
const STEP_US: u128 = 50;
/// How many events over the limit are listed; all are counted.
const LISTED: usize = 200;

/// Times of one kind of event, in a fixed space however long the run is.
struct Times {
    buckets: Vec<u32>,
    count: u64,
    max: Duration,
}

impl Times {
    fn new() -> Self {
        Self {
            buckets: vec![0; BUCKETS],
            count: 0,
            max: Duration::ZERO,
        }
    }

    fn add(&mut self, time: Duration) {
        let bucket = (time.as_micros() / STEP_US).min(BUCKETS as u128 - 1);
        self.buckets[bucket as usize] += 1;
        self.count += 1;
        self.max = self.max.max(time);
    }

    /// Nearest rank, as the upper edge of its step, never above the maximum.
    fn percentile(&self, percent: u64) -> f64 {
        let rank = (self.count * percent).div_ceil(100).max(1);
        let mut seen = 0;
        for (bucket, &count) in self.buckets.iter().enumerate() {
            seen += u64::from(count);
            if seen >= rank && bucket + 1 < BUCKETS {
                let edge = Duration::from_micros((bucket as u64 + 1) * STEP_US as u64);
                return ms(edge.min(self.max));
            }
        }
        ms(self.max)
    }

    fn json(&self) -> String {
        format!(
            r#"{{"median":{:.2},"p95":{:.2},"p99":{:.2},"max":{:.2}}}"#,
            self.percentile(50),
            self.percentile(95),
            self.percentile(99),
            ms(self.max)
        )
    }
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

#[derive(Clone, Copy, Default)]
struct Minute {
    events: u64,
    drawn: u64,
    skipped: u64,
    over: u64,
    busy_max: Duration,
}

struct Stats {
    origin: Option<(Instant, u128)>,
    busy: Vec<Times>,
    wait: Vec<Times>,
    /// Both together: how long the event kept the interface thread.
    elapsed: Vec<Times>,
    elapsed_over_after_first_frame: u64,
    after_settle: [u64; KINDS.len()],
    drawn: u64,
    skipped: u64,
    skipped_after_drawn: u64,
    minutes: Vec<Minute>,
    over: u64,
    over_after_first_frame: u64,
    listed: Vec<String>,
    closed_at: Option<(Instant, Duration)>,
}

impl Stats {
    fn new(minutes: usize) -> Self {
        Self {
            origin: None,
            busy: KINDS.iter().map(|_| Times::new()).collect(),
            wait: KINDS.iter().map(|_| Times::new()).collect(),
            elapsed: KINDS.iter().map(|_| Times::new()).collect(),
            elapsed_over_after_first_frame: 0,
            after_settle: [0; KINDS.len()],
            drawn: 0,
            skipped: 0,
            skipped_after_drawn: 0,
            minutes: vec![Minute::default(); minutes],
            over: 0,
            over_after_first_frame: 0,
            listed: Vec::with_capacity(LISTED),
            closed_at: None,
        }
    }

    fn add(&mut self, event: &Delivered, closing: bool) {
        let (origin, epoch) = *self.origin.get_or_insert_with(|| {
            let since = event.started.elapsed().as_millis();
            (event.started, epoch_ms().saturating_sub(since))
        });
        let at = event.started.saturating_duration_since(origin);
        let busy = event.total.saturating_sub(event.drawable_wait);
        let kind = KINDS
            .iter()
            .position(|&kind| kind == event.kind)
            .unwrap_or(KINDS.len() - 1);
        self.busy[kind].add(busy);
        self.wait[kind].add(event.drawable_wait);
        self.elapsed[kind].add(event.total);
        if at >= SETTLE && !closing {
            self.after_settle[kind] += 1;
        }
        // Before this event's own frame.
        let after_first_frame = self.drawn > 0;
        self.elapsed_over_after_first_frame += u64::from(after_first_frame && event.total > LIMIT);
        let last = self.minutes.len() - 1;
        let minute = &mut self.minutes[(at.as_secs() as usize / 60).min(last)];
        minute.events += 1;
        minute.busy_max = minute.busy_max.max(busy);
        match event.frame {
            Some(FrameOutcome::Drawn) => {
                self.drawn += 1;
                minute.drawn += 1;
            }
            Some(FrameOutcome::Skipped) => {
                self.skipped += 1;
                minute.skipped += 1;
                self.skipped_after_drawn += u64::from(after_first_frame);
            }
            None => {}
        }
        if event.kind == "close" {
            self.closed_at = Some((event.started, busy));
        }
        if busy > LIMIT {
            minute.over += 1;
            self.over += 1;
            self.over_after_first_frame += u64::from(after_first_frame);
            if self.listed.len() < LISTED {
                self.listed.push(format!(
                    r#"{{"epoch_ms":{},"at_s":{:.3},"kind":"{}","busy_ms":{:.2},"drawable_wait_ms":{:.2},"frame":"{:?}","before_first_frame":{}}}"#,
                    epoch + at.as_millis(),
                    at.as_secs_f64(),
                    event.kind,
                    ms(busy),
                    ms(event.drawable_wait),
                    event.frame,
                    !after_first_frame,
                ));
            }
        }
    }

    fn json(&self) -> String {
        let mut kinds = Vec::new();
        for (index, kind) in KINDS.iter().enumerate() {
            if self.busy[index].count > 0 {
                kinds.push(format!(
                    r#""{kind}":{{"count":{},"after_settle":{},"busy_ms":{},"drawable_wait_ms":{},"elapsed_ms":{}}}"#,
                    self.busy[index].count,
                    self.after_settle[index],
                    self.busy[index].json(),
                    self.wait[index].json(),
                    self.elapsed[index].json()
                ));
            }
        }
        let used = self.minutes.iter().rposition(|m| m.events > 0);
        let minutes: Vec<_> = self.minutes[..used.map_or(0, |last| last + 1)]
            .iter()
            .map(|m| {
                format!(
                    r#"{{"events":{},"drawn":{},"skipped":{},"over_limit":{},"busy_max_ms":{:.2}}}"#,
                    m.events,
                    m.drawn,
                    m.skipped,
                    m.over,
                    ms(m.busy_max)
                )
            })
            .collect();
        format!(
            r#""events":{},"events_after_settle":{},"settle_s":{},"by_kind":{{{}}},"frames":{{"drawn":{},"skipped":{},"skipped_after_first_drawn":{}}},"by_minute":[{}],"over_limit":{{"limit_ms":{},"count":{},"after_first_frame":{},"with_drawable_wait_after_first_frame":{},"events":[{}]}}"#,
            self.busy.iter().map(|t| t.count).sum::<u64>(),
            self.after_settle.iter().sum::<u64>(),
            SETTLE.as_secs(),
            kinds.join(","),
            self.drawn,
            self.skipped,
            self.skipped_after_drawn,
            minutes.join(","),
            LIMIT.as_millis(),
            self.over,
            self.over_after_first_frame,
            self.elapsed_over_after_first_frame,
            self.listed.join(",")
        )
    }
}

fn epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

/// Processor time of this process so far, in seconds.
fn cpu_seconds() -> Result<f64, Failure> {
    let out = Command::new("ps")
        .args(["-o", "cputime=", "-p"])
        .arg(std::process::id().to_string())
        .output()?;
    let text = String::from_utf8(out.stdout)?;
    // `[[hours:]minutes:]seconds`.
    let mut seconds = 0.0;
    for part in text.trim().split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>()?;
    }
    Ok(seconds)
}

/// Memory that could be given to this process without swapping.
fn available_bytes() -> Result<u64, Failure> {
    if cfg!(target_os = "linux") {
        let info = std::fs::read_to_string("/proc/meminfo")?;
        let line = info
            .lines()
            .find_map(|line| line.strip_prefix("MemAvailable:"))
            .ok_or("no MemAvailable")?;
        let kib: u64 = line.trim().trim_end_matches(" kB").parse()?;
        return Ok(kib * 1024);
    }
    let out = Command::new("vm_stat").output()?;
    let text = String::from_utf8(out.stdout)?;
    let number = |text: &str| {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u64>()
    };
    let page = number(text.lines().next().ok_or("no output from vm_stat")?)?;
    let mut pages = 0;
    for key in [
        "Pages free:",
        "Pages inactive:",
        "Pages speculative:",
        "Pages purgeable:",
    ] {
        let line = text.lines().find_map(|line| line.strip_prefix(key));
        pages += number(line.ok_or("vm_stat lacks a count")?)?;
    }
    Ok(pages * page)
}

fn footprint_json() -> Result<String, Failure> {
    Ok(match footprint::footprint()? {
        Some((current, peak)) => {
            format!(r#"{{"footprint_bytes":{current},"footprint_peak_bytes":{peak}}}"#)
        }
        None => "null".into(),
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Large,
    LargeCloseLoading,
    Table(Option<Duration>),
}

/// What the large data told, from any thread.
#[derive(Default)]
struct Large {
    addresses: Vec<(&'static str, usize)>,
    percent: u32,
    loaded: Option<Duration>,
    accepted: u64,
    refused: u64,
    freed: Option<(Duration, thread::ThreadId)>,
}

impl Large {
    fn note(&mut self, note: Note) {
        match note {
            // Each observer once for each address it saw.
            Note::Address { by, at } => {
                if !self.addresses.contains(&(by, at)) && self.addresses.len() < 16 {
                    self.addresses.push((by, at));
                }
            }
            Note::Percent(percent) => self.percent = percent,
            Note::Loaded(took) => self.loaded = Some(took),
            Note::Piece { accepted: true } => self.accepted += 1,
            Note::Piece { accepted: false } => self.refused += 1,
            Note::Freed { took, on } => self.freed = Some((took, on)),
        }
    }
}

struct Args {
    name: String,
    mode: Mode,
    seconds: u64,
    out: String,
}

fn arguments() -> Result<Args, Failure> {
    let usage = "run this through scripts/record-real-window.sh: \
                 --record <mode> --seconds <N> --out <file>";
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [record, name, seconds_flag, seconds, out_flag, out] = args.as_slice() else {
        return Err(usage.into());
    };
    if record != "--record" || seconds_flag != "--seconds" || out_flag != "--out" {
        return Err(usage.into());
    }
    let mode = match name.as_str() {
        "large" => Mode::Large,
        "large-close-loading" => Mode::LargeCloseLoading,
        "table-10" => Mode::Table(Some(Duration::from_millis(100))),
        "table-1000" => Mode::Table(Some(Duration::from_millis(1))),
        "table-idle" => Mode::Table(None),
        _ => return Err(usage.into()),
    };
    Ok(Args {
        name: name.clone(),
        mode,
        seconds: seconds.parse()?,
        out: out.clone(),
    })
}

/// Counts of the live table.
#[derive(Default)]
struct Feed {
    accepted: AtomicU64,
    full: AtomicU64,
}

/// Update the table every `every`, keeping to the times however late one is.
fn feed(remote: Remote<Vec<live_table::Record>>, every: Duration, counts: Arc<Feed>) {
    thread::spawn(move || {
        let mut next = Instant::now();
        while !remote.is_closed() {
            next += every;
            match next.checked_duration_since(Instant::now()) {
                Some(early) => thread::sleep(early),
                // Far behind, as after a sleep of the machine: start over.
                None if next.elapsed() > Duration::from_secs(1) => next = Instant::now(),
                None => {}
            }
            if remote.update(live_table::change).is_ok() {
                counts.accepted.fetch_add(1, SeqCst);
            } else if !remote.is_closed() {
                counts.full.fetch_add(1, SeqCst);
            }
        }
    });
}

fn record(args: &Args) -> Result<(), Failure> {
    if std::env::var_os("CI").is_some() {
        return Err("a recorded run is not for CI".into());
    }
    let large = matches!(args.mode, Mode::Large | Mode::LargeCloseLoading);
    let available = available_bytes()?;
    if large && available < NEEDED {
        return Err(format!("{available} bytes of memory are available, {NEEDED} needed").into());
    }
    let start_memory = footprint_json()?;
    let start_cpu = cpu_seconds()?;
    let started = Instant::now();

    // Not the system's: records are compared with earlier ones, made in light.
    let app = Application::new()?.appearance(ThemeMode::Light);
    // Nothing reads it: setting it wakes the window and runs no view.
    let wake = app.state(0_u32).remote();
    let (arm, armed) = mpsc::channel::<()>();
    let due = Arc::new(AtomicBool::new(false));
    let delay = match args.mode {
        Mode::Large => Duration::from_secs(args.seconds.min(STREAM)),
        Mode::LargeCloseLoading => Duration::ZERO,
        Mode::Table(_) => Duration::from_secs(args.seconds),
    };

    let runs = Rc::new(Cell::new(0_u64));
    let shown = Rc::new(Cell::new((0_u64, 0_u64)));
    let counts = Arc::new(Feed::default());
    let told = Arc::new(Mutex::new(Large::default()));

    let title = Window::new().title("Recorded run");
    let window = if let Mode::Table(every) = args.mode {
        let records = app.state(live_table::records());
        if let Some(every) = every {
            feed(records.remote(), every, Arc::clone(&counts));
        }
        arm.send(())?;
        let (runs, shown) = (Rc::clone(&runs), Rc::clone(&shown));
        title.view(move |cx| {
            runs.set(runs.get() + 1);
            let updates = records.read(|records| records[0].updates);
            let (last, changes) = shown.get();
            shown.set((updates, changes + u64::from(updates != last)));
            live_table::table_view(cx, records)
        })
    } else {
        let told = Arc::clone(&told);
        let close_loading = args.mode == Mode::LargeCloseLoading;
        let arm = Mutex::new(Some(arm.clone()));
        let notes: large_data::Notes = Arc::new(move |note| {
            let ready = match note {
                Note::Percent(percent) => close_loading && percent >= 25,
                Note::Loaded(_) => !close_loading,
                _ => false,
            };
            told.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .note(note);
            if ready {
                if let Some(arm) = arm.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    let _ = arm.send(());
                }
            }
        });
        let screen = large_data::start(&app, Arc::clone(&notes));
        let runs = Rc::clone(&runs);
        title.view(move |cx| {
            runs.set(runs.get() + 1);
            large_data::view(cx, screen, &notes)
        })
    };

    // Both readings are off the interface thread.
    let (first, first_seen) = mpsc::channel::<()>();
    let rest_from = Arc::new(Mutex::new(None::<(Instant, f64)>));
    let from = Arc::clone(&rest_from);
    thread::spawn(move || {
        if first_seen.recv().is_ok() {
            thread::sleep(REST);
            if let Ok(cpu) = cpu_seconds() {
                *from.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), cpu));
            }
        }
    });
    // Stays `null` when the window is closed before the rest begins.
    let at_rest = Arc::new(Mutex::new(String::from("null")));
    let rested = Arc::clone(&at_rest);

    // Read off the interface thread, just before the window is closed. Not
    // while the data loads: the load would go on until the reading ends.
    let read_memory = args.mode != Mode::LargeCloseLoading;
    let before_close = Arc::new(Mutex::new(String::from("null")));
    let closer = Arc::clone(&due);
    let last = Arc::clone(&before_close);
    thread::spawn(move || {
        if armed.recv().is_ok() {
            thread::sleep(delay);
            // Before the memory reading, which takes processor time itself.
            let from = rest_from
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some((from, before)) = from {
                if let Ok(after) = cpu_seconds() {
                    let (cpu, wall) = (after - before, from.elapsed().as_secs_f64());
                    *rested.lock().unwrap_or_else(PoisonError::into_inner) = format!(
                        r#"{{"from_s":{},"cpu_s":{cpu:.2},"wall_s":{wall:.2},"percent_of_one_core":{:.2}}}"#,
                        REST.as_secs(),
                        cpu / wall * 100.0
                    );
                }
            }
            if read_memory {
                if let Ok(memory) = footprint_json() {
                    *last.lock().unwrap_or_else(PoisonError::into_inner) = memory;
                }
            }
            closer.store(true, SeqCst);
            let _ = wake.set(1);
        }
    });
    // Nothing should take this long; a run that hangs must still end.
    let longest = delay + Duration::from_secs(200);
    thread::spawn(move || {
        thread::sleep(longest);
        eprintln!("recorded_runs: the window did not close; giving up");
        std::process::exit(1);
    });

    // All of it is allocated before the window exists.
    let stats = Rc::new(RefCell::new(Stats::new(delay.as_secs() as usize / 60 + 8)));
    let measured = Rc::clone(&stats);
    let asked = Rc::new(Cell::new(false));
    // View runs up to the last redraw, and the most from one to the next.
    let between = Rc::new(Cell::new((0_u64, 0_u64)));
    let (asking, counting, ran) = (Rc::clone(&asked), Rc::clone(&between), Rc::clone(&runs));
    let mut first = Some(first);
    mikui_graphics::__debug_measure_next_run(move |event| {
        if let Some(first) = first.take() {
            let _ = first.send(());
        }
        if event.kind == "redraw" {
            let (before, most) = counting.get();
            counting.set((ran.get(), most.max(ran.get() - before)));
        }
        let closing = due.load(SeqCst);
        measured.borrow_mut().add(event, closing);
        let close = closing && !asking.get() && event.kind == "wake";
        asking.set(asking.get() || close);
        close.then_some(DebugInput::Close)
    });
    app.window(window).run()?;
    let returned = Instant::now();

    // The worker drops the data once the states are gone.
    let waited = Instant::now();
    if large {
        while told
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .freed
            .is_none()
            && waited.elapsed() < Duration::from_secs(20)
        {
            thread::sleep(Duration::from_millis(1));
        }
    }
    let wall = started.elapsed().as_secs_f64();
    let cpu = cpu_seconds()? - start_cpu;
    let end_memory = footprint_json()?;

    let stats = stats.borrow();
    if stats.busy.iter().all(|times| times.count == 0) {
        return Err("no event was recorded: no window opened (is HEADLESS set?)".into());
    }
    if !asked.get() {
        return Err("the window was closed before the run was over".into());
    }
    let (closed_at, close_busy) = stats.closed_at.ok_or("the window was not closed")?;
    let close_to_return = returned.duration_since(closed_at);
    let mut json = format!(
        r#"{{"mode":"{}","seconds":{},"build_profile":"{}","available_bytes":{available},{},"close":{{"event_busy_ms":{:.2},"until_run_returns_ms":{:.2}}},"view_runs":{},"most_view_runs_between_redraws":{}"#,
        args.name,
        args.seconds,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        stats.json(),
        ms(close_busy),
        ms(close_to_return),
        runs.get(),
        between.get().1,
    );
    if large {
        let told = told.lock().unwrap_or_else(PoisonError::into_inner);
        let addresses: Vec<_> = told
            .addresses
            .iter()
            .map(|(by, at)| format!(r#"{{"by":"{by}","address":"{at:#x}"}}"#))
            .collect();
        let same = told.addresses.windows(2).all(|pair| pair[0].1 == pair[1].1);
        let freed = told.freed.ok_or("the data was not dropped")?;
        if args.mode == Mode::LargeCloseLoading && told.loaded.is_some() {
            return Err("the data was loaded before the window was closed".into());
        }
        write!(
            json,
            r#","data":{{"bytes":{},"percent_loaded":{},"load_ms":{},"addresses":[{}],"same_address":{same},"freed_off_interface_thread":{},"free_ms":{:.2},"pieces_accepted":{},"pieces_refused":{}}}"#,
            large_data::BYTES,
            told.percent,
            told.loaded
                .map_or("null".into(), |took| format!("{:.1}", ms(took))),
            addresses.join(","),
            freed.1 != thread::current().id(),
            ms(freed.0),
            told.accepted,
            told.refused,
        )?;
    } else {
        let (applied, changes) = shown.get();
        write!(
            json,
            r#","updates":{{"accepted":{},"full":{},"last_applied_the_view_saw":{applied},"view_runs_with_new_data":{changes}}}"#,
            counts.accepted.load(SeqCst),
            counts.full.load(SeqCst),
        )?;
    }
    writeln!(
        json,
        r#","memory":{{"at_start":{start_memory},"before_close":{},"after_run":{end_memory}}},"processor":{{"cpu_s":{cpu:.2},"wall_s":{wall:.2},"percent_of_one_core":{:.2}}},"processor_at_rest":{}}}"#,
        before_close.lock().unwrap_or_else(PoisonError::into_inner),
        cpu / wall * 100.0,
        at_rest.lock().unwrap_or_else(PoisonError::into_inner),
    )?;
    std::fs::write(&args.out, json)?;
    Ok(())
}

pub fn main() -> ExitCode {
    match arguments().and_then(|args| record(&args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("recorded_runs: {error}");
            ExitCode::FAILURE
        }
    }
}
