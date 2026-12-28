# Text input

What a text field does today with input methods, with writes by assistive
technology and automation, and with characters made of several code points, on
each platform.

The behaviour every editor shares is in the core: a composition holds the
program's writes and reports once at its end
([ADR 0026](architecture/0026-state-views-and-async.md)), and the cursor, Backspace
and Delete take whole characters (grapheme clusters). Where mikui edits the text
itself, not the browser's element, Backspace, Delete and Cut also take all of a
character that a selection only partly covers, while text put over a selection
replaces exactly its range. The cases in
`crates/core/src/text_input_cases.json` are run by
`crates/core/tests/text_input_cases.rs`, by the desktop host and in the browser.

| Platform | Input methods | Tool writes | Whole-character deletion | Change announcements |
| --- | --- | --- | --- | --- |
| Browser, DOM | Yes [1] | Yes [1] | Yes, but Backspace can remove only a combining mark [1] | Yes: the browser's own element [1] |
| Browser, canvas | Yes [1] [2] | Yes [1] [2] [3] | Yes [1] | Yes: through the field's native proxy [1] |
| macOS, owned AppKit window (default) | Yes [4] [7] [8] | Yes [3] [8] [9] [10] | Yes [4] [5] [6] | Yes [8] [9] |
| macOS, winit window (opt-in) | Yes [4] | No: it has no accessibility tree | Yes [4] [5] [6] | No |
| Windows, winit window | Yes [4] [11] | No: it has no accessibility tree | Yes [4] [5] [6] | No |
| Windows, `WindowsAccessibility` owner (opt-in, `windows-accessibility`) | Not by the owner: its host gives it the input | Yes [3] [12] [13] | Yes [4] [5] [6] | Yes [13] |
| Linux, winit window | Yes [4] [14] | No: it has no accessibility tree | Yes [4] [5] [6] | No |
| Linux, `LinuxAccessibility` owner (opt-in, `linux-accessibility`) | Not by the owner: its host gives it the input | Yes [3] [12] [15] | Yes [4] [5] [6] | Yes [15] |
| Console | The terminal composes; only the committed text arrives | Not yet | Yes [5] [6] | Not yet |

Input methods are for single-line and multi-line fields alike.

1. `examples/shadcn-parity/verify-canvas-text-input.mjs`, with Chrome's own
   composition and keys. No check runs in Safari or Firefox.
2. `crates/web/tests/text_input_canvas.rs`.
3. `crates/core/tests/text_access.rs`.
4. `the_shared_text_input_cases_hold` and
   `the_shared_text_input_cases_hold_between_the_lines_of_a_textarea` in
   `crates/graphics/src/app/preedit/tests.rs`: the window host's input method and
   key events, not an operating system's input method.
5. `a_whole_cluster_is_moved_over_and_deleted` in
   `crates/core/src/headless/text_edit.rs`.
6. `deletion_and_vertical_moves_keep_clusters_whole` in
   `crates/core/src/headless/textarea.rs`.
7. `the_shared_text_input_cases_hold_in_a_textarea_by_native_edits` in
   `crates/graphics/src/app/appkit_input.rs`: the native session's edits.
8. `crates/graphics/tests/macos_text_access.rs`: the live elements and the
   native text session of an owned window.
9. `crates/native/tests/macos_window_text.rs`: the elements alone.
10. `crates/graphics/src/app/text_requests/tests.rs`.
11. `the_windows_sequences_write_and_report_each_commit_once`,
    `a_live_window_turns_its_input_method_on_on_desktop_systems`,
    `only_a_press_the_input_method_took_is_left_alone`,
    `a_move_of_focus_ends_the_session_and_nothing_of_it_reaches_the_next_field`,
    `a_window_that_loses_focus_turns_the_input_method_off_and_on_again` and
    `the_first_enabled_counts_only_after_the_turn_that_turned_the_input_method_on`
    in `crates/graphics/src/app/preedit/tests.rs`, and
    `the_windows_sequences_write_the_query_once_and_choose_nothing` in
    `crates/graphics/src/app/combobox/tests.rs`: winit's events as it sends them on
    Windows, with no real input method.
12. `crates/graphics/src/app/retained_accessibility/editor_tests.rs` (the owner,
    on every platform) and
    `crates/graphics/src/app/retained_accessibility/text_ranges/tests.rs`.
13. `crates/graphics/src/app/windows_accessibility/subclass/tests/text.rs`: the
    UI Automation providers, on Windows.
14. `the_x11_sequences_write_and_report_each_commit_once`,
    `the_wayland_sequences_write_and_report_each_commit_once`,
    `a_commit_with_no_marked_text_writes_once`,
    `a_commit_replaces_the_selection_after_the_composition_ended_first`,
    `a_control_character_from_a_key_is_not_committed`,
    `without_a_text_input_keys_still_write`,
    `a_preedit_with_no_range_hides_the_caret_of_a_field`,
    `a_preedit_with_no_range_hides_the_caret_of_a_textarea`,
    `a_reversed_preedit_range_commits_once`,
    `a_live_window_turns_its_input_method_on_on_desktop_systems`,
    `a_late_commit_on_wayland_never_reaches_the_next_field`,
    `an_emptied_composition_on_x11_holds_a_write_until_its_end`,
    `what_else_ends_an_emptied_composition`,
    `an_emptied_composition_ends_with_the_turn_outside_x11`,
    `the_window_losing_focus_on_linux_leaves_nothing_behind` and
    `a_key_right_after_the_marked_text_was_cleared_reaches_the_editor` in
    `crates/graphics/src/app/preedit/tests.rs`,
    `a_hosted_window_on_linux_waits_a_turn_between_two_sessions` in
    `crates/graphics/src/app/shell_platform_tests.rs`, and
    `the_linux_sequences_write_the_query_once_and_choose_nothing` and
    `an_enter_right_after_the_marked_text_was_cleared_chooses_the_option` in
    `crates/graphics/src/app/combobox/tests.rs`: winit's events as it sends them on
    X11 and Wayland, with no real input method.
15. `crates/graphics/src/app/linux_accessibility/tests.rs` (what is published and
    asked, on every platform) and, on Linux, `/atspi/text-reads`,
    `/atspi/text-interfaces`, `/atspi/text-writes`, `/atspi/text-full-queue`,
    `/atspi/text-close-with-a-write` and `/atspi/text-events` in
    `crates/graphics/src/app/linux_accessibility/bridge_tests.c`, over a real
    D-Bus connection with no screen reader.

Notes:

- **Input methods on Windows.** A key press that the input method consumed, such
  as the Enter that confirms or the Backspace that edits the composing text, does
  nothing to the editor [11].
- **Input methods on Linux** are for X11 and Wayland. A request of the input
  method to delete text around the caret does nothing on Wayland, as winit does
  not handle it. When the focus moves to another editor on Wayland, the input
  method goes off, the window waits for the compositor's answer, and the input
  method goes on one turn of the event loop later: a commit still on its way to
  the editor that was left is dropped (`crates/graphics/src/wayland_ime.rs`).
  A window run through a `Platform` waits that turn on X11 too.
- **Marked text that becomes empty on X11.** An update to nothing hides the
  marked text and keeps the composition open, so a held write stays held. It ends
  with a commit, the input method's own end, the end of its session, a move of
  focus, or a key that reaches the editor. On Wayland empty marked text is a
  cancel, as winit gives no other sign of one.
- **A key while marked text shows.** A key that reaches the window is left to the
  input method by a textarea or a `Combobox`. In a plain field it is the user's
  edit, which drops the marked text (`a_key_that_arrives_while_composing` in
  `crates/graphics/src/app/preedit/tests.rs`).
- **Passwords and input methods.** A winit window tells its input method that a
  field is a password before it turns it on, and when the field's kind changes
  under the focus, so that the text is not learned or suggested
  (`crates/graphics/src/app/ime_purpose.rs`). Of winit's platforms only Wayland
  takes this: X11, Windows and macOS with winit ignore it. A host of the
  `LinuxAccessibility` owner that runs its own input method has to say it itself.
  In the browser the editor is a native password input.
- **Read-only editors** start no composition on the desktop, and one that was
  open when the editor became read-only still finishes
  (`a_read_only_editor_has_no_input_method_but_finishes_its_composition` in
  `crates/graphics/src/app/preedit/tests.rs`). In an owned AppKit window the input
  method can still open on such a field, but nothing it composes is shown or
  written. They are copied from: Cut and Paste change nothing and leave the
  clipboard alone, on the desktop and in the browser canvas
  (`cut_and_paste_leave_a_read_only_editor_and_the_clipboard_alone` in
  `crates/graphics/src/app.rs` and `crates/web/tests/text_input_canvas.rs`).
- **Canvas.** Each editor has a transparent native `<input>` or `<textarea>`, which
  holds the focus of the focused editor. A field that is scrolled out of view or
  covered has none, unless it is focused or composing, so a tool finds it only once
  it is in view. A Combobox paints the composing text at
  once and filters its list when the composition ends; in the DOM it filters while
  composing.
- **Tool writes** on the canvas go through `mikui_core::text_access::edit_text`: a
  field's length limit and filter apply, one changed text is reported, and a
  disabled or read-only field refuses it. A tool can also select in an editor that
  is not focused, and focus stays where it is.
- **Selections by a tool**, on the desktop and on the canvas, take whole
  characters: an end inside one moves outward, and a caret moves to its start
  [3] (`a_tools_selection_inside_a_cluster_takes_the_whole_of_it` and
  `a_tools_selection_inside_a_surrogate_pair_takes_the_whole_character` in
  `crates/web/tests/text_input_canvas.rs`). In a password each code point is one
  bullet.
- **Tool writes on macOS** reach the editors of an owned AppKit window through
  the same entry point. A client can set the value, replace the selected text and
  set the selected range [8].
  - Writes are applied in order [9], in the window's next turn. A read straight
    after a write still gives the old value [8].
  - During a composition a write is held, as on the canvas [8].
  - A read-only field takes a selected range only; a disabled one takes nothing.
    Nothing is written behind a modal dialog [8] [10].
  - A write needs a published element: none is taken before the first frame is
    published, or when accessibility is not enabled on the window.
  - A code of `InputOtp` with slots is one field, where its slots are painted
    [8]. An `InputOtp` without slots and the query box of a `Command` take no
    write.
  - A single write of more than 64 KiB is refused.
- **Tool writes on Windows** reach the editors of the `WindowsAccessibility`
  owner through the same entry point, by the value pattern and the text pattern
  [12] [13]. A combo box of a `Combobox` is an editor too; a `Select` is not.
  - A code of `InputOtp` with slots is one field. An `InputOtp` without slots and
    the query box of a `Command` take no write.
  - A client sets the value, or sets the selected range through a text range. UI
    Automation has no "replace the selected text": select, then type, or set the
    value.
  - Writes are applied in order, in the owner's next turn and before a later key.
    A read straight after a write still gives the old value. During a composition
    a write is held.
  - A call succeeds when the write is queued. One that the field's filter then
    refuses, or that finds its editor gone or behind a modal dialog, changes
    nothing.
  - A refused call says why: `UIA_E_ELEMENTNOTENABLED` for a disabled editor,
    `UIA_E_INVALIDOPERATION` for a read-only one (which still takes a
    selection), `UIA_E_ELEMENTNOTAVAILABLE` for an element that is gone or a
    closed window, `E_INVALIDARG` for a null text, broken UTF-16 or more than
    64 KiB of UTF-8, and `E_FAIL` when 64 writes are waiting or the window cannot
    be woken.
  - A password shows one bullet for each character in its ranges, and its value
    cannot be read: the value pattern answers access denied.
  - A line of a text range is its paragraph, as wrapped lines are not known
    there. The rectangles of a range are the frame of its field, as the places of
    glyphs are not known.
- **Tool writes on Linux** reach the editors of the `LinuxAccessibility` owner
  through the same entry point, by the AT-SPI `Text` and `EditableText`
  interfaces [12] [15]. A combo box of a `Combobox` is an editor too; a `Select`
  is not.
  - Every editor has both interfaces, so that none comes or goes while a client
    watches. Its states say what it takes: a read-only one answers false to a
    write and still takes a selection, and a disabled one takes nothing.
  - A client sets the value, inserts or deletes text, and sets the selection or
    the caret. A code of `InputOtp` with slots is one field. An `InputOtp` without
    slots and the query box of a `Command` take no write.
  - True means that the write is queued. One that the field's filter then refuses,
    or that finds its editor gone or behind a modal dialog, changes nothing.
  - Offsets are counted in code points, in the text that the write finds when it
    runs, so a second insert counts the first. Offsets past the end are the end.
    -1 as an end is the end; any other negative offset is refused.
  - The `length` of `InsertText` counts bytes, as at-spi2-core documents. A
    character is never cut, and a negative length is the whole text.
  - A range grows to whole characters.
  - There is one selection. `AddSelection` makes one where there is none, and
    `RemoveSelection` collapses it to the caret; both look at the editor when
    they run. False means that the frame shows there is nothing to do, and that no
    write to the editor was queued since that frame or still waits; else true means
    queued. Another index than 0 is false.
  - Writes and actions run in the order they came in. During a composition a write
    is held: it is dropped when the composition commits a change, and otherwise
    shows at its end.
  - The clipboard methods are refused. A write of more than 64 KiB is refused, as
    is one while 64 calls or writes wait.
- **Reading text on Linux.** A line and a sentence are a paragraph, as wrapped
  lines are not known there. Text has no attributes. The extents of a range that
  holds a character are the frame of its field, in window or parent coordinates,
  and the offset at a point is unknown.
- **Passwords** can be set by a tool and are not in the accessibility tree. As with
  any native password input, a script in the same page can read the value. On
  macOS, Windows and Linux the element shows one bullet for each character, and
  its ranges count bullets [8] [13] [15].
- **Long texts.** In an owned AppKit window a field or textarea with more than
  60 KiB of text is typed by its keys, without an input method
  (`crates/graphics/tests/macos_text_commands.rs`).
- **Change announcements** mean that a changed text reaches a screen reader without
  being asked for. An owned AppKit window posts one notice for a changed value
  and one for a moved caret or selection [8] [9]. The `WindowsAccessibility` owner
  raises the value and text events once for a changed text, and the selection
  event once for a moved caret or selection [13]. The `LinuxAccessibility` owner
  signals, once after a presented frame, the smallest changed span as a
  `TextChanged` delete and insert, then `TextSelectionChanged` and
  `TextCaretMoved`. A password of the same length is announced too [15].
- **Test platform.** Scripted compositions (`PlatformEvent::Composition`) are sent
  only by `TestPlatform`.
