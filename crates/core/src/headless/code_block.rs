//! Source, syntax roles and transitions for a code display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineVariant {
    #[default]
    Default,
    Added,
    Removed,
    Highlighted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Keyword,
    String,
    Number,
    Muted,
    Error,
    Function,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeLine {
    pub variant: LineVariant,
    pub spans: Vec<(Tone, String)>,
}

impl CodeLine {
    pub fn parse(line: &str, language: &str) -> Self {
        let mut spans: Vec<(Tone, String)> = Vec::new();
        let mut input = line;
        let mut tone = Tone::Plain;
        while let Some(c) = input.chars().next() {
            if language == "ansi" {
                if let Some((s, rest)) = input.strip_prefix("\x1b[").and_then(|s| s.split_once('m'))
                {
                    tone = match s {
                        "31" => Tone::Error,
                        "32" => Tone::String,
                        "2" => Tone::Muted,
                        _ => Tone::Plain,
                    };
                    input = rest;
                    continue;
                }
            } else if !matches!(language, "" | "text") {
                if input.starts_with("//") || (matches!(language, "python" | "bash") && c == '#') {
                    spans.push((Tone::Muted, input.into()));
                    break;
                }
                if matches!(c, '"' | '\'' | '\u{60}') {
                    let mut escaped = false;
                    let len = input[1..]
                        .char_indices()
                        .find_map(|(i, ch)| {
                            if !escaped && ch == c {
                                return Some(i + 2);
                            }
                            escaped = !escaped && ch == '\\';
                            None
                        })
                        .unwrap_or(input.len());
                    spans.push((Tone::String, input[..len].into()));
                    input = &input[len..];
                    continue;
                }
                if c.is_alphanumeric() || c == '_' {
                    let len = input
                        .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                        .unwrap_or(input.len());
                    let word = &input[..len];
                    tone = match word {
                        "as" | "class" | "const" | "let" | "var" | "def" | "export" | "default"
                        | "import" | "from" | "async" | "await" | "function" | "if" | "else"
                        | "return" | "type" | "interface" | "new" | "throw" => Tone::Keyword,
                        "true" | "false" | "null" | "undefined" | "string" | "number" => {
                            Tone::Number
                        }
                        _ if c.is_numeric() => Tone::Number,
                        _ if input[len..].starts_with('(') => Tone::Function,
                        _ => Tone::Plain,
                    };
                    spans.push((tone, word.into()));
                    input = &input[len..];
                    tone = Tone::Plain;
                    continue;
                }
            }
            if let Some((_, text)) = spans.last_mut().filter(|(t, _)| *t == tone) {
                text.push(c);
            } else {
                spans.push((tone, c.to_string()));
            }
            input = &input[c.len_utf8()..];
        }
        Self {
            spans,
            ..Self::default()
        }
    }

    pub fn text(&self) -> String {
        self.spans.iter().map(|(_, s)| s.as_str()).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeAction {
    Copy,
    Download,
    Wrap,
    Expand,
    Replay,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeContent {
    pub title: String,
    pub lines: Vec<CodeLine>,
    pub first: Option<usize>,
    pub wrap: bool,
    pub copy: Option<String>,
    pub expanded: bool,
    pub revealed: Option<usize>,
}

impl CodeContent {
    pub fn source(&self) -> String {
        self.lines
            .iter()
            .map(CodeLine::text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn value(&self) -> String {
        self.copy.clone().unwrap_or_else(|| self.source())
    }

    pub fn activate(&mut self, action: CodeAction) {
        match action {
            CodeAction::Wrap => self.wrap = !self.wrap,
            CodeAction::Expand => self.expanded = !self.expanded,
            CodeAction::Replay => self.revealed = Some(0),
            CodeAction::Copy | CodeAction::Download => {}
        }
    }

    pub fn advance(&mut self, step: usize) -> bool {
        let Some(visible) = self.revealed else {
            return false;
        };
        let next = visible.saturating_add(step);
        let full = self
            .lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|(_, text)| text.chars().count())
                    .sum::<usize>()
                    + 1
            })
            .sum::<usize>();
        self.revealed = (next < full).then_some(next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenization_preserves_input_and_strips_only_ansi_styling() {
        let source = "if (n) return \"✔\\\"\"; // a < b";
        assert_eq!(CodeLine::parse(source, "ts").text(), source);
        let result = CodeLine::parse("\x1b[31mfailed\x1b[0m", "ansi");
        assert_eq!(result.spans, [(Tone::Error, "failed".to_owned())]);
    }

    #[test]
    fn replay_and_view_changes_preserve_the_source() {
        let mut content = CodeContent {
            lines: vec![CodeLine::parse("one", "text")],
            ..Default::default()
        };
        content.activate(CodeAction::Wrap);
        content.activate(CodeAction::Expand);
        content.activate(CodeAction::Replay);
        assert!(content.wrap && content.expanded);
        assert_eq!(content.revealed, Some(0));
        assert!(content.advance(2));
        assert_eq!(content.revealed, Some(2));
        assert!(content.advance(2));
        assert_eq!(content.revealed, None);
        assert_eq!(content.value(), "one");
    }
}
