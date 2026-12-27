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
| macOS | Single-line yes [4]; multi-line not yet | Not yet | Yes [4] [5] [6] | Only in the opt-in AppKit host [7] |
| Windows | Single-line yes [4]; multi-line not yet | Not yet | Yes [4] [5] [6] | Not yet |
| Linux | Single-line yes [4]; multi-line not yet | Not yet | Yes [4] [5] [6] | Not yet |
| Console | The terminal composes; only the committed text arrives | Not yet | Yes [5] [6] | Not yet |

1. `examples/shadcn-parity/verify-canvas-text-input.mjs`, with Chrome's own
   composition and keys. No check runs in Safari or Firefox.
2. `crates/web/tests/text_input_canvas.rs`.
3. `crates/core/tests/text_access.rs`.
4. `the_shared_text_input_cases_hold` in
   `crates/graphics/src/app/preedit/tests.rs`: the window host's input method and
   key events, not an operating system's input method.
5. `a_whole_cluster_is_moved_over_and_deleted` in
   `crates/core/src/headless/text_edit.rs`.
6. `deletion_and_vertical_moves_keep_clusters_whole` in
   `crates/core/src/headless/textarea.rs`.
7. The host publishes a field's committed value
   (`popover_press_publishes_only_the_open_editors_committed_value_and_focus` in
   `crates/graphics/src/app/appkit_accessibility.rs`) and posts a value change for
   a published value that differs. `check_checkbox_notifications` in
   `crates/native/tests/macos_window_owner.rs` covers that posting with
   checkboxes; no test covers it with a text field.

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
  is not focused, and focus stays where it is. The desktop platforms have no write path
  from their accessibility interfaces yet.
- **Passwords** can be set by a tool and are not in the accessibility tree. As with
  any native password input, a script in the same page can read the value.
- **Change announcements** mean that a changed text reaches a screen reader without
  being asked for. Windows and Linux do not publish a text field's value yet, so no
  notice is sent for one.
- **Test platform.** Scripted compositions (`PlatformEvent::Composition`) are sent
  only by `TestPlatform`.
