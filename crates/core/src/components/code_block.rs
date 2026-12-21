//! Selectable source, terminal output or diffs with ordinary Button controls.
use super::{Button, ButtonSize, Component, LowerToTree, LoweringRegistry};
use crate::headless::ButtonVariant;
pub use mikui_runtime::code_block::{CodeAction, CodeContent, CodeLine, LineVariant, Tone};
use mikui_runtime::{AppTree, ClassParseError, NodeId};

#[derive(Default)]
pub struct CodeBlock {
    content: CodeContent,
    controls: Vec<Button>,
    class: String,
}

impl CodeBlock {
    pub fn new(source: &str) -> Self {
        Self::highlighted(source, "text")
    }
    pub fn highlighted(source: &str, language: &str) -> Self {
        Self::lines(source.split('\n').map(|s| CodeLine::parse(s, language)))
    }
    pub fn lines(lines: impl IntoIterator<Item = CodeLine>) -> Self {
        Self {
            content: CodeContent {
                lines: lines.into_iter().collect(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
    pub fn title(mut self, label: impl Into<String>) -> Self {
        self.content.title = label.into();
        self
    }
    pub fn small(mut self, small: bool) -> Self {
        self.content.small = small;
        self
    }
    pub fn destructive(mut self, destructive: bool) -> Self {
        self.content.destructive = destructive;
        self
    }
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.content.wrap = wrap;
        self
    }
    /// Mark a range of one-based source lines, independent of the displayed numbers.
    pub fn highlight_lines(mut self, range: std::ops::RangeInclusive<usize>) -> Self {
        for (index, line) in self.content.lines.iter_mut().enumerate() {
            if range.contains(&(index + 1)) {
                line.variant = LineVariant::Highlighted;
            }
        }
        self
    }
    pub fn line_numbers(mut self, start: usize) -> Self {
        self.content.first = Some(start);
        self
    }
    pub fn max_height(mut self, height: usize) -> Self {
        self.content.max_height = Some(height);
        self
    }
    pub fn copy_value(mut self, text: impl Into<String>) -> Self {
        self.content.copy = Some(text.into());
        self
    }
    pub fn action(mut self, action: CodeAction, button: Button) -> Self {
        self.content.actions.push(action);
        self.controls.push(button.on_press(|| {}));
        self
    }
    pub fn show_more(mut self, collapsed: usize, expanded: Option<usize>) -> Self {
        self.content.max_height = Some(collapsed);
        self.content.expanded_height = expanded;
        self.action(
            CodeAction::Expand,
            Button::new("Show more")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs),
        )
    }
}
impl Component for CodeBlock {}
impl LowerToTree for CodeBlock {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let id = tree.push_view(parent, format!("w-full {}", self.class))?;
        for button in &mut self.controls {
            button.lower_to_tree(tree, id, registry)?;
        }
        tree.set_code_block(id, std::mem::take(&mut self.content));
        Ok(id)
    }
}

/// Apply a real control action. Clipboard and file access belong to the host.
pub fn activate(tree: &mut AppTree, button: NodeId) -> Option<(NodeId, CodeAction)> {
    let id = tree.get(button)?.parent?;
    let mut state = tree.code_block(id)?.clone();
    let index = tree.get(id)?.children.iter().position(|&n| n == button)?;
    let action = *state.actions.get(index)?;
    match action {
        CodeAction::Wrap => state.wrap = !state.wrap,
        CodeAction::Expand => {
            state.expanded = !state.expanded;
            tree.set_button_label(
                button,
                if state.expanded {
                    "Show less"
                } else {
                    "Show more"
                },
            );
        }
        CodeAction::Replay => state.revealed = Some(0),
        CodeAction::Copy | CodeAction::Download => return Some((id, action)),
    }
    state.scroll = [0, 0];
    tree.set_code_block(id, state);
    Some((id, action))
}

pub fn advance(tree: &mut AppTree, id: NodeId, step: usize) -> bool {
    let Some(block) = tree.code_block(id) else {
        return false;
    };
    let Some(n) = block.revealed else {
        return false;
    };
    let mut block = block.clone();
    let next = n.saturating_add(step);
    let len = block
        .lines
        .iter()
        .map(|l| l.text().chars().count() + 1)
        .sum::<usize>();
    block.revealed = (next < len).then_some(next);
    tree.set_code_block(id, block);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    #[test]
    fn expanding_changes_limits_without_truncating_the_source() {
        let text = "a\nb\nc\nd\ne";
        let mut app = Mikui::new().child(CodeBlock::new(text).show_more(64, None));
        let id = app
            .tree()
            .nodes()
            .find(|n| app.tree().code_block(n.id).is_some())
            .unwrap()
            .id;
        let button = app.tree().get(id).unwrap().children[0];
        let before = app.tree().code_block(id).unwrap().metrics(200.0);
        assert_eq!(
            activate(app.tree_mut(), button),
            Some((id, CodeAction::Expand))
        );
        let block = app.tree().code_block(id).unwrap();
        assert!(block.metrics(200.0).height > before.height);
        assert_eq!(block.value(), text);
    }
}
