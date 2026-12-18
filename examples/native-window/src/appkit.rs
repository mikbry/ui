use mikui_core::components::{Mikui, Text, TextField, View};
use mikui_graphics::appkit::AppKitTextWindow;
use mikui_native::appkit::{AppKitApplication, AppKitWindow};
use mikui_native::{
    install_menu_bar, poll_actions, KeyEquivalent, Menu, MenuBar, MenuItem, Modifiers,
};
use std::error::Error;

mod smoke;

// Resolve once, before either backend claims the application loop.
pub(super) fn selection(value: Option<&str>, headless: bool, embedded: bool) -> Option<bool> {
    if headless || embedded {
        return None;
    }
    match value {
        None if !cfg!(feature = "winit") => Some(false),
        Some("1") => Some(false),
        Some("smoke") => Some(true),
        _ => None,
    }
}

fn form() -> Mikui {
    Mikui::new().child(
        View::new()
            .class("flex flex-col gap-4 p-8")
            .child(Text::new("Mikui on AppKit").class("text-xl"))
            .child(Text::new(
                "Click a field or press Tab to edit. Escape clears focus.",
            ))
            .child(TextField::new("").placeholder("First name"))
            .child(TextField::new("").placeholder("Last name")),
    )
}

pub(super) fn run(smoke: bool) -> Result<(), Box<dyn Error>> {
    let application = AppKitApplication::launch()?;
    let wake = application.wake_handle();
    let quit = MenuItem::new(1, "Quit Mikui")
        .key_equivalent(KeyEquivalent::with_modifiers('q', Modifiers::command()));
    install_menu_bar(&MenuBar::new().menu(Menu::new("Mikui").item(quit)));
    let window = AppKitWindow::new("Mikui", [120.0; 2], [640.0, 360.0]);
    let mut host = AppKitTextWindow::new(&window, form().into_parts().0, 1.0);
    let mut proof = smoke.then(|| smoke::Proof::new(wake.clone()));
    let mut result = Ok(());
    application.run(&window, |event| {
        if poll_actions().contains(&1) {
            window.close();
            return;
        }
        let draw = match &mut proof {
            Some(proof) => proof.handle(&window, &mut host, event),
            None => host.handle(event),
        };
        match draw {
            Ok(presented) => {
                if let Some(proof) = &mut proof {
                    proof.observe(&window, &host, presented);
                }
            }
            Err(error) => {
                result = Err(error);
                window.close();
            }
        }
    });
    result?;
    host.wait_for_gpu()?;
    drop(host);
    assert!(window.is_closed());
    drop(window);
    if let Some(proof) = proof {
        proof.finish();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_selects_the_compiled_default() {
        #[cfg(feature = "winit")]
        assert_eq!(selection(None, false, false), None);
        #[cfg(not(feature = "winit"))]
        assert_eq!(selection(None, false, false), Some(false));
    }

    #[test]
    fn legacy_options_require_winit_even_for_smoke() {
        assert_eq!(selection(Some("0"), false, false), None);
        assert_eq!(selection(Some("other"), false, false), None);
        assert_eq!(selection(Some("1"), false, false), Some(false));
        assert_eq!(selection(Some("smoke"), false, false), Some(true));
        for value in [None, Some("1"), Some("smoke")] {
            assert_eq!(selection(value, true, false), None);
            assert_eq!(selection(value, false, true), None);
        }
    }
}
