# ADR 0026 — Application state, views and async work

## Status

Accepted, 2026-12-24, by the maintainer. Proposed 2026-12-23 ([issue
#1330](https://github.com/mikbry/ui/issues/1330)). Completes [ADR
0022](0022-application-core.md).

## Context

[ADR 0022](0022-application-core.md) decides that a view is a function from
state to a tree, re-run and reconciled, and that the application owns the
shared state and the tasks. It does not say how state is reached, how it
changes, what survives a new run, or how async work and other threads take
part. An application can open a window today, but nothing carries its own data
to the screen after that.

What the code does today:

- **A component is built once.** `LowerToTree::lower_to_tree` turns a builder
  into nodes and consumes it. Nothing runs a view again.
- **Components keep their own state in the tree.** A press on a checkbox flips
  its `checked` property (`activate` in
  `crates/core/src/components/checkbox.rs`); `Collapsible` and `Tabs` add or
  remove the class `hidden`. Handlers are told afterwards and cannot refuse.
- **An action carries no value.** It is an `FnMut(&mut RuntimeCtx)`
  (`crates/runtime/src/actions.rs`). Components work around it: `Checkbox`
  registers one action per outcome, `Accordion` keeps a second copy of its open
  items inside its closures, `Collapsible::on_toggle` reports nothing, and
  `TextField` has no change handler for this reason.
- **Another thread can wake the loop.** `WakeHandle` and its mailbox, which
  keeps the latest value only, are in `crates/core/src/platform/wake.rs`. There
  is no task and no executor.
- **`State` is taken.** It is a marker trait that the headless components
  implement (`crates/core/src/state.rs`), and the prelude exports it.

## Decision

- A **state** is a value with one owner: the application or a component. It is
  reached through a handle that is passed on.
- A **view** is a function that runs again after a state it read has changed.
  Only what differs changes in the retained tree.
- A **resource** loads data for a view; a **task** does one piece of work. Both
  belong to an owner and stop with it.
- The engine underneath holds no Rust type, so every language gets the same
  rules.

The [four programs](#four-programs) are compiled and run on the test platform.
Of the real windows, the native ones run views (on macOS the AppKit window by
default); Web and Console do not yet. Names may still move while the rest is
implemented.

### State

| Owner | Created with | Freed when |
|---|---|---|
| the application | `app.state(value)` | the application ends |
| a component | `cx.state(\|\| value)` | the component leaves the screen; for a window's main view, when the window closes |

Resources and tasks follow the same rule.

- **`State<T>` is a small handle that is `Copy`,** so a handler captures it
  without a clone. It names its application, its slot and a generation. It
  cannot reach a state of another application, even in the same process or on
  the same page.
- **Sharing is passing.** Two windows share a document because both views were
  given the same handle. There is no lookup by type, nothing to register, and
  no state for the whole program: such a store would be shared by two
  applications in one process.
- **Reading:** `state.read(|value| …)` borrows; `state.get()` copies, for small
  values.
- **Changing:** `state.set(value)` and `state.update(|value| …)`. The change
  applies at once: the same handler reads the new value.
- **After the owner is gone,** the slot is freed and its generation moves on. A
  handle kept elsewhere then gets an error that says so. It never reaches a
  value that was put in the slot later. A view that outlives a state it read is
  marked when the state is freed: it runs again and meets the error, instead of
  showing the old value.
- **How an error arrives (proposed).** `get`, `read`, `set` and `update` return
  plain values, so an error ends the component, task or handler it happens in
  (see "Panics"). `try_get`, `try_read`, `try_set` and `try_update` return it,
  for a handle that may outlive its owner.
- **Inside `read` and `update`,** another state may be used, outside a view run,
  and a state may be read again inside its own `read`.
- **A state never leaves the interface thread.** `State<T>` is not `Send`, so
  moving it to a thread does not compile, and `T` needs neither `Send` nor
  `Sync`.

`State` becomes the name of the handle. The marker trait is renamed.

Errors have names, the same for states, resources, tasks and remote handles:

| Kind | Name | When |
|---|---|---|
| expected | closed | the owner is gone |
| expected | full | a limit of waiting changes is reached |
| expected | cancelled | the work was cancelled |
| expected | replaced | newer work took its place |
| a mistake | another application | a handle is used in an application that is not its own |
| a mistake | already borrowed | a state is used inside its own `update`, or changed inside its own `read` |
| a mistake | change during a view run | a view changes a state, or starts, reloads or cancels work, while it runs |

### Views

A view takes a `Cx` and returns a component:

```rust
fn counter(cx: Cx) -> impl Component { … }
```

- **When it runs again.** Reading a state during a run records that this view,
  or this keyed component, depends on it. A change marks them, and they run
  again at most once per frame, however many changes there were. Windows
  that did not read the state do not run.
- **A state is marked as changed when it is written.** Its value is never
  compared, so setting an equal value also causes a run. That run changes
  nothing in the tree.
- **`Cx` is `Copy` and has no lifetime.** Handlers may keep it to start tasks.
  `cx.state`, `cx.resource` and `cx.component` are for the run itself, and are an
  error at any other time.
- **A program without state needs no view function:**
  `mikui::run(Text::new("Hello World!"))` stays.

What survives a new run: the state of the component, its resources and tasks,
the identity of its nodes, and with it focus, scroll position, selection and
text being typed. "Not decided" names one exception, for older browsers.

A node's transform (rotation, scale, opacity) has two parts, which the tree
keeps apart:

- what a **component declares**, such as the dimming of a disabled label,
  follows the view from run to run. A component author writes it with
  `AppTree::declare_transform` or `declare_opacity`;
- what a **host animates**, with `set_rotation`, `set_scale` and
  `set_opacity`, survives a run. A view's build does not write it.

What is drawn, `Node::transform`, is the two combined: the rotations added, the
scales multiplied and the opacities multiplied. A host that reads a value to
write it back reads `animated_transform`.

A run makes the children of each node equal to the view's, with one exception: a
child that a renderer declares (`AppTree::set_added_by_renderer`), such as the
text field of a Combobox. It lives exactly as long as its owner. The other way,
to lower that field in the shared component, would change every renderer, the
snapshots and the Console.

**When work starts.** A run has four steps: build, compare, apply, start work.
What a run declares, that is states, resources, handlers and components, counts
only once the run is applied. A run that is thrown away starts nothing, cancels
nothing and changes no handler. After applying:

1. owners that left the screen are closed;
2. their work is cancelled;
3. new work starts.

`cx.spawn` during a run is an error that points to `cx.resource` (proposed),
because the run may be thrown away, and a later one would start the work again.

### Components and lists

A component used in a list gets its own place, by key:

```rust
rows.map(|project| cx.component(project.id, move |cx| project_row(cx, project)))
```

- **The place follows the key.** States, focus and tasks move with the row when
  the list is sorted, and are freed when the row goes. Without this, a row shows
  the state of the row that was at its position before.
- **Two equal keys under one parent are an error.**
- **Without a key,** a component is matched by its parent, its kind and its
  position.
- **Inside one component,** states and resources are matched by the order of the
  calls that declare them, as hooks are in React. The calls must not depend on a condition or
  a loop; when their order changes between two runs, the error names the
  component.

This is the keyed-rows helper that ADR 0022 announces for the view register.

### Who decides: the component or the application

Each component with state has two calls. The start value belongs to the
component afterwards; the decided value belongs to the application.

| Start value | Decided value | Handler receives |
|---|---|---|
| `default_open(true)` | `open(value)` | the new open state |
| `default_checked(true)` | `checked(value)` | the new checked state |
| `default_selected(0)` | `selected(value)` | the new selection |
| `default_value("…")` | `value(value)` | the new value |

- **A start value counts once,** when the component first appears. A later run
  does not reset it.
- **With a decided value, the component reports what the user asked for and
  shows what it is given.** If the application ignores the report, nothing
  changes on screen, for the component and for others that depend on it, such as
  the other items of a group.
- **Text during typing** belongs to the field, unless the application decides
  it. With a decided value, a report that is ignored puts the application's text
  back and keeps the selection where the text allows it.
- **A composition of an input method is never interrupted.**
  [One rule](#program-writes-during-a-composition) covers every write that
  arrives during one.
- **The text of a password field is protected.** It never appears in snapshots,
  traces, error messages or debugging tools. Snapshots contain it today
  ([#1337](https://github.com/mikbry/ui/issues/1337)).

Today `open(bool)`, `checked(bool)`, `selected(usize)` and `value(…)` give the
start value. Their meaning changes, so each component changes in one step, with
its `default_` call and a line in the changelog. A text field differs: its
constructor takes the start value and keeps it, and `value`, a getter today,
becomes the call for the decided value.

**This comes first:** an action must be able to carry a value. Until then no
handler can report one in general, and `TextField` cannot report at all.

### Program writes during a composition

A view, application code, automation and a reload write the text of a field the
same way while it composes, on single-line and multi-line fields:

- **The write is held,** not shown: text, caret and anchor, the last one wins,
  also when it equals the text on screen or the one from the start. Nothing on
  screen moves. Every other property applies at once. The field remembers its
  text, caret and anchor from the start, and no write changes them.
- **A composition that leaves the text as it was** (cancelled) shows the held
  text, with no report.
- **A composition that changes the text** (confirmed) sends one report, with
  what the user typed, and drops the held text, whoever wrote it. The user's
  text is reported first; then the handler or the next run decides, as a view
  that decides a value does for any change. Without a handler or a view that
  decides, the held write is lost.
- **A one-time code compares the normalised text** with the start. Text that
  reads as the start again is not a change, and the held write shows with no
  report. With projected slots, text that the pattern rejects counts as the
  start again.
- **A held write can be withdrawn,** and a writer can put back the one it
  replaced. A view run that does not decide the text removes only what a view
  held.
- **A program that must write at once ends the composition first,** by
  confirming or cancelling it. No other call ends it.
- **A tool's write is the user's edit** (`mikui_core::text_access`). The
  control's own filter and limits apply, and one changed text is reported
  once. During a composition it is held as a program's write is, but one that
  is then shown is reported. A later program write replaces it, unreported.
- **The user's edits still go to the field.** A field disabled or made read-only
  meanwhile takes them until the end, and a changed text is still reported. A
  field that is removed takes its composition, held text and report with it. A
  field that is already disabled or read-only opens no composition.
- **A host that keeps composing text outside the field** gives the composition
  the whole text and caret that the user sees, so that confirming commits
  exactly that, over whatever range the input method marked.
- **On the Web, the mount answers for every control.** A one-time code without
  projected slots and a Combobox compose in their element, not in the tree:
  `DomMount::is_composing`, `confirm_text_composition` and
  `cancel_text_composition` cover them too. A one-time code is completed by a
  composition that changes the text it started with into a full code, when the
  start was not one. A close ends the browser's composition with a `blur`; a
  close called again from a handler of it changes nothing.

### Async work and threads

**Resources.** A resource is data that loads by itself, for a screen that needs
it when it opens.

| Call | Starts |
|---|---|
| `app.resource(load)` | when the loop runs |
| `cx.resource(load)` | when its component is on screen |
| `cx.resource_for(key, load)` | the same, and again when the key changes |

- **The handle is there at once, and the load starts once,** after the run is
  applied. Later runs and moves by key do not start it again. The run that
  declares it, or gives it a new key, already reads it as loading, without a
  value or an error. Others see that once the run is applied.
- **The view reads** `loading()`, `value()` and `error()`, and runs again when one
  of them changes, as with a state. The last two copy what
  they return, as `get` does; `read(|value| …)` borrows (proposed). `reload()`
  starts a new request, and `cancel()` stops the running one.
- **A reload with the same key keeps the last value visible,** also when it
  fails.
- **A new key removes the old value and the old error at once.** A late result of
  an earlier request never shows, also when the key goes from A to B and back
  to A.
- **It ends with its owner.** A resource of the application goes on when one
  window closes.
- **It is for reading,** because its work may be cancelled or repeated. A write
  uses a task, which is never repeated by itself. A write that must outlive its
  window uses a task of the application; that one still stops when the
  application ends.

`load` returns a future with a `Result`, and runs as a task does. `reload` uses
the `load` of the last applied run.

**Tasks.** `cx.spawn(future)` runs a future on the interface thread. The future
may hold `State` handles and need not be `Send`.

- **The owner keeps the task.** Ignoring the returned `Task` is safe, and
  dropping it does not stop the work. The task stops when its owner goes, or
  earlier with `task.cancel()`. A cancelled task is not polled again and its
  result is not delivered. A poll that is running is not interrupted: a task that
  cancels or replaces itself goes on until it next yields, which an `await` on
  something already finished does not do. What it wrote stays.
- **A task may have a name,** as in `cx.spawn_named("save", future)`. A new task
  under the same name in the same owner replaces the running one.

**Work on other threads.** `spawn_blocking(|stop| …)` runs a closure on a worker
thread and is awaited. The closure and its result must be `Send`. A thread
cannot be killed: when nobody waits for the result any more, `stop` is set, and
the closure has to look at it.

**Changes from other threads.** `state.remote()` gives a handle that is `Send`
and `Clone`.

| Call | Delivery | For |
|---|---|---|
| `remote.update(\|value\| …)` | every change, in order for each sender | events, appended text |
| `remote.set(value)` | the latest value; it replaces one that is still waiting right before it | snapshots, progress |

- **Ordered changes are limited,** for each sender and for the whole application.
  `update` returns "full" when either limit is reached, so the producer learns
  that it should slow down. Every handle from `remote()` or from a clone is one
  sender.
- **Each sender has one place reserved for its latest value,** outside both
  limits. So a sender that only uses `set` never gets "full", also when the
  application's limit is reached: simple progress code cannot fail that way. An
  `update` behind a waiting value moves that value into the queue, and is
  accepted only if both fit within the limits.
- **When the owner is gone,** both return "closed".
- **`set` and `update` of one sender keep their order.** Only values that wait
  directly after one another are merged. An `update` keeps the value that was set
  before it, because it has to see that value.
- **A sender that waits for data asks `remote.is_closed()`** between two waits,
  so that it ends although nothing arrives.
- **No lock is held while application code runs,** and that includes dropping a
  value that was replaced.

**Fairness.** A task is polled once per wake, however often it was woken before.
The work of one turn is limited, and input, timers and drawing are served
between turns. A future that never yields still blocks the window; long work
belongs on a worker.

**Panics.**

| Where | What happens |
|---|---|
| in a task | the task ends and the panic is reported; the loop goes on |
| in a worker's closure | the task that awaits it receives an error |
| in a view or a handler | the component it belongs to ends and the panic is reported; the rest of the window goes on |
| in the browser | the application ends, because a panic cannot be caught there |

Code that a component runs during a comparison counts as the component's: its
hooks, and the equality and `remap_ids` of what it attaches.

**Runtimes.** No async runtime is required and `mikui-core` gains no
dependency. The executor uses the standard library and the existing wake. An
application with a runtime such as tokio starts its input and output there and
awaits the result in a task. A timer or socket of that runtime does not work
when it is polled directly on the interface thread.

**The browser.** Tasks run on the page's own loop. There is no
`spawn_blocking`, because the page has one thread and must not wait.

### Large data

A state may hold gigabytes, such as the weights of a model, by holding a
reference (`Arc<Model>`).

- mikui never copies, compares, prints or serialises a value.
- The last reference can be dropped on a worker thread, because freeing
  gigabytes on the interface thread can freeze a window.
- Loading runs on a worker, inside a resource or a task, with progress through
  `remote.set` and a stop.
- A fast stream, such as generated text, is appended with `remote.update` and
  shown at most once per frame.

### Other languages

Owners, change marks, keys, component places, resources and tasks live in an
engine that knows no Rust type. `State<T>` is a thin layer on it, and so is each
binding. The host's object stays the host's: it is kept by reference and never
converted.

| | C | C++ | Python |
|---|---|---|---|
| Value | a pointer and a function that frees it | an object | an object |
| Freed | once, when its owner goes | by its destructor | by reference counting |
| Other threads | send a change | the same | the same |
| Used after its owner is gone | an error code | an exception | an exception |

No exception crosses the C interface. No borrow of a value lasts across a
callback into the host language or an `await`.

The bindings can only run in a terminal today. Windows, states and tasks for
them come after the Rust version works in a real window.

### How differences are found

Two candidates. A trial on real components decides, behind an interface that
lets the other replace it.

- **Build and compare.** The view builds a spare tree, which is compared with
  the live one. It suits the bindings, which build trees step by step. A first
  measurement on the real tree took about 1 ms for 300 rows of 6 text cells, on
  an M4 Max in a release build. It covers building, comparing and one change,
  and neither layout nor drawing.
- **A thin description per component,** compared in place of the nodes, for
  components that keep handlers or state inside their nodes.

The two may be combined: the first in general, the second where it is needed.

What makes comparing hard in today's code:

- `Custom` nodes store action ids in their properties. A new run registers new
  actions, so the ids differ although nothing changed; in a spare tree they can
  also be equal by accident while the closures differ.
- `Collapsible` and `Tabs` keep state in classes, which look like input.
- An `Accordion` handler takes its value from a copy captured at build time, so
  a handler from a spare tree reports the wrong value.
- The Web renderer refuses some changes in place: the action ids of a mounted
  checkbox (`set_checkbox_props` in `crates/web/src/live_update.rs`), and moving
  children in a browser without `Element.moveBefore`. Removing and inserting
  them again would lose focus and end a composition. This limits both
  candidates.
- Dropping a replaced handler can run application code that enters the tree
  again, which is why `Retired` exists (`crates/runtime/src/tree.rs`).

**What the trial must show,** on Button, TextField, Checkbox, Collapsible,
Accordion, DropdownMenu and Table:

1. A run after which nothing differs leaves the tree's revision unchanged.
2. A component's own state, focus, selection, typed text and a running
   composition survive a run. Only a row that moves in a browser without
   `moveBefore` may lose focus and selection (point 3).
3. Rows that move keep their state, and a removed row frees its own. In a browser
   without `moveBefore`, a move that would interrupt a composition waits until
   it ends. Focus and selection may be lost there; that is measured and
   reported, and does not fail the trial.
4. The handler that fires is always the one of the last applied run, with the right
   value.
5. An ignored report changes nothing on screen.
6. 10,000 runs do not grow the action table, and each replaced handler is
   dropped once.
7. One changed cell in a table of 300 rows and 6 columns takes under 4 ms, on an
   M4 Max in a release build.
8. A run that is built and thrown away starts no work, keeps every live handler
   and leaves no memory behind.

The trial also compares the peak memory of the two candidates.

**What would make us change:**

- If build and compare fails one of these for a component, that component gets a
  description.
- If most components need one, descriptions become the general way.
- If neither passes, properties bound to a state replace the second run: a
  property takes a closure that runs again alone. The handles, owners, resources
  and tasks of this ADR stay; the section on views is then revised.

### Four programs

`crates/mikui/tests/adr_programs.rs` compiles these programs word for word and
runs their views on the test platform. Of the real windows, the native ones run
views; on Web and Console `mikui::run` and `Application::run` return an error for
a view.

A counter:

```rust
use mikui::prelude::*;

fn counter(cx: Cx) -> impl Component {
    let count = cx.state(|| 0);
    View::new()
        .child(Text::new(format!("{}", count.get())))
        .child(Button::new("Add").on_press(move || count.update(|n| *n += 1)))
}

fn main() -> Result<(), MikuiError> {
    mikui::run(counter)
}
```

A live table fed by a thread. The latest snapshot wins. The thread notices that
the application has ended within the time limit of one read:

```rust
// `read_quotes` waits for the next snapshot and
// returns `None` after the given time without one.
use mikui::prelude::*;
use std::time::Duration;

struct Quote {
    id: u64,
    symbol: String,
    price: f64,
}

fn quotes_table(cx: Cx, quotes: State<Vec<Quote>>) -> impl Component {
    quotes.read(|quotes| {
        // The records, their key, and a builder for one row with the row's
        // own `Cx`.
        Table::new().rows(cx, quotes, |quote| quote.id, |_row, quote| {
            TableRow::new()
                .cell(TableCell::text(quote.symbol.clone()))
                .cell(TableCell::text(format!("{:.2}", quote.price)))
        })
    })
}

fn main() -> Result<(), MikuiError> {
    let app = Application::new()?;
    let quotes = app.state(Vec::new());
    let feed = quotes.remote();
    std::thread::spawn(move || {
        while !feed.is_closed() {
            if let Some(snapshot) = read_quotes(Duration::from_millis(500)) {
                let _ = feed.set(snapshot); // fails only when closed
            }
        }
    });
    app.window(Window::new().title("Quotes").view(move |cx| quotes_table(cx, quotes)))
        .run()
}
```

Two windows on one document. Both follow an edit; the zoom is made in the
preview's main view, so it belongs to that window alone:

```rust
use mikui::prelude::*;

struct Document {
    title: String,
    text: String,
}

fn editor(document: State<Document>) -> impl Component {
    TextField::new("")
        .accessible_name("Text")
        .value(document.read(|document| document.text.clone()))
        .on_change(move |text| document.update(|document| document.text = text))
}

fn preview(cx: Cx, document: State<Document>) -> impl Component {
    let zoom = cx.state(|| 100);
    View::new()
        .child(Text::new(document.read(|document| {
            format!("{} at {} %: {}", document.title, zoom.get(), document.text)
        })))
        .child(Button::new("Larger").on_press(move || zoom.update(|zoom| *zoom += 10)))
}

fn main() -> Result<(), MikuiError> {
    let app = Application::new()?;
    let document = app.state(Document {
        title: "Notes".into(),
        text: String::new(),
    });
    app.window(Window::new().title("Editor").view(move |_cx| editor(document)))
        .window(Window::new().title("Preview").view(move |cx| preview(cx, document)))
        .run()
}
```

An async request that starts when the screen opens, with loading, an error, and
a newer request that replaces the older. Closing the window stops it:

```rust
// `fetch_user(id, stop)` blocks and returns
// `Result<String, String>`.
use mikui::prelude::*;

fn user(cx: Cx) -> impl Component {
    let id = cx.state(|| 1);
    // Loads once this run is applied, and again for another id, which cancels
    // the older request.
    let name = cx.resource_for(id.get(), |id| async move {
        match spawn_blocking(move |stop| fetch_user(id, stop)).await {
            Ok(answer) => answer,
            Err(panic) => Err(format!("the request panicked: {panic}")),
        }
    });
    let status = if name.loading() {
        "Loading".to_string()
    } else {
        name.error()
            .map(|error| format!("Error: {error}"))
            .unwrap_or_default()
    };
    View::new()
        // Stays during a reload, also when it fails.
        .child(Text::new(name.value().unwrap_or_default()))
        .child(Text::new(status))
        .child(Button::new("User 1").on_press(move || id.set(1)))
        .child(Button::new("User 2").on_press(move || id.set(2)))
        .child(Button::new("Reload").on_press(move || name.reload()))
}

fn main() -> Result<(), MikuiError> {
    mikui::run(user)
}
```

### What this changes in ADR 0022

No sentence of ADR 0022 is withdrawn. Three are completed:

| ADR 0022 says | This ADR adds |
|---|---|
| Views are "a function from state to a tree, re-run and reconciled" | the function takes a `Cx`; when it runs again; what survives |
| The application "owns the shared state; […] tasks and wake" | a component also owns states, resources and tasks |
| "A single-window program may use the one-line form `mikui::run(view)`" | `view` may also be a view function |

`Window` gains `view(…)` beside `child(…)`.

### Not decided

- **How `mikui::run` takes both a component and a view function** is decided:
  one trait with a marker type. A closure that uses its argument names its type,
  `|cx: Cx|`.
- **The spelling of table rows** is decided: `Table::rows(cx, records, key, row)`.
- **Moving rows on the Web.** `Element.moveBefore` is preferred. Without it, a
  fallback removes and inserts the row, never during a composition, and reports
  focus and selection it could not restore. The trial shows how much is lost.
- **The limits of waiting changes** and of work per turn. Measurements settle
  them. One value per sender can wait outside the limits, so an application that
  makes a sender for each value has to bound their number itself.
- **What survives when the application's code changes during development:**
  states, keys, handlers and tasks. This is settled separately. This ADR makes no
  promise about it, in either direction.
- **Long texts and conversations.** They need layout of the visible part only,
  with rows of different heights. The windowed lists have rows of one fixed
  height and use the index as key
  ([windowed collections](../windowed-collections.md)). This needs its own
  design.
- **Not in the first version:** `window.state`, which can be added without
  breaking anything; waiting for a resource with `ready().await` and
  `reload_and_wait().await`, and a cache across its keys; finding a shared state
  from far away, such as `cx.get::<Theme>()`;
  skipping unchanged parts of a view; undo and saving; several windows on real
  platforms; bindings.

## Consequences

- An application gets one way to hold data, one way to change it and one way to
  run work beside the interface, on all three renderers.
- Wrong use is found early where Rust allows it: a state moved to a thread, or a
  value of the wrong type, does not compile. The rest is an error at run time:
  a state used after its owner is gone, a change during a view run, calls to
  `cx.state` in another order.
- Every component with state changes: one handler that receives the new value,
  and two calls in place of one. This breaks the public API, and so does the
  renaming of the `State` trait.
- A function deep in a view takes its handles as arguments. The list can become
  long; it also shows what the function depends on.
- Each run builds the view again. The cost grows with the size of the view, so
  long lists use windowed rows.
- Order of work: values in actions, then state, resources and tasks, then the
  trial, then views. Only views and the components' two calls wait for the trial.

## Alternatives considered

**Lookup by type.** A view asks for "the state of type `T`" and finds what an
ancestor or the application provided. Rejected: a missing one is found when the
window opens and not by the compiler, two values of one type need wrappers, and
a view's signature does not show what it depends on. It can return as a small
addition for values that are everywhere, such as a theme.

**Properties bound to a state, with no second run.** The tree is built once, and
a property takes a closure that runs again alone. Rejected for now: every
property that can change needs a second form, and conditions and lists need
helpers in place of `if` and `for`. It remains the way out if the trial fails.

**One application state changed by messages.** One value, one message type and
one update function. Rejected: a component could not keep its own state, and
each reusable part would have to be wired through the application's messages.

**Components that update themselves,** with an update function beside the one
that builds. Rejected as the general way: two code paths for each component
have to stay equal. A thin description keeps one.

**State behind a lock, shared by threads.** Rejected: the interface could wait
for a worker that holds the lock, and application code could deadlock. Threads
send changes instead.

**A required async runtime.** Rejected: it would add a dependency to every
application, does not fit the browser, and would conflict with an application
that already has one.
