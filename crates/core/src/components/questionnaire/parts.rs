//! Named elements for the active question and its sibling controls.
use super::{Form, Model, Options, QuestionnaireLayout as Layout};
use crate::components::{
    icon::glyph,
    overlay,
    view::set_visible,
    view_input::{InlineElement, Passive},
    Button, ButtonSize, Icon, IconLabel, LowerToTree, LoweringRegistry, Select, SelectOption,
    TextField,
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, Frameless, ViewGeometry},
    AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind, TextVariant,
};
use mikui_style::{element::Paragraph, questionnaire as style};
type Result<T> = std::result::Result<T, ClassParseError>;

pub(super) struct Parts {
    pub items: Vec<Question>,
    pub picker: Option<NodeId>,
    pub panel: Option<NodeId>,
    cancel: Option<NodeId>,
    status: Option<NodeId>,
    steps: Vec<NodeId>,
    progress: Option<NodeId>,
    pub previous: NodeId,
    pub next: NodeId,
    pub submit: NodeId,
    pub skip: Option<NodeId>,
    pub reset: Option<NodeId>,
    actions: NodeId,
}
pub(super) struct Question {
    pub group: NodeId,
    pub choices: Vec<OptionRow>,
    pub editor: Option<NodeId>,
    progress: Option<NodeId>,
    error: NodeId,
}
pub(super) struct OptionRow {
    pub row: NodeId,
    indicator: NodeId,
    mark: NodeId,
    badge: NodeId,
    key: NodeId,
}

impl Parts {
    pub fn interactive(&self) -> Vec<NodeId> {
        self.items
            .iter()
            .flat_map(|q| q.choices.iter().map(|c| c.row))
            .collect()
    }
    pub fn controls(&self) -> Vec<NodeId> {
        let mut ids = self.interactive();
        ids.extend([self.previous, self.next, self.submit]);
        ids.extend(self.cancel);
        ids.extend(self.skip);
        ids.extend(self.reset);
        for q in &self.items {
            ids.push(q.group);
            ids.extend(q.editor);
        }
        ids
    }
    pub fn outputs(&self) -> Vec<NodeId> {
        let mut ids = self.controls();
        ids.push(self.actions);
        ids.extend(self.steps.iter().copied());
        ids.extend(self.status);
        ids.extend(self.progress);
        for q in &self.items {
            ids.push(q.error);
            ids.extend(q.progress);
            for c in &q.choices {
                ids.extend([c.indicator, c.mark, c.badge, c.key]);
            }
        }
        ids
    }
}

fn attrs(tree: &mut AppTree, id: NodeId, slot: &str, mut values: Vec<(&'static str, String)>) {
    values.push(("data-slot", format!("questionnaire{slot}")));
    tree.set_presentation(id, ElementAttributes(values));
}
fn text(
    tree: &mut AppTree,
    parent: NodeId,
    value: &str,
    slot: &str,
    class: &str,
    rhythm: Paragraph,
) -> Result<NodeId> {
    let id = tree.push_text(parent, value, TextVariant::Body, class)?;
    tree.set_presentation(id, rhythm);
    tree.set_presentation(id, InlineElement::Span);
    attrs(tree, id, slot, vec![]);
    Ok(id)
}
fn button(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    label: &str,
    slot: &str,
    variant: ButtonVariant,
) -> Result<NodeId> {
    let id = Button::new(label)
        .variant(variant)
        .size(ButtonSize::Default)
        .on_press(|| {})
        .lower_to_tree(tree, parent, registry)?;
    attrs(tree, id, slot, vec![]);
    Ok(id)
}
fn name(root: NodeId, part: &str) -> String {
    format!("question-{}-{}-{part}", root.index(), root.generation())
}

fn question(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    item: &crate::headless::questionnaire::Item,
    card: bool,
) -> Result<Question> {
    let group = tree.push_view(parent, if card { style::CARD_BODY } else { style::FORM })?;
    let header = tree.push_view(group, style::HEADER)?;
    let caption = tree.push_view(
        header,
        if card {
            style::CARD_HEADER
        } else {
            style::CAPTION
        },
    )?;
    tree.set_presentation(
        caption,
        ViewGeometry {
            fill: true,
            ..Default::default()
        },
    );
    let title = text(
        tree,
        caption,
        &item.label,
        "-title",
        style::TITLE,
        style::HEADING,
    )?;
    attrs(tree, title, "-title", vec![("id", name(group, "title"))]);
    if let Some(copy) = &item.description {
        let d = text(
            tree,
            caption,
            copy,
            "-description",
            style::DESCRIPTION,
            style::BODY,
        )?;
        attrs(
            tree,
            d,
            "-description",
            vec![("id", name(group, "description"))],
        );
    }
    let progress = card
        .then(|| text(tree, header, "", "-progress", style::PROGRESS, style::META))
        .transpose()?;
    let list = tree.push_view(group, style::GROUP)?;
    attrs(tree, list, "-choices", vec![]);
    let mut choices = vec![];
    for choice in &item.choices {
        let row = tree.push_view(list, style::OPTION)?;
        tree.set_presentation(
            row,
            ViewGeometry {
                gap: Some(style::OPTION_GAP),
                padding: Some(style::OPTION_PADDING),
                padding_inline: Some(style::OPTION_PADDING_INLINE),
                min_height: Some(style::OPTION_MIN_HEIGHT),
                ..Default::default()
            },
        );
        let indicator = tree.push_view(row, style::INDICATOR)?;
        attrs(
            tree,
            indicator,
            "-choice-indicator",
            vec![("aria-hidden", "true".into())],
        );
        let mark = if item.multiple {
            tree.set_presentation(indicator, style::CHECK_INK);
            let check = Icon::from_document(glyph::check_document(), IconLabel::Decorative)
                .size(style::CHECK_SIZE)
                .fallback('✓')
                .lower_to_tree(tree, indicator, registry)?;
            attrs(tree, check, "-choice-indicator-check", vec![]);
            check
        } else {
            let dot = tree.push_view(indicator, style::MARK)?;
            tree.set_presentation(dot, style::DOT);
            dot
        };
        let labels = tree.push_view(row, style::CAPTION)?;
        tree.set_presentation(
            labels,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
        text(
            tree,
            labels,
            &choice.label,
            "-choice-label",
            style::LABEL,
            style::HEADING,
        )?;
        if let Some(description) = &choice.description {
            text(
                tree,
                labels,
                description,
                "-choice-description",
                style::DESCRIPTION,
                style::HEADING,
            )?;
        }
        let badge = tree.push_view(row, style::KEY)?;
        tree.set_presentation(badge, style::KEY_SURFACE);
        attrs(
            tree,
            badge,
            "-shortcut",
            vec![("aria-hidden", "true".into())],
        );
        let key = text(
            tree,
            badge,
            "",
            "-choice-shortcut",
            style::SHORTCUT,
            style::META,
        )?;
        choices.push(OptionRow {
            row,
            indicator,
            mark,
            badge,
            key,
        });
    }
    let editor = if let Some(value) = &item.input {
        let field = TextField::new(value)
            .class(style::EDITOR)
            .id(name(group, "answer"))
            .accessible_name(item.input_label.as_ref().unwrap_or(&item.label))
            .disabled(item.input_disabled)
            .placeholder(item.placeholder.as_deref().unwrap_or_default())
            .lower_to_tree(tree, list, registry)?;
        Some(field)
    } else {
        None
    };
    let error = text(tree, group, "", "-error", style::ERROR, style::BODY)?;
    attrs(
        tree,
        error,
        "-error",
        vec![("id", name(group, "error")), ("role", "alert".into())],
    );
    Ok(Question {
        group,
        choices,
        editor,
        progress,
        error,
    })
}

pub(super) fn lower(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    model: &Model,
    options: &Options,
) -> Result<(NodeId, Parts)> {
    let modal = options.layout == Layout::Dialog;
    let root = tree.push_view(
        parent,
        if modal {
            style::DIALOG_ROOT
        } else {
            style::FORM
        },
    )?;
    let result = lower_parts(tree, root, registry, model, options);
    if result.is_err() {
        tree.remove_node(root);
    }
    result.map(|parts| (root, parts))
}

fn lower_parts(
    tree: &mut AppTree,
    root: NodeId,
    registry: &LoweringRegistry,
    model: &Model,
    options: &Options,
) -> Result<Parts> {
    let layout = options.layout;
    let card = matches!(layout, Layout::Card | Layout::CompactProgress);
    let modal = layout == Layout::Dialog;
    let (trigger, panel) = if modal {
        let open = button(
            tree,
            root,
            registry,
            &options.trigger_label,
            "-trigger",
            ButtonVariant::Outline,
        )?;
        attrs(
            tree,
            open,
            "-trigger",
            vec![("aria-haspopup", "dialog".into())],
        );
        let panel = tree.push_view(root, style::DIALOG)?;
        tree.set_presentation(
            panel,
            ElementAttributes(vec![
                ("data-slot", "dialog-content".into()),
                ("role", "dialog".into()),
                ("tabindex", "-1".into()),
                ("aria-modal", "true".into()),
                ("aria-label", options.trigger_label.clone()),
            ]),
        );
        (Some(open), Some(panel))
    } else {
        tree.set_presentation(
            root,
            ViewGeometry {
                max_width: Some(style::MAX_WIDTH),
                fill: matches!(layout, Layout::ShortcutPicker | Layout::Checkpoints),
                full_width: true,
                ..Default::default()
            },
        );
        (None, None)
    };
    let top = if let Some(panel) = panel {
        let viewport = tree.push_scroll_area(panel, style::DIALOG_VIEWPORT)?;
        tree.set_presentation(viewport, Frameless);
        attrs(tree, viewport, "-viewport", vec![("tabindex", "-1".into())]);
        viewport
    } else {
        root
    };
    let mut picker = None;
    let mut status = None;
    if matches!(layout, Layout::ShortcutPicker | Layout::Checkpoints) {
        let line = tree.push_view(top, style::STATUS)?;
        let inline_spacer = tree.push_view(line, style::SPACER)?;
        tree.set_presentation(
            inline_spacer,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
        if layout == Layout::ShortcutPicker {
            let select = Select::native("Shortcut style")
                .item(SelectOption::new("none", "No shortcuts"))
                .item(SelectOption::new("letters", "Letters"))
                .item(SelectOption::new("numbers", "Numbers"))
                .selected(model.shortcuts_mode() as usize)
                .class(style::PICKER_WIDTH)
                .id(name(root, "shortcuts"))
                .lower_to_tree(tree, line, registry)?;
            picker = Some(select);
        } else {
            let label = text(tree, line, "", "-status", style::DESCRIPTION, style::BODY)?;
            attrs(tree, label, "-status", vec![("role", "status".into())]);
            status = Some(label);
        }
        let block_spacer = tree.push_view(top, style::SPACER)?;
        tree.set_presentation(
            block_spacer,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
    }
    let form = tree.push_view(top, if card { style::CARD } else { style::FORM })?;
    attrs(tree, form, "", vec![("role", "form".into())]);
    if card {
        tree.set_presentation(form, style::CARD_SURFACE);
    }
    let mut steps = vec![];
    let progress = if model.items().len() > 1 && !card {
        let wrap = tree.push_view(form, style::GROUP)?;
        if layout == Layout::Steps {
            let bars = tree.push_view(wrap, style::STEPS)?;
            tree.set_presentation(
                bars,
                ViewGeometry {
                    full_width: true,
                    gap: Some(style::STEP_GAP),
                    ..Default::default()
                },
            );
            for _ in model.items() {
                let id = tree.push_view(bars, style::STEP)?;
                tree.set_presentation(
                    id,
                    ViewGeometry {
                        height: Some(style::STEP_HEIGHT),
                        fill: true,
                        ..Default::default()
                    },
                );
                steps.push(id);
            }
        }
        Some(text(
            tree,
            wrap,
            "",
            "-progress",
            style::PROGRESS,
            style::META,
        )?)
    } else {
        None
    };
    let items = model
        .items()
        .iter()
        .map(|item| question(tree, form, registry, item, card))
        .collect::<Result<Vec<_>>>()?;
    let footer = if card || modal {
        let footer = tree.push_view(form, style::FOOTER)?;
        tree.set_presentation(footer, style::FOOTER_SURFACE);
        footer
    } else {
        form
    };
    let cancel = if modal {
        Some(button(
            tree,
            footer,
            registry,
            &options.cancel_label,
            "-cancel",
            ButtonVariant::Outline,
        )?)
    } else {
        None
    };
    let actions = tree.push_view(footer, style::ACTIONS)?;
    attrs(tree, actions, "-actions", vec![]);
    let previous = button(
        tree,
        actions,
        registry,
        "Previous",
        "-previous",
        ButtonVariant::Outline,
    )?;
    let spacer = tree.push_view(actions, style::SPACER)?;
    tree.set_presentation(
        spacer,
        ViewGeometry {
            fill: true,
            ..Default::default()
        },
    );
    let reset = options
        .reset_label
        .as_ref()
        .map(|s| button(tree, actions, registry, s, "-reset", ButtonVariant::Outline))
        .transpose()?;
    let skip = options
        .skip_action
        .then(|| {
            button(
                tree,
                actions,
                registry,
                "Skip",
                "-skip",
                ButtonVariant::Outline,
            )
        })
        .transpose()?;
    let next = button(
        tree,
        actions,
        registry,
        "Next",
        "-next",
        if options.secondary_next {
            ButtonVariant::Secondary
        } else {
            ButtonVariant::Primary
        },
    )?;
    let submit = button(
        tree,
        actions,
        registry,
        &options.submit_label,
        "-submit",
        ButtonVariant::Primary,
    )?;
    if let (Some(trigger), Some(panel), Some(cancel)) = (trigger, panel, cancel) {
        tree.set_binding(root, overlay::OnOpen(super::input::initialize));
        overlay::bind(
            tree,
            root,
            overlay::Binding {
                trigger,
                panel,
                close: vec![cancel],
                modal: true,
                outside: true,
                edge: overlay::Edge::Center,
                wide: None,
                snaps: vec![],
            },
            style::dialog(),
        );
    }
    tree.set_presentation(root, Passive);
    Ok(Parts {
        items,
        panel,
        cancel,
        actions,
        previous,
        skip,
        submit,
        next,
        reset,
        steps,
        progress,
        picker,
        status,
    })
}

impl Form {
    pub(super) fn project(&self, tree: &mut AppTree) {
        let m = &self.model;
        let parts = &self.parts;
        let layout = self.options.layout;
        let progress = m.progress();
        let label = match layout {
            Layout::Steps => format!("Checkpoint {} of {}", progress.current, progress.total),
            Layout::CompactProgress => format!("{} / {}", progress.current, progress.total),
            _ => progress.label().unwrap_or_default(),
        };
        for id in parts
            .progress
            .into_iter()
            .chain(parts.items.iter().filter_map(|q| q.progress))
        {
            tree.set_text(id, &label);
            tree.set_presentation(id, m.progress_semantics());
            attrs(
                tree,
                id,
                "-progress",
                vec![
                    ("role", "progressbar".into()),
                    ("aria-label", label.clone()),
                    ("aria-valuemin", "1".into()),
                    ("aria-valuemax", progress.total.to_string()),
                    ("aria-valuenow", progress.current.to_string()),
                ],
            );
        }
        for (i, &id) in parts.steps.iter().enumerate() {
            set_visible(tree, id, i < progress.total);
            tree.set_presentation(id, style::step(i < progress.current));
        }
        if let Some(id) = parts.status {
            let label = m
                .active()
                .and_then(|i| {
                    self.options
                        .checkpoints
                        .iter()
                        .find(|(k, _)| *k == m.items()[i].name)
                })
                .map_or("", |(_, v)| v);
            tree.set_text(id, &format!("Current checkpoint: {label}"));
        }
        for (i, q) in parts.items.iter().enumerate() {
            let active = m.active() == Some(i);
            let item = &m.items()[i];
            set_visible(tree, q.group, active);
            let error = m.error(i);
            let invalid = error.is_some();
            let mut descriptions = vec![];
            if item.description.is_some() {
                descriptions.push(name(q.group, "description"));
            }
            if invalid {
                descriptions.push(name(q.group, "error"));
            }
            let mut group = vec![
                ("role", "group".into()),
                ("tabindex", "-1".into()),
                ("aria-labelledby", name(q.group, "title")),
                ("aria-invalid", invalid.to_string()),
            ];
            if !descriptions.is_empty() {
                group.push(("aria-describedby", descriptions.join(" ")));
            }
            if active {
                group.push(("data-active", "".into()));
            } else {
                group.push(("inert", "".into()));
            }
            attrs(tree, q.group, "-item", group);
            if layout == Layout::Animated && active {
                tree.set_presentation(q.group, style::motion(self.elapsed));
            }
            set_visible(tree, q.error, invalid);
            tree.set_text(q.error, error.unwrap_or_default());
            for (j, c) in q.choices.iter().enumerate() {
                let checked = m.checked(i, j);
                let semantics = m.choice_semantics(i, j);
                let mut attributes = vec![
                    (
                        "role",
                        if item.multiple { "checkbox" } else { "radio" }.into(),
                    ),
                    ("aria-label", item.choices[j].label.clone()),
                    ("aria-checked", checked.to_string()),
                    ("aria-invalid", invalid.to_string()),
                    ("aria-disabled", semantics.disabled.to_string()),
                    ("tabindex", if m.tab_stop(i, j) { "0" } else { "-1" }.into()),
                ];
                if let Some(description) = &semantics.description {
                    attributes.push(("aria-description", description.clone()));
                }
                if checked {
                    attributes.push(("data-checked", "".into()));
                }
                tree.set_presentation(c.row, semantics);
                tree.set_presentation(c.row, style::choice(checked, invalid));
                tree.set_presentation(c.indicator, style::indicator(item.multiple, checked));
                set_visible(tree, c.mark, checked);
                let key = m.shortcut(i, j);
                set_visible(tree, c.badge, key.is_some());
                if let Some(key) = key {
                    tree.set_text(c.key, &key.to_string());
                    attributes.push(("aria-keyshortcuts", key.to_string()));
                }
                attrs(tree, c.row, "-choice", attributes);
            }
            if let Some(editor) = q.editor {
                tree.set_presentation(
                    editor,
                    ViewGeometry {
                        height: Some(style::action_height(self.width)),
                        full_width: true,
                        ..Default::default()
                    },
                );
                let value = m.input(i).unwrap_or_default();
                // While composing, the model still has the text from before.
                if !tree.is_composing(editor)
                    && matches!(tree.get(editor).map(|n|&n.kind),Some(NodeKind::TextField(field)) if field.value!=value)
                {
                    tree.set_text_field_value(editor, value, value.len(), None);
                }
                tree.set_text_field_invalid(editor, invalid);
                attrs(
                    tree,
                    editor,
                    "-input",
                    vec![
                        ("aria-invalid", invalid.to_string()),
                        (
                            "aria-label",
                            item.input_label.as_ref().unwrap_or(&item.label).clone(),
                        ),
                    ],
                );
            }
        }
        let nav = m.navigation();
        set_visible(tree, parts.previous, nav.previous);
        if let Some(id) = parts.skip {
            set_visible(tree, id, nav.skip);
        }
        set_visible(tree, parts.next, nav.next);
        tree.set_button_state(parts.next, "Next", nav.next_disabled);
        set_visible(tree, parts.submit, nav.submit);
        tree.set_button_state(
            parts.submit,
            &self.options.submit_label,
            nav.submit_disabled,
        );
        for id in [
            Some(parts.previous),
            Some(parts.next),
            Some(parts.submit),
            parts.reset,
            parts.skip,
        ]
        .into_iter()
        .flatten()
        {
            tree.set_presentation(
                id,
                ViewGeometry {
                    height: Some(style::action_height(self.width)),
                    ..Default::default()
                },
            );
        }
        tree.set_presentation(
            parts.actions,
            ViewGeometry {
                height: Some(style::action_height(self.width)),
                full_width: true,
                ..Default::default()
            },
        );
    }
}
