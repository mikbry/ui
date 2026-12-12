//! Bounded keyboard-only terminal Sheet. No terminal mouse capture.
use crossterm::{
    cursor::MoveTo,
    event::{read, Event, KeyCode, KeyEventKind},
    execute,
    style::Print,
    terminal::{size, Clear, ClearType},
};
use mikui_console::{sheet::ConsoleSheet, ConsoleRenderer};
use mikui_core::{headless::Sheet, overlay::Side};
use mikui_runtime::NodeId;
use std::io::{self, Write};
fn node(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}
struct Terminal(ConsoleRenderer);
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.0.leave_alt_screen();
    }
}
fn main() -> io::Result<()> {
    let side = match std::env::args().nth(1).as_deref() {
        Some("left") => Side::Left,
        Some("top") => Side::Top,
        Some("bottom") => Side::Bottom,
        _ => Side::Right,
    };
    let mut sheet = ConsoleSheet::new(Sheet::new().side(side).extent(
        if matches!(side, Side::Left | Side::Right) {
            36.0
        } else {
            10.0
        },
    ));
    let renderer = ConsoleRenderer::new();
    renderer.enter_alt_screen()?;
    let _terminal = Terminal(renderer);
    let mut output = io::stdout();
    let mut disabled = false;
    let mut focus = Some(node(9));
    let mut saved = 0;
    loop {
        let (columns, rows) = size()?;
        execute!(
            output,
            Clear(ClearType::All),
            MoveTo(0, 0),
            Print("Sheet | Enter: open, O: host open, D: disable trigger, Q: quit")
        )?;
        if sheet.is_open() {
            // Refresh cell bounds without losing cursor ownership.
            sheet.open(columns, rows, focus, vec![node(1), node(2)]);
            let close = if sheet.focus() == Some(node(1)) {
                "> Close"
            } else {
                "  Close"
            };
            let save = if sheet.focus() == Some(node(2)) {
                "> Save (keep open)"
            } else {
                "  Save (keep open)"
            };
            sheet.paint(
                &mut output,
                &[
                    "Settings",
                    close,
                    save,
                    &format!("Saved {saved} times"),
                    "Tab/Shift+Tab; Escape closes",
                ],
            )?;
        } else {
            execute!(
                output,
                MoveTo(0, 2),
                Print(format!(
                    "Trigger disabled: {disabled}; focus: {focus:?}; saved: {saved}"
                ))
            )?;
        }
        output.flush()?;
        if let Event::Key(key) = read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            if sheet.is_open() {
                let result = sheet.key(key.code);
                if let Some(id) = result.activate {
                    if id == node(1) {
                        focus = sheet.close();
                    } else if id == node(2) {
                        saved += 1;
                    }
                } else if !sheet.is_open() {
                    focus = result.refocus;
                }
            } else {
                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Char('d') => {
                        disabled = !disabled;
                        sheet.set_trigger_disabled(disabled);
                    }
                    KeyCode::Char('o') => {
                        focus = None;
                        sheet.open(columns, rows, None, vec![node(1), node(2)]);
                    }
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        focus = Some(node(9));
                        sheet.activate_trigger(columns, rows, node(9), vec![node(1), node(2)]);
                    }
                    _ => {}
                }
            }
        }
    }
    sheet.close();
    Ok(())
}
