// `fetch_user(id, stop)` blocks and returns
// `Result<String, String>`.
use mikui::prelude::*;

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

fn main() -> Result<(), MikuiError> {
    mikui::run(user)
}
