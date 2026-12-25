//! Selectable source, terminal output or diffs with ordinary Button controls.
use super::{
    element_command::{Animation, ButtonState, CommandResult, Effect, ElementCommand},
    Button, ButtonSize, Component, LowerToTree, LoweringRegistry,
};
pub use crate::headless::code_block::{CodeAction, CodeContent, CodeLine, LineVariant, Tone};
use crate::headless::ButtonVariant;
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, Direction, NodeId, TextVariant,
};
use mikui_style::{
    code_block::{code_block, CodeBlockRecipe},
    element::{
        Foreground, HoverFill, HoverForeground, PreformattedText, TextRow, TextRun,
        GHOST_HOVER_FILL,
    },
};

pub struct CodeBlock {
    content: CodeContent,
    controls: Vec<(CodeAction, Button)>,
    small: bool,
    destructive: bool,
    max_height: Option<usize>,
    expanded_height: Option<usize>,
    class: String,
    ghost_actions: bool,
    origin: crate::origin::Origin,
}

impl Default for CodeBlock {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            content: Default::default(),
            controls: Default::default(),
            small: Default::default(),
            destructive: Default::default(),
            max_height: Default::default(),
            expanded_height: Default::default(),
            class: Default::default(),
            ghost_actions: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl CodeBlock {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(source: &str) -> Self {
        Self::highlighted(source, "text")
    }
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn highlighted(source: &str, language: &str) -> Self {
        Self::lines(source.split('\n').map(|s| CodeLine::parse(s, language)))
    }
    #[cfg_attr(debug_assertions, track_caller)]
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
        self.small = small;
        self
    }
    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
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
        self.max_height = Some(height);
        self
    }
    pub fn copy_value(mut self, text: impl Into<String>) -> Self {
        self.content.copy = Some(text.into());
        self
    }
    pub fn action(mut self, action: CodeAction, button: Button) -> Self {
        self.controls.push((action, button.on_press(|| {})));
        self
    }
    /// Give the header's actions the look of ordinary ghost buttons instead
    /// of the code block's own foreground tint.
    pub fn ghost_actions(mut self) -> Self {
        self.ghost_actions = true;
        self
    }
    pub fn show_more(mut self, collapsed: usize, expanded: Option<usize>) -> Self {
        self.max_height = Some(collapsed);
        self.expanded_height = expanded;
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
        let _origin = self.origin.enter();
        let recipe = code_block(self.small, self.destructive);
        let root = tree.push_view(parent, format!("{} {}", recipe.root, self.class))?;
        tree.set_presentation(root, recipe.surface);
        part(tree, root, "code-block", true);

        let mut controls = Vec::new();
        if !self.content.title.is_empty()
            || self
                .controls
                .iter()
                .any(|(action, _)| *action != CodeAction::Expand)
        {
            let header = tree.push_view(root, recipe.header(!self.content.title.is_empty()))?;
            part(tree, header, "code-block-header", false);
            let leading = tree.push_view(header, "flex")?;
            tree.set_presentation(
                leading,
                ViewGeometry {
                    fill: true,
                    clip: true,
                    ..Default::default()
                },
            );
            if !self.content.title.is_empty() {
                let title = tree.push_text(
                    leading,
                    &self.content.title,
                    TextVariant::Body,
                    recipe.title,
                )?;
                part(tree, title, "code-block-title", false);
            }
            let actions = tree.push_view(header, recipe.actions)?;
            part(tree, actions, "code-block-actions", false);
            for (action, button) in &mut self.controls {
                if *action != CodeAction::Expand {
                    controls.push((*action, button.lower_to_tree(tree, actions, registry)?));
                }
            }
        }

        let body = tree.push_text(root, self.content.source(), TextVariant::Code, "w-full")?;
        tree.set_direction(body, Some(Direction::Ltr));
        part(tree, body, "code-block-content", false);
        if self.controls.iter().any(|(a, _)| *a == CodeAction::Expand) {
            let footer = tree.push_view(root, recipe.footer())?;
            part(tree, footer, "code-block-footer", false);
            for (action, button) in &mut self.controls {
                if *action == CodeAction::Expand {
                    controls.push((*action, button.lower_to_tree(tree, footer, registry)?));
                }
            }
        }

        let mounted = CodeBlockMount {
            state: std::mem::take(&mut self.content),
            recipe,
            body,
            controls,
            max_height: self.max_height,
            expanded_height: self.expanded_height,
        };
        for &(action, id) in &mounted.controls {
            tree.set_binding(
                id,
                ElementCommand {
                    owner: root,
                    invoke: activate,
                },
            );
            mounted.update_button(tree, action, id);
            tree.declare_ids::<ElementCommand>(id);
            tree.declare_ids::<crate::components::element_command::ButtonState>(id);
            // Another variant keeps the colours its caller chose.
            let ghost = tree.get(id).is_some_and(|node| {
                matches!(&node.kind, mikui_runtime::NodeKind::Button(button) if button.variant == ButtonVariant::Ghost)
            });
            if !ghost {
                continue;
            }
            if action == CodeAction::Expand || self.ghost_actions {
                tree.set_presentation(id, Foreground(recipe.muted));
                tree.set_presentation(id, HoverFill(GHOST_HOVER_FILL));
            } else {
                tree.set_presentation(id, Foreground(recipe.action));
                tree.set_presentation(id, HoverFill(recipe.action_hover_fill));
            }
            tree.set_presentation(id, HoverForeground(recipe.action_hover));
        }
        mounted.project(tree);
        tree.set_binding(root, mounted);
        tree.declare_ids::<CodeBlockMount>(root);
        Ok(root)
    }
}

fn part(tree: &mut AppTree, id: NodeId, name: &'static str, scope: bool) {
    let mut attributes = vec![("data-slot", name.into())];
    if scope {
        attributes.push(("data-visual-scope", String::new()));
    }
    tree.set_presentation(id, ElementAttributes(attributes));
}

#[doc(hidden)]
#[derive(Clone, PartialEq)]
pub struct CodeBlockMount {
    pub state: CodeContent,
    pub body: NodeId,
    pub controls: Vec<(CodeAction, NodeId)>,
    recipe: CodeBlockRecipe,
    max_height: Option<usize>,
    expanded_height: Option<usize>,
}

impl mikui_runtime::reconcile::RemapIds for CodeBlockMount {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            body: ids.node(self.body),
            controls: self
                .controls
                .iter()
                .map(|&(action, id)| (action, ids.node(id)))
                .collect(),
            ..self.clone()
        }
    }
}

impl CodeBlockMount {
    fn project(&self, tree: &mut AppTree) {
        let state = &self.state;
        let recipe = self.recipe;
        let mut remaining = state.revealed.unwrap_or(usize::MAX);
        let mut rows = Vec::new();
        for (index, line) in state.lines.iter().enumerate() {
            if remaining == 0 {
                break;
            }
            let mut runs = Vec::new();
            for (tone, text) in &line.spans {
                if remaining == 0 {
                    break;
                }
                let text = text.chars().take(remaining).collect::<String>();
                remaining = remaining.saturating_sub(text.chars().count());
                let color = match tone {
                    Tone::Plain => recipe.text,
                    Tone::Muted => recipe.muted,
                    Tone::Error => recipe.error,
                    Tone::Keyword => recipe.keyword,
                    Tone::String => recipe.string,
                    Tone::Number => recipe.number,
                    Tone::Function => recipe.function,
                };
                runs.push(TextRun { text, color });
            }
            remaining = remaining.saturating_sub(1);
            let label = state.first.map(|start| start.saturating_add(index));
            let mut gutter: Vec<_> = label
                .map(|value| TextRun {
                    text: format!("{value}  "),
                    color: recipe.muted,
                })
                .into_iter()
                .collect();
            let fill = match line.variant {
                LineVariant::Default => None,
                LineVariant::Highlighted => Some(recipe.highlight),
                LineVariant::Added | LineVariant::Removed => {
                    let added = line.variant == LineVariant::Added;
                    gutter.push(TextRun {
                        text: if added { "+" } else { "−" }.into(),
                        color: if added { recipe.text } else { recipe.error },
                    });
                    Some(if added {
                        recipe.highlight
                    } else {
                        recipe.removed
                    })
                }
            };
            rows.push(TextRow {
                runs,
                gutter,
                fill,
                label,
            });
        }
        let max_height = if state.expanded {
            self.expanded_height
        } else {
            self.max_height
        };
        let expandable = self.controls.iter().any(|(a, _)| *a == CodeAction::Expand);
        let line_digits = state.first.map_or(0, |first| {
            first
                .saturating_add(state.lines.len())
                .to_string()
                .len()
                .max(3)
                + 2
        });
        let gutter = line_digits as f32 * recipe.cell;
        let (padding_top, padding_bottom) = recipe.body_padding(
            !state.title.is_empty(),
            self.controls.iter().any(|(a, _)| *a != CodeAction::Expand),
            expandable,
        );
        tree.set_presentation(
            self.body,
            PreformattedText {
                rows,
                row_part: Some("code-block-line"),
                font_size: recipe.font_size,
                line_height: recipe.line_height,
                cell: recipe.cell,
                padding: recipe.padding as f32,
                padding_top,
                padding_bottom,
                gutter,
                wrap: state.wrap,
                max_height: max_height.map(|height| height as f32),
                vertical_scroll: !expandable || state.expanded,
            },
        );
    }

    fn update_button(&self, tree: &mut AppTree, action: CodeAction, button: NodeId) {
        let state = &self.state;
        let expanded = (action == CodeAction::Expand).then_some(state.expanded);
        let pressed = (action == CodeAction::Wrap).then_some(state.wrap);
        if expanded.is_some() || pressed.is_some() {
            tree.set_presentation(
                button,
                ButtonState {
                    controls: self.body,
                    expanded,
                    pressed,
                },
            );
        }
        if action == CodeAction::Expand {
            tree.set_button_label(
                button,
                if state.expanded {
                    "Show less"
                } else {
                    "Show more"
                },
            );
        }
    }
}

fn activate(tree: &mut AppTree, root: NodeId, button: NodeId) -> Option<CommandResult> {
    let mut mount = tree.binding::<CodeBlockMount>(root)?.clone();
    let action = mount.controls.iter().find(|(_, id)| *id == button)?.0;
    let effect = match action {
        CodeAction::Copy => Effect::Copy(mount.state.value()),
        CodeAction::Download => Effect::Download {
            name: mount
                .state
                .title
                .rsplit('/')
                .next()
                .filter(|name| !name.is_empty())
                .unwrap_or("output.txt")
                .into(),
            text: mount.state.value(),
        },
        _ => {
            mount.state.activate(action);
            mount.update_button(tree, action, button);
            mount.project(tree);
            let body = mount.body;
            tree.set_binding(root, mount);
            let effect = if action == CodeAction::Replay {
                Effect::Animate(Animation {
                    owner: root,
                    target: body,
                    step: advance,
                })
            } else {
                Effect::None
            };
            return Some(CommandResult {
                changed: Some(body),
                effect,
            });
        }
    };
    Some(CommandResult {
        changed: None,
        effect,
    })
}

fn advance(tree: &mut AppTree, root: NodeId) -> bool {
    let Some(mut mount) = tree.binding::<CodeBlockMount>(root).cloned() else {
        return false;
    };
    if !mount.state.advance(3) {
        return false;
    }
    mount.project(tree);
    tree.set_binding(root, mount);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{element_command, Mikui};

    #[test]
    fn expanding_changes_limits_without_truncating_the_source() {
        let text = "a\nb\nc\nd\ne";
        let mut app = Mikui::new().child(CodeBlock::new(text).show_more(64, None));
        let id = app
            .tree()
            .nodes()
            .find(|n| app.tree().binding::<CodeBlockMount>(n.id).is_some())
            .unwrap()
            .id;
        let mounted = app.tree().binding::<CodeBlockMount>(id).unwrap();
        let body = mounted.body;
        let button = mounted.controls[0].1;
        let before = app
            .tree()
            .presentation::<PreformattedText>(body)
            .unwrap()
            .max_height;
        assert!(element_command::dispatch(app.tree_mut(), button).is_some());
        assert!(
            app.tree()
                .presentation::<PreformattedText>(body)
                .unwrap()
                .max_height
                .is_none()
                && before == Some(64.0)
        );
        assert_eq!(
            app.tree()
                .binding::<CodeBlockMount>(id)
                .unwrap()
                .state
                .value(),
            text
        );
    }
}
