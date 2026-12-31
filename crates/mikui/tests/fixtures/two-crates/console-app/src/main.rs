//! A terminal program that uses the view of a library.

use mikui::{Application, MikuiError, Window};

// `run_retained` is there only when the Console renderer runs. It is named and
// never called.
#[allow(deprecated)]
const _: fn(mikui::Mikui) -> Result<(), MikuiError> = mikui::Mikui::run_retained;

fn main() -> Result<(), MikuiError> {
    // Not run: the terminal screen stays closed.
    let _app = Application::new()?.window(Window::new().child(library::greeting()));
    Ok(())
}
