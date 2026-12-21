//! Renderer-independent code, token roles, wrapped lines and scroll limits.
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
    pub small: bool,
    pub destructive: bool,
    pub wrap: bool,
    pub copy: Option<String>,
    pub actions: Vec<CodeAction>,
    pub max_height: Option<usize>,
    pub expanded_height: Option<usize>,
    pub expanded: bool,
    pub scroll: [usize; 2],
    pub revealed: Option<usize>,
}

pub struct CodeMetrics {
    pub header: f32,
    pub padding: f32,
    pub gutter: f32,
    pub line_height: f32,
    pub cell: f32,
    pub font_size: f32,
    pub body: f32,
    pub height: f32,
    pub columns: usize,
    pub overflow: [usize; 2],
}

impl CodeContent {
    pub fn metrics(&self, width: f32) -> CodeMetrics {
        let padding = if self.small { 12.0 } else { 16.0 };
        let font_size = if self.small { 12.0 } else { 14.0 };
        let cell = font_size * 0.60;
        let line_height = font_size * 1.625;
        let header = if self.title.is_empty() {
            0.0
        } else {
            padding * 0.5 + 20.0
        };
        let expandable = self.actions.contains(&CodeAction::Expand);
        let footer = if expandable {
            24.0 + padding / 2.0
        } else {
            0.0
        };
        let gutter = self.first.map_or(0.0, |first| {
            (first
                .saturating_add(self.lines.len())
                .to_string()
                .len()
                .max(3) as f32
                + 2.0)
                * cell
        });
        let viewport = (width - 2.0 * padding - gutter).max(cell);
        let columns = if self.wrap {
            (viewport / cell).floor() as usize
        } else {
            usize::MAX
        };
        let mut rows = 0;
        let mut longest = 0;
        let mut remaining = self.revealed.unwrap_or(usize::MAX);
        for line in &self.lines {
            if remaining == 0 {
                break;
            }
            let count = line
                .spans
                .iter()
                .map(|(_, s)| s.chars().count())
                .sum::<usize>()
                .min(remaining);
            longest = longest.max(count);
            rows += count.max(1).div_ceil(columns);
            remaining = remaining.saturating_sub(count + 1);
        }
        let natural = line_height * rows.max(1) as f32;
        let limit = if self.expanded {
            self.expanded_height
        } else {
            self.max_height
        };
        let body = limit.map_or(natural, |h| {
            natural.min((h as f32 - 2.0 * padding).max(line_height))
        });
        let overflow = [
            if self.wrap {
                0
            } else {
                (longest as f32 * cell - viewport).ceil() as usize
            },
            if expandable && !self.expanded {
                0
            } else {
                (natural - body).ceil() as usize
            },
        ];
        CodeMetrics {
            header,
            padding,
            gutter,
            line_height,
            cell,
            font_size,
            body,
            height: header + body + footer + 2.0 * padding,
            columns,
            overflow,
        }
    }
    pub fn value(&self) -> String {
        self.copy.clone().unwrap_or_else(|| {
            self.lines
                .iter()
                .map(CodeLine::text)
                .collect::<Vec<_>>()
                .join("\n")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokenization_preserves_input_and_strips_only_ansi_styling() {
        let text = "if (n) return \"✔\\\"\"; // a < b";
        assert_eq!(CodeLine::parse(text, "ts").text(), text);
        let result = CodeLine::parse("\x1b[31mfailed\x1b[0m", "ansi");
        assert_eq!(result.spans, [(Tone::Error, "failed".to_owned())]);
    }
    #[test]
    fn wrapping_changes_height_and_scroll_limits() {
        let mut value = CodeContent {
            lines: vec![CodeLine::parse(&"x".repeat(80), "")],
            ..Default::default()
        };
        let narrow = value.metrics(160.0);
        assert!(narrow.overflow[0] > 0);
        value.wrap = true;
        let wrapped = value.metrics(160.0);
        assert!(wrapped.body > narrow.body);
        assert_eq!(wrapped.overflow, [0, 0]);
    }
}
