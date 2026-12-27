//! An optional read-only composer. Both renderers observe the same transcript,
//! control state and one-shot timer requests.
use super::{
    context::Peek,
    controls::{binding, Controller},
    flag, glyph, motion, part, recipe, rule, AnchorRole, AppTree, Button, ButtonIconPosition,
    ButtonSize, ButtonVariant, ClassParseError, DropdownMenu, ElementAttributes, Footer, Glyph,
    LowerToTree, LoweringRegistry, MenuEntry, MenuWidth, MessageScroller, NodeId, Row, TextVariant,
    ViewGeometry,
};
use crate::{
    components::{
        view::set_visible,
        view_input::{DelayedTick, ViewEvent},
        Bubble, BubbleVariant, Message, MessageAlign,
    },
    headless::message_scroller::chat::ScriptedChat,
};
use mikui_runtime::NodeKind;
use std::{rc::Rc, time::Duration};

#[derive(Default)]
pub(super) struct Options {
    pub reset_label: String,
    pub auto_scroll: bool,
    pub picker: Option<(String, String)>,
    seed: usize,
    peek: Option<(String, u32, u32, u32)>,
    exhausted: String,
    reset_when_empty: bool,
    delay_ms: u32,
    exchanges: Vec<(String, String, String)>,
    menu: Option<(String, Vec<MenuEntry>)>,
}

impl MessageScroller {
    /// Queue local exchanges, with distinct scroll-follow and reset policies.
    pub fn scripted_chat(
        mut self,
        reset_label: impl Into<String>,
        exhausted: impl Into<String>,
        auto_scroll: bool,
        delay_ms: u32,
    ) -> Self {
        self.footer = Some(Footer::Chat);
        self.chat.reset_label = reset_label.into();
        self.chat.exhausted = exhausted.into();
        self.chat.auto_scroll = auto_scroll;
        self.chat.delay_ms = delay_ms;
        self
    }

    /// Completed exchanges to retain when resetting the transcript.
    pub fn initial_exchanges(mut self, count: usize) -> Self {
        self.chat.seed = count;
        self
    }

    /// Add a stepped control for the previous reply visible above a turn.
    pub fn previous_context(
        mut self,
        label: impl Into<String>,
        min: u32,
        max: u32,
        default: u32,
    ) -> Self {
        self.chat.peek = Some((label.into(), min, max, default));
        self
    }

    /// Replace the prompt composer with a preset picker and a Send button.
    pub fn animation_picker(
        mut self,
        label: impl Into<String>,
        send_label: impl Into<String>,
    ) -> Self {
        self.chat.picker = Some((label.into(), send_label.into()));
        self
    }

    pub fn reset_when_empty(mut self, enabled: bool) -> Self {
        self.chat.reset_when_empty = enabled;
        self
    }

    pub fn chat_menu(
        mut self,
        label: impl Into<String>,
        entries: impl IntoIterator<Item = MenuEntry>,
    ) -> Self {
        self.chat.menu = Some((label.into(), entries.into_iter().collect()));
        self
    }

    /// The prompt starts an anchored turn. Its reply shares the same anchor.
    pub fn exchange(
        mut self,
        id: impl Into<String>,
        prompt: impl Into<String>,
        reply: impl Into<String>,
    ) -> Self {
        self.chat
            .exchanges
            .push((id.into(), prompt.into(), reply.into()));
        self
    }
}

impl Options {
    pub fn add_messages(&self, rows: &mut Vec<Row>) {
        for (id, prompt, reply) in &self.exchanges {
            for (id, role, align, variant, text) in [
                (
                    id.clone(),
                    AnchorRole::User,
                    MessageAlign::End,
                    BubbleVariant::Muted,
                    prompt,
                ),
                (
                    format!("{id}-reply"),
                    AnchorRole::Assistant,
                    MessageAlign::Start,
                    BubbleVariant::Ghost,
                    reply,
                ),
            ] {
                let message = Message::new()
                    .inline()
                    .align(align)
                    .child(Bubble::message(text).variant(variant));
                rows.push(Row {
                    id,
                    label: None,
                    role: Some(role),
                    child: Box::new(message),
                });
            }
        }
    }
}

#[derive(Clone, PartialEq)]
struct Parts {
    state: ScriptedChat,
    controller: Controller,
    reset: NodeId,
    send: NodeId,
    button: NodeId,
    viewport: NodeId,
    content: NodeId,
    empty: Option<NodeId>,
    picker: Option<NodeId>,
    active: Option<motion::Active>,
    peek: Option<Peek>,
    prompt: Option<Prompt>,
    tail: NodeId,
    initial: usize,
    rows: Rc<[NodeId]>,
    replies: Rc<[Vec<NodeId>]>,
}

pub(super) fn visible(tree: &AppTree, root: NodeId) -> Option<usize> {
    tree.binding::<Parts>(root)
        .map(|p| p.initial + p.state.visible_count())
}

pub(super) struct Mount<'a> {
    pub controller: Controller,
    pub reset: NodeId,
    pub button: NodeId,
    pub viewport: NodeId,
    pub content: NodeId,
    pub empty: Option<NodeId>,
    pub tail: NodeId,
    pub items: &'a [NodeId],
}

// Capture paragraph IDs once. The existing Bubble composition owns wrapping,
// spacing and alignment. No markup parsing is needed on a streaming tick.
fn paragraphs(tree: &AppTree, root: NodeId, out: &mut Vec<NodeId>) {
    if let Some(node) = tree.get(root) {
        if matches!(node.kind, NodeKind::Text(_)) {
            out.push(root);
        }
        for &child in &node.children {
            paragraphs(tree, child, out);
        }
    }
}

#[derive(Clone, PartialEq)]
struct Prompt {
    preview: NodeId,
    text: NodeId,
    exhausted: Rc<str>,
}

impl Prompt {
    fn lower(
        tree: &mut AppTree,
        footer: NodeId,
        exhausted: String,
    ) -> Result<(NodeId, Self), ClassParseError> {
        let group = tree.push_view(footer, recipe::ITEM)?;
        tree.set_presentation(
            group,
            ElementAttributes(vec![
                ("data-slot", "input-group".into()),
                ("role", "group".into()),
            ]),
        );
        tree.set_presentation(group, recipe::CHAT_SURFACE);
        tree.set_presentation(
            group,
            ViewGeometry {
                padding: Some(recipe::CHAT_PADDING),
                padding_inline: Some(recipe::CHAT_INLINE_PADDING),
                height: Some(recipe::CHAT_HEIGHT),
                gap: Some(recipe::CHAT_GAP),
                ..Default::default()
            },
        );
        let preview = tree.push_view(group, recipe::ITEM)?;
        tree.set_presentation(
            preview,
            ViewGeometry {
                height: Some(recipe::CHAT_PROMPT_HEIGHT),
                clip: true,
                ..Default::default()
            },
        );
        let prompt = tree.push_text(preview, "", TextVariant::Body, recipe::CHAT_PROMPT)?;
        part(tree, prompt, "message-scroller-prompt");
        tree.set_presentation(prompt, recipe::prompt_lines());
        let actions = tree.push_view(group, recipe::CHAT_ACTIONS)?;
        Ok((
            actions,
            Self {
                preview,
                text: prompt,
                exhausted: exhausted.into(),
            },
        ))
    }

    fn project(&self, tree: &mut AppTree, state: &ScriptedChat) {
        tree.set_presentation(
            self.preview,
            recipe::prompt_ink(state.busy(), state.next_prompt().is_none()),
        );
        tree.set_text(self.text, state.next_prompt().unwrap_or(&self.exhausted));
    }
}

impl Mount<'_> {
    pub fn lower(
        self,
        tree: &mut AppTree,
        root: NodeId,
        card: NodeId,
        registry: &LoweringRegistry,
        options: Options,
    ) -> Result<(), ClassParseError> {
        let animation = options.picker.is_some();
        if animation {
            let rule = rule(tree, card, recipe::RULE_HEIGHT)?;
            tree.set_presentation(rule, recipe::RULE);
        }
        let footer = tree.push_view(card, recipe::ITEM)?;
        tree.set_presentation(
            footer,
            ViewGeometry {
                padding_inline: Some(recipe::PADDING),
                padding: animation.then_some(recipe::PADDING),
                ..Default::default()
            },
        );
        let mut prompt = None;
        let actions;
        let mut picker = None;
        let mut send_label = String::from("Send");
        let mut peek = None;
        if let Some((label, send)) = options.picker {
            actions = tree.push_view(footer, recipe::CHAT_ACTIONS)?;
            picker = Some(motion::picker(tree, actions, registry, label)?);
            send_label = send;
        } else {
            let (action_row, preview) = Prompt::lower(tree, footer, options.exhausted)?;
            actions = action_row;
            prompt = Some(preview);
            tree.set_presentation(
                actions,
                ElementAttributes(vec![
                    ("data-slot", "input-group-addon".into()),
                    ("data-align", "block-end".into()),
                    ("role", "group".into()),
                ]),
            );
            if let Some((name, entries)) = options.menu {
                let trigger = Button::new("")
                    .accessible_name(name)
                    .size(ButtonSize::Icon)
                    .variant(ButtonVariant::Outline)
                    .rounded(true)
                    .icon(ButtonIconPosition::Start, glyph(Glyph::Plus));
                let menu = DropdownMenu::new(trigger)
                    .ring_border()
                    .entries(entries)
                    .prefer_above(true)
                    .width(MenuWidth::Wide);
                registry.lower_boxed(Box::new(menu), tree, actions)?;
            }
            if let Some((label, min, max, default)) = options.peek {
                peek = Some(Peek::lower(
                    tree,
                    actions,
                    self.controller.clone(),
                    label,
                    min,
                    max,
                    default,
                )?);
            }
        }
        let space = tree.push_view(actions, "")?;
        tree.set_presentation(
            space,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
        let send = Button::new("")
            .accessible_name(send_label)
            .size(ButtonSize::Icon)
            .rounded(true)
            .icon(ButtonIconPosition::Start, glyph(Glyph::Up))
            .on_press(|| {})
            .lower_to_tree(tree, actions, registry)?;
        part(tree, send, "message-scroller-send");
        crate::components::input_group::action_hover(tree, actions);
        if !animation {
            rule(tree, card, recipe::PADDING)?;
        }
        let seed = options.seed.min(options.exchanges.len());
        let initial = self.items.len() - (options.exchanges.len() - seed) * 2;
        let rows = &self.items[initial..];
        let mut outputs = vec![
            self.reset,
            send,
            self.viewport,
            self.button,
            self.tail,
            self.content,
        ];
        if let Some(prompt) = &prompt {
            outputs.extend([prompt.preview, prompt.text]);
        }
        outputs.extend(self.empty);
        outputs.extend(rows);
        if let Some(peek) = &peek {
            outputs.extend(peek.outputs());
        }
        for &row in rows.iter().step_by(2) {
            outputs.extend(tree.get(row).and_then(|n| n.children.first().copied()));
        }
        let mut replies = Vec::new();
        for &row in rows.iter().skip(1).step_by(2) {
            let mut ids = Vec::new();
            paragraphs(tree, row, &mut ids);
            outputs.extend(&ids);
            replies.push(ids);
        }
        let exchanges = options
            .exchanges
            .into_iter()
            .skip(seed)
            .map(|(_, q, a)| (q, a))
            .collect();
        let parts = Parts {
            state: ScriptedChat::new(
                exchanges,
                options.delay_ms,
                options.reset_when_empty || seed > 0,
            ),
            peek,
            picker,
            active: None,
            controller: self.controller,
            reset: self.reset,
            send,
            prompt,
            button: self.button,
            viewport: self.viewport,
            content: self.content,
            empty: self.empty,
            initial,
            tail: self.tail,
            rows: rows.into(),
            replies: replies.into(),
        };
        parts.clear(tree);
        parts.project(tree);
        tree.set_binding(root, binding(root, vec![self.reset, send], outputs, handle));
        tree.set_binding(root, parts);
        Ok(())
    }
}

impl Parts {
    fn clear(&self, tree: &mut AppTree) {
        if let Some(peek) = &self.peek {
            peek.project(tree, false, true);
        }
        flag(tree, self.button, "data-active", false);
        set_visible(tree, self.button, false);
        tree.set_button_state(self.button, "", true);
        tree.set_presentation(
            self.tail,
            ViewGeometry {
                height: Some(0),
                ..Default::default()
            },
        );
        for &id in self.replies.iter().flatten() {
            tree.set_text(id, "");
            set_visible(tree, id, false);
        }
    }

    fn project(&self, tree: &mut AppTree) {
        if let Some(peek) = &self.peek {
            peek.project(tree, self.state.busy(), false);
        }
        let count = self.state.visible_count();
        if let Some(empty) = self.empty {
            let show = self.initial + count == 0;
            set_visible(tree, empty, show);
            set_visible(tree, self.viewport, !show);
        }
        flag(tree, self.content, "aria-busy", self.state.busy());
        if let Some(prompt) = &self.prompt {
            prompt.project(tree, &self.state);
        }
        tree.set_button_state(self.reset, "", !self.state.can_reset());
        tree.set_button_state(self.send, "", !self.state.can_send());
        for (index, &id) in self.rows.iter().enumerate() {
            set_visible(tree, id, index < count);
            if index >= count {
                flag(tree, id, "data-current", false);
            }
        }
        if let Some((index, text)) = self.state.active_reply() {
            let mut chunks = text.split("\n\n");
            for &id in &self.replies[index] {
                let paragraph = chunks.next().unwrap_or_default();
                tree.set_text(id, paragraph);
                set_visible(tree, id, !paragraph.is_empty());
            }
        }
    }
}

fn handle(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut parts) = tree.binding::<Parts>(root).cloned() else {
        return false;
    };
    match event {
        ViewEvent::Activate(id) if id == parts.reset && parts.state.reset() => {
            parts.controller.model.borrow_mut().reset();
            parts.clear(tree);
        }
        ViewEvent::Activate(id) if id == parts.send && parts.state.send() => {
            let row = parts.rows[parts.state.visible_count() - 1];
            parts.active = motion::Active::start(tree, row, parts.picker);
        }
        ViewEvent::Tick if parts.state.busy() => {
            let Some(timer) = tree.binding::<DelayedTick>(root) else {
                return false;
            };
            let elapsed = timer.elapsed().as_millis().min(u32::MAX as u128) as u32;
            parts.state.tick(elapsed);
            if let Some(frame) = &mut parts.active {
                if !frame.tick(tree, elapsed) {
                    parts.active = None;
                }
            }
        }
        _ => return false,
    }
    if let Some(ms) = parts.state.next_tick_ms() {
        let ms = if parts.active.is_some() {
            ms.min(recipe::FRAME_MS)
        } else {
            ms
        };
        DelayedTick::request(tree, root, Duration::from_millis(ms.into()));
    }
    parts.project(tree);
    parts.controller.wake.request();
    tree.set_binding(root, parts);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{view_input::ViewInput, Mikui};

    fn assert_text(tree: &AppTree, id: NodeId, expected: &str) {
        let NodeKind::Text(text) = &tree.get(id).unwrap().kind else {
            panic!("expected text");
        };
        assert_eq!(text.content, expected);
    }

    #[test]
    fn seeded_turns_survive_reset_and_motion_never_advances_the_transport_early() {
        use mikui_style::element::PaintMotion;
        let mut app = Mikui::new().child(
            MessageScroller::new("Previous context", "")
                .scripted_chat("Reset", "Done", false, 35)
                .initial_exchanges(1)
                .previous_context("Peek", 64, 128, 64)
                .exchange("seed", "Seed", "Initial")
                .exchange("next", "Continue", "Done"),
        );
        let tree = app.tree_mut();
        let root = tree
            .nodes()
            .find(|node| tree.binding::<Parts>(node.id).is_some())
            .unwrap()
            .id;
        let parts = tree.binding::<Parts>(root).unwrap().clone();
        let text = parts.prompt.as_ref().unwrap().text;
        assert_eq!(visible(tree, root), Some(2));
        assert_text(tree, text, "Continue");
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Activate(parts.send),
            320.
        ));
        let child = tree.get(parts.rows[0]).unwrap().children[0];
        let tick = |tree: &mut AppTree, ms| {
            let timer = DelayedTick::take(tree, root).unwrap();
            timer.record_elapsed(Duration::from_millis(ms));
            assert!(ViewInput::dispatch(tree, root, ViewEvent::Tick, 320.));
        };
        tick(tree, 50);
        let frame = tree.presentation::<PaintMotion>(child).unwrap();
        assert!(frame.y > 0. && frame.opacity > 0. && frame.opacity < 1.);
        tick(tree, 949);
        assert_eq!(visible(tree, root), Some(3));
        assert_eq!(
            tree.presentation::<PaintMotion>(child),
            Some(&PaintMotion::default())
        );
        tick(tree, 36);
        assert_eq!(visible(tree, root), Some(4));
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Activate(parts.reset),
            320.
        ));
        assert_eq!(visible(tree, root), Some(2));
        assert_text(tree, text, "Continue");
    }

    #[test]
    fn chat_consumes_one_shot_ticks_and_preserves_completed_paragraphs() {
        let mut app = Mikui::new().child(
            MessageScroller::new("Test", "")
                .empty_state("Start", "")
                .scripted_chat("Restart", "Done", true, 20)
                .exchange("question", "Go", "First sentence.\n\nSecond paragraph.")
                .exchange("more", "Continue", "Last."),
        );
        let tree = app.tree_mut();
        let root = tree
            .nodes()
            .find(|node| tree.binding::<Parts>(node.id).is_some())
            .unwrap()
            .id;
        let p = tree.binding::<Parts>(root).unwrap().clone();
        let act =
            |tree: &mut AppTree, id| ViewInput::dispatch(tree, root, ViewEvent::Activate(id), 320.);
        let tick = |tree: &mut AppTree, elapsed| {
            let ticket = DelayedTick::take(tree, root).unwrap();
            assert!(DelayedTick::take(tree, root).is_none());
            ticket.record_elapsed(Duration::from_millis(elapsed));
            assert!(ViewInput::dispatch(tree, root, ViewEvent::Tick, 320.));
            ticket
        };
        let busy = |tree: &AppTree| {
            tree.presentation::<ElementAttributes>(p.content)
                .unwrap()
                .0
                .iter()
                .any(|(k, v)| *k == "aria-busy" && v == "true")
        };
        assert!(!act(tree, p.reset));
        assert!(act(tree, p.send));
        assert!(!act(tree, p.send));
        assert!(!act(tree, p.reset));
        assert!(busy(tree));
        assert_eq!(visible(tree, root), Some(1));
        assert_text(tree, p.prompt.as_ref().unwrap().text, "Continue");
        let first = tick(tree, 1020);
        assert!(!first.current(tree, root));
        assert_eq!(visible(tree, root), Some(2));
        let [a, b] = p.replies[0][..] else {
            panic!("expected two paragraphs")
        };
        assert_text(tree, a, "First ");
        assert!(tree.get(b).unwrap().resolved.hidden);
        tick(tree, 60);
        assert!(!busy(tree));
        assert!(!tree.get(b).unwrap().resolved.hidden);
        assert_text(tree, a, "First sentence.");
        assert_text(tree, b, "Second paragraph.");
        assert!(act(tree, p.send));
        tick(tree, 2000);
        assert_eq!(visible(tree, root), Some(4));
        assert!(DelayedTick::take(tree, root).is_none());
        assert!(!act(tree, p.send));
        assert_text(tree, a, "First sentence.");
        assert_text(tree, p.replies[1][0], "Last.");
        assert_text(tree, p.prompt.as_ref().unwrap().text, "Done");
        assert!(act(tree, p.reset));
        assert_eq!(visible(tree, root), Some(0));
        assert_text(tree, p.prompt.as_ref().unwrap().text, "Go");
        assert_text(tree, a, "");
        assert!(tree.get(p.viewport).unwrap().resolved.hidden);
        assert!(act(tree, p.send));
        tick(tree, 1000);
        assert_text(tree, a, "");
        assert_text(tree, b, "");
    }
}
