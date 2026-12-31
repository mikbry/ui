//! A web application that uses the view of a library. It is checked for wasm32,
//! where every renderer but Web is refused.

use mikui::MikuiError;

fn main() -> Result<(), MikuiError> {
    mikui::run(library::greeting())
}
