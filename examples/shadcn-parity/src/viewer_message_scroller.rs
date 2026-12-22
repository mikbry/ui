//! Shared compositions for the pinned Message Scroller examples.

use mikui_core::components::{
    Bubble, BubbleVariant, Marker, MarkerVariant, Message, MessageAlign, MessageScroller, View,
};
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

fn anchoring() -> MessageScroller {
    let turns = [
        (
            "anchor-1-user",
            true,
            "Can you show me how anchoring behaves when a new prompt starts the turn?",
        ),
        (
            "anchor-1-assistant",
            false,
            "Append the user prompt first, then append the assistant response. With User selected, the prompt settles near the top and the assistant response fills in below it.",
        ),
        (
            "anchor-2-user",
            true,
            "What changes when assistant messages are the anchor?",
        ),
        (
            "anchor-2-assistant",
            false,
            "Now each assistant response is the item `MessageScroller` keeps in view. This is useful when the reply is the moment you want readers to land on after each turn.",
        ),
        (
            "anchor-3-user",
            true,
            "Can I switch roles and keep adding turns?",
        ),
        (
            "anchor-3-assistant",
            false,
            "Yes. The next appended message with the selected role becomes the anchor, so you can compare user and assistant anchoring without resetting the demo.",
        ),
    ];
    let mut scroller = MessageScroller::new(
        "Anchoring Turns",
        "Choose which role settles near the top edge.",
    )
    .anchoring()
    .empty_state(
        "No anchored messages yet",
        "Send the first message to see the selected role anchor.",
    )
    .hint("Toggle the anchor role, then send messages to compare where turns settle.");
    for (id, user, text) in turns {
        scroller = scroller.turn(id, user, message(text, user));
    }
    scroller
}

fn group_chat() -> MessageScroller {
    let grace = "ping @rocky";
    let joined = "Rocky has joined the chat";
    MessageScroller::new(
        "Group Chat",
        "A group chat with several participants and an assistant. The Marker is marked as a turn.",
    )
    .sequence(3, "Add Rocky", "Send Message as Rocky")
    .sequence_hints(
        "This will create a marker and make it the anchor",
        "Now send Rocky's reply into the conversation",
    )
    .item(
        "group-1",
        message("@mary, the astrophage line keeps matching Venus energy output. Can you check my math?", true),
    )
    .item(
        "group-2",
        Message::new().inline().header("Mary (Agent)").child(
            Bubble::message("Yes. Confirmed. The curve points to a microorganism harvesting stellar energy and breeding near carbon dioxide. If @rocky agrees, this is the clue we need.")
                .variant(BubbleVariant::Ghost),
        ),
    )
    .anchor("group-3", grace, message(grace, true))
    .anchor("group-4", joined, Marker::new(joined).inline().variant(MarkerVariant::Separator))
    .item(
        "group-5",
        Message::new().inline().header("Rocky").child(
            Bubble::message("Amaze. Astrophage eats light, makes heat, goes to carbon dioxide. Rocky has fuel model. Grace is smart.")
                .variant(BubbleVariant::Tinted),
        ),
    )
    .hint("When a user joins, a marker is created. scrollAnchor on the marker marks it as the next turn")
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

fn opening_position() -> MessageScroller {
    let first = "This is the first message the user sent in the conversation.";
    let last = "This is the last message the user sent in the conversation.";
    MessageScroller::new("Opening Position", "Choose where a saved transcript opens.")
        .position(Position::End)
        .position_tabs(Position::LastAnchor)
        .anchor("open-1", first, message(first, true))
        .item(
            "open-2",
            message("Workspace creation rose 8%, but first invite completion only rose 2%.", false),
        )
        .anchor("open-3", last, message(last, true))
        .item(
            "open-4",
            message(
                "Start with the invite step. Teams are creating workspaces but waiting to add collaborators.\n\nRecommended follow-up:\n\n1. Compare invite drop-off by account size.\n2. Check whether users who skip invites still return within 24 hours.\n3. Review the empty-state copy on the first project screen.\n4. Segment activation by template, since template users may not need invites right away.\n\nIf that pattern holds, the next experiment should make collaboration useful earlier instead of prompting for invites harder.",
                false,
            ),
        )
        .hint("Toggle the defaultScrollPosition to see where the transcript starts when you open the thread")
}

fn load_history() -> MessageScroller {
    let mut scroller = MessageScroller::new("Load History", "Prepended messages keep your place.")
        .history(5)
        .history_hint("Restore earlier messages while keeping your place.")
        .history_notice("History loaded", "Scroll up to see earlier messages.")
        .hint("Click Load History to load the entire conversation");
    let messages = [
        "Can you summarize the incident channel?",
        "The first alert was a delayed export job. It started backing up around 09:42 UTC and triggered the warning once the retry queue crossed the threshold.\n\nNo customer-facing checkout paths were affected, but exports for larger workspaces were running about 12 minutes behind.",
        "Was checkout affected?",
        "No checkout errors were reported. Payment authorization, order creation, and confirmation emails stayed inside their normal latency bands.\n\nThe only elevated metric was export queue depth, which maps to analytics downloads instead of checkout.",
        "What changed in the last deploy?",
        "Only the export queue worker changed. The deploy moved large CSV jobs onto the shared retry policy, which made each failed attempt hold a worker slot longer than before.\n\nThe app deploy did not include checkout, pricing, or billing API changes.",
        "Do we need to roll back?",
        "Not yet. Queue depth is recovering after we reduced retry concurrency, and the oldest pending job is now under five minutes old.\n\nKeep rollback ready if the queue starts climbing again, but the current trend points toward recovery.",
        "Keep watching for customer-visible issues.",
        "I will watch the queue and support tags for another 15 minutes. I am tracking export failures, delayed download requests, and any support thread that mentions missing reports.\n\nIf those stay quiet through the next batch window, we can close this as an internal degradation.",
    ];
    for (index, text) in messages.into_iter().enumerate() {
        let user = index % 2 == 0;
        let role = if user { "user" } else { "assistant" };
        scroller = scroller.item(format!("{role}-{}", index + 1), message(text, user));
    }
    scroller.end_marker("End of Conversation")
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-message-scroller-rows.json"))
        .sample("anchoring", anchoring())
        .sample("group-chat", group_chat())
        .sample("opening-position", opening_position())
        .sample("load-history", load_history())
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
                !tree.is_hidden_at_viewport(node.id, 840.)
                    && tree
                        .presentation::<ElementAttributes>(node.id)
                        .is_some_and(|attrs| {
                            attrs
                                .0
                                .iter()
                                .any(|(key, value)| *key == "data-slot" && value == slot)
                        })
            })
            .count()
    };
    assert_eq!(count("message-scroller-viewport"), 6);
    assert_eq!(count("message"), 40);
}
