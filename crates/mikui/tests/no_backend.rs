//! Without any backend feature enabled, the bridge crate must still
//! compile and `Mikui::new()` must return a clear initialization error
//! rather than panicking or producing a link error.
//!
//! This locks in the contract documented in `mikui/src/lib.rs`: end users
//! get a runtime explanation of which feature to enable, not a confusing
//! build failure deep in a downstream crate.
//!
//! Note: `cargo test --workspace` unifies features (resolver = 2), so when
//! any sibling crate depends on `mikui` with a backend enabled, the no-backend
//! assertion is meaningless. The `cfg` gate below pins the assertion to the
//! configuration where it is actually testable — no primary backend feature
//! (`web`, `console`, or `wgpu`) enabled.

use mikui::prelude::*;

#[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
#[allow(deprecated)] // covers an old entry point until it is removed
#[test]
fn new_without_backend_returns_initialization_error() {
    let result = Mikui::new();
    assert!(
        result.is_err(),
        "Mikui::new() must error when no backend feature is enabled"
    );
}

/// #566: `mikui::app()` must fail exactly the same way `Mikui::new()` does
/// when no backend feature is enabled — it is an alternative entry point,
/// not a separate code path with its own error contract.
#[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
#[allow(deprecated)] // covers an old entry point until it is removed
#[test]
fn app_without_backend_returns_initialization_error() {
    let result = mikui::app();
    assert!(
        result.is_err(),
        "mikui::app() must error when no backend feature is enabled"
    );
}

#[test]
fn mikui_error_generic_is_reachable_through_the_prelude() {
    let err = MikuiError::generic("sanity");
    assert!(err.to_string().contains("sanity"));
}
