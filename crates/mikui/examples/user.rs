//! An async request, from ADR 0026: it shows loading, then the answer or an
//! error, and a newer request replaces the older.
//!
//! `cargo run --release -p mikui --example user`
//!
//! The browser has no `spawn_blocking`, so on wasm32 there is nothing to run.
#[cfg(not(target_arch = "wasm32"))]
use mikui::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
fn user(cx: Cx) -> impl Component {
    let id = cx.state(|| 1);
    // Loads once this run is applied, and again for another id, which cancels
    // the older request.
    let name = cx.resource_for(id.get(), |id| async move {
        match spawn_blocking(move |stop| fetch_user(id, stop)).await {
            Ok(answer) => answer,
            Err(panic) => Err(format!("the request panicked: {panic}")),
        }
    });
    let status = if name.loading() {
        "Loading".to_string()
    } else {
        name.error()
            .map(|error| format!("Error: {error}"))
            .unwrap_or_default()
    };
    View::new()
        // Stays during a reload, also when it fails.
        .child(Text::new(name.value().unwrap_or_default()))
        .child(Text::new(status))
        .child(Button::new("User 1").on_press(move || id.set(1)))
        .child(Button::new("User 2").on_press(move || id.set(2)))
        .child(Button::new("Reload").on_press(move || name.reload()))
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), MikuiError> {
    mikui::run(user)
}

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
