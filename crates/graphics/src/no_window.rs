//! The entry points of a build with neither window.

use std::rc::Rc;

use mikui_core::application::Application;
use mikui_core::error::MikuiError;
use mikui_core::platform::PlatformHost;

fn refused() -> Result<(), MikuiError> {
    Err(MikuiError::initialization(
        "this build has no window: enable the `winit` or `appkit-host` feature",
    ))
}

/// Refuses `application`.
///
/// # Errors
///
/// Always: this build has no window.
pub fn run_application(_: Application) -> Result<(), MikuiError> {
    refused()
}

/// As [`run_application`].
///
/// # Errors
///
/// Always.
pub fn run_application_with_host(
    _: Application,
    _: Rc<dyn PlatformHost>,
) -> Result<(), MikuiError> {
    refused()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_without_a_window_says_so() {
        let error = run_application(Application::new()).expect_err("no window");
        assert!(error.to_string().contains("no window"), "{error}");
    }
}
