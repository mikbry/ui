#![cfg(all(target_arch = "wasm32", not(panic = "unwind")))]
//! A panic in a build that does not unwind. It leaves the instance unusable, so
//! this file holds one test and nothing runs after it.

use mikui_core::state::Engine;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
#[should_panic]
fn a_panic_in_a_task_is_not_resumed_without_unwinding() {
    let engine = Engine::new();
    engine.scope().spawn(async { panic!("on purpose") });
    // Returning from here would go on in a stopped instance.
    engine.turn();
}
