# Coverage of the small one-component examples (#1323)

Ten folders in `examples/` each show one component on one renderer. This page names
every check they contain and where the same behaviour of the same code is tested
elsewhere, or "nowhere". It was made at revision `23a0df24`; line numbers refer to it.

**Result: all ten folders stay.** Each has at least one behaviour that is tested
nowhere else. A folder can go once its last "nowhere" row is gone.

| Folder | Rows tested elsewhere | Rows tested nowhere else | Main behaviour that would be lost |
| --- | ---: | ---: | --- |
| `calendar-dom` | 1 | 19 | Keyboard navigation, focus and range repair of `WebCalendar` |
| `calendar-native` | 5 | 7 | Pixel readback of the calendar painter; the example's own input handling |
| `carousel-dom` | 1 | 14 | Keyboard, focus and accessibility of `WebCarousel` |
| `carousel-native` | 7 | 25 | The forward arrow on the last slide without looping; the example's own focus and mount handling |
| `date-picker-dom` | 3 | 45 | Focus return, stacked popups, trigger changes and teardown of `WebDatePicker` |
| `date-picker-native` | 4 | 31 | `Calendar::set_range` moving the active date down to a new end; the example's own overlay handling |
| `dialog-dom` | 9 | 74 | Nested dialogs, close reasons, popups inside a dialog, all of `WebDrawer` |
| `dropdown-dom` | 5 | 55 | Submenus, focus races, several menus on one page, teardown of `WebDropdown` |
| `dropdown-native` | 2 | 42 | `OverlayBinding::confirm_key` with a submenu; the example's own menu handling |
| `sheet-dom` | 4 | 34 | Focus, tab order, geometry and teardown of `WebSheet` |

Two folders also have users, which must move first: `dialog-dom/check.mjs` starts 20
of the `web-showcase` browser scripts in CI, and `native-showcase` depends on
`dropdown-native`.

## How a row was judged

- "Tested elsewhere" needs the same behaviour of the same code, in a test that runs
  in CI. The types that a web host owns (`WebDialog`, `WebSheet` and so on) are
  different code from the tree components with similar names.
- The native folders contain their own input and focus handling. A test of a similar
  library component does not cover it.
- When in doubt, the row says "nowhere" and names the closest test.

## Do the checks still pass?

Yes, except one that could not be measured. They were run at `23a0df24` on macOS:

| Checks | Result | In CI |
| --- | --- | --- |
| 46 Rust tests of the four native folders (25, 13, 7 and 1) | 46 passed | yes, in `test (workspace-default)` |
| `check.mjs` of the six `-dom` folders, in Chrome; the one of `dialog-dom` includes the Drawer | 6 of 6 passed | no |
| `sheet-dom/check.mjs --responsive` and `--parity` | passed | no |
| The four native `acceptance` programs on Metal, with outline and with bitmap text | 8 of 8 runs passed | no |
| `--window-smoke` of `calendar-native`, `carousel-native` and `date-picker-native`, and the `HEADLESS` start of the first two | passed | no |
| `--window-smoke` of `dropdown-native` | not measured: 0 of 3 frames were presented, with the display asleep and the screen locked. It is the only one of the four that counts presented frames; the others count redraws | no |
| The 20 browser scripts that `dialog-dom/check.mjs` starts | passed in main's own CI run | yes, in `browser-scripts` |

## Native folders

CI job legend (all in `.github/workflows/ci.yml`):

- core = `test (mikui-core)` and `test (workspace-default)`
- gfx = `test (mikui-graphics-default)`, `test (mikui-graphics-no-slug)` and `test (workspace-default)` (`mikui-graphics-compile` is `--no-run`)
- runtime = `test (mikui-runtime)` and `test (workspace-default)`
- probe = `test (workspace-default)`, macOS leg only (push to main, or a PR labelled `ci:full-matrix`); on Linux the test prints a message and passes
- `-` = nothing to run (verdict is nowhere)

The Rust tests of all four folders run today in `test (workspace-default)`. None of the four `acceptance` binaries is built or run by CI: they need `--features acceptance` and no workflow passes it. Their rows below therefore describe manual checks, and so do the rows for the window checks (`--window-smoke`) and the `HEADLESS` start: no workflow runs those either. None of the four folders has a browser or measuring script.

### dropdown-native

Exercises an example-only `Recipe` (`src/projection.rs`) and winit `Host` (`src/host.rs`) over the library `Dropdown`/`MenuList` (core headless), `InputRouter`, `OverlayBinding`, `menu_rows`, `button` and `popover_rect` (graphics).
`examples/native-showcase` depends on this crate (`Cargo.toml` features `slug` and `macos-winit` and both target dependency tables; `src/main.rs:341-343` `--component=dropdown`). Removing the folder breaks that build unless those are removed too. No native-showcase test runs that route; `mikui-examples` only builds and tests the package.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| `shared_navigation_skips_disabled_wraps_and_confirms_once_with_focus_return` | Up/Down skip disabled and wrap; Space returns one `Action` and focus returns to the trigger; stray release ignored | `Recipe` (projection.rs), Dropdown, confirm_key | nowhere (recipe only here). Closest: `crates/core/src/headless/menu_list.rs:600` `move_down_skips_a_disabled_item_in_the_middle`, `crates/core/src/headless/menu_list.rs:616` `move_up_skips_a_disabled_item_when_wrapping`, `crates/graphics/src/components/overlay_binding.rs:823` `confirm_key_pops_the_router_entry_once_the_menu_confirms_and_closes`; lacks the recipe's `Action`, routing and focus return (skip/wrap and confirm-closes are covered there) | - |
| `opening_key_repeat_does_not_confirm_or_reopen_after_dismissal` | Held Enter does not confirm after opening or reopen after Escape | `Recipe` (projection.rs) held/claimed sets, InputRouter | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2607` `repeat_of_a_swallowed_key_replays_the_original_verdict`; lacks a closed-trigger activation key (router leaves it to the host) | - |
| `pointer_disabled_rows_drag_outside_and_outside_dismiss_use_router_capture` | Disabled row inert; drag off then release inert; outside press dismisses without click-through | `Recipe` (projection.rs) hit entries, InputRouter | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:413` `pointer_selection_guards_disabled_and_invalid_rows_and_confirms_once`, `crates/graphics/src/input_router.rs:2230` `drag_stays_consumed_after_the_cursor_leaves_the_control`, `crates/graphics/src/input_router.rs:2114` `disabled_overlap_consumes_gesture_without_hover_activation_or_focus`, `crates/graphics/src/input_router.rs:3367` `outside_press_dismisses_only_the_topmost_overlay_when_stacked`; lacks these rows' geometry and the no-click-through to a host button | - |
| `tab_uses_normal_enabled_router_rows_then_exits_to_next_host_trigger` | Tab walks enabled rows, then leaves to next trigger; Shift+Tab back | `Recipe` (projection.rs) Tab order | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:4220` `tab_cycles_inside_a_non_modal_overlay_then_dismisses_past_the_last_control`; lacks skipping to the next host trigger and row selection following Tab | - |
| `tab_continues_from_the_selected_row_after_pointer_open_and_arrow_repeat` | Tab starts at the selected row; arrow repeat keeps moving | `Recipe` (projection.rs) focus_selected, notify_focus_moved | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:3501` `notify_focus_moved_updates_a_modals_own_tab_position_instead_of_ignoring_it`; lacks menu selection and arrow repeat | - |
| `arrow_focus_is_the_start_of_the_next_tab_in_either_direction` | After arrows, Tab/Shift+Tab leave from that row to the right host control | `Recipe` (projection.rs) | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:4220` `tab_cycles_inside_a_non_modal_overlay_then_dismisses_past_the_last_control`; lacks arrow-moved start point and host order | - |
| `blur_with_a_missing_release_allows_a_fresh_activation_but_never_a_repeat` | After focus loss without key-up, repeat is ignored and a fresh press works | `Recipe` (projection.rs) `focus_lost` | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:3816` `window_focus_loss_dismisses_a_popover_via_the_shared_policy`; lacks key held-state reset and repeat suppression | - |
| `a_physical_activation_key_without_logical_content_never_acts` | Physical Enter with no logical key never opens or confirms | `Recipe` (projection.rs) key | nowhere (recipe only here) | - |
| `empty_and_all_disabled_menus_are_inert_and_dismissible` | Empty or all-disabled root menu: nothing activates; Escape/Tab dismiss | `Recipe` (projection.rs), Dropdown | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:477` `confirm_on_a_disabled_item_neither_fires_nor_closes`; lacks empty list, pointer on disabled row, Escape/Tab dismissal | - |
| `mounting_hiding_blur_resize_and_queued_releases_do_not_transfer_capture` | Hide/remount, resize, blur and undersize cancel presses; panel flips above | `Recipe` (projection.rs) set_visible, scene | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2472` `window_focus_loss_cancels_pending_activation`, `crates/graphics/src/input_router.rs:2445` `cursor_left_cancelling_a_drag_keeps_the_release_consumed`, `crates/core/src/components/popover.rs:352` `placement_flips_and_bounds_oversized_content`; lacks mount lifecycle and resize cancel (the flip itself is covered there) | - |
| `covered_mount_never_acts_and_deferred_callback_can_reenter_after_close` | Only the top surface acts; callback may mutate the recipe after | `Recipe` (projection.rs), OverlayBinding | nowhere (recipe only here). Closest: `crates/graphics/src/components/overlay_binding.rs:796` `confirm_key_does_not_forward_the_key_when_covered_by_another_entry`; lacks two recipe mounts and re-entrant callback | - |
| `stale_cursor_and_key_releases_cannot_reactivate_a_remounted_trigger` | Queued key/pointer releases after remount or cursor-left do nothing | `Recipe` (projection.rs) | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2445` `cursor_left_cancelling_a_drag_keeps_the_release_consumed`; lacks remount and key release | - |
| `hiding_an_empty_open_mount_clears_its_panel_focus` | Hiding an empty open menu clears focus | `Recipe` (projection.rs) | nowhere (recipe only here) | - |
| `arrows_on_the_following_host_button_do_not_activate_it` | Arrow on host button not consumed; Enter activates | `Recipe` (projection.rs) closed-state keys | nowhere (recipe only here) | - |
| `changing_another_mount_preserves_the_active_gesture_then_own_teardown_disarms_it` | Hiding the other mount keeps the press; hiding its own disarms | `Recipe` (projection.rs) set_visible | nowhere (recipe only here) | - |
| `nested_keyboard_restores_the_owner_and_confirms_the_child_once` | Right opens child, Left/Escape return to owner, repeats ignored, child `Action` with owner | `Recipe` (projection.rs) menu_key, Dropdown submenu | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:305` `nested_keyboard_routes_selection_and_activation_to_the_owning_list`, `crates/core/src/headless/dropdown.rs:344` `closing_a_child_restores_its_parent_and_reopening_resets_selection`; lacks `Action`/owner reporting, router focus restoration, Escape repeat (model open/close/reset is covered there) | - |
| `nested_pointer_routes_complete_gestures_to_the_correct_list` | Hover/click route to the right list; disabled and cross-row drags inert | `Recipe` (projection.rs) pointer_move, row_at | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:413` `pointer_selection_guards_disabled_and_invalid_rows_and_confirms_once`; lacks child panel hit routing | - |
| `nested_tab_follows_the_branch_and_leaves_through_the_host` | Tab walks child rows then root, then host; Shift+Tab closes child | `Recipe` (projection.rs) Tab order | nowhere (recipe only here) | - |
| `child_placement_and_dismissal_follow_both_panel_boundaries` | Child panel right or flipped left, inside viewport; padding inert; gap dismisses | `Recipe` (projection.rs) scene, popover_rect Side::Right | nowhere (recipe only here). Closest: `crates/core/src/components/context_menu.rs:596` `placement_flips_and_clamps_to_the_viewport`; lacks two-panel dismissal scope and padding/gap hits (Side::Right and its flip are covered there) | - |
| `nested_teardown_cancels_stale_child_releases` | Escape, resize, hide or blur invalidate a child press | `Recipe` (projection.rs) | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2368` `escape_repeat_does_not_pop_additional_modals_or_disagree_on_release`; lacks child press invalidation | - |
| `unavailable_child_rows_are_inert` | Empty or all-disabled child opens, cannot confirm, Escape steps back | `Recipe` (projection.rs), Dropdown | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:376` `disabled_branches_and_unavailable_child_actions_cannot_confirm`; lacks the recipe's focus on the child panel and two-step Escape (model inertness is covered there) | - |
| `switching_branches_then_dispatching_a_child_action_allows_host_reentry` | Switching branch yields the new child's action; host may re-enter | `Recipe` (projection.rs) | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:305` `nested_keyboard_routes_selection_and_activation_to_the_owning_list`; lacks branch switch by pointer and re-entrancy | - |
| `nested_scene_paints_branch_and_child_labels_only_while_visible` | Branch marker and child labels painted only while open; `create_app` registers a Slug font | `Recipe` (projection.rs) scene, `create_app` | nowhere (recipe only here). Closest: `crates/graphics/src/components/menu.rs:203` `menu_rows_paints_panel_chrome_and_one_label_per_row`; lacks branch marker, child panel, font registration | - |
| `redraw_resize_cancels_child_press_before_release (host.rs)` | A resize first seen at redraw cancels the press and rebuilds hits | `Host::finish_window_event` | nowhere (recipe only here) | - |
| `window_smoke_fails_on_exit_without_presenting (host.rs)` | Smoke run errors if fewer than 3 frames presented | `Host::check_window_smoke` | nowhere (recipe only here) | - |

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| acceptance.rs:295, 176 | Metal adapter on macOS; every frame fully opaque | OffscreenRenderer, capture_scene_rgba | nowhere | - |
| acceptance.rs:302-317 | Opening paints the panel; Down repaints old and new rows, disabled row pixels unchanged | Recipe scene, menu_rows on GPU | nowhere. Closest: `crates/graphics/src/components/menu.rs:222` `highlighted_row_gets_an_accent_quad_behind_it`; lacks GPU pixels (primitive-level only) | - |
| acceptance.rs:318-328 | Enter returns the `Action`; focus back to trigger | Recipe, confirm_key | nowhere (recipe only here). Closest: `crates/graphics/src/components/overlay_binding.rs:823` `confirm_key_pops_the_router_entry_once_the_menu_confirms_and_closes`; lacks the recipe's `Action` and focus state (router pop and returned trigger are covered) | - |
| acceptance.rs:329-340 | Panel pixels vanish; trigger focus ring painted | Recipe scene, button | nowhere (recipe only here) | - |
| acceptance.rs:341-351 | Short viewport flips panel above the trigger, inside viewport | popover_rect | covered: `crates/core/src/components/popover.rs:352` `placement_flips_and_bounds_oversized_content` (same `place_anchored`, Bottom to Top) | core |
| acceptance.rs:352-354 | Hiding the open mount closes its overlay | Recipe set_visible | nowhere (recipe only here) | - |
| acceptance.rs:218-256 | Child panel appears; child label really painted; Slug text differs from bitmap text | Recipe scene, text lanes, GPU | nowhere | - |
| acceptance.rs:257-267 | Child highlight moves, disabled row unchanged, Left restores a byte-identical frame | Recipe scene, menu_rows on GPU | nowhere. Closest: `crates/core/src/headless/dropdown.rs:344` `closing_a_child_restores_its_parent_and_reopening_resets_selection`; lacks any pixel check | - |
| acceptance.rs:268-279 | Child confirm returns owner/index and removes the panel | Recipe | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:305` `nested_keyboard_routes_selection_and_activation_to_the_owning_list`; lacks recipe `Action` and pixels | - |
| acceptance.rs:91-102 | Native events: arrow then Tab exits to the second trigger | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:104-131 | Native events: missing release after blur; repeats suppressed | Recipe | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:3816` `window_focus_loss_dismisses_a_popover_via_the_shared_policy`; lacks key state | - |
| acceptance.rs:136-147 | Native events: nested open; held Escape closes only the child | Recipe | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:344` `closing_a_child_restores_its_parent_and_reopening_resets_selection`, `crates/graphics/src/input_router.rs:2368` `escape_repeat_does_not_pop_additional_modals_or_disagree_on_release`; lacks child-only close under key repeat | - |
| acceptance.rs:148-163 | Native pointer opens a branch and picks a child leaf | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:367-369 | Key event for a foreign window number is rejected | appkit probe fixture | covered: `crates/native/examples/window_probe/appkit.rs:386` `check_input`, run by `crates/native/tests/macos_window_probe.rs:7` | probe |
| acceptance.rs:370-377 | Pointer event for a foreign window number is rejected | appkit probe fixture | nowhere. Closest: `crates/native/examples/window_probe/appkit.rs:386` `check_input`, run by `crates/native/tests/macos_window_probe.rs:7`; lacks a wrong-window pointer case (keys only) | - |
| acceptance.rs:378-399 | Native repeat Enter inert; disabled row click inert; Down skips it | Recipe | nowhere (recipe only here). Closest: `crates/core/src/headless/dropdown.rs:413` `pointer_selection_guards_disabled_and_invalid_rows_and_confirms_once`, `crates/graphics/src/input_router.rs:2607` `repeat_of_a_swallowed_key_replays_the_original_verdict`; lacks native decoding into the recipe | - |
| acceptance.rs:400-427 | Native Space confirm, row click, Escape, focus return | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:428-441 | Outside press does not open the other menu; blur closes; release after hide inert | Recipe | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:3367` `outside_press_dismisses_only_the_topmost_overlay_when_stacked`, `crates/graphics/src/input_router.rs:3816` `window_focus_loss_dismisses_a_popover_via_the_shared_policy`; lacks cross-mount and remount cases | - |
| host.rs:61-73, 166-168 (`--window-smoke`) | A real window presents three frames within ten seconds, or the run fails; the failure path has its own Rust test above | `Host` (host.rs), WgpuApp surface | nowhere. `native-showcase --component=dropdown --window-smoke` runs the same host, not in CI | - |

Missing elsewhere:

Library behaviour that loses its only check:

- (runs in CI today) `OverlayBinding::confirm_key` with a `Dropdown` that has a submenu: opening or closing a child keeps the router entry, confirming a child pops it. The library `confirm_key` tests use flat menus.
- (manual acceptance only) GPU readback of `menu_rows` highlight and disabled rows (primitive-level tests remain).
- (manual acceptance only) Rejection of a foreign-window pointer event by the AppKit probe decoder. Also checked in date-picker-native; lost only if both folders go.

Recipe-only behaviour (goes away with the recipe):

- Recipe routing: activation keys on closed triggers, repeat and release ownership, blur recovery.
- Host Tab order and focus return across two mounts and nested panels.
- Mount hide/remount, resize and undersize cancellation.
- `Action`/owner reporting and re-entrant callbacks.
- Host redraw-resize handling and window-smoke failure.
- The recipe's painted states, including branch marker and Slug font registration.

### date-picker-native

Exercises an example-only `Recipe` (`src/lib.rs`) that owns focus, hit entries and key state, over the library `DatePicker`/`Calendar` (core headless), `InputRouter`, `OverlayBinding`, `calendar`, `popover`, `popover_rect` and `button` (graphics).
Tests are in `src/tests.rs`; `acceptance.rs` also drives the AppKit probe fixture from `crates/native/examples/window_probe`.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| `shared_navigation_selection_clear_and_idempotent_value_changes` | Open, navigate, select returns `Change`; dismiss keeps value; clear; no `Change` when unchanged | `Recipe` (lib.rs), DatePicker | nowhere (recipe only here). Closest: `crates/core/src/headless/date_picker.rs:206` `deterministic_selection_clear_dismiss_and_disabled_repair`, `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection`; lacks `Change` reporting, key opening and focus return (model select/clear/navigation is covered there) | - |
| `tab_uses_one_roving_date_skips_disabled_controls_and_leaves_popup` | One day in Tab order; disabled Previous skipped; Tab/Shift+Tab leave and close | `Recipe` (lib.rs) keyboard_hits, InputRouter | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:4220` `tab_cycles_inside_a_non_modal_overlay_then_dismisses_past_the_last_control`; lacks the single roving date and disabled month control | - |
| `pointer_focus_then_tab_and_keyboard_selection` | Press focuses a date; Tab/Enter change month; Space selects | `Recipe` (lib.rs) | nowhere (recipe only here). Closest: `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection`; lacks pointer-to-model focus and control activation | - |
| `disabled_silhouettes_range_repair_and_navigation_clamps` | Disabled day click inert; clamps; disabled owner refuses all; range repair | `Recipe` (lib.rs), Calendar, DatePicker | nowhere (recipe only here). Closest: `crates/core/src/headless/date_picker.rs:206` `deterministic_selection_clear_dismiss_and_disabled_repair`, `crates/core/src/headless/calendar.rs:452` `range_selection_notifications_and_structural_repair`, `crates/graphics/src/components/calendar.rs:135` `normal_recipes_respect_disabled_days_and_invalid_geometry`; lacks click on a disabled silhouette keeping the popup open, and a range ending before the active date (those tests only move the range forward) | - |
| `outside_press_is_consumed_and_cannot_open_another_mount` | Outside press dismisses without opening the other picker or firing the host | `Recipe` (lib.rs), InputRouter | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:3367` `outside_press_dismisses_only_the_topmost_overlay_when_stacked`; lacks a second trigger/host control behind | - |
| `covered_owner_close_or_disable_never_steals_focus_and_top_dismisses_once` | Closing a covered picker keeps focus; Escape peels one layer | `Recipe` (lib.rs), OverlayBinding | nowhere (recipe only here). Closest: `crates/graphics/src/components/overlay_binding.rs:616` `sync_after_close_removes_a_covered_entry_without_disturbing_the_one_still_open_above_it`, `crates/core/src/headless/date_picker.rs:246` `shared_stack_top_order_subtree_identity_and_removal`; lacks recipe focus on the live day after each change | - |
| `foreign_top_entry_suspends_picker_and_escape_never_falls_through` | A foreign modal blocks picker keys; after it closes, Tab resumes from the day | `Recipe` (lib.rs) sync_dismissals | nowhere (recipe only here). Closest: `crates/graphics/src/components/overlay_binding.rs:796` `confirm_key_does_not_forward_the_key_when_covered_by_another_entry`; lacks a calendar owner and Tab resume position | - |
| `stale_pointer_release_after_drag_navigation_resize_hide_and_blur_is_inert` | Six cancel causes; later release selects nothing | `Recipe` (lib.rs), InputRouter | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2230` `drag_stays_consumed_after_the_cursor_leaves_the_control`, `crates/graphics/src/input_router.rs:2472` `window_focus_loss_cancels_pending_activation`, `crates/graphics/src/input_router.rs:2445` `cursor_left_cancelling_a_drag_keeps_the_release_consumed`; lacks key navigation, resize and remount causes | - |
| `held_physical_keys_survive_dismissal_remount_and_missing_release_after_blur` | Held Enter/Space never reactivates; fresh press does | `Recipe` (lib.rs) held/claimed | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2607` `repeat_of_a_swallowed_key_replays_the_original_verdict`; lacks closed-trigger and remount cases | - |
| `bounds_resize_repositions_hits_and_teardown_removes_all_ownership` | Panel inside viewport and above trigger; undersize closes; hide all clears ownership | `Recipe` (lib.rs) scene, popover_rect | nowhere (recipe only here). Closest: `crates/core/src/components/popover.rs:352` `placement_flips_and_bounds_oversized_content`, `crates/core/src/overlay.rs:1095` `element_anchor_clamps_into_viewport_when_no_side_fits`; lacks undersize close and teardown (placement is covered there) | - |
| `covered_structural_updates_leave_the_top_owners_press_intact` | Updating the covered picker does not cancel the top one's press | `Recipe` (lib.rs) | nowhere (recipe only here) | - |
| `undersize_suspends_without_ending_physical_gesture_lifetimes` | Undersize closes but keeps key and pointer ownership until release | `Recipe` (lib.rs) suspend | nowhere (recipe only here) | - |
| `range_and_month_updates_repair_a_newly_disabled_focused_control` | Focus moves from a newly disabled month control to the day | `Recipe` (lib.rs) set_range, activate | nowhere (recipe only here). Closest: `crates/core/src/headless/calendar.rs:452` `range_selection_notifications_and_structural_repair`; lacks focus repair (value/active repair is covered there) | - |

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| acceptance.rs:180, 300, 64-80 | Metal adapter; every frame fully opaque | OffscreenRenderer | nowhere | - |
| acceptance.rs:186-196 | `app()` font setup lays text out in the Slug (or bitmap) lane | `app` (lib.rs) | nowhere (recipe only here) | - |
| acceptance.rs:197-201 | Opening paints the popup region | Recipe scene, popover, calendar | nowhere (recipe only here) | - |
| acceptance.rs:202-203 | ArrowRight moves Jan 31 to Feb 1 | Calendar::navigation_key | covered: `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection` | core |
| acceptance.rs:204-216 | Popup is opaque: changing covered host text changes no panel pixel | Recipe scene | nowhere (recipe only here) | - |
| acceptance.rs:217-221 | Week move repaints old and new day, disabled day unchanged | calendar painter focus state on GPU | nowhere. Closest: `crates/graphics/src/components/calendar.rs:135` `normal_recipes_respect_disabled_days_and_invalid_geometry`; lacks any focus-paint assertion | - |
| acceptance.rs:222-229 | Enter returns `Change` for Feb 8; focus to trigger | Recipe | nowhere (recipe only here). Closest: `crates/core/src/headless/date_picker.rs:206` `deterministic_selection_clear_dismiss_and_disabled_repair`; lacks `Change` and focus | - |
| acceptance.rs:230-242 | Popup pixels vanish; trigger focus ring and halo painted | Recipe scene, button | nowhere (recipe only here) | - |
| acceptance.rs:243-257 | Clear click returns `Change` with no value | Recipe, DatePicker::clear | nowhere (recipe only here). Closest: `crates/core/src/headless/date_picker.rs:206` `deterministic_selection_clear_dismiss_and_disabled_repair`; lacks click routing and `Change` (clear itself is covered) | - |
| acceptance.rs:258-277 | Disabled-range day press: no change, identical pixels, popup stays open | Recipe, calendar | nowhere (recipe only here). Closest: `crates/graphics/src/components/calendar.rs:135` `normal_recipes_respect_disabled_days_and_invalid_geometry`, `crates/core/src/headless/calendar.rs:452` `range_selection_notifications_and_structural_repair`; lacks press through the router and pixel stability | - |
| acceptance.rs:284 | Key event for a foreign window number is rejected | appkit probe fixture | covered: `crates/native/examples/window_probe/appkit.rs:386` `check_input`, run by `crates/native/tests/macos_window_probe.rs:7` | probe |
| acceptance.rs:285-287 | Pointer event for a foreign window number is rejected | appkit probe fixture | nowhere. Closest: `crates/native/examples/window_probe/appkit.rs:386` `check_input`, run by `crates/native/tests/macos_window_probe.rs:7`; lacks a wrong-window pointer case (keys only) | - |
| acceptance.rs:157-162 | Native pointer position round-trips to logical coordinates | appkit `logical_position` | covered: `crates/native/examples/window_probe/appkit.rs:386` `check_input`, run by `crates/native/tests/macos_window_probe.rs:7` (asserts `logical_position`) | probe |
| acceptance.rs:289-295 | Requested content size is applied | appkit `set_content_size` | covered: `crates/native/examples/window_probe/appkit.rs:425` `run_with_input`, run by `crates/native/tests/macos_window_probe.rs:7` | probe |
| acceptance.rs:303-311 | Native repeat Enter does not select; disabled day click inert | Recipe | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2607` `repeat_of_a_swallowed_key_replays_the_original_verdict`, `crates/graphics/src/input_router.rs:2114` `disabled_overlap_consumes_gesture_without_hover_activation_or_focus`; lacks a calendar popup | - |
| acceptance.rs:312-339 | Native arrows, Shift+Tab/Tab roving, Space selects, focus return | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:340-363 | Native click selects leap day, clears, Escape closes | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:364-372 | Outside press opens nothing else; next press does | Recipe | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:3367` `outside_press_dismisses_only_the_topmost_overlay_when_stacked`; lacks cross-picker case | - |
| acceptance.rs:373-387 | Focus loss closes; repeats cannot reopen, fresh key can | Recipe | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:3816` `window_focus_loss_dismisses_a_popover_via_the_shared_policy`; lacks key state | - |
| acceptance.rs:389-404 | Real window resize with a press held: release inert | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:405-411 | Hidden mounts ignore a late release | Recipe | nowhere (recipe only here) | - |
| main.rs:111-132 (`--window-smoke`) | With the calendar open, three window redraws run with a renderer and laid-out regions | `Host` (main.rs), Recipe, WgpuApp surface | nowhere (closest: the workspace jobs only compile this program) | - |

Missing elsewhere:

Library behaviour that loses its only check:

- (runs in CI today) `Calendar::set_range` clamping the active date down when the new range ends before it.
- (manual acceptance only) `calendar()` painted focus ring on the roving day. Also loosely exercised by calendar-native pixel checks.
- (manual acceptance only) GPU readback of the Calendar painter. Also in calendar-native; lost only if both folders go.
- (manual acceptance only) Rejection of a foreign-window pointer event by the AppKit probe decoder. Also checked in dropdown-native.

Recipe-only behaviour (goes away with the recipe):

- Single-date picker host behaviour: opening keys, roving Tab order, `Change` callbacks, focus return.
- Stacked/covered/foreign overlay handling for two pickers.
- Stale release, held key, undersize and teardown lifecycles.
- Popup opacity, trigger ring and font-lane setup.

### carousel-native

Exercises an example-only `Recipe` and custom `WgpuRenderable` (`src/lib.rs`) over the library `Carousel` (core headless), `carousel`, `button`, `label` (graphics), `WgpuRendererRegistry` and the runtime tree.
The recipe's mount tracking, host buttons, focus order and activation exist only here.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| `input_boundaries_host_ownership_focus_recovery_and_registration` | Axis/modified keys, End, no repeat activation, focus recovery, loop, disable, host button, empty order, scene paints | `Recipe` (lib.rs), Carousel, registry | nowhere (recipe only here). Closest: `crates/core/src/headless/carousel.rs:345` `keyboard_requires_navigation_focus_and_preserves_host_keys`, `crates/core/src/headless/carousel.rs:378` `vertical_keys_loop_and_disabled_actions_respect_boundaries`, `crates/core/src/headless/carousel.rs:405` `selection_notifications_and_resize_are_normalized`; lacks modified-key bypass, focus recovery and order (model key and boundary rules are covered there) | - |
| `pointer_release_tab_and_focus_loss_do_not_leak_activation` | Release off target, Tab away, or cancel: no activation | `Recipe` (lib.rs) | nowhere (recipe only here). Closest: `crates/graphics/src/input_router.rs:2230` `drag_stays_consumed_after_the_cursor_leaves_the_control`, `crates/graphics/src/input_router.rs:2472` `window_focus_loss_cancels_pending_activation`; lacks this recipe's own router (it does not use InputRouter) | - |
| `hidden_mount_cancels_keyboard_and_pointer_before_release_and_remount` | Hiding node or ancestor tears down; stale release inert after remount | `Recipe` (lib.rs) mounted, is_hidden_at_viewport | nowhere (recipe only here). Closest: `crates/runtime/src/tree.rs:3606` `is_hidden_at_viewport_reads_an_ancestors_override_too`, `crates/graphics/src/walker.rs:19645` `hidden_class_skips_node_emission`; lacks input teardown (the hidden predicate is covered there) | - |
| `release_checks_live_mount_with_or_without_a_rebuild` | Release re-checks mount even before a repaint | `Recipe` (lib.rs) | nowhere (recipe only here) | - |
| `removal_and_reused_slot_never_adopt_the_old_recipe_or_press` | A new node in the reused slot gets no paint, hits or old press | `Recipe` (lib.rs), AppTree | nowhere (recipe only here). Closest: `crates/runtime/src/tree.rs:3845` `removed_node_slot_is_recycled_with_a_bumped_generation`; lacks recipe identity and teardown (slot generation is covered there) | - |
| `duplicate_nodes_do_not_paint_or_replace_the_associated_nodes_hits` | Second node of the same type paints nothing and keeps no state alive | `Recipe` (lib.rs) renderer | nowhere (recipe only here) | - |
| `responsive_ancestor_hide_blurs_navigation_and_blocks_input` | `hidden md:block` ancestor at small viewport blurs and blocks | `Recipe` (lib.rs) | nowhere (recipe only here). Closest: `crates/runtime/src/tree.rs:3606` `is_hidden_at_viewport_reads_an_ancestors_override_too`; lacks input blocking | - |

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| acceptance.rs:27-33, 76 | Metal adapter; mounted scene is non-blank, empty scene is blank | OffscreenRenderer, registered renderer | nowhere | - |
| acceptance.rs:83-88 | ArrowRight selects slide 2 | Carousel::navigation_key | covered: `crates/core/src/headless/carousel.rs:345` `keyboard_requires_navigation_focus_and_preserves_host_keys` | core |
| acceptance.rs:89-93 | Selected slide's own pixels change | recipe slide callback, carousel on GPU | nowhere. Closest: `crates/graphics/src/components/carousel.rs:148` `projection_keeps_model_ownership_and_only_invokes_selected_slide`; lacks pixels | - |
| acceptance.rs:96, 98 | Other axis ignored; End selects last | Carousel::navigation_key | covered: `crates/core/src/headless/carousel.rs:345` `keyboard_requires_navigation_focus_and_preserves_host_keys` | core |
| acceptance.rs:97 | Modified key not consumed | Recipe key_down | nowhere (recipe only here) | - |
| acceptance.rs:99-100 | ArrowRight on last slide is consumed and stays | Carousel::navigation_key | nowhere. Closest: `crates/core/src/headless/carousel.rs:345` `keyboard_requires_navigation_focus_and_preserves_host_keys`, `crates/core/src/headless/carousel.rs:405` `selection_notifications_and_resize_are_normalized`; lacks an ArrowRight at the upper end (lower end by key, upper end by `next()`) | - |
| acceptance.rs:102-113 | Click on Next at the end keeps focus and selection | Recipe pointer | nowhere (recipe only here). Closest: `crates/graphics/src/components/carousel.rs:173` `vertical_boundaries_disabled_empty_and_invalid_bounds`; lacks click and focus | - |
| acceptance.rs:115-123 | Vertical: other axis ignored, Up/Down loop | Carousel | covered: `crates/core/src/headless/carousel.rs:378` `vertical_keys_loop_and_disabled_actions_respect_boundaries` | core |
| acceptance.rs:124-132 | Slide button: Home not taken; click and Space each act once | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:133-142 | Host selection moves focus off the replaced slide to navigation | Recipe recover_focus | nowhere (recipe only here) | - |
| acceptance.rs:143-148 | Disabled model ignores Next and End | Carousel | covered: `crates/core/src/headless/carousel.rs:378` `vertical_keys_loop_and_disabled_actions_respect_boundaries` | core |
| acceptance.rs:149-150 | Empty model has no selection | Carousel::set_slide_count | covered: `crates/core/src/headless/carousel.rs:405` `selection_notifications_and_resize_are_normalized` | core |
| acceptance.rs:151-155 | Empty model: no slide in focus order | Recipe focus_order | nowhere (recipe only here) | - |
| acceptance.rs:162-169 | Host button acts by click and by Enter | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:170-177 | Shift+Tab/Tab order; blur cancels armed Enter | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:178-181 | One slide: neither direction available | Carousel | covered: `crates/core/src/headless/carousel.rs:426` `empty_single_and_extreme_counts_do_not_overflow`; `crates/graphics/src/components/carousel.rs:173` `vertical_boundaries_disabled_empty_and_invalid_bounds` | core, gfx |
| acceptance.rs:189-197 | Removing the focused slide restores focus and drops its hit | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:200-220 | Duplicate node paints nothing (identical pixels); original still works | Recipe renderer | nowhere (recipe only here) | - |
| acceptance.rs:221-231 | Hidden mount clears focus and hits | Recipe | nowhere (recipe only here). Closest: `crates/runtime/src/tree.rs:3606` `is_hidden_at_viewport_reads_an_ancestors_override_too`; lacks recipe teardown | - |
| acceptance.rs:232-242 | Remount: stale release inert, fresh click works | Recipe | nowhere (recipe only here) | - |
| acceptance.rs:243-258 | Removal with duplicate present: no state transfer, scene empty | Recipe | nowhere (recipe only here). Closest: `crates/runtime/src/tree.rs:3845` `removed_node_slot_is_recycled_with_a_bumped_generation`; lacks recipe state | - |
| acceptance.rs:266-271 | 1920x1440 at scale 2 gives a 960 logical width | WgpuApp::set_surface_size | covered: `crates/graphics/src/app.rs:9547` `set_surface_size_rebuilds_the_declarative_scene_with_no_stale_frame` | gfx |
| acceptance.rs:272-276 | Recipe controls present at 960 wide; suppressed, with focus cleared, below 700x700 | Recipe paint | nowhere (recipe only here) | - |
| main.rs:105-121 (`--window-smoke`) | Three window redraws run with a renderer, and the last host button is laid out | `Host` (main.rs), Recipe, WgpuApp surface | nowhere (closest: the workspace jobs only compile this program) | - |
| main.rs:137-144 (`HEADLESS`) | Without a window, the registered scene lays out the last host button | Recipe, WgpuRendererRegistry | nowhere outside this folder; its test `input_boundaries_host_ownership_focus_recovery_and_registration` asserts the same | - |

Missing elsewhere:

Library behaviour that loses its only check:

- (manual acceptance only) GPU readback of `carousel()` with a slide drawn through its callback.
- (manual acceptance only) `navigation_key` with the forward arrow at the upper non-looping end. The Rust tests of this folder press only the backward arrow at the lower end.

Recipe-only behaviour (goes away with the recipe):

- Recipe focus order, host buttons, key arm/release, pointer cancel.
- Mount lifecycle: hide, remount, removal, reused slot, duplicates.
- Focus recovery when slides change, minimum-size suppression.

### calendar-native

Exercises an example-only `Recipe` and custom `WgpuRenderable` (`src/lib.rs`) over the library `Calendar` (core headless), `calendar` painter (graphics), `WgpuRendererRegistry` and the runtime tree.
Keyboard arming, pointer capture, focus order and mount tracking exist only here.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| `registered_host_input_crosses_month_and_cancels_stale_activation` | Arrow crosses month; cancelled Enter and off-target release select nothing; click selects; node removal stops input | `Recipe` (lib.rs), Calendar, calendar() | nowhere (recipe only here). Closest: `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection`, `crates/graphics/src/components/calendar.rs:135` `normal_recipes_respect_disabled_days_and_invalid_geometry`; lacks arm/cancel, pointer release rule and teardown (month crossing is covered there) | - |

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| acceptance.rs:15-22, 36 | Metal adapter; registered scene is non-blank | OffscreenRenderer | nowhere | - |
| acceptance.rs:50-55 | ArrowRight moves Jan 31 to Feb 1 | Calendar::navigation_key | covered: `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection` | core |
| acceptance.rs:56 | Month change alters pixels | Recipe scene, calendar on GPU | nowhere. Closest: `crates/graphics/src/components/calendar.rs:135` `normal_recipes_respect_disabled_days_and_invalid_geometry`; lacks pixels | - |
| acceptance.rs:57-63 | Down, then Enter (repeat ignored) on release selects Feb 8 | Recipe key_down/key_up | nowhere (recipe only here). Closest: `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection`; lacks release-activation | - |
| acceptance.rs:64-78 | Click selects the leap day | Recipe pointer, calendar regions | nowhere (recipe only here) | - |
| acceptance.rs:79-81 | PageDown clamps to the range end | Calendar | covered: `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection` | core |
| acceptance.rs:82 | Next has no hit rect when it cannot advance | calendar() | covered: `crates/graphics/src/components/calendar.rs:135` `normal_recipes_respect_disabled_days_and_invalid_geometry` | gfx |
| acceptance.rs:83-91 | Disabled: key refused, no day is clickable | Calendar, calendar() | covered: `crates/core/src/headless/calendar.rs:483` `keyboard_crossings_clamps_and_focus_are_independent_of_selection`; `crates/graphics/src/components/calendar.rs:135` `normal_recipes_respect_disabled_days_and_invalid_geometry` | core, gfx |
| acceptance.rs:92-98 | New range clears the selection and clamps the active day | Calendar::set_range | covered: `examples/date-picker-native/src/tests.rs:123` `disabled_silhouettes_range_repair_and_navigation_clamps`, on the calendar of its picker; that test goes away if its folder does. Cleared selection also: `crates/web/tests/owner_callback_reentry.rs:65` `calendar_change_can_read_selection_through_public_select` | test (workspace-default) |
| main.rs:107-121 (`--window-smoke`) | Three window redraws run with a renderer and laid-out regions | `Host` (main.rs), Recipe, WgpuApp surface | nowhere (closest: the workspace jobs only compile this program) | - |
| main.rs:135-139 (`HEADLESS`) | Without a window, the registered scene has regions | Recipe, WgpuRendererRegistry | nowhere (closest: this folder's one Rust test, which uses the regions without a separate assertion) | - |

Missing elsewhere:

Library behaviour that loses its only check:

- (manual acceptance only) GPU readback of `calendar()` (hit rects are tested, paint state is not). Also in date-picker-native.

Recipe-only behaviour (goes away with the recipe):

- Release-to-activate keys, pointer capture, stale cancel.
- Mount removal stopping input and regions.

## Calendar, Date Picker and Dropdown on the DOM

Rule used: a row is covered only when a test that runs in CI asserts the same behaviour of the same code. Tests of the core headless models cover the model only, so rows that also need DOM wiring (focus, attributes, listeners, events) are "nowhere" and name the model test as closest. Partly covered behaviour is split into separate rows.

CI jobs: `crates/web/tests` run in `wasm32-browser-tests`; the `shadcn-parity` `verify-*` scripts run in `shadcn-parity-browser` (`verify-viewer.mjs` directly, the others through `verify-documented.mjs`); core tests run in `test`. The two browser jobs run only when code changes. No `check.mjs` in these folders runs in CI.

Line ranges in the Check column are lines of the folder's `check.mjs`. Core file names are under `crates/core/src/`.

Not counted as coverage: `verify-calendar.mjs`, `verify-dropdown-menu.mjs`, `dropdown_menu_dom.rs` and `context_menu_dom.rs` drive tree components; `overlay_conformance.rs` uses a stand-in DOM; `verify-data-table.mjs` never opens its menu; `verify-context-menu.mjs` enters `dropdown.rs` through the context-menu constructor: its hover-open and placement are context-only, and its shared Escape and click checks add nothing to the rows already cited.

### calendar-dom

No Rust tests, no measuring script and no `src/bin/acceptance.rs`; `check.mjs` is the only check.
It mounts the library `WebCalendar` (`crates/web/src/calendar.rs`) over the core `Calendar`; `src/lib.rs` only adds host hooks, with no example-only recipe.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check.mjs 108-112 | Tab order into the group: previous control, next control, then the single tabbable day (initial active date) | calendar.rs (web) + core `Calendar` | nowhere | - |
| check.mjs 109-110, 125-126 | A month control at its bound leaves the month unchanged and keeps focus on the control | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/core/src/headless/calendar.rs:452 `range_selection_notifications_and_structural_repair` (`can_previous`/`can_next` in model); lacks DOM activation and focus retention | - |
| check.mjs 113-115 | Arrow keys on a day move DOM focus across a month boundary, update the caption, and do not select | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/core/src/headless/calendar.rs:483 `keyboard_crossings_clamps_and_focus_are_independent_of_selection`; lacks DOM key routing, focus recovery, caption | - |
| check.mjs 116-117 | Native Enter and Space on a focused day select it | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:87 (synthetic `click()`); lacks keyboard activation | - |
| check.mjs 118 | A modified arrow key is not consumed by the day grid | `crates/web/src/calendar.rs` (WebCalendar) | nowhere | - |
| check.mjs 119-120, 122-123 | Home, End, PageDown move DOM focus and clamp at the range end | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/core/src/headless/calendar.rs:483; lacks DOM key routing and focus | - |
| check.mjs 121 | Clicking an enabled day selects it | calendar.rs (web) + core `Calendar` | crates/web/tests/owner_callback_reentry.rs:104-106, `calendar_change_can_read_selection_through_day_click` | `wasm32-browser-tests` |
| check.mjs 124 | Clicking an out-of-range day does not change the selection | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/core/src/headless/calendar.rs:452 (model rejects `select`); lacks the DOM click path | - |
| check.mjs 127-129 | Tab leaves the month from the active day to the next control; Shift+Tab returns to it | `crates/web/src/calendar.rs` (WebCalendar) | nowhere | - |
| check.mjs 130 | Host `select` while a day has focus moves focus to the newly selected day | `crates/web/src/calendar.rs` (WebCalendar) | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:77-78 (selection only); lacks focus recovery | - |
| check.mjs 131-132 | While disabled, arrow and Enter keys do not move or change the selection | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/core/src/headless/calendar.rs:483 and :452 (`set_disabled` in model); lacks the web `set_disabled` and DOM input | - |
| check.mjs 133 | Host `select` returns false while disabled | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/core/src/headless/calendar.rs:452; lacks the web wrapper return value | - |
| check.mjs 134 (selection) | `set_range` that excludes the selected date clears it (checked here while disabled) | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:80-83 `calendar_change_can_read_selection_through_public_select` (enabled only); lacks the disabled state | - |
| check.mjs 135 | Range repair moves DOM focus to an enabled date | `crates/web/src/calendar.rs` (WebCalendar) | nowhere. Closest: crates/core/src/headless/calendar.rs:452 (model active date); lacks DOM focus | - |
| check.mjs 136-138 | After re-enabling, keys clamp to the narrowed range and Enter selects | calendar.rs (web) + core `Calendar` | nowhere. Closest: crates/core/src/headless/calendar.rs:483; lacks DOM input after `set_range` and re-enable | - |
| check.mjs 139-140 | Day buttons expose ISO dates as accessible names | `crates/web/src/calendar.rs` (WebCalendar) | nowhere | - |
| check.mjs 141 | Exactly one day has tabindex 0 | `crates/web/src/calendar.rs` (WebCalendar) | nowhere | - |
| check.mjs 144-146 | Input was trusted, and the handled arrow key had its default prevented | `crates/web/src/calendar.rs` (WebCalendar) | nowhere | - |
| check.mjs 147-149 | Dropping the owner leaves retained DOM with no live key listeners | `crates/web/src/calendar.rs` (WebCalendar) | nowhere | - |
| check.mjs 150 | No browser exception or console error during the whole sequence | `crates/web/src/calendar.rs` (WebCalendar) | nowhere | - |

Missing elsewhere:

- Tab order into the group: previous control, next control, then the single tabbable day (initial active date) (lines 108-112)
- A month control at its bound leaves the month unchanged and keeps focus on the control (lines 109-110, 125-126)
- Arrow keys on a day move DOM focus across a month boundary, update the caption, and do not select (lines 113-115)
- Native Enter and Space on a focused day select it (lines 116-117)
- A modified arrow key is not consumed by the day grid (lines 118)
- Home, End, PageDown move DOM focus and clamp at the range end (lines 119-120, 122-123)
- Clicking an out-of-range day does not change the selection (lines 124)
- Tab leaves the month from the active day to the next control; Shift+Tab returns to it (lines 127-129)
- Host `select` while a day has focus moves focus to the newly selected day (lines 130)
- While disabled, arrow and Enter keys do not move or change the selection (lines 131-132)
- Host `select` returns false while disabled (lines 133)
- `set_range` that excludes the selected date clears it (checked here while disabled) (lines 134 (selection))
- Range repair moves DOM focus to an enabled date (lines 135)
- After re-enabling, keys clamp to the narrowed range and Enter selects (lines 136-138)
- Day buttons expose ISO dates as accessible names (lines 139-140)
- Exactly one day has tabindex 0 (lines 141)
- Input was trusted, and the handled arrow key had its default prevented (lines 144-146)
- Dropping the owner leaves retained DOM with no live key listeners (lines 147-149)
- No browser exception or console error during the whole sequence (lines 150)

### date-picker-dom

No Rust tests, no measuring script and no `src/bin/acceptance.rs`; `check.mjs` is the only check.
It mounts two library `WebDatePicker` owners (`crates/web/src/date_picker.rs`, embedding `calendar.rs`) on a shared `OverlayStack`; the foreign-overlay hook is fixture code. The viewer's date picker replaces the inner calendar and hides Clear (`set_calendar_content`), so it does not exercise either.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check.mjs 113-114 | Trigger is reachable by Tab; value starts empty | `date_picker.rs` (web) | nowhere | - |
| check.mjs 115, 125 | Native Enter or Space on the trigger opens the popup | `date_picker.rs` (web) | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:165-166, `date_picker_change_can_read_owner_through_dom_events` (synthetic `click()`); lacks keyboard activation | - |
| check.mjs 115 (focus), 122, 191, 194 | Opening moves focus to the selected date, or the last active date when empty | `date_picker.rs` (web) + calendar.rs | nowhere. Closest: examples/shadcn-parity/verify-date-picker.mjs:43-44 (focus inside a replacement calendar panel); lacks the built-in calendar and the specific date | - |
| check.mjs 116-117 | Trigger reports `aria-expanded=true` and `aria-controls` pointing at the popup | `date_picker.rs` (web) | nowhere | - |
| check.mjs 118-119 | Arrow navigation in the popup does not select | `date_picker.rs` (web) + calendar.rs | nowhere. Closest: crates/core/src/headless/calendar.rs:483; lacks DOM routing inside the popup | - |
| check.mjs 120-121, 124 (commit) | Enter or Space on a day commits that date, closes the popup and fires one change callback | `date_picker.rs` (web) | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:167-170 (same result through synthetic `click()`); lacks keyboard activation on a day | - |
| check.mjs 121, 124, 137 (focus) | Selection returns focus to the trigger | `date_picker.rs` (web) | nowhere | - |
| check.mjs 122-123 | ArrowDown on the trigger opens the popup | `date_picker.rs` (web) | nowhere. Closest: examples/shadcn-parity/verify-date-picker.mjs:85-86 (ArrowDown on a text input, handled by the viewer's own listener); lacks the library trigger handler | - |
| check.mjs 126 | Choosing the already selected date closes without a change callback | `date_picker.rs` (web) + core `DatePicker` | nowhere. Closest: crates/core/src/headless/date_picker.rs:206 `deterministic_selection_clear_dismiss_and_disabled_repair` (no callback in model); lacks dismissal in the DOM owner | - |
| check.mjs 130-133 | Modified arrow is ignored; PageDown and arrows cross months and stop at the upper bound | `date_picker.rs` (web) + calendar.rs | nowhere. Closest: crates/core/src/headless/calendar.rs:483; lacks DOM routing and modifier filter | - |
| check.mjs 134-135, 138-139 | Pressing an out-of-range day neither commits nor dismisses | `date_picker.rs` (web) + core | nowhere. Closest: crates/core/src/headless/date_picker.rs:206 (`select` rejected, stays open); lacks the DOM press path | - |
| check.mjs 136-137, 140 (commit) | Clicking an enabled day commits it and closes | `date_picker.rs` (web) | crates/web/tests/owner_callback_reentry.rs:167-170, `date_picker_change_can_read_owner_through_dom_events` | `wasm32-browser-tests` |
| check.mjs 136-137, 140 (bounds) | Both inclusive range bounds are selectable by click | `date_picker.rs` (web) | nowhere. Closest: crates/core/src/headless/date_picker.rs:206 (upper bound, model); lacks the DOM click and the lower bound | - |
| check.mjs 144-146 | Escape consumed by a descendant (`preventDefault`) does not dismiss | `date_picker.rs` (web) | nowhere | - |
| check.mjs 147 (dismiss) | Escape closes the popup | `date_picker.rs` (web) | examples/shadcn-parity/verify-viewer-overlays.mjs:244-246 (`date-picker` case, DOM pane); examples/shadcn-parity/verify-date-picker.mjs:64-65 | `shadcn-parity-browser` |
| check.mjs 147 (value, focus) | Escape keeps the value and returns focus to the trigger | `date_picker.rs` (web) | nowhere. Closest: examples/shadcn-parity/verify-viewer-overlays.mjs:244-246; lacks value and focus assertions | - |
| check.mjs 148-150 | Closing a covered picker leaves the top picker open with its focus intact | `date_picker.rs` (web) | nowhere | - |
| check.mjs 151-153 | A reopened picker paints above older popups and is the one Escape closes | `date_picker.rs` (web) | nowhere | - |
| check.mjs 154-158 | With two open, each Escape closes only the top one, returns focus to its trigger and removes one stack entry | `date_picker.rs` (web) + core `OverlayStack` | nowhere. Closest: crates/core/src/headless/date_picker.rs:246 `shared_stack_top_order_subtree_identity_and_removal`; lacks the DOM Escape listener and focus | - |
| check.mjs 159-161 | A foreign top overlay suspends the picker's Escape | `date_picker.rs` (web) | nowhere. Closest: crates/core/src/overlay.rs:1146 `only_the_topmost_entry_is_the_escape_target_when_overlays_stack`; lacks the layer listener | - |
| check.mjs 162-165 | A foreign overlay removed during the same Escape does not let it fall through to the picker | `date_picker.rs` (web) | nowhere | - |
| check.mjs 166-167 | Same, for an outside press | `date_picker.rs` (web) | nowhere | - |
| check.mjs 171-173 | Outside press closes, keeps focus on the pressed control and keeps the value | `date_picker.rs` (web) | nowhere. Closest: crates/core/src/overlay.rs:1223 `stacked_outside_press_only_ever_targets_the_topmost_entry`; lacks DOM listener and focus | - |
| check.mjs 174-175 | Tab from the last control closes the popup and moves to the next picker | `date_picker.rs` (web) | nowhere | - |
| check.mjs 176-177 | Shift+Tab from the calendar to the trigger keeps the popup open | `date_picker.rs` (web) | nowhere | - |
| check.mjs 178 | Shift+Tab out of the trigger closes the popup | `date_picker.rs` (web) | nowhere | - |
| check.mjs 179-180 (clear) | Activating Clear with a value empties it, fires the callback and closes | `date_picker.rs` (web) | crates/web/tests/owner_callback_reentry.rs:172-174 and :127 (callback asserts closed), `date_picker_change_can_read_owner_through_dom_events` | `wasm32-browser-tests` |
| check.mjs 179-180 (keyboard, focus) | Clear works from the keyboard and returns focus to the trigger | `date_picker.rs` (web) | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:172 (synthetic `click()`); lacks keyboard activation and focus | - |
| check.mjs 181-183 | Clear with an empty value closes without a callback | `date_picker.rs` (web) | nowhere. Closest: crates/core/src/headless/date_picker.rs:206 (no callback in model); lacks dismissal in the DOM owner | - |
| check.mjs 186-188 | Disabling closes the popup; `open()` returns false and a trigger click does nothing | `date_picker.rs` (web) | nowhere. Closest: crates/core/src/headless/date_picker.rs:206; lacks the web `set_disabled`, trigger attribute and click | - |
| check.mjs 189 | While disabled, `select` and `clear` return false | `date_picker.rs` (web) + core | nowhere. Closest: crates/core/src/headless/date_picker.rs:206 (model rejects); lacks the web wrapper return values | - |
| check.mjs 190, 192-193 | Range update while disabled keeps a still-valid selection and clears an invalid one | `date_picker.rs` (web) | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:154-157 (enabled only); crates/core/src/headless/date_picker.rs:206 (model); lacks the web `set_range` while disabled | - |
| check.mjs 191, 194-196 | Re-enabling does not leave stale focus; a repaired active date is focused and selectable | `date_picker.rs` (web) + calendar.rs | nowhere. Closest: crates/core/src/headless/date_picker.rs:206; lacks DOM focus and keys | - |
| check.mjs 207-209 | Removing the trigger closes the popup; `open()` is refused | `date_picker.rs` (web) | nowhere | - |
| check.mjs 210-212 | `aria-disabled` on the trigger closes the popup; `open()` is refused | `date_picker.rs` (web) | nowhere | - |
| check.mjs 213-214 | Hiding the trigger closes the popup | `date_picker.rs` (web) | nowhere | - |
| check.mjs 215-216 | A restored trigger works again and receives focus on close | `date_picker.rs` (web) | nowhere | - |
| check.mjs 217-219 | A trigger disabled during the selecting click does not receive focus | `date_picker.rs` (web) | nowhere | - |
| check.mjs 220-223 | A trigger moved outside its owner closes the popup and cannot reopen it | `date_picker.rs` (web) | nowhere | - |
| check.mjs 226-228 (day) | Day buttons expose ISO dates as accessible names | `date_picker.rs` (web) + calendar.rs | nowhere | - |
| check.mjs 228 (trigger) | Trigger accessible name includes the label and the selected value | `date_picker.rs` (web) | nowhere. Closest: crates/web/tests/owner_callback_reentry.rs:131-136 (visible trigger text); lacks the `aria-label` | - |
| check.mjs 229 | Exactly one day has tabindex 0 | calendar.rs (web) + core `Calendar` | nowhere | - |
| check.mjs 230-235 | On viewport resize the open popup is re-placed inside it, day nodes are not recreated and focus stays | `date_picker.rs` (web) | nowhere. Closest: examples/shadcn-parity/verify-date-picker.mjs:59-63 and :103-113 (fit at open, replacement panel); lacks resize while open, node stability | - |
| check.mjs 240-241 | Input was trusted, and the handled arrow key had its default prevented | `date_picker.rs` (web) | nowhere | - |
| check.mjs 242-243 | Dropping one owner removes only its own stack entry | `date_picker.rs` (web) | nowhere | - |
| check.mjs 244-248 | The dropped owner's retained trigger and calendar have no listeners | `date_picker.rs` (web) + calendar.rs | nowhere | - |
| check.mjs 249-250 | Dropping the last owner; later Escape and outside press raise no error | `date_picker.rs` (web) | nowhere | - |
| check.mjs 252 | No browser exception or console error during the whole sequence | `date_picker.rs` (web) | nowhere | - |

Missing elsewhere:

- Trigger is reachable by Tab; value starts empty (lines 113-114)
- Native Enter or Space on the trigger opens the popup (lines 115, 125)
- Opening moves focus to the selected date, or the last active date when empty (lines 115 (focus), 122, 191, 194)
- Trigger reports `aria-expanded=true` and `aria-controls` pointing at the popup (lines 116-117)
- Arrow navigation in the popup does not select (lines 118-119)
- Enter or Space on a day commits that date, closes the popup and fires one change callback (lines 120-121, 124 (commit))
- Selection returns focus to the trigger (lines 121, 124, 137 (focus))
- ArrowDown on the trigger opens the popup (lines 122-123)
- Choosing the already selected date closes without a change callback (lines 126)
- Modified arrow is ignored; PageDown and arrows cross months and stop at the upper bound (lines 130-133)
- Pressing an out-of-range day neither commits nor dismisses (lines 134-135, 138-139)
- Both inclusive range bounds are selectable by click (lines 136-137, 140)
- Escape consumed by a descendant (`preventDefault`) does not dismiss (lines 144-146)
- Escape keeps the value and returns focus to the trigger (lines 147 (value, focus))
- Closing a covered picker leaves the top picker open with its focus intact (lines 148-150)
- A reopened picker paints above older popups and is the one Escape closes (lines 151-153)
- With two open, each Escape closes only the top one, returns focus to its trigger and removes one stack entry (lines 154-158)
- A foreign top overlay suspends the picker's Escape (lines 159-161)
- A foreign overlay removed during the same Escape does not let it fall through to the picker (lines 162-165)
- Same, for an outside press (lines 166-167)
- Outside press closes, keeps focus on the pressed control and keeps the value (lines 171-173)
- Tab from the last control closes the popup and moves to the next picker (lines 174-175)
- Shift+Tab from the calendar to the trigger keeps the popup open (lines 176-177)
- Shift+Tab out of the trigger closes the popup (lines 178)
- Clear works from the keyboard and returns focus to the trigger (lines 179-180 (keyboard, focus))
- Clear with an empty value closes without a callback (lines 181-183)
- Disabling closes the popup; `open()` returns false and a trigger click does nothing (lines 186-188)
- While disabled, `select` and `clear` return false (lines 189)
- Range update while disabled keeps a still-valid selection and clears an invalid one (lines 190, 192-193)
- Re-enabling does not leave stale focus; a repaired active date is focused and selectable (lines 191, 194-196)
- Removing the trigger closes the popup; `open()` is refused (lines 207-209)
- `aria-disabled` on the trigger closes the popup; `open()` is refused (lines 210-212)
- Hiding the trigger closes the popup (lines 213-214)
- A restored trigger works again and receives focus on close (lines 215-216)
- A trigger disabled during the selecting click does not receive focus (lines 217-219)
- A trigger moved outside its owner closes the popup and cannot reopen it (lines 220-223)
- Day buttons expose ISO dates as accessible names (lines 226-228 (day))
- Trigger accessible name includes the label and the selected value (lines 228 (trigger))
- Exactly one day has tabindex 0 (lines 229)
- On viewport resize the open popup is re-placed inside it, day nodes are not recreated and focus stays (lines 230-235)
- Input was trusted, and the handled arrow key had its default prevented (lines 240-241)
- Dropping one owner removes only its own stack entry (lines 242-243)
- The dropped owner's retained trigger and calendar have no listeners (lines 244-248)
- Dropping the last owner; later Escape and outside press raise no error (lines 249-250)
- No browser exception or console error during the whole sequence (lines 252)

### dropdown-dom

No Rust tests, no measuring script and no `src/bin/acceptance.rs`; `check.mjs` is the only check.
It mounts library `WebDropdown` owners on one `WebDropdownLayer` (`crates/web/src/dropdown.rs`) over core `Dropdown`/`MenuList`; `src/lib.rs` only supplies models and callbacks. The `--case=` flags select subsets of the same script.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check.mjs 122 | One set of five global listeners is shared by all mounts | `dropdown.rs` (web) | nowhere | - |
| check.mjs 123 | Element IDs are unique across mounts | `dropdown.rs` (web) | nowhere | - |
| check.mjs 130-145 `stale-key-target` | Enter or Space acts on neither row when capture moved focus between child rows | `dropdown.rs` (web) | nowhere | - |
| check.mjs 147-157 `stale-key-target` | Right does not open a branch that received focus after the key was dispatched | `dropdown.rs` (web) | nowhere | - |
| check.mjs 158-167 `stale-key-target` | A child key cannot confirm a root row that received focus during capture | `dropdown.rs` (web) | nowhere | - |
| check.mjs 170-193 `focus-peer` | A peer opened from a focus handler (root or child row) takes over; displaced DOM state reconciles; Escape returns to the peer trigger | `dropdown.rs` (web) | nowhere | - |
| check.mjs 194-211 `focus-peer` | Same for a peer opened from a window capture `focusin` | `dropdown.rs` (web) | nowhere | - |
| check.mjs 214-226 `focus-redirect` | A focus handler redirecting to another child row changes which row Enter confirms | `dropdown.rs` (web) | nowhere | - |
| check.mjs 227-235 `focus-redirect` | A focus handler redirecting outside dismisses the whole menu path | `dropdown.rs` (web) | nowhere | - |
| check.mjs 238-258 `callback-focus` | A child action callback that moves focus outside keeps it; the old trigger is never refocused; fires once | `dropdown.rs` (web) | nowhere | - |
| check.mjs 238-262 `callback-drop` | A child action callback may drop its own owner; other owners still work | `dropdown.rs` (web) | nowhere | - |
| check.mjs 276-282 | Right on a branch opens the child, focuses its first enabled row and fires no callback | `dropdown.rs` (web) + core `Dropdown` | nowhere. Closest: crates/core/src/headless/dropdown.rs:305 `nested_keyboard_routes_selection_and_activation_to_the_owning_list`; lacks DOM focus and visibility | - |
| check.mjs 283-297 | Submenu ARIA wiring and tab order; accessibility tree shows child inside root, disabled rows, only the open path | `dropdown.rs` (web) | nowhere | - |
| check.mjs 298-305 | Child Up/Down wrap past disabled rows, parent selection unchanged; Right on a leaf does nothing | `dropdown.rs` (web) + core | nowhere. Closest: crates/core/src/headless/dropdown.rs:305; lacks DOM focus movement | - |
| check.mjs 306-315 | Left or Escape closes only the child and refocuses its parent row; Space reopens; second Escape restores the trigger | `dropdown.rs` (web) + core | nowhere. Closest: crates/core/src/headless/dropdown.rs:344 `closing_a_child_restores_its_parent_and_reopening_resets_selection`; lacks DOM focus and the DOM Escape routing | - |
| check.mjs 317-321 | Keyboard activation in the child invokes only the child action once, closes both levels, focuses the trigger | `dropdown.rs` (web) + core | nowhere. Closest: crates/core/src/headless/dropdown.rs:305; lacks DOM activation and focus | - |
| check.mjs 322-329 | A disabled branch cannot open by pointer or keyboard, or take pointer focus | `dropdown.rs` (web) + core | nowhere. Closest: crates/core/src/headless/dropdown.rs:376 `disabled_branches_and_unavailable_child_actions_cannot_confirm`; lacks DOM pointer and key paths | - |
| check.mjs 330-336 | Pointer opens a branch; a disabled child cannot take focus by pointer or confirm by key | `dropdown.rs` (web) | nowhere. Closest: crates/core/src/headless/dropdown.rs:376; lacks DOM paths | - |
| check.mjs 337-344 | Pointer movement over a parent leaf does not steal child focus; moving in the child highlights; clicking the open branch confirms nothing | `dropdown.rs` (web) | nowhere | - |
| check.mjs 345-348 | Pointer click on a child row invokes it once and closes both levels | `dropdown.rs` (web) | nowhere | - |
| check.mjs 350-357 | Clicking another branch replaces the child; a root leaf routes to the root callback | `dropdown.rs` (web) | nowhere. Closest: crates/core/src/headless/dropdown.rs:305 (root and child callback routing in model); lacks DOM clicks | - |
| check.mjs 358-374 | Empty and all-disabled submenus focus their container and cannot confirm | `dropdown.rs` (web) + core | nowhere. Closest: crates/core/src/headless/dropdown.rs:376; lacks DOM container focus | - |
| check.mjs 376-384 | Tab, outside press and outside focus dismiss both levels | `dropdown.rs` (web) | nowhere | - |
| check.mjs 386-405 | Opening another mount by pointer closes the first tree; the peer owns its own submenu | `dropdown.rs` (web) | nowhere | - |
| check.mjs 406-411 | A child callback may synchronously open another mount, which keeps focus | `dropdown.rs` (web) | nowhere | - |
| check.mjs 413-421 | Submenu flips and clamps at the viewport edge | `dropdown.rs` (web) + core `place_anchored` | nowhere. Closest: crates/core/src/overlay.rs:1095 `element_anchor_clamps_into_viewport_when_no_side_fits`; lacks submenu wiring | - |
| check.mjs 422-427 | Unmounting removes both levels; the remaining mount still works | `dropdown.rs` (web) | nowhere | - |
| check.mjs 430-431, 577-579 | Input was trusted; arrow keys consumed, Tab left to the browser | `dropdown.rs` (web) | nowhere | - |
| check.mjs 434-448 `outside-press` | A captured press on a non-focusable outside target that stops propagation and prevents default still dismisses and returns focus | `dropdown.rs` (web) | nowhere. Closest: crates/core/src/overlay.rs:1223; lacks the capture listener | - |
| check.mjs 450-461 `focus-departure` | Focus moving outside dismisses even if the target stops `focusin`, and stays at the destination | `dropdown.rs` (web) | nowhere. Closest: crates/core/src/overlay.rs:1239 `focus_loss_dismisses_a_popover_when_focus_leaves_its_owned_set`; lacks the capture listener | - |
| check.mjs 463-489 `cross-mount` | An action may drop another mount and open a third, by Enter, Space or pointer; one callback; the new menu keeps overlay and focus | `dropdown.rs` (web) | nowhere | - |
| check.mjs 495-498 (expanded state) | Trigger sets `aria-expanded=true` when opened | `dropdown.rs` (web) | examples/shadcn-parity/verify-viewer.mjs:190 (`verifyMenus`, DOM pane); examples/shadcn-parity/verify-avatar.mjs:80-82 | `shadcn-parity-browser` |
| check.mjs 495-498 (Enter) | Native Enter on a Tab-reached trigger opens and focuses the first enabled row | `dropdown.rs` (web) | nowhere. Closest: examples/shadcn-parity/verify-avatar.mjs:101-103 (ArrowDown, not Enter); lacks Enter activation | - |
| check.mjs 499-501 | Down/Up skip a disabled row and wrap in the DOM | `dropdown.rs` (web) + core `MenuList` | nowhere. Closest: crates/core/src/headless/menu_list.rs:600 `move_down_skips_a_disabled_item_in_the_middle`, :616; examples/shadcn-parity/verify-avatar.mjs:104-105 (one step, no wrap); lacks DOM focus with skip and wrap | - |
| check.mjs 502-504 (action) | Enter or Space on a row invokes the action once with its index | `dropdown.rs` (web) + core | nowhere. Closest: crates/web/tests/dropdown_dom.rs:92-93 (click only); examples/shadcn-parity/verify-avatar.mjs:106-107 (closes, no action check); lacks keyboard invocation of the callback | - |
| check.mjs 502 (close) | Enter on a focused row closes the menu | `dropdown.rs` (web) | examples/shadcn-parity/verify-avatar.mjs:106-107 | `shadcn-parity-browser` |
| check.mjs 502-504 (focus) | After keyboard confirm, focus returns to the trigger | `dropdown.rs` (web) | nowhere. Closest: examples/shadcn-parity/verify-avatar.mjs:106-107 (Enter closes); lacks a focus assertion | - |
| check.mjs 505 | ArrowUp on the trigger opens at the last enabled row | `dropdown.rs` (web) | nowhere | - |
| check.mjs 506 | Escape from a row closes and returns focus to the trigger | `dropdown.rs` (web) | examples/shadcn-parity/verify-viewer.mjs:193-194 (`verifyMenus`); examples/shadcn-parity/verify-avatar.mjs:93-99 | `shadcn-parity-browser` |
| check.mjs 507-508 | Escape with focus back on the trigger also closes | `dropdown.rs` (web) | nowhere | - |
| check.mjs 509-512 | Tab and Shift+Tab close and continue traversal from the trigger | `dropdown.rs` (web) | nowhere | - |
| check.mjs 513, 519 (open and close) | Click on the trigger opens; click on a row closes | `dropdown.rs` (web) | crates/web/tests/dropdown_dom.rs:90-95, `destructive_variant_is_item_metadata_and_uses_production_styles`; examples/shadcn-parity/verify-avatar.mjs:108-110 | `wasm32-browser-tests`, `shadcn-parity-browser` |
| check.mjs 514-516 | A disabled row cannot be activated, selected or focused by pointer | `dropdown.rs` (web) + core | nowhere. Closest: crates/core/src/headless/dropdown.rs:413 `pointer_selection_guards_disabled_and_invalid_rows_and_confirms_once`; lacks DOM pointer events and focus | - |
| check.mjs 517-518 | Pointer movement highlights the row under it | `dropdown.rs` (web) | nowhere | - |
| check.mjs 519-520 (callback) | Pointer click invokes the action with the row index | `dropdown.rs` (web) | crates/web/tests/dropdown_dom.rs:92-93, same test | `wasm32-browser-tests` |
| check.mjs 519-520 (once, focus) | Pointer click invokes exactly once and returns focus to the trigger | `dropdown.rs` (web) | nowhere. Closest: crates/core/src/headless/dropdown.rs:413 (once, model); lacks DOM invocation count and focus | - |
| check.mjs 521-522 | Opening a second menu closes the first; each keeps its own state | `dropdown.rs` (web) | nowhere. Closest: examples/shadcn-parity/verify-breadcrumb.mjs:35-46 (three menus, one at a time, Escape between); lacks switching while open | - |
| check.mjs 523 | Focus moving outside closes and is preserved | `dropdown.rs` (web) | nowhere. Closest: crates/core/src/overlay.rs:1239; lacks DOM listener | - |
| check.mjs 524 | Outside press on another control closes and leaves focus there | `dropdown.rs` (web) | nowhere. Closest: crates/core/src/overlay.rs:1223; lacks DOM listener | - |
| check.mjs 525 | A second click on the trigger closes without reopening | `dropdown.rs` (web) | nowhere. Closest: crates/web/tests/dropdown_dom.rs:99-101 (second click with no state assertion); lacks the closed assertion | - |
| check.mjs 526-530 | Disabled-only and empty menus focus the container and cannot confirm; Escape refocuses | `dropdown.rs` (web) + core | nowhere. Closest: crates/core/src/headless/dropdown.rs:376 (submenu form, model); lacks root menu in DOM | - |
| check.mjs 531-536 | Accessibility tree: menu named by trigger, disabled item exposed, closed menus excluded | `dropdown.rs` (web) | nowhere | - |
| check.mjs 540-543 | Popup flips above and clamps at the bottom/right viewport edge | `dropdown.rs` (web) + core `place_anchored` | nowhere. Closest: examples/shadcn-parity/verify-avatar.mjs:84-86 (horizontal fit only); crates/core/src/overlay.rs:1086 and :1095 (flip and clamp math only); lacks flip in the DOM owner | - |
| check.mjs 544-546 | Resize re-places the open popup | `dropdown.rs` (web) | nowhere | - |
| check.mjs 549-552 | Scroll re-anchors the open popup to the trigger | `dropdown.rs` (web) | nowhere | - |
| check.mjs 555-557 | A root action may drop its own owner and its DOM | `dropdown.rs` (web) | nowhere | - |
| check.mjs 558-565 | Unmounting an open menu leaves retained DOM closed and inert | `dropdown.rs` (web) | nowhere | - |
| check.mjs 566-572 | Removing other mounts keeps the active overlay, focus, listeners and actions | `dropdown.rs` (web) | nowhere | - |
| check.mjs 573-574 | Dropping the last owner removes the global listeners and all DOM | `dropdown.rs` (web) | nowhere | - |
| check.mjs 580 | No browser exception or console error during the whole sequence | `dropdown.rs` (web) | nowhere | - |

Missing elsewhere:

- One set of five global listeners is shared by all mounts (lines 122)
- Element IDs are unique across mounts (lines 123)
- Enter or Space acts on neither row when capture moved focus between child rows (lines 130-145)
- Right does not open a branch that received focus after the key was dispatched (lines 147-157)
- A child key cannot confirm a root row that received focus during capture (lines 158-167)
- A peer opened from a focus handler (root or child row) takes over; displaced DOM state reconciles; Escape returns to the peer trigger (lines 170-193)
- Same for a peer opened from a window capture `focusin` (lines 194-211)
- A focus handler redirecting to another child row changes which row Enter confirms (lines 214-226)
- A focus handler redirecting outside dismisses the whole menu path (lines 227-235)
- A child action callback that moves focus outside keeps it; the old trigger is never refocused; fires once (lines 238-258)
- A child action callback may drop its own owner; other owners still work (lines 238-262)
- Right on a branch opens the child, focuses its first enabled row and fires no callback (lines 276-282)
- Submenu ARIA wiring and tab order; accessibility tree shows child inside root, disabled rows, only the open path (lines 283-297)
- Child Up/Down wrap past disabled rows, parent selection unchanged; Right on a leaf does nothing (lines 298-305)
- Left or Escape closes only the child and refocuses its parent row; Space reopens; second Escape restores the trigger (lines 306-315)
- Keyboard activation in the child invokes only the child action once, closes both levels, focuses the trigger (lines 317-321)
- A disabled branch cannot open by pointer or keyboard, or take pointer focus (lines 322-329)
- Pointer opens a branch; a disabled child cannot take focus by pointer or confirm by key (lines 330-336)
- Pointer movement over a parent leaf does not steal child focus; moving in the child highlights; clicking the open branch confirms nothing (lines 337-344)
- Pointer click on a child row invokes it once and closes both levels (lines 345-348)
- Clicking another branch replaces the child; a root leaf routes to the root callback (lines 350-357)
- Empty and all-disabled submenus focus their container and cannot confirm (lines 358-374)
- Tab, outside press and outside focus dismiss both levels (lines 376-384)
- Opening another mount by pointer closes the first tree; the peer owns its own submenu (lines 386-405)
- A child callback may synchronously open another mount, which keeps focus (lines 406-411)
- Submenu flips and clamps at the viewport edge (lines 413-421)
- Unmounting removes both levels; the remaining mount still works (lines 422-427)
- Input was trusted; arrow keys consumed, Tab left to the browser (lines 430-431, 577-579)
- A captured press on a non-focusable outside target that stops propagation and prevents default still dismisses and returns focus (lines 434-448)
- Focus moving outside dismisses even if the target stops `focusin`, and stays at the destination (lines 450-461)
- An action may drop another mount and open a third, by Enter, Space or pointer; one callback; the new menu keeps overlay and focus (lines 463-489)
- Native Enter on a Tab-reached trigger opens and focuses the first enabled row (lines 495-498 (Enter))
- Down/Up skip a disabled row and wrap in the DOM (lines 499-501)
- Enter or Space on a row invokes the action once with its index (lines 502-504 (action))
- After keyboard confirm, focus returns to the trigger (lines 502-504 (focus))
- ArrowUp on the trigger opens at the last enabled row (lines 505)
- Escape with focus back on the trigger also closes (lines 507-508)
- Tab and Shift+Tab close and continue traversal from the trigger (lines 509-512)
- A disabled row cannot be activated, selected or focused by pointer (lines 514-516)
- Pointer movement highlights the row under it (lines 517-518)
- Pointer click invokes exactly once and returns focus to the trigger (lines 519-520 (once, focus))
- Opening a second menu closes the first; each keeps its own state (lines 521-522)
- Focus moving outside closes and is preserved (lines 523)
- Outside press on another control closes and leaves focus there (lines 524)
- A second click on the trigger closes without reopening (lines 525)
- Disabled-only and empty menus focus the container and cannot confirm; Escape refocuses (lines 526-530)
- Accessibility tree: menu named by trigger, disabled item exposed, closed menus excluded (lines 531-536)
- Popup flips above and clamps at the bottom/right viewport edge (lines 540-543)
- Resize re-places the open popup (lines 544-546)
- Scroll re-anchors the open popup to the trigger (lines 549-552)
- A root action may drop its own owner and its DOM (lines 555-557)
- Unmounting an open menu leaves retained DOM closed and inert (lines 558-565)
- Removing other mounts keeps the active overlay, focus, listeners and actions (lines 566-572)
- Dropping the last owner removes the global listeners and all DOM (lines 573-574)
- No browser exception or console error during the whole sequence (lines 580)

## Dialog, Sheet and Carousel on the DOM

CI jobs cited: `wasm32-browser-tests` (`wasm-pack test crates/web`, on code changes), `shadcn-parity-browser` (on code changes; component verifiers run through `examples/shadcn-parity/verify-documented.mjs`), `browser-scripts` (main, and PRs labelled `ci:scripts`). Core unit tests run in the `test` job.

None of the three folders has a Rust test or a `src/bin/acceptance.rs`. None of their own checks run in CI (the dialog-dom harness mode does, for other components' scripts). The crates are workspace members, so the workspace jobs compile their Rust.

### dialog-dom

Exercises `crates/web/src/dialog.rs` (WebDialog, WebDialogLayer), `crates/web/src/drawer.rs` (WebDrawer), and, for popups inside a dialog, `crates/web/src/render/{menubar,combobox,popover,popup}.rs`. `src/lib.rs` and `src/drawer.rs` only wire these up for the browser scripts.

Harness mode: when `check.mjs` is given a `--<name>` flag it does not load this folder's recipe. It serves the web showcase, runs `check<Name>` imported from `examples/web-showcase/check-<name>.mjs`, then for entries with `samples` navigates to the sample's fragment at two viewport sizes and asserts the first sample is in view, and finally asserts no browser errors. `examples/web-showcase/run-browser-checks.sh` runs 20 scripts this way in `browser-scripts`. `check.mjs` also statically imports `./check-drawer.mjs`, so deleting the folder, or only that file, breaks that CI job until the harness is moved.

#### `check.mjs` with a flag (harness mode)

The assertions of the 20 scripts belong to `examples/web-showcase` and stay with it. These are the harness's own; they run in CI today, in `browser-scripts`.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check.mjs:139-161 | Loading the page with a fragment shows the first sample of Kbd, Typography, Slider, Toggle and Toggle Group inside the viewport, at 1024x400 and 360x469 | web showcase page and fragment scroll | nowhere for these five (closest: examples/web-showcase/check-input-group.mjs:215 and check-item.mjs:148, same behaviour for Input Group and Item) | - |
| check.mjs:127, 163 | No browser exception or Rust error while any of the 20 scripts runs | web showcase | nowhere for these 20 (closest: examples/web-showcase/check-resizable.mjs:95, same assertion for the scripts it starts) | - |

#### `check.mjs` without a flag

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check.mjs:194 | Two dialogs get distinct title and description ids | dialog.rs | nowhere | - |
| check.mjs:202-203, 212 | Trusted Enter and Space on the trigger button open the dialog | dialog.rs | nowhere (closest: examples/shadcn-parity/verify-attachment.mjs:91-92 opens with Enter; no Space) | - |
| check.mjs:203 | Initial focus is the Close button | dialog.rs | examples/web-showcase/check-sidebar.mjs:160-163 (through WebSidebar) | browser-scripts |
| check.mjs:204-205 | Opening pushes one overlay-stack entry and sets `aria-expanded=true` on the trigger | dialog.rs | nowhere (model: crates/core/tests/dialog_lifecycle.rs:88; no DOM) | - |
| check.mjs:206-209 | Tab and Shift+Tab wrap at both ends | dialog.rs | examples/web-showcase/check-sidebar.mjs:178-182 | browser-scripts |
| check.mjs:210 | Enter on an ordinary button does not close or confirm | dialog.rs | nowhere | - |
| check.mjs:211 | Escape closes and returns focus to the trigger | dialog.rs | examples/shadcn-parity/verify-dialog.mjs:85-88 (retained Dialog, render/dialog.rs); check-sidebar.mjs:189-193 | shadcn-parity-browser, browser-scripts |
| check.mjs:213 | Close button click closes and returns focus | dialog.rs | examples/web-showcase/check-sidebar.mjs:219-223 | browser-scripts |
| check.mjs:211, 220-221, 297, 364, 737 | `on_close` reports the right reason (escape, cancel, confirm, outside, unmount) | dialog.rs | nowhere (model: dialog_lifecycle.rs:173, :268) | - |
| check.mjs:216-217 | `open_from` restores the actual opener, not the default trigger | dialog.rs | nowhere | - |
| check.mjs:218 | `open()` restores the focus captured at open time | dialog.rs | nowhere | - |
| check.mjs:219-220 | Cancel and Confirm requests from owned controls close the dialog | dialog.rs `request_close` | nowhere (model: dialog_lifecycle.rs:173) | - |
| check.mjs:224-233 | Escape that is consumed by a descendant, modified or composing does not close | dialog.rs | nowhere | - |
| check.mjs:235-240, 244 | `on_close` can reopen synchronously; held Escape and the queued native close do not close the new life | dialog.rs | nowhere (model: dialog_lifecycle.rs:88) | - |
| check.mjs:242-243 | Stale generation and non-owned control are rejected by `request_close` | dialog.rs | nowhere | - |
| check.mjs:247-249 | A click cannot close a life that replaced the one it was aimed at | dialog.rs | nowhere | - |
| check.mjs:252-256 | Nested dialogs: only the top closes; focus returns to the parent's control; already-open is a no-op | dialog.rs | nowhere (model: dialog_lifecycle.rs:206) | - |
| check.mjs:257-259 | Closing a covered parent keeps top focus; removed parent control is not restored | dialog.rs | nowhere (model: dialog_lifecycle.rs:299) | - |
| check.mjs:262-268 | A foreign overlay-stack entry suspends Escape, including the press that releases it | dialog.rs | nowhere | - |
| check.mjs:269-282 | A foreign entry released during pointerdown: that gesture does not dismiss or click through; the next one does | dialog.rs | nowhere | - |
| check.mjs:283-285 | Closing while covered leaves focus in a foreign native modal | dialog.rs | nowhere (closest: check-sidebar.mjs:225-255 keeps Tab and Escape with a foreign native modal; never closes while covered) | - |
| check.mjs:289-291 | Secondary press and press inside the panel do not close | dialog.rs | nowhere | - |
| check.mjs:292-299 | Outside-press close with synchronous reopen: the same release and click neither close again nor click through | dialog.rs | nowhere | - |
| check.mjs:292-293 | Primary press on the backdrop dismisses | dialog.rs | examples/shadcn-parity/verify-dialog.mjs:97-101; check-sidebar.mjs:195-203 (also no click-through) | shadcn-parity-browser, browser-scripts |
| check.mjs:302-322 | Popover with Combobox in a dialog: Escape closes the combobox, then the popover; the dialog stays | dialog.rs, render/popover.rs, combobox.rs | nowhere | - |
| check.mjs:323-333 | Three backdrop presses close Combobox, then Popover, then Dialog | same, popup backdrop claim | nowhere | - |
| checkPopupOwners, check-popover.mjs:198-205 (run only from check.mjs:336) | Independent popover roots: the last opened takes the outside press, in either order | render/popover.rs, popup.rs | nowhere (check-popover.mjs `checkPopover`, run in CI, covers only a parent/child pair; it does not call this function) | - |
| checkPopupOwners, check-popover.mjs:206-224 | Updating an older combobox does not promote it above a newer popover | popup.rs, combobox.rs | nowhere | - |
| checkPopupOwners, check-popover.mjs:225-238 | A child popover mounted after its parent still takes the press first | popup.rs | nowhere | - |
| checkPopupOwners, check-popover.mjs:239-248 | A popover disposed during a press does not pass it on; window, document and visualViewport listeners return to baseline | popover.rs, popup.rs | nowhere | - |
| checkPopupOwners, check-popover.mjs:250-265 | Without `visualViewport` the panel is sized to the layout viewport | popover.rs | nowhere | - |
| check.mjs:339-349 | Menubar in a dialog: pressing an ordinary control closes the menu and keeps focus on the control | render/menubar.rs | nowhere (closest: check-menubar.mjs:129-134, not in a modal) | - |
| check.mjs:350-366 | Menubar in a dialog: first backdrop press closes only the menu and restores its trigger; the second closes the dialog | menubar.rs, dialog.rs | nowhere | - |
| check.mjs:369-388 | Combobox in a dialog: an ordinary control receives the trusted gesture after the listbox closes | render/combobox.rs | nowhere (closest: check-menubar.mjs:206-219, not in a modal) | - |
| check.mjs:390-421 | Combobox in a dialog: first backdrop press closes the list keeping focus and draft; the second closes the dialog without selecting | combobox.rs, dialog.rs | nowhere | - |
| check.mjs:423-429 | Same at 320px after keyboard reopen | combobox.rs, dialog.rs | nowhere | - |
| check.mjs:432-452 | Same for backdrop points within a fraction of a pixel of the dialog's right and bottom edges | dialog.rs `pointer_point`, combobox.rs | nowhere | - |
| check.mjs:454-460 | A combobox in a covered dialog cannot claim the top dialog's backdrop press | dialog.rs `claim_popup_backdrop` | nowhere | - |
| check.mjs:461-476 | Combobox moved into a closed shadow root inside a dialog keeps the editor on backdrop press; Escape works after reopen | combobox.rs, dialog.rs | nowhere (closest: crates/web/tests/combobox_dom.rs:459 `inside_pointer_events_survive_closed_shadow_retargeting`; no modal) | - |
| check.mjs:493-523 | Menubar in open and closed shadow roots: command click runs once, closes, restores the trigger | menubar.rs | nowhere | - |
| check.mjs:524-536 | Shadow-root menubar: outside press dismisses in capture even if propagation is stopped; focus stays on the target | menubar.rs | nowhere (combobox_dom.rs:542 covers combobox.rs only) | - |
| check.mjs:537-564 | Nested closed shadow roots: commands still run; a press on host padding dismisses without a focus change | menubar.rs | nowhere (combobox_dom.rs:542 covers combobox.rs only) | - |
| check.mjs:566-585 | Host capture that stops propagation: internal press still waits for click; padding press dismisses before release | menubar.rs | nowhere | - |
| check.mjs:587-618 | Reentrant synthetic pointerdown cannot cancel a trusted host-press dismissal; its coordinates are not hit-tested | menubar.rs | nowhere (combobox_dom.rs:495 covers combobox.rs only) | - |
| check.mjs:620-660 | Fractional host/row edges are resolved without truncation, with and without stopped capture | menubar.rs | nowhere (examples/web-showcase/check-combobox.mjs:136-144 covers combobox.rs only) | - |
| check.mjs:662-671 | A pending host press cannot dismiss a reopened menu | menubar.rs | nowhere | - |
| check.mjs:673-685 | Disposing during host capture causes no late dismissal | menubar.rs | nowhere | - |
| check.mjs:687-695 | Shadow-root menubar teardown removes all listeners | menubar.rs | nowhere (closest: crates/web/tests/menubar_dom.rs:34 asserts a disposed trigger is inert; no listener count) | - |
| check.mjs:698-702 (aria-disabled) | An `aria-disabled` opener is not refocused | dialog.rs | examples/web-showcase/check-sidebar.mjs:255-260 | browser-scripts |
| check.mjs:698-702 (disabled, hidden, inert) | A `disabled`, `hidden` or `inert` opener is not refocused | dialog.rs | nowhere (model: dialog_lifecycle.rs:494) | - |
| check.mjs:703-704 | A replacement element with the same HTML id is not refocused | dialog.rs | examples/web-showcase/check-sidebar.mjs:261-269 | browser-scripts |
| check.mjs:705-706 | Disabling the focused control while open repairs focus to Close | dialog.rs | nowhere | - |
| check.mjs:707-711 | With no eligible content the panel takes focus and keeps Tab | dialog.rs | nowhere | - |
| check.mjs:715-716 | AX tree exposes the dialog's name | dialog.rs | examples/web-showcase/check-sidebar.mjs:175-176 | browser-scripts |
| check.mjs:716-718 | AX tree exposes description, heading and named Close button | dialog.rs | nowhere | - |
| check.mjs:719 | Background is inert while open | dialog.rs (native modal) | examples/web-showcase/check-sidebar.mjs:184-185 | browser-scripts |
| check.mjs:720-721 | Default-styled panel fits a 320x480 viewport | dialog.rs | nowhere (the Sidebar user removes the panel style) | - |
| check.mjs:727-734 | Dropping an owner removes its stack entry and its trigger and Close listeners | dialog.rs | nowhere (closest: check-sidebar.mjs:270-291 tests WebSidebar drop) | - |
| check.mjs:735-737 | Removing the panel from the DOM unmounts the dialog | dialog.rs | nowhere | - |
| check.mjs:738-742 | Dropping the last layer removes all listeners and observers and releases background input | dialog.rs | nowhere | - |
| check.mjs:743-745, 748 | Inputs were trusted and Tab was consumed; no browser exceptions or Rust errors | whole fixture | nowhere (for this fixture) | - |

#### `check-drawer.mjs` (called only from the no-flag mode)

No CI job runs it, and nothing outside this folder uses WebDrawer. The tree Drawer checks (`verify-drawer.mjs`, console and core tests) are different code or model only. WebDrawer is a wrapper over dialog.rs, so some shared paths are exercised by WebDialog users, but never with a drawer.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check-drawer.mjs:72-77 | Space opens; initial focus on Close; AX name and description | drawer.rs, dialog.rs | nowhere | - |
| check-drawer.mjs:78-86 | Tab wraps both ways; ordinary activation leaves it open | dialog.rs | nowhere (WebDialog wrap: check-sidebar.mjs:178-182) | - |
| check-drawer.mjs:87-97 | Dialog over Drawer: Escape closes the top one, focus returns into the Drawer; Close restores the opener | dialog.rs, drawer.rs | nowhere (model: crates/core/tests/drawer_lifecycle.rs:365) | - |
| check-drawer.mjs:98-111 | Covered Drawer removal keeps top focus; removed or disabled openers are not refocused | dialog.rs | nowhere (model: drawer_lifecycle.rs:148, :365) | - |
| check-drawer.mjs:112-135 | Dialog opened from a focus handler during `showModal` stacks correctly and keeps focus and Tab | dialog.rs `open` | nowhere | - |
| check-drawer.mjs:136-151 | A throwing or vetoed `showModal` leaves stack and focus intact | dialog.rs `open` | nowhere | - |
| check-drawer.mjs:152-188 | Three-level stack; body-targeted Escape closes only the top | dialog.rs | nowhere | - |
| check-drawer.mjs:189-200 | Geometry on all four edges, with extent clamped to the viewport | drawer.rs, dialog.rs `bounds` | nowhere (model: drawer_lifecycle.rs:34, :582) | - |
| check-drawer.mjs:202-213 | Cross-axis, inward, short slow and content gestures keep it open | drawer.rs `Drag` | nowhere (model: drawer_lifecycle.rs:255, :290, :335) | - |
| check-drawer.mjs:214-228 | Touch drag captures the grip and translates; touchcancel restores | drawer.rs, dialog.rs | nowhere | - |
| check-drawer.mjs:230-253 | Mouse chord: losing the primary button cancels the drag; a later secondary release does not dismiss | dialog.rs `update_drag` | nowhere | - |
| check-drawer.mjs:255-269 | Same when the host consumes the chord move | dialog.rs `update_drag` | nowhere | - |
| check-drawer.mjs:271-276 | Transient coverage cancels a captured drag | dialog.rs | nowhere (model: drawer_lifecycle.rs:623) | - |
| check-drawer.mjs:277-280 | A late release cannot dismiss a reopened Drawer | dialog.rs | nowhere | - |
| check-drawer.mjs:281-295 | Resize cancels the drag and re-anchors the panel | dialog.rs | nowhere (model: drawer_lifecycle.rs:501) | - |
| check-drawer.mjs:297-305 | Outward drag dismisses (vertical and horizontal), reports Drag, restores focus | drawer.rs, dialog.rs | nowhere (model: drawer_lifecycle.rs:255) | - |
| check-drawer.mjs:307-320 | Menubar in Drawer: first backdrop press closes only the menu | menubar.rs, dialog.rs | nowhere | - |
| check-drawer.mjs:321-325 | Backdrop press dismisses without click-through and restores focus | dialog.rs | nowhere (WebDialog: check-sidebar.mjs:195-203; model: drawer_lifecycle.rs:539) | - |
| check-drawer.mjs:327-347 | Close or removal from a focus handler during open retires the modal with one notification of the right kind | dialog.rs `open` | nowhere (closest: check-sidebar.mjs:299-343, Sidebar only, no reason or count) | - |
| check-drawer.mjs:349-357 | Unmount closes, restores focus, removes `aria-expanded`, listeners and observers; trusted capture occurred | dialog.rs, drawer.rs | nowhere | - |

Missing elsewhere:

- The harness's own fragment and browser error checks, as long as `web-showcase` uses it.
- Every WebDrawer behaviour (all `check-drawer.mjs` rows).
- WebDialog: close reasons, request_close/generation, open_from and programmatic restore, reentry, consumed/modified/held Escape, nested and covered dialogs, foreign overlay entries, focus repair and empty panel, AX description and heading, default-style bounds, drop and last-layer teardown.
- Popups inside a modal: Escape and backdrop layering for Combobox, Popover and Menubar.
- Popover ownership order across independent roots (`checkPopupOwners`).
- Menubar in open, closed and nested shadow roots, including host-press handling and teardown.

### sheet-dom

Exercises the library `crates/web/src/sheet.rs` (WebSheet, using `modal_focus.rs` and the headless Sheet). The responsive presentation (75% width capped at 384px, resize listener, SVG X button, CSS) is a recipe that exists only in this folder (`src/lib.rs`, `index.html`); it calls the library `set_extent`. `reference/` is the pinned React comparison build for `--parity`. `--inline-resources` only changes delivery and `--serve` only serves; neither adds a behaviour.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check.mjs:132-133 | Trigger click opens | sheet.rs | crates/web/tests/owner_callback_reentry.rs:221 `sheet_open_change_can_read_open_state_through_methods_and_clicks` (:262-263, synthetic click) | wasm32-browser-tests |
| check.mjs:222 | Close button closes | sheet.rs | owner_callback_reentry.rs:264-265, same test | wasm32-browser-tests |
| check.mjs:238, 245-246 (open/close calls) | Programmatic `open` and `close` | sheet.rs | owner_callback_reentry.rs:258-261, same test | wasm32-browser-tests |
| check.mjs:233 (dismiss) | Primary press on the backdrop closes | sheet.rs | crates/web/tests/sheet_fixed_popup_press.rs:148 `pressing_backdrop_outside_panel_closes_sheet` (synthetic pointerdown) | wasm32-browser-tests |
| check.mjs:234-235 | Outside press does not activate the host control and restores the trigger | sheet.rs | nowhere | - |
| check.mjs:134 | Initial focus is Close | sheet.rs | nowhere | - |
| check.mjs:135-138 | Fixed 320/280 geometry on the four edges | sheet.rs `layout` | nowhere (model: crates/core/src/headless/sheet.rs:176 `edges_clamp_to_offset_viewport_and_reject_invalid_bounds`) | - |
| check.mjs:139-144 | Content editing works; Tab and Shift+Tab wrap past disabled content | sheet.rs keydown | nowhere | - |
| check.mjs:145-146 | Background cannot take focus | sheet.rs (native modal) | nowhere | - |
| check.mjs:147-149 | Escape closes and restores the trigger | sheet.rs | nowhere (model: core sheet.rs:235) | - |
| check.mjs:153-206 | Tab order matches native dialog order: positive tabindex, details, contenteditable, disabled fieldset, hidden and inert | sheet.rs, modal_focus.rs `tabbable` | nowhere (crates/web/tests/popover_dom.rs:247-343 covers other projections and fewer cases) | - |
| check.mjs:207-213 | Host DOM edits change the Tab order on the next press | sheet.rs | nowhere | - |
| check.mjs:216-219 | Panel fits the layout viewport beside a scrollbar | sheet.rs `layout` | nowhere | - |
| check.mjs:220-221 | Native Enter and Space on the trigger open | sheet.rs | nowhere | - |
| check.mjs:223 | Close button restores the trigger | sheet.rs | nowhere | - |
| check.mjs:224 | Content is retained across reopen | sheet.rs | nowhere | - |
| check.mjs:225-231 | AX: closed excluded; open has named dialog and Close, background absent | sheet.rs | nowhere | - |
| check.mjs:236-240 | Disabled trigger does not open (native or `set_trigger_disabled`); host open still does; disabled trigger is not refocused | sheet.rs | nowhere (model: core sheet.rs:219 `transitions_are_idempotent_and_disabled_only_gates_trigger`) | - |
| check.mjs:241-243 | Without a trigger, Escape restores previous focus | sheet.rs | nowhere | - |
| check.mjs:244-246 | A queued close event cannot close a reopened Sheet | sheet.rs | nowhere | - |
| check.mjs:247-254 | Resize to 240x180: panel clamps and content scrolls | sheet.rs | nowhere | - |
| check.mjs:258-262 | Trigger disabled or removed while open is not restored; Escape still closes | sheet.rs | nowhere | - |
| check.mjs:263-266 | Drop while open restores focus and closes the dialogs | sheet.rs `Drop` | nowhere | - |
| check.mjs:267-273 | After drop: no stale listeners or resize handling, ARIA reference and styles removed | sheet.rs `Drop`, example resize listener | nowhere | - |
| check.mjs:274-278 | Inputs were trusted; no browser exceptions or Rust errors | whole fixture | nowhere (for this fixture) | - |
| check.mjs --responsive:136, 250-251 | Recipe widths: 75% of layout viewport, capped at 384px; the rest of the run repeats with the X button | example recipe | nowhere (recipe only) | - |
| check.mjs --responsive; measure-parity.mjs:145-153 | `set_extent` re-lays out an open Sheet on resize across 639/640, 511/512 and 240px, keeping focus | sheet.rs `set_extent` | nowhere | - |
| measure-parity.mjs:104-118 | Trusted Tab reaches the opener, Enter opens; initial focus and both Tab cycles (mikui and reference orders differ) | sheet.rs, recipe | nowhere | - |
| measure-parity.mjs:119-121 | Named modal in AX, background excluded | sheet.rs | nowhere | - |
| measure-parity.mjs:122-131 | Keyboard focus shows a focus-visible Close; responsive size and physical edge | recipe CSS, sheet.rs | nowhere | - |
| measure-parity.mjs:134-143 | Enter and Space on Close dismiss and restore the opener | sheet.rs | nowhere | - |
| measure-parity.mjs:155-162 | Panel wheel scrolls the Sheet, not the document | sheet.rs | nowhere | - |
| measure-parity.mjs:163-172 | Escape and pointer Close restore the opener in the recipe | sheet.rs, recipe | nowhere | - |
| measure-parity.mjs:173-188 | Host body keeps its overflow and still scrolls under the scrim (the reference locks it) | sheet.rs | nowhere | - |
| measure-parity.mjs:193-201 | Same labels and panel/Close geometry as the reference | recipe | nowhere | - |
| measure-parity.mjs:202-204 | Panel, scrim, border and focus-ring colours match the reference | recipe CSS, sheet.rs backdrop | nowhere | - |
| measure-parity.mjs:205-225 | Focused Close crop matches the reference within a corner antialiasing allowance | recipe CSS and SVG | nowhere | - |
| measure-parity.mjs:189-190, 230 | Inputs were trusted; no browser errors | whole fixture | nowhere (for this fixture) | - |

Missing elsewhere:

- WebSheet focus: initial focus, Tab cycle and order, inert background, Escape and Close restoration, absent/disabled/removed triggers.
- Geometry: four edges, scrollbar and small-viewport clamping, `set_extent`, scrolling, host body scroll preserved.
- AX names, queued close event, outside press without click-through, drop and teardown.
- The whole responsive recipe and its comparison with the reference.

### carousel-dom

Exercises the library `crates/web/src/carousel.rs` (WebCarousel) over the headless Carousel in `crates/core/src/headless/carousel.rs`. `src/lib.rs` only builds five instances. `verify-carousel.mjs` tests the tree Carousel, a different projection.

| Check | Behaviour | Code exercised | Tested elsewhere (path:line, name) | CI job |
|---|---|---|---|---|
| check.mjs:120-123, 132-133 (selection), 148-149 (select) | `select()` and previous/next clicks change the selected index | web carousel.rs | crates/web/tests/owner_callback_reentry.rs:185 `carousel_change_can_read_index_through_methods_and_clicks` (synthetic clicks) | wasm32-browser-tests |
| check.mjs:104-108 | Region role, role description and name; one mounted slide labelled "1 of 3" | web carousel.rs | nowhere | - |
| check.mjs:109, 144 | `aria-disabled` on unavailable previous/next | web carousel.rs `sync` | nowhere | - |
| check.mjs:110-116 | Tab reaches navigation; arrows, Home and End move and clamp; other axis ignored | web carousel.rs keydown | nowhere (model: core carousel.rs:345 `keyboard_requires_navigation_focus_and_preserves_host_keys`) | - |
| check.mjs:117, 161 | Modified keys and unhandled arrows are left to the browser (not prevented) | web carousel.rs | nowhere (model: core carousel.rs:345) | - |
| check.mjs:118-124 | Enter and Space on the buttons work; focus is retained, also at the boundary | web carousel.rs | nowhere | - |
| check.mjs:125-126 | Editing keys in slide content do not move the carousel | web carousel.rs | nowhere | - |
| check.mjs:127-129 | Tab and Shift+Tab pass through the selected slide only | web carousel.rs | nowhere | - |
| check.mjs:130-131 | Host selection moves focus to navigation before detaching the focused slide | web carousel.rs `sync` | nowhere | - |
| check.mjs:134-139 | Vertical orientation: Up/Down with looping; Left/Right ignored | web carousel.rs | nowhere (model: core carousel.rs:378 `vertical_keys_loop_and_disabled_actions_respect_boundaries`) | - |
| check.mjs:140-145 | Empty, single and disabled instances do not move | web carousel.rs | nowhere (model: core carousel.rs:426 `empty_single_and_extreme_counts_do_not_overflow`) | - |
| check.mjs:146-149 | `set_disabled` blocks keys and selection, then re-enables | web carousel.rs `set_disabled` | nowhere (model: core carousel.rs:378) | - |
| check.mjs:150-155 | AX: region name, disabled Next, only the selected slide exposed | web carousel.rs | nowhere | - |
| check.mjs:162-165 | Drop detaches the region and leaves no stale listeners | web carousel.rs `Drop` | nowhere | - |
| check.mjs:159-160, 166 | Inputs were trusted and consumed keys prevented; no browser exceptions | whole fixture | nowhere (for this fixture) | - |

Missing elsewhere:

- DOM semantics and AX: region, slide labels, `aria-disabled`, hidden inactive slides.
- DOM keyboard wiring, both orientations, key pass-through and Tab order.
- Focus retention and recovery, `set_disabled`, empty/single/disabled projections, teardown.
