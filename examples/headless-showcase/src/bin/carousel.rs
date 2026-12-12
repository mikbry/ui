//! Interactive, line-command host for the headless contract. Run:
//! `cargo run -p headless-showcase --bin carousel --locked`
//! Commands: right/left/home/end, tab/backtab, enter, previous/next, quit.
//! This deliberately small projection uses the existing console walker. It
//! rebuilds the active slide only, and owns its local focus boundary. No hidden
//! slide subtree or stale action survives rebuilding. It is not a backend-wide
//! Carousel renderer, drag/animation implementation or automatic rotator.
use std::{
    cell::RefCell,
    io::{self, BufRead, Write},
    rc::Rc,
};

use mikui_console::components::{walk_tree, Line, ScrollWindow, Selectable};
use mikui_core::{
    components::{Button, Mikui, Text, View},
    headless::{Carousel, Focusable},
};

const SLIDES: [&str; 3] = ["Mountains", "Forest", "Coast"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Before,
    Navigation,
    SlideAction,
    After,
}

struct Demo {
    carousel: Rc<RefCell<Carousel>>,
    focus: Focus,
    opened: Rc<RefCell<String>>,
}
impl Demo {
    fn new() -> Self {
        Self {
            carousel: Rc::new(RefCell::new(
                Carousel::builder().slide_count(SLIDES.len()).build(),
            )),
            focus: Focus::Before,
            opened: Rc::default(),
        }
    }
    fn move_focus(&mut self, backward: bool) {
        self.focus = match (self.focus, backward) {
            (Focus::Before, false) => Focus::Navigation,
            (Focus::Navigation, false) => Focus::SlideAction,
            (Focus::SlideAction, false) => Focus::After,
            (Focus::After, true) => Focus::SlideAction,
            (Focus::SlideAction, true) => Focus::Navigation,
            (Focus::Navigation, true) => Focus::Before,
            (focus, _) => focus, // Exit boundary: no carousel-local wrapping.
        };
        if self.focus == Focus::Navigation {
            self.carousel.borrow_mut().focus();
        } else {
            self.carousel.borrow_mut().blur();
        }
    }
    fn project(&self) -> Mikui {
        let c = self.carousel.borrow();
        let mut view = View::new().child(Text::new("Manual landscape carousel"));
        for (label, enabled, forward) in [
            ("Previous slide", c.can_previous(), false),
            ("Next slide", c.can_next(), true),
        ] {
            let state = self.carousel.clone();
            view = view.child(Button::new(label).disabled(!enabled).on_press(move || {
                if forward {
                    state.borrow_mut().next();
                } else {
                    state.borrow_mut().previous();
                }
            }));
        }
        if let Some(i) = c.selected() {
            let opened = self.opened.clone();
            view = view
                .child(Text::new(format!(
                    "Slide {} of {}: {}",
                    i + 1,
                    SLIDES.len(),
                    SLIDES[i]
                )))
                .child(
                    Button::new(format!("Open {}", SLIDES[i])).on_press(move || {
                        *opened.borrow_mut() = format!("Opened {}", SLIDES[i]);
                    }),
                );
        }
        Mikui::new().child(view)
    }
    fn activate(&self, label: &str) {
        let app = self.project();
        let mut lines = Vec::new();
        let mut controls = Vec::new();
        walk_tree(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
        );
        if let Some(action) = controls
            .iter()
            .find(|c| c.label() == label)
            .and_then(Selectable::on_activate)
        {
            app.tree().actions().fire(action);
        }
    }
    fn command(&mut self, command: &str) {
        match command {
            "tab" => self.move_focus(false),
            "backtab" => self.move_focus(true),
            "previous" => self.activate("Previous slide"),
            "next" => self.activate("Next slide"),
            "enter" if self.focus == Focus::SlideAction => {
                let i = self.carousel.borrow().selected().unwrap();
                self.activate(&format!("Open {}", SLIDES[i]));
            }
            key => {
                let key = match key {
                    "left" => "ArrowLeft",
                    "right" => "ArrowRight",
                    "home" => "Home",
                    "end" => "End",
                    key => key,
                };
                self.carousel.borrow_mut().navigation_key(key);
            }
        }
    }
    fn render(&self) {
        let app = self.project();
        let mut lines = Vec::new();
        let mut controls = Vec::new();
        walk_tree(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
        );
        for line in lines {
            match line {
                Line::Body(text) => println!("{text}"),
                Line::Button(i) => println!(
                    "[{}{}]",
                    controls[i].label(),
                    if controls[i].on_activate().is_some() {
                        ""
                    } else {
                        " (disabled)"
                    }
                ),
                _ => {}
            }
        }
        println!("Focus: {:?} | {}", self.focus, self.opened.borrow());
    }
}

fn main() -> io::Result<()> {
    let mut demo = Demo::new();
    println!("right/left/home/end, tab/backtab, enter, previous/next, quit");
    demo.render();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim() == "quit" {
            break;
        }
        demo.command(line.trim());
        demo.render();
        io::stdout().flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(demo: &Demo) -> Vec<String> {
        let app = demo.project();
        let mut lines = Vec::new();
        let mut controls = Vec::new();
        walk_tree(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
        );
        controls.iter().map(|c| c.label().to_owned()).collect()
    }

    #[test]
    fn real_projection_actions_change_visible_slide_and_exclude_inactive_controls() {
        let demo = Demo::new();
        assert_eq!(
            controls(&demo),
            ["Previous slide", "Next slide", "Open Mountains"]
        );
        demo.activate("Previous slide");
        assert_eq!(demo.carousel.borrow().selected(), Some(0));
        demo.activate("Next slide");
        assert_eq!(
            controls(&demo),
            ["Previous slide", "Next slide", "Open Forest"]
        );
        demo.activate("Open Mountains");
        assert!(demo.opened.borrow().is_empty());
        demo.activate("Open Forest");
        assert_eq!(*demo.opened.borrow(), "Opened Forest");
        demo.activate("Next slide");
        demo.activate("Next slide");
        assert_eq!(
            controls(&demo),
            ["Previous slide", "Next slide", "Open Coast"]
        );
    }

    #[test]
    fn keyboard_focus_enters_and_leaves_without_trapping_or_stealing_content_keys() {
        let mut demo = Demo::new();
        demo.command("right");
        assert_eq!(demo.carousel.borrow().selected(), Some(0));
        demo.command("tab");
        demo.command("right");
        assert_eq!(demo.carousel.borrow().selected(), Some(1));
        assert_eq!(demo.focus, Focus::Navigation);
        demo.command("tab");
        demo.command("home");
        demo.command("right");
        assert_eq!(demo.carousel.borrow().selected(), Some(1));
        demo.command("enter");
        assert_eq!(*demo.opened.borrow(), "Opened Forest");
        demo.command("tab");
        demo.command("tab");
        assert_eq!(demo.focus, Focus::After);
        demo.command("end");
        assert_eq!(demo.carousel.borrow().selected(), Some(1));
        demo.command("backtab");
        demo.command("backtab");
        demo.command("end");
        assert_eq!(demo.carousel.borrow().selected(), Some(2));
        demo.command("backtab");
        demo.command("backtab");
        assert_eq!(demo.focus, Focus::Before);
        assert!(!demo.carousel.borrow().is_focused());
    }
}
