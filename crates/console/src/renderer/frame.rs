//! Shared styled-row projection for full repaint and retained output.

use super::ConsoleRenderer;
use crossterm::style::{ContentStyle, StyledContent, Stylize};
use std::{fmt, io};

pub(crate) trait FrameOutput {
    fn print_spans(
        &mut self,
        col: u16,
        row: u16,
        spans: &[StyledContent<String>],
    ) -> io::Result<()>;

    fn print_styled(&mut self, col: u16, row: u16, text: StyledContent<String>) -> io::Result<()> {
        self.print_spans(col, row, &[text])
    }

    fn print_footer(&mut self, row: u16, text: &str) -> io::Result<()> {
        self.print_styled(0, row, text.to_owned().dark_grey())
    }
}

impl FrameOutput for ConsoleRenderer {
    fn print_spans(
        &mut self,
        col: u16,
        row: u16,
        spans: &[StyledContent<String>],
    ) -> io::Result<()> {
        struct Spans<'a>(&'a [StyledContent<String>]);
        impl fmt::Display for Spans<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                for span in self.0 {
                    write!(f, "{span}")?;
                }
                Ok(())
            }
        }
        ConsoleRenderer::print_styled(self, col, row, Spans(spans))
    }

    fn print_footer(&mut self, row: u16, text: &str) -> io::Result<()> {
        ConsoleRenderer::print_footer(self, row, text)
    }
}

pub(crate) struct StyledFrame {
    pub rows: Vec<Vec<StyledContent<String>>>,
    width: u16,
}

impl StyledFrame {
    pub fn new(size: (u16, u16)) -> Self {
        Self {
            rows: vec![Vec::new(); usize::from(size.1)],
            width: size.0,
        }
    }
}

impl FrameOutput for StyledFrame {
    fn print_spans(
        &mut self,
        col: u16,
        row: u16,
        spans: &[StyledContent<String>],
    ) -> io::Result<()> {
        if col < self.width {
            if let Some(target) = self.rows.get_mut(usize::from(row)) {
                // Every projected line starts at a fixed margin. The footer
                // can replace a content row on very short viewports.
                target.clear();
                target.push(ContentStyle::new().apply(" ".repeat(usize::from(col))));
                target.extend_from_slice(spans);
            }
        }
        Ok(())
    }
}
