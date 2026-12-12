//! Keyboard-only Console recipe. Run with `cargo run -p mikui-console --example carousel`.
use crossterm::{
    cursor::MoveTo,
    event::{
        read, DisableFocusChange, EnableFocusChange, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
    execute,
    style::Print,
    terminal::{size, Clear, ClearType},
};
use mikui_console::prelude::{CarouselFocus, CarouselLine, ConsoleCarousel, ConsoleRenderer};
use mikui_core::headless::{Carousel, CarouselOrientation};
use mikui_runtime::NodeId;
use std::io::{self, Write};

struct Terminal(ConsoleRenderer);
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableFocusChange);
        let _ = self.0.leave_alt_screen();
    }
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let orientation = if args.iter().any(|arg| arg == "--vertical") {
        CarouselOrientation::Vertical
    } else {
        CarouselOrientation::Horizontal
    };
    let mut carousel = ConsoleCarousel::new(
        Carousel::builder()
            .slide_count(3)
            .orientation(orientation)
            .looping(args.iter().any(|arg| arg == "--loop"))
            .build(),
    );
    let terminal = Terminal(ConsoleRenderer::new());
    terminal.0.enter_alt_screen()?;
    let mut output = io::stdout();
    execute!(output, EnableFocusChange)?;
    let mut actions = 0;
    let mut host_focus = "before";
    let mut visible = true;
    loop {
        let (columns, rows) = size()?;
        execute!(output, Clear(ClearType::All))?;
        if visible {
            carousel.refresh(columns, rows, |index| {
                vec![
                    CarouselLine::Text(format!("Item {}", index + 1)),
                    CarouselLine::Action {
                        id: NodeId::from_raw(index as u32, 0),
                        label: format!("Use item {}", index + 1),
                        disabled: false,
                    },
                ]
            });
            carousel.paint(&mut output)?;
        }
        if columns > 1 && rows > 0 {
            let host_label = if carousel.focus().is_some() {
                "carousel"
            } else {
                host_focus
            };
            let status = format!(
                "Host:{host_label} Actions:{actions} | Tab D:disable E:empty S:select H:hide Q:quit"
            );
            // ASCII host footer; leave the last column unused to avoid wrap.
            execute!(
                output,
                MoveTo(0, rows - 1),
                Print(&status[..status.len().min(usize::from(columns - 1))])
            )?;
        }
        output.flush()?;
        match read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                // Deliberate I/O error for the PTY restoration negative control.
                if args.iter().any(|arg| arg == "--fail-after-input") {
                    return Err(io::Error::other("Carousel PTY failure control"));
                }
                if key.modifiers.is_empty() {
                    match key.code {
                        KeyCode::Char('q') => break,
                        KeyCode::Char('d') => {
                            let disabled = !carousel.model().is_disabled();
                            carousel.model_mut().set_disabled(disabled);
                            continue;
                        }
                        KeyCode::Char('e') => {
                            let count = if carousel.model().slide_count() == 0 {
                                3
                            } else {
                                0
                            };
                            carousel.model_mut().set_slide_count(count);
                            continue;
                        }
                        KeyCode::Char('s') => {
                            carousel.model_mut().select(2);
                            continue;
                        }
                        KeyCode::Char('h') => {
                            visible = !visible;
                            carousel.suspend();
                            host_focus = "before";
                            continue;
                        }
                        _ => {}
                    }
                }
                let was_focused = carousel.focus().is_some();
                let backwards = key.code == KeyCode::BackTab
                    || (key.code == KeyCode::Tab && key.modifiers == KeyModifiers::SHIFT);
                let result = carousel.key(key);
                if result.activate.is_some() {
                    actions += 1;
                }
                if !result.consumed
                    && matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
                    && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT)
                {
                    if was_focused {
                        host_focus = if backwards { "before" } else { "after" };
                    } else if visible {
                        if backwards {
                            let selected = carousel.model().selected();
                            if !selected.is_some_and(|index| {
                                carousel.set_focus(Some(CarouselFocus::Slide(NodeId::from_raw(
                                    index as u32,
                                    0,
                                ))))
                            }) {
                                carousel.set_focus(Some(CarouselFocus::Next));
                            }
                        } else {
                            carousel.set_focus(Some(CarouselFocus::Navigation));
                        }
                    }
                }
            }
            Event::FocusLost => {
                carousel.set_focus(None);
                host_focus = "before";
            }
            _ => {}
        }
    }
    carousel.suspend();
    Ok(())
}
