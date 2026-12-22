//! Shared compositions for the pinned Message Scroller examples.

use mikui_core::components::{Bubble, BubbleVariant, Message, MessageAlign, MessageScroller, View};
use mikui_core::headless::message_scroller::Position;

use super::viewer_rows::Rows;

fn message(text: &str, user: bool) -> Message {
    let (align, variant) = if user {
        (MessageAlign::End, BubbleVariant::Muted)
    } else {
        (MessageAlign::Start, BubbleVariant::Ghost)
    };
    Message::new()
        .inline()
        .align(align)
        .child(Bubble::message(text).variant(variant))
}

fn transcript(mut scroller: MessageScroller, turns: &[(&str, &str, &str)]) -> MessageScroller {
    for &(id, question, reply) in turns {
        scroller = scroller
            .anchor(id, question, message(question, true))
            .item(format!("{id}-reply"), message(reply, false));
    }
    scroller
}

fn commands() -> MessageScroller {
    transcript(
        MessageScroller::new("Commands", "Drive the transcript from outside.")
            .position(Position::End)
            .commands()
            .hint("Use the controls to jump to any message in the conversation."),
        &[
            (
                "command-activation",
                "We're seeing activation dip after workspace creation. Can you help me find the likely step?",
                "The sharpest drop is between creating the workspace and inviting the first teammate.\n\nWorkspace creation is still healthy, but the invite step is where users pause. That suggests the product is asking for collaboration before the user has enough confidence in the workspace.",
            ),
            (
                "command-compare",
                "What should I compare before we change the onboarding flow?",
                "Compare three cohorts:\n\n1. Users who choose a template before inviting teammates.\n2. Users who start from a blank workspace.\n3. Users who skip invites and return within 24 hours.\n\nIf template users invite faster, the fix is probably better first-run guidance rather than a louder invite prompt.",
            ),
            (
                "command-experiment",
                "Can you turn that into an experiment?",
                "Yes. Create a variant that shows a short checklist after workspace creation:\n\n- Pick a template.\n- Add one project detail.\n- Invite a teammate when the workspace has context.\n\nMeasure first invite completion, 24-hour return rate, and whether teams create a second project.",
            ),
            (
                "command-risk",
                "What's the risk if we delay the invite prompt?",
                "The main risk is reducing team creation for accounts that already know who they want to invite.\n\nTo protect that path, keep the invite action visible in the header and only change the primary empty-state guidance. That gives confident teams a direct route without forcing uncertain users through the invite step too early.",
            ),
        ],
    )
}

fn visibility() -> MessageScroller {
    transcript(
        MessageScroller::new("Transcript Outline", "Track the current anchored turn.")
            .position(Position::End)
            .scroll_margin(12.)
            .outline()
            .hint("Open the outline to jump between anchored turns as you read."),
        &[
            (
                "vis-brief",
                "Review the incident handoff and tell me what to read first.",
                "Start with the summary and the impact section. The regression affected the upload queue, but the recovery path completed for every queued job.",
            ),
            (
                "vis-impact",
                "What was the customer impact?",
                "Impact was limited to delayed processing.\n\nNo records were dropped, and the reconciliation worker confirmed each retry batch. Support saw confusion from two customers, but there were no checkout or billing errors.",
            ),
            (
                "vis-actions",
                "What actions are open?",
                "Keep the retry window enabled until the next deploy, then add a queue-depth alert as the long-term fix.\n\nThe alert should fire on sustained queue growth, not a single short spike.",
            ),
            (
                "vis-checklist",
                "Give me the follow-up checklist.",
                "After that, compare the queue recovery graph with the deploy timeline so the handoff shows exactly when processing returned to baseline. That makes it easier for support and engineering to answer the same customer questions without re-reading the whole incident thread.\n\nI would also add a short owner note beside each follow-up item. The checklist is small, but ownership keeps the retry-window decision, alert tuning, and support macro from drifting into separate follow-up conversations.\n\nKeep the retry window enabled until the next deploy, then add a queue-depth alert as the long-term fix.\n\nThe alert should fire on sustained queue growth, not a single short spike.",
            ),
        ],
    )
}

fn scrollable() -> MessageScroller {
    let mut scroller = MessageScroller::new(
        "Scroll Status",
        "Where the reader can go scroll to based on current scroll position.",
    )
    .position(Position::Start)
    .scroll_status(|up, down| match (up, down) {
        (true, true) => "You can scroll both ways.",
        (false, true) => "You are at the top. You can only scroll down.",
        (true, false) => "You are at the bottom. You can only scroll up.",
        (false, false) => "All messages fit in the viewport.",
    })
    .hint("Scroll the transcript to see the footer update.");
    for index in 1..=12 {
        let id = format!("scrollable-{index}");
        if index % 2 == 1 {
            let question = format!("Review scroll checkpoint {index}.");
            let item = message(&question, true);
            scroller = scroller.anchor(id, question, item);
        } else {
            let reply = format!(
                "Checkpoint {index} is synced. The scrollable hook updates as the viewport moves.\n\nWhen the reader is at the first message, the footer should only point them down. Once they move into the middle of the transcript, it should explain that both directions are available.\n\nAt the latest message, the footer should switch again and only point them back up."
            );
            scroller = scroller.item(id, message(&reply, false));
        }
    }
    scroller
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-message-scroller-rows.json"))
        .sample("commands", commands())
        .sample("visibility", visibility())
        .sample("scrollable", scrollable())
        .finish()
}

#[test]
fn shared_message_scroller_compositions_mount_all_turns() {
    use mikui_core::components::Mikui;
    use mikui_runtime::view_geometry::ElementAttributes;

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    let count = |slot| {
        tree.nodes()
            .filter(|node| {
                tree.presentation::<ElementAttributes>(node.id)
                    .is_some_and(|attrs| {
                        attrs
                            .0
                            .iter()
                            .any(|(key, value)| *key == "data-slot" && value == slot)
                    })
            })
            .count()
    };
    assert_eq!(count("message-scroller-viewport"), 3);
    assert_eq!(count("message"), 28);
}
