//! The two browser panes share these Questionnaire examples.
use super::{viewer_rows::Rows, viewer_toast::notify};
use mikui_core::components::{Questionnaire, QuestionnaireLayout, View};
use mikui_core::headless::questionnaire::{Choice, Item, Shortcuts, Status, Submission};

fn answer<'a>(submission: &'a Submission, name: &str) -> Option<&'a str> {
    submission.get(name)?.values.first().map(String::as_str)
}

fn answer_list(submission: &Submission, name: &str) -> String {
    match submission.get(name) {
        Some(answer) if !answer.values.is_empty() => answer.values.join(", "),
        _ => "None".to_owned(),
    }
}

fn notify_submission(title: &str, description: String) {
    notify(&format!("{title} · {description}"), false);
}

fn demo() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("direction")
            .label("What should the agent build next?")
            .description("Choose a direction or describe another task.")
            .required(true)
            .choice(
                Choice::new("tool-calls")
                    .label("Tool call timeline")
                    .description("Show what the agent ran and what came back."),
            )
            .choice(
                Choice::new("approvals")
                    .label("Approval checkpoints")
                    .description("Ask before sensitive or destructive actions."),
            )
            .choice(
                Choice::new("handoffs")
                    .label("Sub-agent handoffs")
                    .description("Make delegated work and results easier to follow."),
            )
            .input("")
            .input_label("Another agent feature")
            .placeholder("Describe another feature…"),
        Item::new("signals")
            .label("What should every progress update include?")
            .description("Select all that apply, or skip this question.")
            .multiple(true)
            .choice(Choice::new("progress").label("Progress"))
            .choice(Choice::new("decisions").label("Decisions"))
            .choice(Choice::new("risks").label("Risks"))
            .choice(Choice::new("next-step").label("Next step")),
        Item::new("timing")
            .label("When should work begin?")
            .description("Choose when the agent should begin the work.")
            .required(true)
            .choice(Choice::new("now").label("Start now"))
            .choice(Choice::new("next-cycle").label("Next development cycle"))
            .choice(Choice::new("backlog").label("Add it to the backlog")),
    ])
    .default_item("direction")
    .shortcuts(Shortcuts::Letters)
    .skip_action(true)
    .submit_label("Save plan")
    .on_submit(|submission, _| {
        notify_submission(
            "Agent plan saved",
            format!(
                "Direction: {} · Progress signals: {} · Timing: {}",
                answer(submission, "direction").unwrap_or("None"),
                answer_list(submission, "signals"),
                answer(submission, "timing").unwrap_or("None"),
            ),
        );
    })
}

fn multiple() -> Questionnaire {
    Questionnaire::new(vec![Item::new("context")
        .label("What context should the agent inspect?")
        .description("Select every source that may affect the implementation.")
        .required(true)
        .multiple(true)
        .choice(Choice::new("source").label("Relevant source files"))
        .choice(Choice::new("tests").label("Existing tests"))
        .choice(Choice::new("docs").label("Architecture documentation"))
        .choice(Choice::new("history").label("Recent commit history"))])
    .shortcuts(Shortcuts::Letters)
    .submit_label("Share context")
    .on_submit(|submission, _| {
        notify_submission(
            "Context selected",
            format!("Context: {}", answer_list(submission, "context"),),
        );
    })
}

fn freeform() -> Questionnaire {
    Questionnaire::new(vec![Item::new("approach")
        .label("How should the agent approach this refactor?")
        .description("Choose a strategy or write a more specific instruction.")
        .required(true)
        .choice(Choice::new("incremental").label("Make the smallest safe change"))
        .choice(Choice::new("module").label("Refactor one module at a time"))
        .choice(Choice::new("rewrite").label("Replace the implementation completely"))
        .input("")
        .input_label("Another refactoring approach")
        .placeholder("Describe another approach…")])
    .shortcuts(Shortcuts::Letters)
    .submit_label("Use this approach")
    .on_submit(|submission, _| {
        notify_submission(
            "Approach selected",
            format!(
                "Approach: {}",
                answer(submission, "approach").unwrap_or("None"),
            ),
        );
    })
}

fn skip() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("task")
            .label("What kind of change is this?")
            .description("Choose the category that best describes the work.")
            .required(true)
            .choice(Choice::new("feature").label("New feature"))
            .choice(Choice::new("fix").label("Bug fix"))
            .choice(Choice::new("refactor").label("Refactor")),
        Item::new("constraints")
            .label("Are there any implementation constraints?")
            .description("Answer if needed, or intentionally skip this question.")
            .choice(Choice::new("no-dependencies").label("Do not add dependencies"))
            .choice(Choice::new("no-migrations").label("Do not change the database"))
            .choice(Choice::new("preserve-api").label("Preserve the public API"))
            .input("")
            .input_label("Another implementation constraint")
            .placeholder("Describe another constraint…"),
        Item::new("review")
            .label("How should the work be reviewed?")
            .description("Choose the checks the agent should complete before handoff.")
            .required(true)
            .choice(Choice::new("tests").label("Run the test suite"))
            .choice(Choice::new("diff").label("Review the final diff"))
            .choice(Choice::new("both").label("Tests and diff review")),
    ])
    .default_item("task")
    .skip_action(true)
    .submit_label("Submit brief")
    .on_submit(|submission, _| {
        let constraints = match submission.get("constraints") {
            Some(answer) if matches!(answer.status, Status::Skipped) => "Skipped",
            _ => answer(submission, "constraints").unwrap_or("None"),
        };
        notify_submission(
            "Agent brief submitted",
            format!(
                "Task: {} · Constraints: {constraints} · Review: {}",
                answer(submission, "task").unwrap_or("None"),
                answer(submission, "review").unwrap_or("None"),
            ),
        );
    })
}

fn shortcuts() -> Questionnaire {
    Questionnaire::new(vec![Item::new("action")
        .label("What should the agent do next?")
        .description("Use the displayed shortcut or navigate with the keyboard.")
        .required(true)
        .choice(Choice::new("inspect").label("Inspect the implementation"))
        .choice(Choice::new("tests").label("Run the relevant tests"))
        .choice(Choice::new("patch").label("Prepare the patch"))])
    .shortcuts(Shortcuts::Letters)
    .layout(QuestionnaireLayout::ShortcutPicker)
    .submit_label("Confirm action")
    .on_submit(|submission, shortcuts| {
        let mode = match shortcuts {
            Shortcuts::None => "none",
            Shortcuts::Letters => "letters",
            Shortcuts::Numbers => "numbers",
        };
        notify_submission(
            "Next action selected",
            format!(
                "Action: {} · Shortcuts: {mode}",
                answer(submission, "action").unwrap_or("None"),
            ),
        );
    })
}

fn validation() -> Questionnaire {
    let item = std::rc::Rc::new(std::cell::RefCell::new(String::from("detail")));
    let current = item.clone();
    Questionnaire::new(vec![
        Item::new("detail")
            .label("How much detail should the answer include?")
            .description("Choose the response depth.")
            .required(true)
            .choice(Choice::new("summary").label("Concise summary"))
            .choice(Choice::new("complete").label("Complete answer")),
        Item::new("audience")
            .label("Who will read the answer?")
            .description("Public answers require complete context.")
            .required(true)
            .choice(Choice::new("team").label("My team"))
            .choice(Choice::new("public").label("Public audience")),
    ])
    .default_item("detail")
    .controlled_item(
        move || current.borrow().clone(),
        move |name| *item.borrow_mut() = name.to_owned(),
    )
    .layout(QuestionnaireLayout::CompactProgress)
    .submit_label("Validate answers")
    .validate(|submission| {
        (answer(submission, "audience") == Some("public")
            && answer(submission, "detail") == Some("summary"))
        .then(|| {
            (
                "detail".to_owned(),
                "Public answers need enough context. Choose a complete answer.".to_owned(),
            )
        })
    })
    .on_submit(|submission, _| {
        notify_submission(
            "Agent response configured",
            format!(
                "Detail: {} · Audience: {}",
                answer(submission, "detail").unwrap_or("None"),
                answer(submission, "audience").unwrap_or("None"),
            ),
        );
    })
}

fn controlled() -> Questionnaire {
    let item = std::rc::Rc::new(std::cell::RefCell::new(String::from("scope")));
    let current = item.clone();
    Questionnaire::new(vec![
        Item::new("scope")
            .label("What may the agent change?")
            .description("The host stores the active checkpoint while Questionnaire navigates.")
            .required(true)
            .choice(Choice::new("component").label("Only the target component"))
            .choice(Choice::new("tests").label("Component and related tests"))
            .choice(Choice::new("feature").label("The complete feature area")),
        Item::new("checks")
            .label("Which verification level should it use?")
            .required(true)
            .choice(Choice::new("targeted").label("Targeted tests"))
            .choice(Choice::new("package").label("Package tests and typecheck"))
            .choice(Choice::new("full").label("Full workspace verification")),
        Item::new("output")
            .label("What should the agent return when finished?")
            .required(true)
            .choice(Choice::new("summary").label("Concise summary"))
            .choice(Choice::new("diff").label("Summary with changed files"))
            .choice(Choice::new("handoff").label("Detailed implementation handoff")),
    ])
    .default_item("scope")
    .controlled_item(
        move || current.borrow().clone(),
        move |name| *item.borrow_mut() = name.to_owned(),
    )
    .layout(QuestionnaireLayout::Checkpoints)
    .checkpoints(&[
        ("scope", "Change scope"),
        ("checks", "Verification"),
        ("output", "Final output"),
    ])
    .submit_label("Save workflow")
    .on_submit(|submission, _| {
        notify_submission(
            "Agent workflow configured",
            format!(
                "Scope: {} · Verification: {} · Output: {}",
                answer(submission, "scope").unwrap_or("None"),
                answer(submission, "checks").unwrap_or("None"),
                answer(submission, "output").unwrap_or("None"),
            ),
        );
    })
}

fn resume() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("change")
            .label("What kind of migration is this?")
            .description("This answer was saved during the previous session.")
            .required(true)
            .choice(
                Choice::new("incremental")
                    .label("Incremental migration")
                    .default_checked(true),
            )
            .choice(Choice::new("cutover").label("Single cutover")),
        Item::new("verification")
            .label("How should the migration be verified?")
            .description("These checks were selected during the previous session.")
            .required(true)
            .multiple(true)
            .choice(
                Choice::new("tests")
                    .label("Run migration tests")
                    .default_checked(true),
            )
            .choice(
                Choice::new("typecheck")
                    .label("Run the typecheck")
                    .default_checked(true),
            )
            .choice(Choice::new("manual").label("Perform a manual smoke test")),
        Item::new("notes")
            .label("Anything else the agent should remember?")
            .description("This note was saved with the draft.")
            .input("Keep the existing public API stable.")
            .input_label("Saved migration note"),
    ])
    .default_item("verification")
    .reset_label("Reset changes")
    .on_reset(|| notify("Saved answers restored", false))
    .submit_label("Update draft")
    .on_submit(|submission, _| {
        notify_submission(
            "Draft updated",
            format!(
                "Migration: {} · Verification: {} · Notes: {}",
                answer(submission, "change").unwrap_or("None"),
                answer_list(submission, "verification"),
                answer(submission, "notes").unwrap_or("None"),
            ),
        );
    })
}

fn conditional() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("runtime")
            .label("Where should the agent run?")
            .description("Cloud runs add an environment question to this flow.")
            .required(true)
            .choice(
                Choice::new("local")
                    .label("Local workspace")
                    .default_checked(true),
            )
            .choice(Choice::new("cloud").label("Cloud workspace")),
        Item::new("environment")
            .label("Which cloud environment should it use?")
            .required(true)
            .enabled_if("runtime", "cloud")
            .choice(Choice::new("preview").label("Preview"))
            .choice(Choice::new("staging").label("Staging"))
            .choice(Choice::new("isolated").label("Isolated sandbox")),
        Item::new("approval")
            .label("When should the agent request approval?")
            .required(true)
            .choice(Choice::new("writes").label("Before writing files"))
            .choice(Choice::new("commands").label("Before running commands"))
            .choice(Choice::new("sensitive").label("Only for sensitive actions")),
    ])
    .default_item("runtime")
    .submit_label("Save execution plan")
    .on_submit(|submission, _| {
        notify_submission(
            "Execution plan saved",
            format!(
                "Runtime: {} · Environment: {} · Approval: {}",
                answer(submission, "runtime").unwrap_or("None"),
                answer(submission, "environment").unwrap_or("Not applicable"),
                answer(submission, "approval").unwrap_or("None"),
            ),
        );
    })
}

fn navigation_state() -> Questionnaire {
    let item = std::rc::Rc::new(std::cell::RefCell::new(String::from("permission")));
    let current = item.clone();
    Questionnaire::new(vec![
        Item::new("permission")
            .label("What may the agent modify?")
            .description("Next is intentionally disabled until an answer is selected.")
            .required(true)
            .choice(Choice::new("files").label("Project files"))
            .choice(Choice::new("tests").label("Project files and tests"))
            .choice(Choice::new("config").label("Files, tests, and configuration")),
        Item::new("verification")
            .label("What must pass before completion?")
            .required(true)
            .choice(Choice::new("tests").label("Tests"))
            .choice(Choice::new("types").label("Tests and types"))
            .choice(Choice::new("all").label("Tests, types, and visual QA")),
    ])
    .default_item("permission")
    .controlled_item(
        move || current.borrow().clone(),
        move |name| *item.borrow_mut() = name.to_owned(),
    )
    .require_answer_to_navigate(true)
    .secondary_next(true)
    .submit_label("Save permissions")
    .on_submit(|submission, _| {
        notify_submission(
            "Permissions saved",
            format!(
                "Permission: {} · Verification: {}",
                answer(submission, "permission").unwrap_or("None"),
                answer(submission, "verification").unwrap_or("None"),
            ),
        );
    })
}

fn progress() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("scope")
            .label("How large is the change?")
            .required(true)
            .choice(Choice::new("small").label("Small patch"))
            .choice(Choice::new("medium").label("Feature-sized change"))
            .choice(Choice::new("large").label("Cross-package change")),
        Item::new("strategy")
            .label("How should commits be organized?")
            .required(true)
            .choice(Choice::new("single").label("Single commit"))
            .choice(Choice::new("logical").label("Logical commits"))
            .choice(Choice::new("squash").label("Squash before review")),
        Item::new("tests")
            .label("Which tests should run?")
            .required(true)
            .choice(Choice::new("targeted").label("Targeted tests"))
            .choice(Choice::new("package").label("Package suite"))
            .choice(Choice::new("workspace").label("Full workspace")),
        Item::new("delivery")
            .label("How should the work be delivered?")
            .required(true)
            .choice(Choice::new("patch").label("Patch only"))
            .choice(Choice::new("commit").label("Committed locally"))
            .choice(Choice::new("branch").label("Push a review branch")),
    ])
    .default_item("scope")
    .layout(QuestionnaireLayout::Steps)
    .submit_label("Finish plan")
    .on_submit(|submission, _| {
        notify_submission(
            "Pull request plan ready",
            format!(
                "Scope: {} · Commits: {} · Tests: {} · Delivery: {}",
                answer(submission, "scope").unwrap_or("None"),
                answer(submission, "strategy").unwrap_or("None"),
                answer(submission, "tests").unwrap_or("None"),
                answer(submission, "delivery").unwrap_or("None"),
            ),
        );
    })
}

fn animated() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("task")
            .label("What should the agent do?")
            .description("Choose the task for this run.")
            .required(true)
            .choice(Choice::new("implement").label("Implement the requested change"))
            .choice(Choice::new("debug").label("Debug the current behavior"))
            .choice(Choice::new("review").label("Review the implementation")),
        Item::new("review")
            .label("How should the work be reviewed?")
            .description("Select the verification depth.")
            .required(true)
            .choice(Choice::new("targeted").label("Targeted checks"))
            .choice(Choice::new("complete").label("Complete test suite"))
            .choice(Choice::new("manual").label("Tests and manual QA")),
        Item::new("delivery")
            .label("How should the result be delivered?")
            .description("Choose the final handoff format.")
            .required(true)
            .choice(Choice::new("summary").label("Concise summary"))
            .choice(Choice::new("diff").label("Summary and changed files"))
            .choice(Choice::new("handoff").label("Detailed review handoff")),
    ])
    .default_item("task")
    .layout(QuestionnaireLayout::Animated)
    .submit_label("Save workflow")
    .on_submit(|submission, _| {
        notify_submission(
            "Agent workflow saved",
            format!(
                "Task: {} · Review: {} · Delivery: {}",
                answer(submission, "task").unwrap_or("None"),
                answer(submission, "review").unwrap_or("None"),
                answer(submission, "delivery").unwrap_or("None"),
            ),
        );
    })
}

fn card() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("task")
            .label("What should the agent work on?")
            .description("Choose the task that should be handled next.")
            .required(true)
            .choice(Choice::new("fix").label("Fix the failing tests"))
            .choice(Choice::new("refactor").label("Refactor the data layer"))
            .choice(Choice::new("docs").label("Update the integration guide")),
        Item::new("output")
            .label("What should the final handoff include?")
            .description("Pick the level of detail needed for review.")
            .required(true)
            .choice(Choice::new("summary").label("Summary only"))
            .choice(Choice::new("files").label("Summary and changed files"))
            .choice(Choice::new("review").label("Full review handoff")),
    ])
    .default_item("task")
    .layout(QuestionnaireLayout::Card)
    .shortcuts(Shortcuts::Numbers)
    .submit_label("Create task")
    .on_submit(|submission, _| {
        notify_submission(
            "Agent task created",
            format!(
                "Task: {} · Handoff: {}",
                answer(submission, "task").unwrap_or("None"),
                answer(submission, "output").unwrap_or("None"),
            ),
        );
    })
}

fn dialog() -> Questionnaire {
    Questionnaire::new(vec![
        Item::new("scope")
            .label("Which files are in scope?")
            .description("Choose how broadly the agent can update the workspace.")
            .required(true)
            .choice(Choice::new("component").label("Component only"))
            .choice(Choice::new("feature").label("Complete feature directory"))
            .choice(Choice::new("workspace").label("Any related workspace file")),
        Item::new("tests")
            .label("How much verification is needed?")
            .description("Choose the checks the agent should run before handoff.")
            .required(true)
            .choice(Choice::new("targeted").label("Targeted tests"))
            .choice(Choice::new("package").label("Package tests"))
            .choice(Choice::new("full").label("Full workspace verification")),
    ])
    .default_item("scope")
    .layout(QuestionnaireLayout::Dialog)
    .trigger_label("Open clarification")
    .cancel_label("Cancel")
    .submit_label("Send answer")
    .on_submit(|submission, _| {
        notify_submission(
            "Clarification sent",
            format!(
                "Scope: {} · Verification: {}",
                answer(submission, "scope").unwrap_or("None"),
                answer(submission, "tests").unwrap_or("None"),
            ),
        );
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-questionnaire-rows.json"))
        .sample("demo", demo())
        .sample("multiple", multiple())
        .sample("freeform", freeform())
        .sample("skip", skip())
        .sample("shortcuts", shortcuts())
        .sample("validation", validation())
        .sample("controlled", controlled())
        .sample("resume", resume())
        .sample("conditional", conditional())
        .sample("navigation-state", navigation_state())
        .sample("progress", progress())
        .sample("animated", animated())
        .sample("card", card())
        .sample("dialog", dialog())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    #[test]
    fn questionnaire_examples_lower_real_items_and_editors() {
        let app = Mikui::new().child(examples());
        let tree = app.tree();
        let rows = tree
            .nodes()
            .filter(|n| {
                tree.binding::<mikui_core::components::view_input::ViewResponse>(n.id)
                    .is_some()
            })
            .count();
        assert_eq!(rows, 14);
        assert_eq!(
            tree.nodes()
                .filter(|n| matches!(n.kind, mikui_runtime::NodeKind::TextField(_)))
                .count(),
            4
        );
    }
}
