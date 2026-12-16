use std::io;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    style::{StyledContent, Stylize},
};
use mikui_console::{
    components::{walk_tree_with_width, ScrollWindow},
    renderer::RetainedPresenter,
    ConsoleRenderer, Line,
};
use showcase_common::CoreMikui;

pub(super) struct Preview {
    title: &'static str,
    recipe: fn() -> mikui::View,
}

pub(super) const KBD: Preview = Preview {
    title: "Kbd",
    recipe: showcase_common::kbd::recipe,
};
pub(super) const AVATAR: Preview = Preview {
    title: "Avatar",
    recipe: showcase_common::avatar::recipe,
};

impl Preview {
    fn rows(&self, core: &CoreMikui, width: u16) -> Vec<StyledContent<String>> {
        let mut layout = Vec::new();
        walk_tree_with_width(
            core.tree(),
            &mut layout,
            &mut Vec::new(),
            ScrollWindow::default(),
            // RetainedPresenter leaves the last column clear to avoid autowrap.
            width.saturating_sub(1).into(),
        );
        let mut rows = vec![self.title.to_string().bold()];
        rows.extend(layout.into_iter().filter_map(|line| match line {
            Line::Body(text) => Some(text.stylize()),
            _ => None,
        }));
        rows.push("q/Esc Close".to_string().dim());
        rows
    }

    pub(super) fn preview(&self) -> io::Result<()> {
        let core = CoreMikui::new().child((self.recipe)());
        let renderer = ConsoleRenderer::new();
        let mut output = RetainedPresenter::new(io::stdout());
        loop {
            let size = renderer.size();
            output.present(size, &self.rows(&core, size.0))?;
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press
                    && matches!(key.code, KeyCode::Esc | KeyCode::Char('q'))
                {
                    return Ok(());
                }
            }
        }
    }

    pub(super) fn run(&self) -> io::Result<()> {
        if std::env::var_os("HEADLESS").is_some() {
            let core = CoreMikui::new().child((self.recipe)());
            RetainedPresenter::new(Vec::new()).present((80, 24), &self.rows(&core, 80))?;
            return Ok(());
        }
        let renderer = ConsoleRenderer::new();
        renderer.enter_alt_screen()?;
        self.preview().and(renderer.leave_alt_screen())
    }
}
