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
| Windows | Not yet: the window does not turn the input method on; the handling of its events is tested [4] | Not yet | Yes [4] [5] [6] | Not yet |
| Linux | Not yet: the window does not turn the input method on; the handling of its events is tested [4] | Not yet | Yes [4] [5] [6] | Not yet |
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

Notes:

- **Canvas.** Each editor has a transparent native `<input>` or `<textarea>`, which
  holds the focus of the focused editor. A field that is scrolled out of view or
  covered has none, unless it is focused or composing, so a tool finds it only once
  it is in view. A Combobox paints the composing text at
  once and filters its list when the composition ends; in the DOM it filters while
  composing.
- **Tool writes** on the canvas go through `mikui_core::text_access::edit_text`: a
  field's length limit and filter apply, one changed text is reported, and a
  disabled or read-only field refuses it. A tool can also select in an editor that
  is not focused, and focus stays where it is. Windows and Linux have no write path
  from their accessibility interfaces yet.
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
- **Passwords** can be set by a tool and are not in the accessibility tree. As with
  any native password input, a script in the same page can read the value. On
  macOS the element shows one bullet for each character, and its ranges count
  bullets [8].
- **Long texts.** In an owned AppKit window a field or textarea with more than
  60 KiB of text is typed by its keys, without an input method
  (`crates/graphics/tests/macos_text_commands.rs`).
- **Change announcements** mean that a changed text reaches a screen reader without
  being asked for. An owned AppKit window posts one notice for a changed value
  and one for a moved caret or selection [8] [9]. Windows and Linux do not publish
  a text field's value yet, so no notice is sent for one.
- **Test platform.** Scripted compositions (`PlatformEvent::Composition`) are sent
  only by `TestPlatform`.
