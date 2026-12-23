# ADR 0026 — Application state, views and async work

## Status

Proposed, 2026-12-23 ([issue
#1330](https://github.com/mikbry/ui/issues/1330)). Completes [ADR
0022](0022-application-core.md). Awaiting the maintainer's approval; no code of
the view layer is merged before it.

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

- A **state** is a value with one owner: the application, a window or a
  component. It is reached through a handle that is passed on.
- A **view** is a function that runs again after a state it read has changed.
  Only what differs changes in the retained tree.
- A **task** belongs to an owner and stops with it.
- The engine underneath holds no Rust type, so every language gets the same
  rules.

All code in this ADR is target code. **None of it compiles yet**, and names may
still move while it is implemented.

### State

| Owner | Created with | Freed when |
|---|---|---|
| the application | `app.state(value)` | the application ends |
| a window | `window.state(value)` | the window closes |
| a component | `cx.state(\|\| value)` | the component leaves the screen |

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
- **Three uses are errors with a clear message:** changing any state while a view
  runs; using a state inside its own `update`; and changing a state inside its
  own `read`. Reading it again inside its own `read` is allowed, and so is any
  use of another state inside `read` or `update`, outside a view run.
- **A state never leaves the interface thread.** `State<T>` is not `Send`, so
  moving it to a thread does not compile, and `T` needs neither `Send` nor
  `Sync`.

`State` becomes the name of the handle. The marker trait is renamed.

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
  `cx.state` and `cx.component` are for the run itself, and are an error at any
  other time.
- **A program without state needs no view function:**
  `mikui::run(Text::new("Hello World!"))` stays.

What survives a new run: the state of the component, its tasks, the identity of
its nodes, and with it focus, scroll position, selection and text being typed.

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
- **Inside one component,** states are matched by the order of the calls to
  `cx.state`, as hooks are in React. The calls must not depend on a condition or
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
- **A composition of an input method is never interrupted.** A decided text that
  arrives during one is applied when it ends.

Today `open(bool)`, `checked(bool)`, `selected(usize)` and `value(…)` give the
start value. Their meaning changes, so each component changes in one step, with
its `default_` call and a line in the changelog. A text field differs: its
constructor takes the start value and keeps it, and `value`, a getter today,
becomes the call for the decided value.

**This comes first:** an action must be able to carry a value. Until then no
handler can report one in general, and `TextField` cannot report at all.

### Async work and threads

**Tasks.** `cx.spawn(future)` runs a future on the interface thread. The future
may hold `State` handles and need not be `Send`.

- **The owner keeps the task.** Ignoring the returned `Task` is safe, and
  dropping it does not stop the work. The task stops when its owner goes, or
  earlier with `task.cancel()`. A cancelled task is not polled again and its
  result is not delivered. A poll that is running is not interrupted: a task that
  cancels or replaces itself goes on until it next yields, which an `await` on
  something already finished does not do. What it wrote stays.
- **A task may have a name.** A new task under the same name in the same owner
  replaces the running one, so a newer request cancels the older.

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

- **Each sender has its own queue, and it is bounded.** Every handle from
  `remote()` or from a clone is one sender. `update` and `set` return an error when it is full or
  when the owner is gone. A `set` that replaces a waiting value needs no room, so
  a sender that only uses `set` never fills it. A producer learns
  that way that it should slow down or stop.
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
- Loading runs on a worker, with progress through `remote.set` and a stop.
- A fast stream, such as generated text, is appended with `remote.update` and
  shown at most once per frame.

### Other languages

Owners, change marks, keys, component places and tasks live in an engine that
knows no Rust type. `State<T>` is a thin layer on it, and so is each binding.
The host's object stays the host's: it is kept by reference and never
converted.

| | C | C++ | Python |
|---|---|---|---|
| Value | a pointer and a function that frees it | an object | an object |
| Freed | once, when its owner goes | by its destructor | by reference counting |
| Other threads | send a change | the same | the same |
| Used after its owner is gone | an error code | an exception | an exception |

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
   composition survive a run.
3. Rows that move keep their state, and a removed row frees its own. In a browser
   without `moveBefore`, states follow their key and no composition is
   interrupted: a move that would do so waits until the composition ends. Loss
   of focus and selection there is measured and reported, and does not fail the
   trial.
4. The handler that fires is always the one of the last run, with the right
   value.
5. An ignored report changes nothing on screen.
6. 10,000 runs do not grow the action table, and each replaced handler is
   dropped once.
7. One changed cell in a table of 300 rows and 6 columns takes under 4 ms, on an
   M4 Max in a release build.

**What would make us change:**

- If build and compare fails one of these for a component, that component gets a
  description.
- If most components need one, descriptions become the general way.
- If neither passes, properties bound to a state replace the second run: a
  property takes a closure that runs again alone. The handles, owners and tasks
  of this ADR stay as they are; the section on views is then revised.

### Four programs

Target code. These programs do not compile yet.

A counter:

```rust
// Target API, not compiled.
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
// Target API, not compiled. `read_quotes` waits for the next snapshot and
// returns `None` after the given time without one.
use mikui::prelude::*;
use std::time::Duration;

struct Quote {
    id: u64,
    symbol: String,
    price: f64,
}

fn quotes_table(quotes: State<Vec<Quote>>) -> impl Component {
    quotes.read(|quotes| {
        quotes.iter().fold(Table::new(), |table, quote| {
            table.row(
                TableRow::new()
                    .key(quote.id)
                    .cell(TableCell::text(quote.symbol.clone()))
                    .cell(TableCell::text(format!("{:.2}", quote.price))),
            )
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
                let _ = feed.set(snapshot);
            }
        }
    });
    app.window(Window::new().title("Quotes").view(move |_cx| quotes_table(quotes)))
        .run()
}
```

Two windows on one document. Both follow an edit; the zoom belongs to the
preview alone:

```rust
// Target API, not compiled.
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

An async request with loading, an error, and a newer request that replaces the
older. Closing the window stops it:

```rust
// Target API, not compiled. `fetch_user(id, stop)` blocks and returns
// `Result<String, String>`.
use mikui::prelude::*;

enum Load {
    Idle,
    Loading,
    Ready(String),
    Failed(String),
}

fn user(cx: Cx) -> impl Component {
    let load = cx.state(|| Load::Idle);
    let request = move |id: u32| {
        load.set(Load::Loading);
        // Same name: the request still running is cancelled.
        cx.spawn_named("user", async move {
            let answer = spawn_blocking(move |stop| fetch_user(id, stop)).await;
            load.set(match answer {
                Ok(Ok(name)) => Load::Ready(name),
                Ok(Err(error)) => Load::Failed(error),
                Err(panic) => Load::Failed(format!("the request panicked: {panic}")),
            });
        });
    };
    let status = load.read(|load| match load {
        Load::Idle => "Choose a user".to_string(),
        Load::Loading => "Loading".to_string(),
        Load::Ready(name) => name.clone(),
        Load::Failed(error) => format!("Error: {error}"),
    });
    View::new()
        .child(Text::new(status))
        .child(Button::new("User 1").on_press(move || request(1)))
        .child(Button::new("User 2").on_press(move || request(2)))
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
| The application "owns the shared state; […] tasks and wake" | a window and a component also own states and tasks, each its own |
| "A single-window program may use the one-line form `mikui::run(view)`" | `view` may also be a view function |

`Window` gains `view(…)` beside `child(…)`.

### Not decided

- **How `mikui::run` takes both a component and a view function.** Two plain
  blanket implementations of one trait would overlap in Rust.
- **How a window that is not open yet hands out a state.** `Window::new()` does
  not know its application, and a handle names one. The states of the window's
  first view already live as long as the window.
- **How a row of a `Table` takes its key and its own states.** `TableRow` is not
  a `Component` today, so `cx.component` cannot return one. `key` in the example
  above is a proposal.
- **Moving rows in a browser without `moveBefore`:** whether the Web renderer
  requires it, or falls back and loses focus and selection. What the trial
  measures settles it.
- **The size of a sender's queue** and the limit of work per turn.
  Measurements settle them.
- **Long texts and conversations.** They need layout of the visible part only,
  with rows of different heights. The windowed lists have rows of one fixed
  height and use the index as key
  ([windowed collections](../windowed-collections.md)). This needs its own
  design.
- **Not in the first version:** finding a shared state from far away, such as
  `cx.get::<Theme>()`; skipping unchanged parts of a view; undo and saving;
  several windows on real platforms; bindings.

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
- Order of work: values in actions, then state and tasks, which do not depend on
  the comparison, then the trial, then views. Only the last step and the
  components' two calls wait for the trial.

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
