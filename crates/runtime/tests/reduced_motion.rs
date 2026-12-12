use std::time::Duration;

use mikui_runtime::{
    advance, advance_decorative, animation::focus_ring_fade_progress, caret_visible,
    reduced_motion, set_reduced_motion, Animation, CARET_BLINK_HALF_PERIOD_MS,
};

// Keep the global preference test in its own executable so it can toggle
// the switch while the runtime's other tests sample with the default.
#[test]
fn toggling_reduced_motion_settles_transitions_and_suppresses_decorative_motion() {
    let halfway = Duration::from_millis(50);
    // Neither endpoint maps to itself, so this also detects any easing
    // applied to the reduced-motion progress values.
    let transition = Animation::new(halfway * 2).with_easing(|_| 0.25);
    let pulse = transition.repeat();
    let hidden_caret_phase = Duration::from_millis(CARET_BLINK_HALF_PERIOD_MS);

    assert!(!reduced_motion());
    assert_eq!(advance(halfway, &transition), (0.25, false));
    assert_eq!(advance(halfway, &pulse), (0.25, false));
    assert_eq!(advance_decorative(halfway, &transition), (0.25, false));
    assert!(!caret_visible(hidden_caret_phase));
    assert_eq!(focus_ring_fade_progress(Duration::ZERO), (0.0, false));

    set_reduced_motion(true);
    assert!(reduced_motion());
    assert_eq!(advance(Duration::ZERO, &transition), (1.0, true));
    assert_eq!(advance(halfway, &transition), (1.0, true));
    assert_eq!(advance(halfway, &pulse), (0.0, true));
    assert_eq!(advance_decorative(halfway, &transition), (0.0, true));
    assert!(caret_visible(hidden_caret_phase));
    assert_eq!(focus_ring_fade_progress(Duration::ZERO), (1.0, true));

    set_reduced_motion(false);
    assert!(!reduced_motion());
    assert_eq!(advance(halfway, &transition), (0.25, false));
    assert_eq!(advance(halfway, &pulse), (0.25, false));
    assert_eq!(advance_decorative(halfway, &transition), (0.25, false));
    assert!(!caret_visible(hidden_caret_phase));
    assert_eq!(focus_ring_fade_progress(Duration::ZERO), (0.0, false));
}
