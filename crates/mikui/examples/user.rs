//! An async request with loading, an error and a newer request that replaces
//! the older, from ADR 0026. Run it as `live_table` says.
//!
//! The browser has no `spawn_blocking`, so on wasm32 there is nothing to run.

#[cfg(not(target_arch = "wasm32"))]
include!("../tests/adr_programs/user.rs");

/// Stands for a request that takes a second.
#[cfg(not(target_arch = "wasm32"))]
fn fetch_user(id: i32, _: &Stop) -> Result<String, String> {
    std::thread::sleep(std::time::Duration::from_secs(1));
    match id {
        1 => Ok("Ada".into()),
        _ => Err(format!("there is no user {id}")),
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
