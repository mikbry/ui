# How to write one example of the viewer

A reader gets one file for each example, shown and copied whole. It compiles with
`mikui` as the only dependency. The [Bubble files](src/viewer_bubble) are done.

## Move an example

1. Create `src/viewer_<component>/<name>.rs` with `pub fn <name>()`, which returns what
   the old function returns. `<name>` is the row id, with `_` for each `-`.
2. In `src/viewer_<component>.rs`, add `mod <name>;` and `use <name>::<name>;`, and
   remove the old function. `.sample("id", <name>())` stays unchanged. If the old
   function had another name, the call takes the new one.
3. From the repository root, run `node scripts/check-examples.mjs list --write`.
   It removes the key from [unfinished-examples.json](unfinished-examples.json).

## Rules for the file

| Rule | Good | Bad |
|------|------|-----|
| Import from `mikui` (or `std`), by name, one level deep; no `*`, no `as`; every `use` at the top. | `use mikui::{Bubble, View};` | `use mikui_core::components::Bubble;` |
| Call the API directly and name variants in full. | `Bubble::new("Hi").variant(BubbleVariant::Muted)` | `.variant(Muted)` |
| No helper that only renames a call. | `Bubble::new("Hi").rhea()` | `fn bubble(text: &str) -> Bubble` |
| A small function for repeated layout is fine, in the same file. | `fn column() -> View` | `super::column()` |
| Sample text and icons stand in the file. | `const CHECK: &str = r#"<svg …"#;` | `include_str!("check.svg")` |
| Make an icon with `parse_svg`, under its licence line. | `// Icon "check": Lucide, ISC.` then `parse_svg(CHECK)` | `viewer_icons::document` |

The file starts with `use`, so no header comment. Also not allowed: `super::`,
`crate::`, `self::`, `include!`, `macro_rules!`, `#[allow` and unused imports.

**SVG** ([tooltip.rs](src/viewer_bubble/tooltip.rs) has an icon). `parse_svg` takes a [limited subset](../../crates/svg/src/lib.rs). An
unchanged Lucide file fails with an unsupported attribute `class` on `<svg>`.
Remove `class="lucide lucide-check"` and it parses; `xmlns`, `width`, `height`
and a leading comment can stay. `aria-*` and `data-*` attributes fail too.

**A name that `mikui` does not export.** Do not work around it: leave the example on
the list and name the item in the pull request. Today `mikui` has toast types but no
function that shows a toast, so an example that sends one stays on the list.

## The looks do not change

Keep the same class strings, texts and order. From the repository root, with your
component for `bubble`, compare a [build](README.md#build) before and after:

```sh
./examples/shadcn-parity/build.sh   # before the change
node examples/shadcn-parity/compare-viewer.mjs --components bubble --pictures measured --reads --out /tmp/bubble-before
# make the change, then build again
./examples/shadcn-parity/build.sh
node examples/shadcn-parity/compare-viewer.mjs --components bubble --pictures measured --reads --out /tmp/bubble-after
diff /tmp/bubble-before/table.md /tmp/bubble-after/table.md
diff -r /tmp/bubble-before/images/*/bubble /tmp/bubble-after/images/*/bubble
diff -r -x '*-keyboard-*' /tmp/bubble-before/reads /tmp/bubble-after/reads
```

The `diff` commands print nothing when nothing changed. Keyboard reads are left out:
they can differ between two runs of one build. Use new output folders each time. See
[the options](README.md#compare-every-viewer-example-1303) and the recorded
[results](VIEWER-COMPARISON.md).

## Before a pull request

```sh
node scripts/check-examples.mjs list
node scripts/check-examples.mjs compile
node scripts/check-examples.mjs growth --base origin/main
node --test examples/shadcn-parity/viewer.test.mjs
```

## Where the source collector needs care

[build-viewer-sources.mjs](build-viewer-sources.mjs) picks up a new file, except:

- **Button** has its own code, which reads the calls in `viewer_button.rs`. Make it
  take the file before you move a Button example.
- **Direction** `rtl` and **label** `field` show the code of `card/rtl` and
  `field/demo`, and follow them. Their pages call those functions, so write
  `pub(super) use` for them in `viewer_card.rs` or `viewer_field.rs`. The collector
  still reads `fn field` in `viewer_label.rs` by name: it stays there.
- **Others** it reads by name: after `Missing source in …`, update that call.
