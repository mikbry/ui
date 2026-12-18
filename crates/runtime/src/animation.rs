//! Shared animation timing, easing curves, and reduced-motion preference.
//!
//! Before this module, the only animation-capable primitive in the whole
//! workspace was `mikui-graphics`'s `DotAnimation` — a closed enum of named,
//! GPU-shader-driven *looping* patterns, unrelated to "animate from A to B
//! over N ms". The caret-blink timer (#351) *was* exactly this kind of
//! primitive in miniature (an anchor instant + pure phase functions), but
//! it lived bespoke inside `mikui-graphics::app` only, which is why
//! `mikui-web`'s wasm canvas never got a blink timer at all (#444) — there
//! was nothing backend-neutral to port it onto.
//!
//! This mirrors the shape of Zed's `gpui::Animation` (`duration`, `oneshot`,
//! `easing`), the reference architecture #425 names, with two deliberate
//! departures documented below.
//!
//! ## Why `mikui-runtime`, not `mikui-core`
//!
//! #425's own "Open design point" framed this as a value-type-in-core vs.
//! state-in-runtime split (mirroring `platform::PlatformHost` living in
//! `mikui-core`). That split does not type-check here: `crates/core/
//! Cargo.toml` depends on `mikui-runtime` (ADR 0005 made `mikui-runtime`
//! the foundational substrate crate; `mikui-core` sits above it and
//! re-exports runtime types — see `ButtonVariant`/`StyleClass` at
//! `mikui_core::lib`). A type defined in `mikui-core` could not be named by
//! a function in `mikui-runtime` without a dependency cycle. So the whole
//! primitive (value type + driver) lives here instead, exactly matching
//! where `ResolvedStyle` already lives (`mikui-runtime::style`) — the
//! Scope section's own fallback instruction. `mikui-core` re-exports it
//! (see `mikui_core::lib`) for the same historical-path reasons it
//! re-exports `ButtonVariant`/`StyleClass`.
//!
//! ## Why `elapsed: Duration`, not `(state, now: Instant)`
//!
//! #425's own sketch of the driver signature — `advance(state, animation,
//! now) -> (eased_delta, done)`, mirroring GPUI's `Instant`-based state —
//! does not type-check for every mikui backend: `std::time::Instant::now()`
//! panics on `wasm32-unknown-unknown`, and `mikui-runtime` has no wasm-safe
//! clock of its own (nor should it gain one — that's backend-specific
//! glue, not a portable contract). Every backend already owns a working
//! clock (`mikui-graphics`: `std::time::Instant`; `mikui-web`: `Performance::
//! now()`), so [`advance`] takes the one thing both clocks can produce —
//! `elapsed: Duration` since the animation's own anchor — and does the
//! pure phase math. Each backend keeps its own anchor (an `Instant` or an
//! `f64` millisecond timestamp) in whatever per-`NodeId` storage its own
//! render loop already maintains; `mikui-runtime` never sees the anchor
//! itself, only the elapsed span computed from it.
//!
//! ## Deferred: animation chaining
//!
//! GPUI's own `AnimationState` carries an `animation_ix` so several
//! `Animation`s can play in sequence. Nothing in #425's actual scope (the
//! caret blink) ever needs more than one animation active on a node at
//! once, so chaining is not implemented here — add it (a `&[Animation]`
//! plus an index, replayed the same way GPUI's `AnimationElement` does)
//! only once a real chained-animation consumer needs it.
//!
//! ## Deferred: per-node `HashMap<NodeId, _>` storage
//!
//! #425's Scope section recommends each backend keep a
//! `HashMap<NodeId, AnimationState>` (or similar) for concurrent
//! animations on different nodes. The caret blink only ever has one
//! active instance (whichever field is currently focused), so both ports
//! here keep a single scalar anchor field, matching the single
//! `caret_blink_anchor` field #351 already shipped — introduce the keyed
//! map when a second, genuinely concurrent consumer (e.g. a per-field
//! focus-ring fade) actually needs it. #457 lands exactly that
//! focus-ring fade as [`focus_ring_fade`]'s second real consumer, but
//! still only one field can ever hold keyboard focus at a time (the same
//! singleton invariant [`caret_blink`] already relies on), so it still
//! doesn't need the map either — both backends gained a second scalar
//! anchor (native's `focus_ring_fade_anchor`, web's
//! `focus_ring_fade_anchor_ms`), not a keyed collection. This stays
//! deferred until a consumer with genuinely concurrent per-node instances
//! (e.g. a button's hover-fade running while a separate field's
//! focus-ring is also fading) actually lands.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

#[cfg(target_arch = "wasm32")]
thread_local! {
    static REDUCED_MOTION_OBSERVER: std::cell::OnceCell<fn(bool)> =
        const { std::cell::OnceCell::new() };
}

/// Set the global preference for shared animations. The next sample uses
/// the new setting, including for animations already in progress.
pub fn set_reduced_motion(enabled: bool) {
    REDUCED_MOTION.store(enabled, Ordering::Relaxed);

    #[cfg(target_arch = "wasm32")]
    REDUCED_MOTION_OBSERVER.with(|observer| {
        if let Some(notify) = observer.get() {
            notify(enabled);
        }
    });
}

/// Connect the DOM backend's preference observer on the browser thread.
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub fn observe_reduced_motion(observer: fn(bool)) {
    REDUCED_MOTION_OBSERVER.with(|slot| {
        if slot.set(observer).is_ok() {
            observer(reduced_motion());
        }
    });
}

/// Whether shared animations currently use reduced motion. Defaults to `false`.
pub fn reduced_motion() -> bool {
    REDUCED_MOTION.load(Ordering::Relaxed)
}

/// Identity easing: `t` passed straight through. [`Animation::new`]'s
/// default — matches GPUI's own `Animation::new` default.
pub fn linear(t: f32) -> f32 {
    t
}

/// Quadratic ease-in. Starts slowly and accelerates toward the destination.
pub fn ease_in_quad(t: f32) -> f32 {
    t * t
}

/// Quadratic ease-out. Starts quickly and slows toward the destination.
pub fn ease_out_quad(t: f32) -> f32 {
    t * (2.0 - t)
}

/// An easing curve: maps a linear `[0, 1]` progress fraction to an eased
/// `[0, 1]` one. A plain function pointer (not a boxed closure) —
/// `mikui-runtime` is the FFI-safe substrate layer (see `ActionRegistry`'s
/// own doc for why closures never cross that boundary); an `Animation`
/// value needs to be constructible and comparable without smuggling a
/// closure through C/Python bindings the way an `Rc<dyn Fn>` would.
pub type Easing = fn(f32) -> f32;

/// A shared, backend-agnostic description of a state transition (#425):
/// how long it takes, whether it repeats, and the curve its progress
/// follows. Carries no timing state of its own — pair it with an
/// `elapsed: Duration` (computed by the caller's own clock) and
/// [`advance`] to get the actual eased value for "right now".
#[derive(Debug, Clone, Copy)]
pub struct Animation {
    /// How long one full pass takes.
    pub duration: Duration,
    /// `true`: plays once and then clamps/stays at `1.0`-eased (`advance`
    /// reports `done = true`). `false`: repeats indefinitely, `delta`
    /// wrapping back to `0.0` at every `duration` boundary, and `done` is
    /// always `false` when motion is enabled.
    pub oneshot: bool,
    /// The curve applied to the raw `[0, 1]` progress fraction.
    pub easing: Easing,
}

impl Animation {
    /// A new oneshot, linearly-eased animation of `duration` — mirrors
    /// GPUI's own `Animation::new` default (`oneshot: true, easing:
    /// linear`). Call [`Animation::repeat`] / [`Animation::with_easing`]
    /// to change either.
    pub fn new(duration: Duration) -> Self {
        Self {
            duration,
            oneshot: true,
            easing: linear,
        }
    }

    /// Flips this animation to loop indefinitely instead of playing once.
    pub fn repeat(mut self) -> Self {
        self.oneshot = false;
        self
    }

    /// Swaps in a different easing curve.
    pub fn with_easing(mut self, easing: Easing) -> Self {
        self.easing = easing;
        self
    }
}

/// The per-tick driver: given how long `animation` has been
/// running (`elapsed`), returns the eased progress value and whether it has
/// finished.
///
/// With [reduced motion](set_reduced_motion), a oneshot transition returns
/// `(1.0, true)` and a repeating animation returns `(0.0, true)`, bypassing
/// easing in both cases. Apply the returned progress even when `done` is
/// true so functional transitions reach their destination immediately.
/// Use [`advance_decorative`] for a decorative oneshot with a neutral start.
///
/// With motion enabled, a **oneshot** animation's raw delta is
/// `elapsed / duration`, clamped to
/// `1.0` once `elapsed >= duration` — `done` flips to `true` at exactly
/// that point and stays `true` for any larger `elapsed`. A **repeating**
/// one wraps the raw delta into `[0, 1)` via `elapsed % duration` and never
/// reports `done`. Either way the raw delta is run through
/// `animation.easing` before returning. A zero `duration` is treated as
/// already complete (`delta = 1.0`, `done = animation.oneshot`) rather than
/// dividing by zero.
///
/// The division happens in the `u128`-nanosecond domain before converting
/// to `f32` (not `elapsed.as_secs_f32() / duration.as_secs_f32()`) so a
/// long-running repeating animation's wrapped delta stays exact at typical
/// UI durations instead of drifting — `f32`'s 24-bit mantissa can't
/// represent e.g. `500_000_000` nanoseconds exactly, but the *ratio* of two
/// nanosecond counts within one period always fits.
pub fn advance(elapsed: Duration, animation: &Animation) -> (f32, bool) {
    if reduced_motion() {
        return (if animation.oneshot { 1.0 } else { 0.0 }, true);
    }

    advance_unrestricted(elapsed, animation)
}

/// Sample a decorative animation. With [reduced motion](set_reduced_motion),
/// returns the neutral starting progress `(0.0, true)` for any animation.
/// For example, use a zero offset as the start of a decorative parallax.
pub fn advance_decorative(elapsed: Duration, animation: &Animation) -> (f32, bool) {
    if reduced_motion() {
        return (0.0, true);
    }

    advance_unrestricted(elapsed, animation)
}

fn advance_unrestricted(elapsed: Duration, animation: &Animation) -> (f32, bool) {
    if animation.duration.is_zero() {
        return ((animation.easing)(1.0), animation.oneshot);
    }
    let duration_ns = animation.duration.as_nanos();
    let elapsed_ns = elapsed.as_nanos();
    let (delta, done) = if animation.oneshot {
        if elapsed_ns >= duration_ns {
            (1.0, true)
        } else {
            (elapsed_ns as f64 / duration_ns as f64, false)
        }
    } else {
        let wrapped_ns = elapsed_ns % duration_ns;
        (wrapped_ns as f64 / duration_ns as f64, false)
    };
    ((animation.easing)(delta as f32), done)
}

/// Caret blink half-period in milliseconds (#425, generalizing #351's own
/// `mikui_graphics::app::CARET_BLINK_HALF_PERIOD_MS`) — the ~500ms a desktop
/// text caret sits in each phase (the common Windows/macOS/GTK default
/// range). Shared here so [`caret_blink`] and every backend's own wake-
/// scheduling math agree by construction, rather than by two independently
/// hand-copied constants drifting the way #444 found native and web to
/// have (native had a working blink; web had none).
pub const CARET_BLINK_HALF_PERIOD_MS: u64 = 500;

/// The canonical caret-blink [`Animation`] (#351/#444, ported onto this
/// primitive by #425): a repeating, linearly-eased 50%-duty-cycle square
/// wave — [`advance`]'s returned delta below `0.5` is "on", at or above it
/// is "off". Every backend's caret blink is built on this exact
/// definition rather than its own hand-rolled timer.
pub fn caret_blink() -> Animation {
    Animation::new(Duration::from_millis(2 * CARET_BLINK_HALF_PERIOD_MS)).repeat()
}

/// Whether the caret should currently paint, given how long the blink has
/// been running (#425/#351) — `true` for the first half of each period,
/// `false` for the second, with no mutable toggle state to drift: every
/// caller computing it from the same `elapsed` agrees.
pub fn caret_visible(elapsed: Duration) -> bool {
    advance(elapsed, &caret_blink()).0 < 0.5
}

/// Default duration for a text field's focus-ring color fade (#457, the
/// second real `Animation` consumer #425's own Scope section deferred —
/// see this module's own top-level doc). shadcn's real `Input`/`Button`
/// recipes declare `transition-[color,box-shadow]` with no explicit
/// `duration-*` utility (see `examples/shadcn-parity/shadcn.html`'s
/// `.parity-input`/`.parity-btn` classes), so they inherit Tailwind's
/// default `150ms` transition-duration. Shared here so every backend's
/// fade agrees by construction, matching [`CARET_BLINK_HALF_PERIOD_MS`]'s
/// own rationale.
pub const FOCUS_RING_FADE_DURATION_MS: u64 = 150;

/// The canonical text-field focus-ring fade [`Animation`] (#457): a
/// **oneshot**, linearly-eased transition — unlike [`caret_blink`]'s
/// repeating boolean square wave, [`focus_ring_fade_progress`]'s returned
/// delta is a `[0, 1]` mix factor a backend uses to interpolate its own
/// idle and focused chrome colors, reaching `1.0` once [`advance`]
/// reports `done`.
pub fn focus_ring_fade() -> Animation {
    Animation::new(Duration::from_millis(FOCUS_RING_FADE_DURATION_MS))
}

/// [`advance`] specialized to [`focus_ring_fade`] (#457) — the fade's
/// current `(mix_factor, done)` pair for `elapsed` time since a field
/// gained focus. `mikui-runtime` has no `Color` type of its own to return
/// an already-interpolated value directly (see this module's own "Why
/// mikui-runtime" doc); the painter scales the focus halo's alpha by
/// the returned mix factor, the same split [`caret_visible`]
/// already draws between "pure phase math" (here) and "resolved paint
/// color" (the backend).
pub fn focus_ring_fade_progress(elapsed: Duration) -> (f32, bool) {
    advance(elapsed, &focus_ring_fade())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oneshot_clamps_to_one_and_reports_done_once_elapsed_reaches_duration() {
        let animation = Animation::new(Duration::from_millis(100));
        let (delta, done) = advance(Duration::from_millis(50), &animation);
        assert_eq!(delta, 0.5);
        assert!(!done);

        let (delta, done) = advance(Duration::from_millis(100), &animation);
        assert_eq!(delta, 1.0);
        assert!(done, "elapsed == duration must already report done");

        let (delta, done) = advance(Duration::from_millis(250), &animation);
        assert_eq!(delta, 1.0, "delta clamps, never overshoots past 1.0");
        assert!(done);
    }

    #[test]
    fn repeating_wraps_delta_and_never_reports_done() {
        let animation = Animation::new(Duration::from_millis(100)).repeat();

        let (delta, done) = advance(Duration::from_millis(0), &animation);
        assert_eq!(delta, 0.0);
        assert!(!done);

        let (delta, done) = advance(Duration::from_millis(149), &animation);
        assert!((delta - 0.49).abs() < 1e-5);
        assert!(!done);

        let (delta, done) = advance(Duration::from_millis(300), &animation);
        assert_eq!(
            delta, 0.0,
            "an exact multiple of duration wraps back to the start of a period"
        );
        assert!(!done, "a repeating animation is never done");
    }

    #[test]
    fn easing_is_applied_to_the_raw_delta() {
        fn halve(t: f32) -> f32 {
            t / 2.0
        }
        let animation = Animation::new(Duration::from_millis(100)).with_easing(halve);
        let (delta, _) = advance(Duration::from_millis(50), &animation);
        assert_eq!(delta, 0.25, "raw delta 0.5, eased by halve() to 0.25");
    }

    #[test]
    fn zero_duration_completes_immediately_without_dividing_by_zero() {
        let oneshot = Animation::new(Duration::ZERO);
        let (delta, done) = advance(Duration::from_millis(5), &oneshot);
        assert_eq!(delta, 1.0);
        assert!(done);

        let repeating = Animation::new(Duration::ZERO).repeat();
        let (delta, done) = advance(Duration::from_millis(5), &repeating);
        assert_eq!(delta, 1.0);
        assert!(
            !done,
            "a repeating animation reports done = false even at zero duration"
        );
    }

    #[test]
    fn repeat_and_with_easing_are_chainable_builders() {
        let animation = Animation::new(Duration::from_millis(10))
            .repeat()
            .with_easing(linear);
        assert!(!animation.oneshot);
        assert_eq!(animation.duration, Duration::from_millis(10));
    }

    // ---- caret_blink / caret_visible (#351/#444 parity) ----

    #[test]
    fn caret_on_toggles_every_half_period() {
        let half = Duration::from_millis(CARET_BLINK_HALF_PERIOD_MS);
        assert!(caret_visible(Duration::ZERO), "phase starts visible");
        assert!(
            caret_visible(half - Duration::from_millis(1)),
            "still visible just before the first half-period boundary"
        );
        assert!(
            !caret_visible(half),
            "flips at the first half-period boundary"
        );
        assert!(
            !caret_visible(2 * half - Duration::from_millis(1)),
            "still hidden just before the second boundary"
        );
        assert!(
            caret_visible(2 * half),
            "flips back to visible at the second boundary (one full period)"
        );
    }

    #[test]
    fn caret_blink_is_a_repeating_animation_of_two_half_periods() {
        let animation = caret_blink();
        assert!(!animation.oneshot);
        assert_eq!(
            animation.duration,
            Duration::from_millis(2 * CARET_BLINK_HALF_PERIOD_MS)
        );
    }

    // ---- focus_ring_fade / focus_ring_fade_progress (#457) ----

    #[test]
    fn focus_ring_fade_is_a_oneshot_animation_of_the_shadcn_default_duration() {
        let animation = focus_ring_fade();
        assert!(
            animation.oneshot,
            "a focus-ring fade plays once, it doesn't loop like the caret blink"
        );
        assert_eq!(
            animation.duration,
            Duration::from_millis(FOCUS_RING_FADE_DURATION_MS)
        );
    }

    #[test]
    fn focus_ring_fade_progress_ramps_linearly_then_clamps_done_at_the_duration() {
        let (delta, done) = focus_ring_fade_progress(Duration::ZERO);
        assert_eq!(delta, 0.0, "a freshly-focused field starts at idle chrome");
        assert!(!done);

        let (delta, done) =
            focus_ring_fade_progress(Duration::from_millis(FOCUS_RING_FADE_DURATION_MS / 2));
        assert_eq!(delta, 0.5, "halfway through the fade is an even mix");
        assert!(!done);

        let (delta, done) =
            focus_ring_fade_progress(Duration::from_millis(FOCUS_RING_FADE_DURATION_MS));
        assert_eq!(delta, 1.0, "fully elapsed lands exactly on focused chrome");
        assert!(done);

        let (delta, done) =
            focus_ring_fade_progress(Duration::from_millis(FOCUS_RING_FADE_DURATION_MS * 10));
        assert_eq!(
            delta, 1.0,
            "delta clamps, never overshoots past focused chrome"
        );
        assert!(done);
    }
}
