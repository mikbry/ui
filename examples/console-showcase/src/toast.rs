use mikui_console::{
    prelude::*,
    toast::{ToastPlacement, ToastVariant, ToastViewport},
};
use std::time::{Duration, Instant};

pub(super) fn run(bottom: bool) -> std::io::Result<()> {
    let placement = if bottom {
        ToastPlacement::BottomRight
    } else {
        ToastPlacement::TopRight
    };
    let app = Mikui::new()?;
    let persistent = app.toasts();
    let timed = app.toasts();
    let burst = app.toasts();

    app.child(Text::new("Toast notifications"))
        .child(Text::new("B browse | Arrows move | Esc back"))
        .child(Button::new("Save").on_press(move || {
            persistent
                .borrow_mut()
                .push(ToastVariant::Success, "Saved", None);
        }))
        .child(Button::new("Notify for 2 seconds").on_press(move || {
            timed.borrow_mut().push(
                ToastVariant::Warning,
                "Connection lost",
                Some(Instant::now() + Duration::from_secs(2)),
            );
        }))
        .child(TextField::new("").placeholder("Edit while a toast expires"))
        .child(Button::new("Send nine").on_press(move || {
            for i in 1..=9 {
                burst
                    .borrow_mut()
                    .push(ToastVariant::Info, format!("Update {i}"), None);
            }
        }))
        .child(ToastViewport::new(placement))
        .run_retained()
}
