//! Inline formatting for markup already sanitized by the host.

use std::ops::Range;

/// The formatting active on a range of visible text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub emphasis: bool,
    pub strong: bool,
    pub small: bool,
    pub medium: bool,
}

/// Visible text and its inline styles. Renderers insert the strings as text.
#[derive(Clone, Debug, PartialEq)]
pub struct RichText {
    text: String,
    runs: Vec<(Range<usize>, InlineStyle)>,
}

impl RichText {
    /// Parse `em`, `i`, `strong`, `b`, `p`, `br`, `small`, and `span`
    /// from host-sanitized markup. A `span` of the class `font-medium` has
    /// the medium weight. Tag names are ASCII case-insensitive.
    /// Other attributes, comments, and unsupported tags are discarded. Text
    /// between tags is retained. Paragraph boundaries insert a blank line
    /// between text blocks, `br` inserts a hard break, and any other `span`
    /// is a no-op.
    ///
    /// Style tags have independent scopes by spelling, so an unmatched
    /// closing tag has no effect. Common escaped characters and numeric
    /// references are decoded as literal text.
    pub fn from_markup(mut markup: &str) -> Self {
        let mut result = Self {
            text: String::new(),
            runs: Vec::new(),
        };
        let mut depth = [0_usize; 5];
        let mut paragraph_break = false;
        // Whether each open `span` is a medium one.
        let mut spans = Vec::new();
        while !markup.is_empty() {
            if let Some(comment) = markup.strip_prefix("<!--") {
                markup = comment.split_once("-->").map_or("", |(_, rest)| rest);
                continue;
            }
            if let Some(rest) = markup.strip_prefix('<').filter(|rest| starts_tag(rest)) {
                let (tag, rest) = take_tag(rest);
                markup = rest;
                if let Some((tag, self_closing)) = tag {
                    let closing = tag.starts_with('/');
                    let name = tag.strip_prefix('/').unwrap_or(tag).trim_end();
                    let name = if self_closing {
                        name.strip_suffix('/').unwrap_or(name)
                    } else {
                        name
                    };
                    let name = name.split_ascii_whitespace().next().unwrap_or("");
                    if let Some(index) = ["em", "i", "strong", "b", "small"]
                        .iter()
                        .position(|candidate| name.eq_ignore_ascii_case(candidate))
                    {
                        if closing {
                            depth[index] = depth[index].saturating_sub(1);
                        } else if !self_closing {
                            depth[index] += 1;
                        }
                    } else if name.eq_ignore_ascii_case("span") {
                        if closing {
                            spans.pop();
                        } else if !self_closing {
                            spans.push(has_class(tag, "font-medium"));
                        }
                    } else if name.eq_ignore_ascii_case("p") {
                        paragraph_break = true;
                    } else if !closing && name.eq_ignore_ascii_case("br") {
                        if std::mem::take(&mut paragraph_break) {
                            result.break_paragraph();
                        }
                        result.push("\n", InlineStyle::default());
                    }
                }
                continue;
            }

            // A literal '<' is one byte, so this always advances on a
            // UTF-8 character boundary.
            let start = usize::from(markup.starts_with('<'));
            let end = markup[start..]
                .find('<')
                .map_or(markup.len(), |i| start + i);
            let text = &markup[..end];
            markup = &markup[end..];
            // Ignore inter-tag whitespace while retaining literal nonbreaking spaces.
            if paragraph_break
                && text.chars().all(|ch| {
                    ch.is_whitespace() && !matches!(ch, '\u{00a0}' | '\u{202f}' | '\u{2007}')
                })
            {
                continue;
            }
            if std::mem::take(&mut paragraph_break) {
                result.break_paragraph();
            }
            let style = InlineStyle {
                emphasis: depth[0] > 0 || depth[1] > 0,
                strong: depth[2] > 0 || depth[3] > 0,
                small: depth[4] > 0,
                medium: spans.contains(&true),
            };
            result.push_text(text, style);
        }
        result
    }

    /// Plain text, with structural breaks represented by newlines.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Consecutive runs in display order. Newlines represent hard breaks.
    pub fn runs(&self) -> impl Iterator<Item = (&str, InlineStyle)> + '_ {
        self.runs
            .iter()
            .map(|(range, style)| (&self.text[range.clone()], *style))
    }

    fn break_paragraph(&mut self) {
        if !self.text.is_empty() {
            let trailing = self
                .text
                .bytes()
                .rev()
                .take(2)
                .take_while(|&b| b == b'\n')
                .count();
            self.push(&"\n\n"[trailing..], InlineStyle::default());
        }
    }

    fn record(&mut self, start: usize, style: InlineStyle) {
        let end = self.text.len();
        if start == end {
            return;
        }
        if let Some((range, _)) = self
            .runs
            .last_mut()
            .filter(|(_, previous)| *previous == style)
        {
            range.end = end;
        } else {
            self.runs.push((start..end, style));
        }
    }

    fn push(&mut self, text: &str, style: InlineStyle) {
        let start = self.text.len();
        self.text.push_str(text);
        self.record(start, style);
    }

    fn push_text(&mut self, mut text: &str, style: InlineStyle) {
        let start = self.text.len();
        while let Some((prefix, suffix)) = text.split_once('&') {
            self.text.extend(prefix.chars().filter(|&ch| visible(ch)));
            // Bound lookahead in strings of bare ampersands.
            let reference = suffix.as_bytes().iter().take(16).position(|&b| b == b';');
            if let Some((ch, end)) =
                reference.and_then(|end| decode(&suffix[..end]).map(|ch| (ch, end)))
            {
                self.text.extend(Some(ch).filter(|&ch| visible(ch)));
                text = &suffix[end + 1..];
            } else {
                self.text.push('&');
                text = suffix;
            }
        }
        self.text.extend(text.chars().filter(|&ch| visible(ch)));
        self.record(start, style);
    }
}

fn visible(ch: char) -> bool {
    !ch.is_control() || matches!(ch, '\n' | '\t')
}

fn decode(reference: &str) -> Option<char> {
    match reference {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => {
            let number = reference.strip_prefix('#')?;
            let codepoint = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(codepoint)
        }
    }
}

/// Whether the quoted `class` attribute of a tag names `class`.
fn has_class(tag: &str, class: &str) -> bool {
    tag.split_once("class=")
        .and_then(|(_, value)| {
            let quote = value.chars().next().filter(|&ch| ch == '"' || ch == '\'')?;
            value[1..].split(quote).next()
        })
        .is_some_and(|names| names.split_ascii_whitespace().any(|name| name == class))
}

fn starts_tag(rest: &str) -> bool {
    rest.starts_with(|ch: char| ch.is_alphabetic() || matches!(ch, '/' | '!' | '?'))
}

// Quotes protect delimiters inside ignored attributes. An unquoted '<'
// starts a fresh token, letting a valid tag after a malformed one recover.
fn take_tag(rest: &str) -> (Option<(&str, bool)>, &str) {
    enum AttributeState {
        Name,
        BeforeValue,
        UnquotedValue,
        QuotedValue(u8),
    }

    use AttributeState::*;
    let mut state = Name;
    let mut self_closing = false;
    for (index, byte) in rest.bytes().enumerate() {
        if let QuotedValue(open) = state {
            if byte == open {
                state = Name;
            }
            continue;
        }
        match byte {
            b'>' => return (Some((&rest[..index], self_closing)), &rest[index + 1..]),
            b'<' => return (None, &rest[index..]),
            byte if byte.is_ascii_whitespace() => {
                if matches!(state, UnquotedValue) {
                    state = Name;
                }
            }
            byte => {
                self_closing = byte == b'/' && matches!(state, Name);
                state = match (state, byte) {
                    (Name | BeforeValue, b'\'' | b'"') => QuotedValue(byte),
                    (Name, b'=') => BeforeValue,
                    (BeforeValue | UnquotedValue, _) => UnquotedValue,
                    _ => Name,
                };
            }
        }
    }
    (None, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraph_boundaries_preserve_nonbreaking_spaces() {
        for (space, entity) in [
            ('\u{00a0}', "&nbsp;"),
            ('\u{202f}', "&#x202f;"),
            ('\u{2007}', "&#8199;"),
        ] {
            let literal = space.to_string();
            for source in [literal.as_str(), entity] {
                let text = RichText::from_markup(&format!(
                    "<p>A</p>\n\t<p>{source}<strong>B</strong></p>"
                ));
                let prefix = format!("A\n\n{space}");
                assert_eq!(text.as_str(), format!("{prefix}B"));
                assert_eq!(
                    text.runs().collect::<Vec<_>>(),
                    [
                        (prefix.as_str(), InlineStyle::default()),
                        (
                            "B",
                            InlineStyle {
                                strong: true,
                                ..InlineStyle::default()
                            }
                        ),
                    ]
                );
            }
        }
        assert_eq!(
            RichText::from_markup("<p>A</p><p> \t<strong>B</strong></p>").as_str(),
            "A\n\nB"
        );
    }

    #[test]
    fn allowlist_formats_nested_runs_and_breaks() {
        let text = RichText::from_markup(
            "<P><EM>A<i>B</i>C</EM><br/>D</p>\n<p><strong>E<b><small>F</small></b>G</strong><span>H</span></p>",
        );
        let plain = InlineStyle::default();
        let strong = InlineStyle {
            strong: true,
            ..plain
        };
        assert_eq!(
            text.runs().collect::<Vec<_>>(),
            [
                (
                    "ABC",
                    InlineStyle {
                        emphasis: true,
                        ..plain
                    }
                ),
                ("\nD\n\n", plain),
                ("E", strong),
                (
                    "F",
                    InlineStyle {
                        small: true,
                        ..strong
                    }
                ),
                ("G", strong),
                ("H", plain),
            ]
        );
    }

    #[test]
    fn a_span_of_the_medium_class_is_medium_until_it_closes() {
        let text = RichText::from_markup(
            "a<span class='x font-medium'>b<span>c</span></span><span class=font-medium>d</span>",
        );
        let medium: Vec<_> = text
            .runs()
            .map(|(run, style)| (run, style.medium))
            .collect();
        // An unquoted value is not read.
        assert_eq!(medium, [("a", false), ("bc", true), ("d", false)]);
    }

    #[test]
    fn slash_in_an_ignored_attribute_value_does_not_close_a_style_tag() {
        let strong = InlineStyle {
            strong: true,
            ..Default::default()
        };
        for attributes in ["title=path/", "title = path/ ", "title='path/'", "title=/"] {
            let text = RichText::from_markup(&format!("<strong {attributes}>bold</strong>plain"));
            assert_eq!(
                text.runs().collect::<Vec<_>>(),
                [("bold", strong), ("plain", InlineStyle::default())]
            );
        }
        for tag in [
            "<strong/>",
            "<strong title=path />",
            "<strong title='path/'/>",
        ] {
            let text = RichText::from_markup(&format!("{tag}plain"));
            assert_eq!(
                text.runs().collect::<Vec<_>>(),
                [("plain", InlineStyle::default())]
            );
        }
    }

    #[test]
    fn drops_opaque_tokens_and_recovers_at_the_next_tag() {
        let text = RichText::from_markup(
            "a<!-- <b>ignored</b> --><custom title='> <b>'>é</custom><bad attr <i>中</i><tail",
        );
        assert_eq!(text.as_str(), "aé中");
        assert_eq!(
            text.runs().collect::<Vec<_>>(),
            [
                ("aé", InlineStyle::default()),
                (
                    "中",
                    InlineStyle {
                        emphasis: true,
                        ..InlineStyle::default()
                    }
                ),
            ]
        );
        assert_eq!(
            RichText::from_markup("a < 3 <x q='unclosed>").as_str(),
            "a < 3 "
        );
        assert_eq!(RichText::from_markup("a<!-- unfinished").as_str(), "a");
        assert_eq!(
            RichText::from_markup("&#x1b;&lt;b&gt;&amp;&#233;").as_str(),
            "<b>&é"
        );
    }

    #[test]
    fn arbitrary_tag_soup_produces_only_visible_utf8_runs() {
        let tokens = [
            "<em>",
            "</i>",
            "<strong>",
            "<b a=1>",
            "</B>",
            "<br/>",
            "<p>",
            "</p>",
            "<small>",
            "<span>",
            "</b>",
            "<",
            ">",
            "/",
            "=",
            "a",
            "<!--",
            "-->",
            "\"",
            "'",
            "é",
            "🦀",
            "\0",
            "\x1b",
            "\n",
            "<unsupported hidden='DROP_MARKER'>",
            "</unsupported>",
            "&#x1b;",
            "<broken",
            "</broken",
            "<p ignored=\"<unsupported>\">",
        ];
        let mut state = 0x9e37_79b9_u32;
        for size in (1..=64).cycle().take(4096) {
            let mut input = String::new();
            for _ in 0..size {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                input.push_str(tokens[state as usize % tokens.len()]);
            }
            let parsed = RichText::from_markup(&input);
            assert!(parsed.as_str().chars().all(visible));
            assert!(parsed.as_str().len() <= input.len() * 2);
            assert_eq!(
                parsed.runs().map(|(text, _)| text).collect::<String>(),
                parsed.as_str()
            );
            assert!(!parsed.as_str().contains("<unsupported"));
            assert!(!parsed.as_str().contains("DROP_MARKER"));
        }
    }
}
