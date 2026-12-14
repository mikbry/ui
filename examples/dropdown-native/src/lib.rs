//! Bounded native WGPU projection of the shared headless Dropdown.
mod host;
mod projection;
pub use host::{create_app, run};
pub use projection::{Action, Recipe};
