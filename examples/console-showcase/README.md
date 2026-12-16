# Console Showcase

Run the grouped catalogue with `cargo run --locked -p console-showcase --bin console-showcase`.
Use Page Up and Page Down to browse, then the arrow keys to reach a control.

To open a single example, append one of these selectors after `--` in the same command.

| Selector | Example |
| --- | --- |
| `--chart` | Select a chart with Up or Down and inspect monthly values with Left or Right |
| `--avatar` | Show initials with and without an image, also available under **Data display → Avatar** |
| `--combobox` | Search and select a framework |
| `--conversation` | Read messages, open Route.pdf or select Save |
| `--data-table` | Filter, sort and select payments |
| `--direction` | Compare LTR and RTL order actions with a nested LTR invoice number |
| `--field` | Edit the [Profile form](../shadcn-parity/README.md#field-recipe), also available in the **Field** card |
| `--hover-card` | Switch profiles with Tab or the arrow keys, also available under **Data display → Hover Card** |
| `--input-group` | Edit a project name or message and activate Check or Send |
| `--item` | Browse [project files](../shadcn-parity/README.md#item-recipe) and activate Open or Refresh, also available under **Data display → Item** |
| `--kbd` | Preview keycaps and keyboard shortcuts, also available under **Data display → Kbd** |
| `--native-select` | Choose fruit and delivery options in a retained preview |
| `--navigation-menu` | Explore links with the keyboard or mouse. Add `--retained` for retained output. |
| `--popover` | Edit [Dimensions](../../docs/popover.md) and open a nested panel |
| `--resizable` | Move horizontal and vertical dividers with the arrow keys or Home and End |
| `--sidebar` | Toggle the sidebar. Add `--right` for the opposite edge. |
| `--slider` | Use Left and Right to adjust the enabled slider, also available under **Inputs → Slider** |
| `--spinner` | Show the loading and saving statuses from **Feedback → Spinner** |
| `--toast` | Browse notifications. Add `--bottom-right` to change placement. |
| `--typography` | Read the type samples, also available under **Data display → Typography** |

## Native Select

In the grouped catalogue, move down past **Data display → Typography** to **Fruit**.
For the same controls in a separate preview, run

```sh
cargo run --locked -p console-showcase --bin console-showcase -- --native-select
```

Press Enter or Space to open the list. Up and Down skip group headings and
disabled choices. Press Escape to cancel or Enter to commit. Left and Right
cycle through enabled choices immediately. The disabled Region control is
skipped during navigation.

## Combobox

The Text Field section includes **Project framework**. For a smaller retained
example with a longer list, a disabled field and an empty field, run

```sh
cargo run --locked -p console-showcase --bin console-showcase -- --combobox
```

Press Enter or Space on the field, or click it. Type to filter. Left, Right,
Home, End, Backspace and Delete edit the query. Up and Down wrap among
enabled matches. The popup shows up to five rows and opens above the field
when there is more room there. `>` marks the highlight and `*` the saved choice.

Press Enter or click a result to select it. Escape, an outside press, terminal
focus loss or resize dismisses the popup. Tab and Shift-Tab dismiss it and
move to the next or previous control. Reopening restores the filter. With
the field closed, press `q` to quit. The focused example prints the original
zero-based indices received by `on_select` after restoring the terminal.

Add `--fresh` for full repaint or `--overlays` to include a Menubar, Popover
and Toast viewport. Choose **File → Notify** to show a two-second notification.
The open list hides notifications while their deadlines keep running.
A click on a result over the menu selects only that result.

Both examples use the [shared component](../../crates/core/src/components/combobox.rs)
and the same Console event loop. The grouped ScrollArea uses the ordinary
page walker. The focused example also exercises keyed leaf reuse and retained
output. Inside a Resizable pane the field and its popup follow the divider.
The popup temporarily covers adjacent rows and leaves the focus order intact.

## Input Group

In the grouped showcase, press Tab in the open **Project framework**
Combobox to move to the project name field. Press Enter to edit it.
In the direct `--input-group` example, Tab and Shift-Tab move between
the editors and their actions, skipping the disabled archive group.
Press Enter in the message editor to insert a line break. The example
prints the activated actions after restoring the terminal.

## Conversation

The grouped Conversation card follows Direction and comes before Chart.
Use Page Down to reach Route.pdf, then the arrow keys and Enter to activate
Open or Save. Each action logs its own event. Neither accesses a file.
Retry is disabled. At widths too small for button borders the controls
become read-only labels.

## Terminal checks

To check the grouped catalogue and all selectors on a Unix host, run

```sh
cargo build --locked -p console-showcase
python3 -B crates/console/tests/avatar_pty.py target/debug/console-showcase
python3 -B crates/console/tests/button_group_pty.py target/debug/console-showcase
python3 -B crates/console/tests/chart_pty.py target/debug/console-showcase
python3 -B crates/console/tests/retained_combobox_pty.py target/debug/console-showcase
python3 -B crates/console/tests/conversation_pty.py target/debug/console-showcase
python3 -B crates/console/tests/data_table_pty.py target/debug/console-showcase
python3 -B crates/console/tests/direction_pty.py target/debug/console-showcase
python3 -B crates/console/tests/empty_pty.py target/debug/console-showcase
python3 -B crates/console/tests/hover_card_pty.py target/debug/console-showcase
python3 -B crates/console/tests/input_group_pty.py target/debug/console-showcase
python3 -B crates/console/tests/item_pty.py target/debug/console-showcase
python3 -B crates/console/tests/field_pty.py target/debug/console-showcase
python3 -B crates/console/tests/kbd_pty.py target/debug/console-showcase
python3 -B crates/console/tests/native_select_pty.py target/debug/console-showcase
python3 -B crates/console/tests/slider_pty.py target/debug/console-showcase
python3 -B crates/console/tests/retained_toast_pty.py target/debug/console-showcase
python3 -B crates/console/tests/menubar_pty.py target/debug/console-showcase
python3 -B crates/console/tests/navigation_menu_pty.py target/debug/console-showcase
python3 -B crates/console/tests/popover_pty.py target/debug/console-showcase
python3 -B crates/console/tests/resizable_pty.py target/debug/console-showcase
python3 -B crates/console/tests/sidebar_pty.py target/debug/console-showcase
python3 -B crates/console/tests/spinner_pty.py target/debug/console-showcase
python3 -B crates/console/tests/typography_pty.py target/debug/console-showcase
```
