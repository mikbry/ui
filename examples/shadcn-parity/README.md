# shadcn/ui parity fixture (#277, #278, #353)

## Component viewer (#1279)

[Build the example](#build), then serve it from the repository root.

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory examples/shadcn-parity
```

Open [Button](http://127.0.0.1:8000/?component=button) or
[dark, narrow Button](http://127.0.0.1:8000/?component=button&theme=dark&viewport=narrow).
Choose a component in the sidebar with a click, or move with the arrow
keys, Home or End and press Enter. The URL keeps the component, theme
and viewport. The three previews share a scroll position. Narrow mode
sets each pane to 320 CSS pixels. The column titles stay above the panes.
Icons sit at the right edge of their title. The one in the **shadcn/ui**
column title opens that component's documentation in a new tab. Button has
a second one for Button Group.

### Explanations

Each component shows its upstream description under its title, and each
example row the text that introduces that example upstream. A row without
one shows nothing. A text that does not fit its row is cut, and **More**
opens the whole of it beside the row.

The texts come from the shadcn/ui documentation at the pinned revision,
[apps/v4/content/docs/components/base](https://github.com/shadcn-ui/ui/tree/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base),
under its [MIT license](viewer-reference/LICENSE.md). The command that
records the example names also writes them to
[viewer-texts.json](viewer-texts.json) and the coverage count to
[VIEWER-TEXTS.md](VIEWER-TEXTS.md), so builds stay offline. It needs no
hand-written entry for a new example.

```sh
node examples/shadcn-parity/generate-viewer-examples.mjs    # refresh from the pin
node examples/shadcn-parity/check-reference.mjs             # check the stored files, offline
node examples/shadcn-parity/check-reference.mjs --upstream  # compare with the pinned pages
```

The offline check also compares the vendored examples, recipes, images, fonts
and styles with [their digests](reference-digests.json). After an intended
change there, run `check-reference.mjs --record` and commit the list.

After a rebuild, reload the page as usual. `build.sh` ends by giving the
build a new address (`dist/b/<stamp>`, a link to this directory), and the
page loads everything through it. The ten newest addresses are kept, so a
tab opened earlier still works.

The sidebar lists the [shadcn/ui components](https://ui.shadcn.com/docs/components)
alphabetically. The checked-in [catalogue](viewer-catalogue.json) keeps builds
offline. Button Group appears in the Button page, including for bookmarks
using `?component=button-group`. The native Components example keeps its grouped
catalogue. The viewer maps Conversation bookmarks to Message.

`generate-viewer-examples.mjs` also refreshes the catalogue, from the index at
the pinned revision.

Button covers the [15 Base UI examples](https://ui.shadcn.com/docs/components/base/button)
in documentation order. The middle pane uses [pinned Base Nova recipes](viewer-reference/README.md).
Mik/ui uses [one set of Button examples](src/viewer_button_examples.rs) for DOM and WebGPU.
Try More Options, the Label As submenu, and the RTL language picker.
In WebGPU, the ellipsis opens a canvas-rendered command menu. Choose
Label As with the arrow keys or pointer. Escape returns to the parent menu
or closes the popup. The canvas draws Login and a browser anchor tracks its
bounds for keyboard navigation and native link actions. Arabic and Hebrew
labels use the opt-in single-line OpenType text layout.

### Example coverage

The [pinned example inventory](viewer-examples.json) records every embed in
documentation order. The [viewer](viewer.mjs) lists pages with individual
example rows in `documented`. Each uses one Rust component tree for DOM
and WebGPU and a local React reference. Try
[Accordion](http://127.0.0.1:8000/?component=accordion) for single and
multiple selection, disabled triggers, borders, a card and RTL,
[Alert Dialog](http://127.0.0.1:8000/?component=alert-dialog) for modal
focus and dismissal, or [Breadcrumb](http://127.0.0.1:8000/?component=breadcrumb)
for native links, dropdowns and separators. Other entries still have
a single preview or a gap. The attachment preview uses the browser's
accessible dialog host for the canvas trigger.

CI checks the stored inventory, texts and catalogue against each other and
their digests, with the upstream hosts blocked. A separate workflow,
`parity-reference`, compares them with the pinned pages every week and on a
pull request that changes them. It reports a page it cannot read as not
reachable, not as different. The vendored examples and recipes carry the
changes listed in [their README](viewer-reference/README.md), so only their
digests are checked. A page needs the shared row descriptor,
a real Rust function per example, and the matching vendored reference.
`viewer.test.mjs` checks the reference names and their order. A source
match establishes example coverage only. Browser tests separately check
behavior, including keyboard handling and RTL.

The [layout check](verify-viewer-layout.mjs) covers the header, borders,
lines, icon buttons and their placement, and reloading after a rebuild. The
[text check](verify-viewer-texts.mjs) covers the descriptions, the row texts
and the panel.

The [check runner](run-checks.mjs) runs each entry of [the list of
checks](checks.mjs) in its own process, with its own Chrome session (see [Run
the checks](#run-the-checks-1378)). Static comparison checks live in [verify-viewer.mjs](verify-viewer.mjs).
Set `VIEWER_OUT` to retain screenshots and `coverage.json`. Its `missingExamples`
records which pinned example names still need a separate comparison row.
A passing load status means the renderer mounted successfully.

The standalone pages without a `component` parameter keep the original
new-york-v4 capture fixture and measurements.

### Inspect the examples

Choose the `<>` icon at the right of an example row's title, or of the
component's title for what its rows share. The dialog shows the exact Rust call and the local reference used
by the browser, with repository paths, line ranges and a copy action.
Expand the source sections to inspect shared helpers, size metrics,
DOM styles, WebGPU rendering, layout and theme. A missing reference has no
source pane content. The [source collector](build-viewer-sources.mjs)
extracts these sections at build time. Rebuild after changing source files.

The interactive viewer disables the old capture classes and never loads
`mikui.css`. It uses Mik/ui’s production CSS and WebGPU renderer. The
[viewer stylesheet](viewer-layout.css) enables layout utilities. Row heights,
sample content, icon paths and spacing are example inputs. Both browser
panes share theme tokens and Lato. All three draw Arabic in
[Noto Sans Arabic](fonts/arabic/PROVENANCE.md) and Hebrew in
[Noto Sans Hebrew](fonts/hebrew/PROVENANCE.md), listed after Lato so that Latin
letters stay in the interface font. The [script font check](verify-script-fonts.mjs)
compares the lines of every RTL example, and
[lists](script-fonts-differences.json) what differs for another reason.

The [authored width check](verify-authored-widths.mjs) compares, at 640 and
320 px, the x and width of examples that limit their width with `max-w-*`, and
of the parts that fill them, between the reference and both Mik/ui panes. It
lists the boxes that differ for another reason.

Buttons request a size, including Default. In Mik/ui explicit sizes, icons
and loading spinners select the sized Button appearance. Plain unsized
controls keep the older appearance. The trailing Downloading spinner uses
the public End position. The pinned TSX labels its trailing icon inline-start,
so its horizontal padding can differ.

Run the catalogue check and Chrome verification after building.

```sh
node --test examples/shadcn-parity/viewer.test.mjs examples/shadcn-parity/viewer-results.test.mjs
VIEWER_OUT=/tmp/parity-viewer node examples/shadcn-parity/verify-viewer.mjs
VIEWER_OUT=/tmp/parity-viewer node examples/shadcn-parity/verify-viewer-layout.mjs
VIEWER_OUT=/tmp/parity-viewer node examples/shadcn-parity/verify-viewer-texts.mjs
VIEWER_OUT=/tmp/parity-viewer node examples/shadcn-parity/verify-viewer-results.mjs
# Every check of the list; requires a WebGPU adapter
VIEWER_OUT=/tmp/parity-viewer node examples/shadcn-parity/run-checks.mjs
cargo test --locked -p shadcn-parity --features webgpu-canvas --lib viewer_
```

The Chrome run visits every selection, exercises menus and filtering,
checks table data, and records Button in both themes and widths. The
output directory also contains an open menu, Table and `coverage.json`.
The GPU check records the open submenu, Login focus and both RTL languages.
A pane marked `pass` mounted a preview. A `gap` identifies an unavailable preview and
`unsupported` means the browser could not start WebGPU.

### Run the checks (#1378)

[checks.mjs](checks.mjs) lists every browser check that CI runs here, with its
script, arguments, environment and measured time. After `./build.sh`:

```sh
node examples/shadcn-parity/run-checks.mjs                  # every check
node examples/shadcn-parity/run-checks.mjs dialog drawer    # by name
node examples/shadcn-parity/run-checks.mjs --list           # the names
node examples/shadcn-parity/run-checks.mjs --part 2/10      # one CI part
node examples/shadcn-parity/run-checks.mjs --budget-minutes 20  # stops then; what is left counts as failed
```

A failing check does not stop the others; the run names all of them at the end
and exits 1. A check that runs past its limit is stopped, with its children, and
counts as failed. The browser flags for the CI runner are applied only where
`CI` is `true`; a local run keeps your own `CHROME_EXTRA_ARGS`. A run of every
check writes over `screenshots/` (`capture.mjs`).

**A new check** goes into `CHECKS`, with the seconds it took. A `verify-*.mjs`
script that is neither there nor named as not run in CI fails
`checks.test.mjs`. Then update the list of everything CI runs, and read its
diff:

```sh
node .github/scripts/ci-checks.mjs --write
```

**CI.** `shadcn-parity-build` builds once and the other parity jobs unpack that
build ([the setup action](../../.github/actions/parity-setup/action.yml)).
`shadcn-parity-browser` runs the list in 8 jobs of about the same time; its job
summary shows the seconds of every check, to update the list. The tests that
need neither build nor browser are in `shadcn-parity-tools`.

### Compare every viewer example (#1303)

After `./build.sh`, one command compares every registered example with the
viewer's own reference, on the DOM and WebGPU panes, at 640 px and scale 1:

```sh
node examples/shadcn-parity/compare-viewer.mjs
```

It reports: it exits 0 with differences and with examples it
could not measure, and fails only when it cannot run. What gates is
[the lock](#lock-the-matching-examples-1320). The rows are `documented`
in `viewer.mjs` plus each `viewer-<component>-rows.json`, so a new example is
included without a change. To add or change the code of an example, see
[How to write one example](WRITING-EXAMPLES.md). Output goes to `dist/viewer-comparison/`: `table.md`
(one row per component, then one per example with its verdict and the first
reason), `result.json`, `index.json` (what the viewer reads),
and `images/<run>/<component>/`: `<name>.png` with reference, DOM and WebGPU side
by side, and beside it `<name>-dom-diff.png` and `<name>-webgpu-diff.png`, the
pixels that the number counts in magenta over a faded reference. Options:
`--components a,b`, `--themes light,dark`, `--states hover,focus,open|none`,
`--width`, `--jobs`, `--budget-minutes`, `--out`, `--renderers dom,webgpu` (a run
with it cannot be recorded), `--pictures measured|differing` (default: of all that
was measured), and `--example <component>/<id>` (see below).

A component taller than 8192 px, the largest texture every WebGPU adapter
supports, is compared in batches of rows. All three pages get the same batch
(`?rows=<id>,<id>`), at the same width and scale.

**A difference.** A pixel is wrong when its luminance difference is above 40. An
example differs at rest when wrong pixels below the 24 px title space exceed
0.2 % of the row, or when its height differs from the row file.

**The same in every run.** All three pages have a fixed day, 1 January 2027, so
that Calendar and Date Picker do not change from one day to the next, and the
Carousel does not play by itself (`verify-carousel.mjs` checks that it does).
In the two DOM panes, pictures are painted again once all are decoded and the
page has its full height: the rounded corners of their boxes otherwise often
differ by a few pixels between runs. This makes it rare, it does not end it: in
3 of 144 runs the four corners of one picture still came out up to 4 levels
apart, and why is not known ([still-page.mjs](still-page.mjs)).

**States**, driven with real pointer and keyboard input, on controls sampled from
the reference: hover on up to two of different kind, focus-visible on the first
that can take focus, opening on the first popup or disclosure trigger. A state differs when the pane
does not react, reacts where the reference does not, changes under 0.4 or over
2.5 times as many pixels, lacks the hover underline, draws the changed region
differently (over 0.2 %), or lacks the backdrop blur. A state to which neither
side reacts (for opening: the reference does not) is not a difference; the table
gives their number. The rules are in [viewer-diff.mjs](viewer-diff.mjs).

**Not measured** is never counted as equal: a pane that does not load, a missing
row or control, no WebGPU adapter, a blank canvas, an example taller than the
adapter's largest texture, a native select (the browser draws its popup outside
the page), a browser that stops twice, or the time budget running out. The table lists each reason with its count, and what
the check never measures: motion, the pressed state, unsampled controls, other
widths, right-to-left beyond the RTL examples and differences under the
threshold. "Does not differ" is not "identical". The canvas is read from its
render attachment. Where elements of the page stand over it, such as the
calendar of a Date Picker, a screenshot of them without the canvas is laid on it;
a backdrop filter of theirs then has no canvas to blur. Changes over time are
read from the canvas alone.

Where the reference opens a panel for the pointer or the focus, such as a
tooltip, each pane is captured once its panel is there and stands still, or
after 3 s without one.

**Recording.** `--record` stores the summary in `viewer-comparison.json` under
`<platform>-<hardware|software>` and regenerates `VIEWER-COMPARISON.md`; later
runs on the same kind of adapter show the change in each count, over the results
that both runs have, and say how many are left out. It refuses a
partial run, another width than 640 px, an unknown adapter, uncommitted changes
under `crates/` or this example, and a viewer built from another revision. To record a finished run, for example from a CI artifact:
`node examples/shadcn-parity/compare-viewer.mjs --from result.json --record`.

**CI.** The comparison runs in 10 jobs, `shadcn-parity-compare`, each with a
tenth of the work (`--part i/N`, [compare-parts.mjs](compare-parts.mjs)).
`shadcn-parity-compare-table` joins them, adds the table to the job summary and
keeps the output for 14 days as the `viewer-comparison` artifact:

```sh
node examples/shadcn-parity/compare-viewer.mjs --join <folder>... --out <folder>
```

The join refuses a missing part, a component in two parts, and parts of another
revision, width or thresholds. Parts of two browser versions or graphics
adapters join with a warning. A part without a result fails, and so does a new
wrong finding in the structure of a protected example (see the lock below); no
other difference does. The tests of the tool (`viewer-diff.test.mjs`,
`verify-viewer-comparison.mjs`, `verify-viewer-example.mjs`) are among the
checks above; `verify-viewer-comparison.mjs` is one entry per group (`panes`,
`findings`, `behaviour`), and without a group runs them all.

### Structure and text (#1426)

The same run also reads what each example has, and names the parts that differ,
with the value expected and the value found. It reports only.

It reads at rest and open, in both themes, and where the reference opens a list
of options, once more after choosing the next one (not in the RTL examples).
The DOM reader takes the visible texts, the value or placeholder of each field
and the controls and `data-slot` parts; the WebGPU pane is what its canvas
paints together with the page's elements over it. What is for screen readers
only, and what a scroll container clips away, is left out on both sides.

Compared, relative to the example's row: which texts and parts exist, reading
order, rows, columns and alignment, the box of each control and part, the place
and width of each text, font size and weight, the spaces inside a text, text
colour, and the width and colour of each of the four edges of a border. A place
or size up to 1 px is the same, up to 3 px `small` and more `wrong`; the width of
a text is the same up to 1.5 px, because the two renderers measure up to 1 px
differently. A colour is the same up to 3 of 255, `small` up to 16 and `wrong`
beyond. Any other font size or weight is `wrong`, as is a missing or extra part
and a space lost or added. A text with another size, weight, spacing or line
break has no second finding for its width. Texts that a renderer cuts
differently are joined first, a space at a cut being no difference, and what
moved together is one finding, with the worst severity and the largest move.

Both DOM panes name parts by `data-slot`, so a named part that one of them lacks
is a finding. A part that paints nothing of its own and does not act is a
wrapper: without a partner it is not compared, nor is a part that only a role
names, such as a table cell. Between the two DOM panes, a part that does not act
and has no partner is paired with an element of about its size, close by, that is
drawn without a name, such as a line or an icon: it is compared like any other
and counts as missing or extra only without one. What the two panes name
differently is paired by slot or by box, but by box not a part
that paints and one in which nothing is drawn. Of a line that is
clipped in part, the words whose middle is visible are compared. Where both sides state a panel, the texts in it and those behind it
are paired among themselves first. A colour with alpha is laid on the
surface behind its item before it is compared with a solid one.

A part without partner on each side is one control with another role where the
two are at the same place (centres within 3 px, or one box holds the other's
centre), have the same name or the same words in sight, and no other part fits.
Both act, or the reference names a part that does not and is at least as large as
the pane's control, as a row; never the other way round, where the control is
missing. Its place, size, border and surface are compared, and the role is listed
as a difference that nobody sees: a reason that begins `nobody sees it: `, under
a heading of its own in `table.md` and `structure.md`. Where the reference's row
is larger than the control, these are not compared.

What CSS `content` writes is read as text where its words and box are known: a
string or a `counter()`, placed by `left` and `top` in its element, or as the
first item of a grid from left to right. Elsewhere it is not read, nor is a
string of symbols alone, such as `✓`: that is a picture, as an icon is.

A value one side cannot state is listed as not compared: the border of a control
on the canvas, the parts that the canvas has no name for, an edge drawn as a
shadow, a line that the reference clips and the canvas states whole (or in
pieces that together have all of its visible words, but for a letter at an
edge that cuts a word), and a
translucent colour over an unknown surface (the canvas, a picture or a
gradient). The surface is that of the element and its ancestors: what another
element paints behind it is not seen. A field's value that the field itself cuts
is stated whole. The rules are in
[viewer-structure.mjs](viewer-structure.mjs).

Opened, both sides also state the box of the control that was opened and that of
its panel: the largest of the outermost new boxes that paint something, without
what covers the window; on the canvas the front overlay, the open list of a
Select or the open dialog, and without one the same of the page's elements over
the canvas. The canvas exports no panel for a Context Menu or a Combobox: there
it is not compared. A DOM control in a field, as a text input with its buttons,
is placed by the box of the field, which is what the canvas states. Named are the
side of the control that the panel is on (above, below, left, right, over), its
alignment (start, centre, end), the gap, the offset along the shared edge and the
size of the panel: one that opens above and is higher than the reference's also
stands higher, with the same gap. Another side or alignment is `wrong`; a
distance has the tolerances of places. A panel over an edge of the window is
`wrong` where the reference's is not. What appeared inside a panel is compared
relative to the panel, so a displaced panel is one finding and not one for each
of its parts.

A panel that the window places does not follow its control: one that reaches
from side to side with the same room at both ends and stands at most 16 px from
an edge, as a sheet or a drawer, or one in the middle of the window that is not
just beside its control, as a dialog. Compared are its size, its parts and the
distance to its edge. Where only one pane has such a panel, or the two stand at
other edges, the place of each against the window is named. A panel opened with
the right button is compared with the pointer, also in the middle of the
window; the pointer is in the middle of the control: on which side of it the panel is, across and down, and how far. The
pane gets the window of the reference, stated as `window` in the result, because
the room decides the side a panel takes. Where the control lies below that
window the pane has its own, stated as `paneWindow`, and the panels are not
placed.

The first popup of a right-to-left example picks the language. The example's own
popup is also opened, as the state `open-own`, for structure and text only: it has
no pixel result and no key in the lock. That is one more page load of the
reference and of each renderer, per such example and theme.

Two texts can be stated with the same size, weight and colour and one still be
drawn lighter. At rest, the **ink** of each pair of texts that is equal in words
and style is compared: for each pixel of its box, how far it lies on the line
from the ground's colour to the text's, summed, in CSS px². More than 5 %
apart is `wrong`, stated once for each example and scale as lighter or heavier.
A text is measured on the surface it stands on: where the box about it would
leave what is painted behind it, as that of a Badge, both panes are read in the
same rows of that surface.
It is read at 1x from the captures of the run and, in the light theme, at 2x
(state `rest-2x`, one more load of each pane, no pictures and nothing compared
but ink and edges). The limit stands between two controls in the reference's font: a text
moved by up to half a pixel changes its ink by 1.2 % at most, and weight 400
against 500 by 8 % at least. Listed as not compared: a text that is clipped, one
with a picture or an unknown surface behind it, too little contrast, too little
ink, or something else in its box, and a text that the page draws over the
canvas. A pane that cannot be read at 2x is listed with its reason. The
measure is [viewer-ink.mjs](viewer-ink.mjs).
From the same captures, each **Spinner** that both panes name is compared by
where its ink lies in its box (the share in each cell of a 4 by 4 raster, `wrong`
when more than 20 % is in other cells, or when nothing is painted where the
reference has ink), so another or a missing glyph is found; the canvas
names none inside a Button or Badge, which is listed as not compared.

The canvas states no border, so a line drawn too thin shows only in pixels. From
the same captures, the **edge** of each pair of controls of which the reference
states a border is measured, each side in its own box: along the normal of the
outline, at steps along the straight sides and around the corners, the coverage
of the border's colour is summed, in device px. The surface is read on both sides
of the line, so a translucent ring outside it does not count. The mean is the
thickness, the standard deviation along the way the roughness; more than 15 %
thinner or thicker is `wrong` (`edge thickness`), and so is more than 0.04 device
px rougher (`edge roughness`). On the canvas the reference's width, colour and
radius say what to look for, up to 2 px in or out of the box; a line that is
nowhere is 0 thick, and each step around a corner finds its own line, so another
radius is not roughness. On a DOM pane only an equal stated width is compared. Of
controls drawn by the tests, one moved by half a pixel kept its thickness within
2 % and its roughness within 0.01 px, half the width lost half the thickness, and
corners of steps were rougher by 0.11 px at least; a radius 1 px larger added no
roughness. Not compared, with the reason: a soft shadow beside the line, which
pixels do not tell from it, too little contrast, a side that is too short or that
the reference does not show whole, an edge that is a shadow, a dashed line, and a
translucent border between two surfaces or on another surface than is beside it. The measure is [viewer-edge.mjs](viewer-edge.mjs).

The **colours of each pair of controls** are read in the same captures, at rest in
both themes and, after opening, in the panel and at the control that opened it.
The `surface` is the colour that most of the inside has, without the border, the
corners, the texts and the controls inside; there is none where no colour has
half of it, as with a picture or a gradient, or where hardly anything is left.
The `ring` is read outside the box where the reference states a shadow that only
spreads, or an outline: missing (or there only in the pane) is `wrong`, and so is
one 0.6 px wider or narrower; `ring colour` is that of its middle. One only in the pane
is named at a control that acts, where it starts at the box. Controls that stand at
another turn among those of their kind are not compared: one may be taken for another. Where the
canvas states no border, `border colour` is that of the pixels that the line
covers whole: a 1 px line on half a pixel has none and is not compared. Colours
have the limits of texts. A finding names the state that the reference states
(disabled, invalid, checked, pressed), and four or more parts with the same
difference are one. Of controls drawn by the tests, one moved by half a pixel
differs in nothing, a ring 1 px narrower and one of half the alpha are named, and
`muted` against white is `small`. The measure is
[viewer-surface.mjs](viewer-surface.mjs).

**Hovered and focused** (the states `hover-0`, `hover-1` and `focus-0` of the
pixel results), each pane is read once more while the state holds. Compared, as
above, are the control or its field, the texts and parts in it, what stands
around it and changes with the state, and a panel that opens, as a tooltip. What
the same comparison finds at rest is not named again. Where only one side changes
a surface, border, ring or text colour of a control and the two then differ in it,
that is one finding, `reaction`. Where the pixel result has no control, the reason
is the same here; where it takes a control of another kind elsewhere for the
reference's, the reason says so.

**Rows of tables** are compared although the canvas names none: a row is found
by the texts of its cells. At rest, each row's ground and the line at its lower
edge are read in the pictures of both panes. The states `hover-row-0` and
`hover-row-1` put the pointer on a text of the first body row and of the footer
row, and say which rows react, and with what ground; they are structure only,
with no pixel result. A change of 3 of 255 or less is not seen, and is listed as
not compared. The measure is [viewer-tables.mjs](viewer-tables.mjs).

`table.md` has the counts per component and the worst findings in words, and
`result.json` every finding in `structure`. `--reads` writes what was read to
`<out>/reads/`; the fixtures of
[viewer-structure.test.mjs](viewer-structure.test.mjs) are such files, and it
needs no browser.

The comparison's browser hides its scrollbars, which the pixel results depend
on. Once all panes at rest are read, the examples in which the reference or a
pane has something to scroll are read again in a browser that shows them, as
the state `scrollbars`, without pictures: one more page load of each pane, for
each batch of rows and theme. The boxes of the two sides are paired only where
they overlap. For each box that scrolls, and each axis, it
states whether there is a bar, its side, its distance from that side and from
the start of the box, the thickness and length of its track and thumb, and the
room it takes from the content. The reference's bars are elements, which are
there at rest; a DOM pane's are the browser's own, of which the thickness is the
box less its client size and borders, and its thumb cannot be read: the
browser draws it shorter than the scroll sizes give; the canvas states what
it painted (`debug_scrollbars`), and no room that a bar takes, which the sizes
of its parts show. Another presence or side is `wrong`, and so is a thickness
or a room that differs by more than 1 px, or a thumb's thickness by more than
half a pixel; lengths and places have the
tolerances of sizes and places. A browser can draw its own bars beside the
content or over it, as macOS does without a mouse: that browser is asked to draw
them beside it, and `table.md` says which it does. Over the content their place
and size are not known; where the two sides were read with
different kinds, the room is not compared. The boxes, borders and texts are
compared in that read too, the part around a box that scrolls being the same on
both sides, and only what the read at rest did not state (by
part, property and difference) is listed. The
reference's bar and thumb elements are compared as bars only, not as parts, so
the bars inside an opened panel are not compared.

#### Changes over time

At rest in the light theme, the first control of each example that changes where
it stands is clicked: a switch, checkbox, radio, toggle, tab, or accordion or
collapsible trigger. It adds one load of each pane, no pictures, and results in
the state `motion`. The first control that opens a panel is opened too, in a
load of its own; see [Panels over time](#panels-over-time).

Motion is not reduced for this read, and time only moves when told: the
reference's and DOM's animations are held and set to each time, one that repeats
for ever left out, and the canvas page's `performance.now` and frame times are
replaced. Read are places, sizes and colours before the click, at 0, 25, 50, 75,
100, 150, 200, 300 and 500 ms after it and at the end. The thumb of a switch,
which the DOM pane draws with a pseudo-element and the canvas as a shape, is
read for this state only. Border colours are not compared over time. A control
that the two sides size too unlike to pair, as a radio that is a row with its
label, is the same one in order among those that act alike in the example.
The two that were clicked are always compared with each other, and where one side
has no labels and both have as many, all of their kind in reading order.

Listed as not compared: a change that a timer of the page's scripts makes, what
moves and has no partner, and what is gone at the end, as what closes.

A part moves when its place, size or colour at 0 ms differs from the end by more
than the limits above. Where it moves in the reference or in the pane, each
side's way is a share of its own, from 0 to 1: another start or end is for the
other states. A part has at most one finding, the first of:

- `moves`: only one side moves it.
- `duration`: the first time from which it stays within 0.02 of the end differs.
- `curve`: before the reference is at its end, the share is more than 0.1 outside
  all that the reference had in the 16 ms before.

The same transition read one frame late is 0.04 off, at its end in the same
time. A linear one is 0.16 off, and 100 or 200 ms against 150 changes the
duration. Both limits are widened by what a read rounds off. The rules are in
[viewer-motion.mjs](viewer-motion.mjs).

##### Panels over time

A select, popover, dropdown, dialog, combobox or context menu is pressed, and a
tooltip or hover card is pointed at, a navigation menu too. The language picker of
a right-to-left example is left for the example's own panel where it has one. The
clocks stand before the pointer moves, and the times are counted from when the
panel is there. Read are the panel's box as painted and its opacity with that of
its ancestors, and the opacity of the backdrop, also a `::backdrop`
([panel-read.mjs](panel-read.mjs)). Each is one pair, with one finding by the
rules above; `opacity` is one more property, with a limit of 0.02. A panel that
is not there before the click and does not move has jumped there. A fade of
100 ms passes read one frame late (0.015 short of the end); no fade, 50 ms and
200 ms fail.

The canvas states the box of some panels and no opacity. It is compared as there
at once where what it paints does not change over the times: at the panel's edge
and, on a backdrop, around it, or for a panel that states no box, within 400 px
above and below its control, as other examples move on their own. The
control and its focus ring are left out, as they change on their own. A menu at
the pointer is inside its control, which is then not left out. A panel that the
canvas page has as elements is read from them.

A canvas paints all of itself at each step of its clock, which takes seconds on a
software adapter. A panel that opens after a delay is therefore looked for in steps
of six frames, and then once more in a new load, from the last step without it, one
frame at a time. While the clock stands, frames of the page run only while the tool
waits for them: a canvas that waits for a delay would otherwise paint the same
picture over and over, and the adapter would fall behind. A run prints the longest
of these reads.

Listed as not compared: closing, a panel that does not open with the clock held,
also not in a second load, one that a script timer of the page still changes, a native select, and a panel
that the canvas paints otherwise on the way than it states.

#### The Tab key in a low window

At rest, in the light theme, each pane is loaded once more in a window 500 px
high, lower than most pages of examples and higher than any one control, and
Tab is pressed with real key events until the focus leaves the page, comes
round, or 90 presses reach nothing new (600 at most). After each press, once
the page is still, the focused control and its box in the window are read, cut
by what scrolls around it. A canvas says which of its controls has the focus;
where a DOM element over it holds the focus and can be seen, its box is taken.
The results are in the state `keyboard`, without pictures, and `--reads` writes
each walk.

Each control that the reference focuses and shows must show in a pane too: all
of it, or as much as the window holds when it is higher, within 1 px. An example
has at most one finding of each sort, with the first control by name and the
number of controls: how far the far edge of the first is out of the window and
on which side (of the window, or of a scroll area that cuts it), and, where the walk of the pane ended by itself, that a control
is not reached with the Tab key. Not compared, and listed: a control that the
reference itself does not show, one that is not found in the pane (as a radio
that a canvas states only as its group), and a page that the window holds. A
canvas states no ancestors of its controls, so a scroll area cuts only a control
whose middle is inside it. The rules are in
[viewer-keyboard.mjs](viewer-keyboard.mjs).

#### The Tab key from pane to pane

A person sees the three panes in [index.html](index.html), side by side in one
scroller, so the focus leaves a pane at its bottom and enters the next at its
top, where the page around the frames has to follow. For each component the
viewer is loaded once in a window of 1440 by 900, in the light theme. For each
pane the focus is put on the last thing before it that takes the Tab key, the
comparison is scrolled to its end, and Tab is pressed until the focus is in the
pane (12 presses at most). The walk goes on until a control lies more than one
visible height below the first, the focus leaves the pane or comes round, or 40
steps. Each box is moved by the place of its frame and judged against the part
of the scroller that the window shows, by the same rules as above, with the
reference pane as the reference. The finding says where the control is the first
after the pane before it. That first one has to be in view also where the
reference does not focus it, or focuses nothing. A walk that its own limit ended calls nothing
unreached. Where the rules above find only a part of a control of the canvas,
such as the thumb of a slider, the focused element over the canvas is taken
whose box is around it. A reference that focuses nothing leaves nothing to
compare, and that is listed, not a failed read. The results are in the state
`keyboard-viewer`; `--reads` writes each walk. Most examples of a long page are
further than the walk goes, and are listed as not compared.

### See the results in the viewer (#1334)

Each example row has a result button with one icon for the DOM pane and one for
the WebGPU pane: a check (matches), two waves (small difference), a not-equal sign
(differs), a cross (wrong), two arrows
(stand-in) or a dash (not measured). A small triangle marks a protected example. The component's title
counts the examples that match on each renderer.

**Wrong** and **small difference** come from the structure, the worst finding in
both themes and all states; **differs** from the pictures. Wrong comes before
differs, and that before small difference. The panel and `table.md` give the first
reason. An example whose structure could not be read is not fully measured. A run
that compared pictures only, such as one recorded before #1426, has the verdict of
its pictures.

The button opens a panel with the revision, date, browser and graphics adapter of
the result, then the numbers of every theme and state, and the reference, the
pane and their difference side by side. A result comes from one run, over both
themes: a local run or the committed `viewer-comparison.json`, one from the
running build first, then the newest.

- **Not measured** is never shown as a match: an example no run covers, a
  renderer, theme or state without an answer. "Not fully measured" means that
  some of it was measured and nothing that was differs.
- **Older** means the result is not known to be from the running build
  (`pkg/build-stamp.json`): the build it measured was of another revision
  or other sources, or of an uncommitted revision without a digest.
- **Stand-in** (two arrows) means that a renderer shows another component, or
  parts put together by the example, in place of the reference's own component.
  It is never shown as a match, whatever the picture. The panel names the
  component, what is shown and what is missing. The list is
  [viewer-stand-ins.json](viewer-stand-ins.json) (#1367). An entry goes away
  only with the real component: `src/viewer_stand_ins.rs` fails when the entry
  is removed first, and when it stays afterwards.
- **Protected** entries are on [viewer-lock.json](viewer-lock.json). The panel
  says how many of the example's entries are.

The summary holds no pictures; they come from local runs, of every
theme and state that was measured. To compare one example:

```sh
node examples/shadcn-parity/compare-viewer.mjs --example button/size
```

It runs the example in the same panes as a full run, writes to
`dist/viewer-comparison/examples/<component>/<id>/` and leaves the full run's
files alone; reload the viewer to see it. A later full run replaces it. A run
that lacks a theme, a state or a renderer, has another width or runs out of time
is not shown by the viewer, nor one that measured nothing; the earlier result
then stays.

### Lock the matching examples (#1320)

The examples that match are listed in [viewer-lock.json](viewer-lock.json), and
a change that makes one differ fails CI (`shadcn-parity-lock`, one job per
renderer). After `./build.sh`:

```sh
node examples/shadcn-parity/viewer-lock.mjs check [--renderer dom|webgpu]
```

**Protected** is one entry per
`renderer/component/example/theme/rest|hover-0|hover-1|focus-0|open-0`. Only
those are run, by the comparison above with its rules and thresholds: the list
has none of its own. So **a colour change under that limit (a luminance
difference of 40) is not seen**, nor is anything else the comparison never
measures. Not protected: what differs, what the software adapter cannot measure
or does not draw the same way every time (listed in `notProtected` with the
reason), a canvas pane that was read late in any run, the first hover, focus and
opening of the RTL examples (the control driven there is the language picker),
`carousel/plugin` (it moves by itself), and the open navigation menu (hover opens
it after 200 ms and a click toggles it, so a slow click closes it).

**A failure.** The report (job summary, `dist/viewer-lock/lock.md`, and the
`viewer-lock-<renderer>` artifact with `images/`) names each failing entry and
why: `differs` with the share of wrong pixels or the findings, or why there is
no answer. A missing, unloadable or unmeasured example fails; it never counts as
matching. Neither does a match in a pane that never held still or whose images
did not load, on the renderer's side or the reference's. A run on another kind of
adapter than the list's (`linux-software`), at another width or with other
thresholds fails as a whole, so on a desktop with a graphics card `check` reports
the differences but cannot pass.

**Adding after a fix.** Run the `parity-lock-measure` workflow on the branch
(mode `compare`), download the `viewer-comparison-<n>` artifacts into separate
directories, then:

```sh
node examples/shadcn-parity/viewer-lock.mjs add --from 1/result.json --from 2/result.json --from 3/result.json
```

and commit the list. It needs at least 3 different runs of one committed revision,
each with a viewer built from it, and adds only what matches in all of them.
`--only dom/alert` (repeatable) limits it to keys under that prefix, or to one
key, which is an error if refused or if it is protected and no longer matches.
It never takes an entry off.

**Removing** an entry: move it from `protected` to `removed` with the reason,
for example `"removed": { "dom/alert/demo/light/rest": "why" }`.
`viewer-lock.mjs growth --base <ref>` fails in CI if an entry disappears without
one, and every report shows the removals.

**Structure (#1426).** `check` compares pictures only. The structure of the
protected examples is judged in the full comparison, which has read it already, by
`shadcn-parity-compare-table`:

```sh
node examples/shadcn-parity/viewer-lock.mjs structure --from result.json
```

A new `wrong` finding fails, although the picture matches, and so does a read that
is missing. The states `open` and `chosen` belong to the entry `open-0`, a hovered
or focused control to its own, and all others to `rest`. Many protected examples had
wrong findings when this began. [viewer-lock-wrong.json](viewer-lock-wrong.json)
names the parts of each, per state and property, and a part that it does not name
fails, also when another one was repaired. The number beside a part is how many of
that name are wrong: parts of one name in an example are not told apart. A known
difference that gets larger is not seen. A finding about several parts has all their
names in `members` of `result.json`; a run without them is refused. Where parts that
moved together are not all wrong by themselves, `wrong` names those that are, and only they
get into the list. `structure.md`
lists the parts that can go after a fix; write the list anew from one or more full
runs in CI:

```sh
node examples/shadcn-parity/viewer-lock.mjs known --from result.json
```

`growth` fails when a part is new in the list, unless `raised` in that file has a new reason for
the entry or the property, for example `"raised": { "ink": "why" }` when the
comparison starts to measure more.

### Text of the fields (#1427)

`verify-field-text.mjs` compares the text of every text entry with the reference:
size, weight, line height, the colour of value, placeholder and caret, and the
direction, also right to left. It reads `input`, `card`, `field`, `input-group`,
`combobox` and `input-otp`, light and dark, on both sides of 768px. The DOM pane
is read from computed styles, the canvas from what its painters were given, so
it needs no pixels. It reads the reference live and fails when that differs from
`measured/shadcn-nova/input-text.json`, which the canvas and native tests read;
`--record` writes the file anew.

```bash
node verify-field-text.mjs [component...] [--pane dom|gpu] [--record]
```

Two differences are accepted, each for one example. The reference's chips input
of `combobox` `rtl` computes left to right, because that example sets no `dir`
around it. The placeholder of `input-group` `custom` stays grey where the
reference takes half the text colour: no public API sets it.

## Measured components (#1367)

A measured component takes its style values from the pinned reference instead
of from hand. Skeleton, Separator, Switch, Select, the choice card of a Switch or
Checkbox and Slider are measured. Button is measured, and only the DOM is drawn
from its generated rules. [Badge](#badge) is measured too, and both the DOM and
the canvas are drawn from its values. A viewer example that uses one needs no stand-in entry, and
`src/viewer_stand_ins.rs` reports an example that mounts fewer switches than its
reference does, or a native Select where its reference has a Select with a list. `Toggle` without `pressed` is the same control as `Switch`. [Spinner](#spinner) is measured too, and both the DOM and
the canvas are drawn from its values.
[`measured/`](measured) holds one folder per design system:
`system.json` (reference page, themes, directions, colour and radius variables,
pinned files), and for each component a hand-written `<component>.spec.json` and
the measured `<component>.json`.

To add a component, after `./build.sh`:

1. Write the spec. Each part has a `selector` (and `pseudo`) for one instance
   to measure, `every`, `web` and `node` (how to find all its instances on the
   reference pane, in the DOM pane and in the WebGPU pane), and the DOM
   `target` element that `web` styles. `axes`, `states`, `unreachable` and
   `drive` say what is measured and how it is reached; `on` gives the DOM
   selector of each axis value; `excluded` lists properties left out, each with
   its reason. A `page` other than the component's own examples shows every
   combination (`viewer-reference/switch-specimens.tsx`).
   `animates` puts the part's animation on what is inside it, such as `> *`.
   Without `verify`, `byExample` leaves out our instances in the examples where
   the reference has none.
2. `node measured/measure.mjs <system> <component>` writes the data.
   `node measured/generate.mjs` writes the DOM rules and the Rust values.
3. Use the generated values in both renderers. Structure and behaviour are
   still written by hand. Until then the spec has `"rendered": false`, and
   `verify.mjs` says that it does not verify the component.
4. `node measured/verify.mjs <component>` compares both panes with the data.
   CI runs it in five jobs, with `--part 1/5` to `--part 5/5`, and measures the
   reference twice in the three parts of `shadcn-parity-reference`.

States are rest, hover, keyboard focus, focus with hover, and pressed, which is
left out when it shows nothing hover does not. They are reached with real
pointer and keyboard input. A cell is stored as its difference from the first
cell of the same part and theme. `differs` lists what sets a part apart from a
bare element of the reference, and `target` what the DOM target does not show
by itself; the generator must say both in the DOM rules, and the first in the
Rust values too, or stop. Each property follows the smallest set of axes that
decides it, and the conditions of the DOM rules exclude each other, so their
order does not matter.

`verify.mjs` compares every instance of a part, per theme and direction:

- DOM: every stored property of the computed style. A property the part does
  not set may also keep what the example or the page gives it; those are listed
  in the output.
- WebGPU: the painted fill, corners, stroke and opacity.
- Animation: values at fixed times of a test clock against the reference's,
  timing and easing against the data (DOM), and the pixel where it is palest.
- Reduced motion, and that the canvas asks for no frame while out of view.

A spec with `verify`, as Switch and the choice card have, is checked instead in
every stored state on its specimens page: computed styles and boxes in DOM, and
in WebGPU what the painter was given, a few pixels and, for the card, its texts.
The four Button specs (`button`, `button-size`, `button-link` and
`button-link-size`) share one page and name the DOM only, so their WebGPU side is
not checked yet. `verify.mjs` does not yet read a stored `inherit` or `mix`
value: such a cell is reported as a difference.

The Spinner's spec names what `animates` inside ours. Beside the stored cells,
every Spinner of its specimens page is then compared with the reference's, in
DOM and WebGPU: its size, its place in its Button or Badge, the colour it
inherits, and, with the clock stopped at the same times, the angle (within 0.1
degree in DOM, 0.5 on the canvas), the pivot, and in DOM the timing. A place is
held to 0.05 px in DOM and 0.5 px on the canvas, which rounds layout. Two things
are not compared. Our `Field` takes a control, so it holds no Spinner. Under
reduced motion the reference keeps turning, while ours stands still at the angle
0 in both and asks for no frames: only ours is checked. Our loading Button is
disabled, and the reference's page has an enabled one: the canvas colour is
compared with the reference's faded as ours in DOM is.

For a spec without it, `verify.mjs` does not cover: states other than rest, boxes
and layout (each component's `verify-*.mjs` does that), anything the WebGPU
painter draws other than quads, and animations of anything but opacity on WebGPU. The data belongs to one
Chrome major version; the `shadcn-parity-measured` CI job measures the
reference twice and compares the two results with each other.

One difference in the shipped theme is not seen there. The dark `destructive`
colour of Graphics has alpha 0.92 where the reference's is opaque, so a dark
invalid Switch differs from the reference by about 8 of 255. The specimens page
is compared under the reference's colour.

### Select

The DOM, Graphics and canvas renderers draw Select from the measured values;
the console draws its own popup. It has three specs, `select-trigger`, `select-list`
and `select-motion`, and the positions of the open list in
`select-positions.json`.

`node measured/verify.mjs select-trigger select-list select-motion` compares
our page (`src/viewer_select_specimens.rs`) with them: every part in every
state, the opening and closing, and each measured position, with
`measured/verify-panel.mjs`. Of the sides of `select-motion`, only `bottom` is
on the page: our list cannot be asked for another.

`select-trigger` and `select-list` also name the WebGPU renderer. The canvas is
read from what it was given to draw and from the pixels of its texture
(`measured/verify-panel-canvas.mjs`); the run names what it cannot compare
there. `select-motion` is compared there in the DOM only; the canvas's motion
is compared by `verify-motion.mjs`.
On Web the arrow keys move off a chosen disabled option, where the reference's
do not.

`node verify-invalid.mjs` compares the invalid Switch and Select of the viewer's
pages, with their own themes, at one and two device pixels to a CSS pixel: the
edges of the ring and border, the colour of every text and the ink of each line.
CI runs `edges colours ink light`: a theme limits `ink` alone. `node
verify-invalid.mjs ink dark` fails: text on the dark theme's canvas is 2 to 5 %
heavier than the reference's, as the coverage curve assumes a page of 23/255 and
this one is 10/255.

`node verify-button-mix.mjs <light|dark> <ltr|rtl> [i/n]` compares a Button in a
Field, a Button Group and an Input Group with the reference at rest, hover and
keyboard focus: the pixels around it and its Input Group, and the label's colour,
in the DOM and on the canvas. It leaves out the points that a disabled or invalid
Input of a Field paints itself. Where the ring of an invalid or focused Button
lies on its neighbour, the canvas is drawn directly. `i/n` takes the i-th of n
runs of specimens. CI runs all four, each in two slices, as blocking checks.

`node verify-select.mjs` checks the viewer's pages. On the seven Select
examples, at 320 and 840 px in light and dark, the DOM and WebGPU panes must
have the reference pane's closed trigger and, after each step, its open list:
entries, highlight, choice, place and size, pointer, keys, typeahead, Escape and
focus, the Align Item switch and a language change. It compares geometry and
state, not pixels. Where the reference leaves a trigger without a name, ours has
one. CI runs it as a blocking check. The other examples with a Select are
covered by their component's `verify-*.mjs`.

The language picker of the RTL examples is this Select too. The checks change
the language with real input on it, through `language-picker.mjs`.

`node verify-select-behaviour.mjs` runs the same keys and pointer input on the
reference's Select and on ours and compares the state after every step: open,
highlight, choice, text shown, focus, form value and where the list is. With
`webgpu` as argument it runs the same steps on the canvas, without the outline
of forced colours; the motion is compared by the next check.

`node verify-motion.mjs` compares how the Switch and Select move on the canvas
with the reference at the same times of each motion: the thumb, the colours, the
ring and border, both sizes and directions, a return in the middle, reduced
motion and the first paint, and for the list beside its trigger the opacity and
place as it opens, closes and opens again. The canvas is held at a time with
`debug_set_motion_time`, and native windows share the code, which their tests
drive with a clock of their own. The web canvas does not group a moving list, so
it fades shape by shape there. Drawn directly that looks as the reference's
group does; blended in linear light, the partly covered pixels of its text fade
more slowly. A disabled Switch changed from code fades but is not compared, as
the canvas page cannot disable one. A change of theme is painted at once.
Of the Tabs it compares what the painter was given for two triggers, in light and
dark, both variants: hover, keyboard focus, a selection, one turned back and
reduced motion, and the focus again with Chrome started at a scale of 2, where it
cuts an outline on its way to device pixels.
Arguments name the parts to run; `part:i/n` takes every n-th case of a part
that compares a group, from the i-th.

It also compares a Button and a Badge that is a link, under the pointer and with
the keyboard focus, in both themes, and for the Badge our DOM too. A focused
link's outline moves its width and offset in the reference, and Chrome paints it
at its end from the first instant, so the canvas's two strokes, drawn at once,
are held against the end.

- `inheritable` gives each listed property a value to set on the parent alone:
  where the part follows it, the cell says `inherit`, and Rust says
  `Inheritable::Inherited`.
- A colour that is a mix of two variables is stored with both and the share.
- `on` on a part replaces selectors of the spec's `on`, for a part inside the
  element that carries them.
- `sources` on a part, with `radius`, also writes the factor and cap of the
  theme's radius to Rust.
- `"rendered": false` also keeps the DOM rules out of the stylesheet: they are
  built, and not written.
- `"panels": true` also scopes the DOM rules to what holds parts outside the
  root: a dialog, a drawer, a sheet, a toast viewport or a hover card.
- `"combines"` lists the axes whose values one element can carry together, as an
  icon at each end. A property then follows the presence of one value at most.
- `"inert"` is a selector for elements that hover and press do not apply to, as
  a disabled link: the reference has no such state. They look as at rest.
- A panel drawn in a portal: `open` names what to press and the panel that
  appears, and `when` the combinations that have it open (`park` moves the
  pointer away). Each instance and state is opened afresh with the pointer and
  closed with Escape.
- `highlighted` is read on each element: the item the panel marks by itself,
  by the pointer (`hover`), by the keyboard (`focus`) or none any more
  (`left`). `unmarked` names the axes a part's own element says nothing about.
- `layout` lists variables that layout writes. What follows one is a `result`.
  A size that is a `result` in some combinations only is left to layout there.
- `lengths` names variables that the component sets itself and that callers
  change: `"--gutter": { "part": "widget/root", "web": "--mikui-widget-gutter" }`
  is the reference's variable, the part that sets it and the name of ours. What
  moves with one is stored as a multiple of it, unless layout decides it. A
  padding or gap becomes `<PART>_PADDING_SCALE` or `<PART>_GAP_SCALE`, factors
  of the item `<part>_<variable>_length`; a fixed length other than `0px` beside
  a factor, or another property that follows a variable, stops the generator.
  Corners or border widths that are not all equal make `<PART>_RADIUS` a
  `Corners` and `<PART>_BORDER_WIDTH` an `Edges`.
- `instance` on a part lists what an example or the component's inline style
  writes, as a list or with a reason each: it is not style.
- `pressed-away` is a press with the pointer gone from the part, by `away`. It
  is what a press shows where no pointer hovers. `"release": "in place"` lets
  go on the part, for one that a held pointer drags.
- `"panels": true` also scopes the DOM rules to what holds parts outside the
  root: a dialog, a drawer, a sheet or a toast viewport.
- A part with `motion` has its `enter` and `leave` animations stored, and the
  generator writes one item for each number that moves.
- `when` on a part limits it to some specimens. `keep` adds a property the
  reference's surroundings happen to have too. `unpainted` leaves out borders
  and outlines that draw nothing. `impossible` gives the reason a state does
  not exist, and the tool checks that the press opens the panel. For `focus`
  it checks that the focused cells are the resting ones.
- `node measured/positions.mjs <system> <name> [--check]` reads
  `<name>.cases.json` and writes the rectangles of each case to `<name>.json`,
  and with a panel its scroll offsets and side.

With `alignItemWithTrigger` off the reference shows no scroll arrows: the panel
itself scrolls.

### Tabs

Tabs are measured, and the DOM renderer and the canvas draw the values:
`tabs` has the root, list and panel, `tabs-trigger` the trigger and the
underline of the line variant, and `tabs-icon` the size of an icon. The viewer's
Tabs page shows the six examples in all three panes. On the specimens page each list
has one trigger with a tab stop of its own, so that the Tab key reaches it
whether it is selected or not.

`verify.mjs` compares the DOM pane and the canvas with the three files on
`tabs-specimens`, every state reached with real input, and the places of
`tabs-positions.json` on `tabs-placed`. On the canvas `tabs-cells.mjs` does it,
linear and direct. One pixel of the selected trigger's shadow is named there as
different. A `Tabs` cannot be given no selection, so where a specimen's trigger
is not selected ours selects a second tab, which only the DOM pane hides: on the
canvas it shows and holds the tab stop. On `tabs-placed` a controlled `Tabs`
without a value, or a value that no tab has, takes the last tab, which is
decided.

The page `tabs-placed` holds one Tabs in a fixed place, between two stops; its
address sets the variant, orientation, tabs, selection, disabled tabs, panels,
box and content. `tabs-positions.json` has the boxes of its root, list,
triggers and visible panel. The underline is not in it: it follows from the
trigger's box and the measured insets, which start inside the 1 px border. In a
horizontal list it is as wide as the trigger less 2 px, 2 px high, 2 px below
it. In a vertical one it is as high as the trigger less 2 px, 2 px wide, 1 px
off its end side.

`node verify-tabs-behaviour.mjs reference` prints the selection, focus, ring,
tab stops, panels and ARIA of the reference after each step of keys, mouse and
touch, and fails if a second run differs. With `dom` or `canvas` it runs the
same on ours and fails on any difference but the decided ones, which it prints:
the last tab, as above; with activate on focus, an arrow that comes back to a
tab pressed with the right button selects it, which the reference no longer does;
and on the canvas alone a Button
keeps the focus of a press on a blank place until the release, and a press on a
panel does not focus it yet. The canvas states no `disabled`. The reference's
`Tabs` does not hand
`orientation` to its primitive: its vertical list takes the arrows of a
horizontal one and has no `aria-orientation`.

### Button

Five specs on one specimens page, so that no property is a full cross product.
`button` holds the look of each variant and state, `button-size` the measures of
each size, and `button-group` the corners, border widths and drawing order
inside a Button Group. A few sizes measured under other variants agreed with the
first two combined.

`button-link` and `button-link-size` hold the same for a link drawn as a button:
`<a className={buttonVariants(...)}>`, whose classes are not merged, so the
stylesheet's order decides between two that conflict. Such a link has a 16 px
icon at every size, the theme's full radius and a line height of 18.29 px at
`sm`; in light an `outline` link has no border colour, and a focused
`destructive` one takes the ordinary ring. A link has no disabled state. They
are specs of their own because a part has one DOM target element, and a link has
no disabled and no group axis. A button with a link target takes these values; a
pagination link is a merged Button and keeps the button's.

The DOM draws a sized Button from the generated rules of the four specs other
than `button-group`, which are in `styles.css` under
`.btn[data-size]:not([data-size=inline])`: a button without a size keeps the
theme's own metrics. `inline` has no counterpart in the reference, so the
element carries its values, from `mikui_style::button`, as variables. The other
renderers take every value through that module.

In a Button Group, `button-size` and `button-group` both give a radius and
border widths, at equal specificity: `button-group` wins, so its rules come
after. An only child has the theme's full radius at every size. The other
places were measured at the default size; that a smaller size has the full
radius there too is read from the classes.

What the reference does:

- Outline and ghost set no text colour at rest.
- A held press moves a button down 1 px, except one with a popup.
- A disabled button takes no pointer.
- The fill ends inside the border (`background-clip: padding-box`), so the
  transparent border of most variants shows the page.
- Button Group has no right to left variation: its corners are physical, so in
  a right to left page the first button is rounded on its left, inner side.

### Badge

Two specs on one specimens page. `badge` holds the colours of each variant, on a
`span` (`badge/root`) and on a link (`badge/link`), with and without
`aria-invalid`; they are two parts because a part has one DOM target element.
`badge-size` holds the measures with an icon at the start, at the end, at both
or at neither. No example has an icon without `data-icon`, so none is measured.
Variants with icons, measured beside the specs, agreed with the two combined.

What the reference does:

- Only `ghost` and `link` react to the pointer on a `span`; the others on a
  link alone. `ghost` sets no text colour at rest.
- The radius is 2.6 times `--radius`, more than half the height.
- The fill lies under the transparent border.
- `aria-invalid` colours the border, and the ring where the focus gives one.
- A focused link has the 3 px shadow ring and the browser's own `auto` outline
  over it, 1 px wide and 1 px out. The viewer's comparison reads the ring in the
  middle of the shadow's band (`ringOf` in `viewer-surface.mjs`), where that
  outline paints a contrasting line: it sees the colour of the page in light and
  near it in dark.
- That outline also paints the box's border row, in its `outline-color`. It
  shows on an invalid link, whose border is not already that grey.
- Its width is `fit-content`, which the data holds as a result of layout: the
  generated rules do not say it.

By hand in `styles.css`: that width, the font family, an application's palette,
and the rules for reduced motion and forced colours. The icons are sized by the
badge's own rule, so `keep` holds their width and height.

`badge-cells.mjs` says how the canvas check differs from the Button's. A `span`
has no hit rect on the canvas, so a ghost or link `span` keeps its rest look
under the pointer, and those states are not compared there.

### Slider

The core `Slider` is built from the reference's parts, and the layout engine
places them as `slider-positions.json` has them. The DOM, Graphics and canvas
renderers draw and drive it from the measured values. `slider.spec.json` and
`slider-positions.cases.json` hold what the reference shows, and the generator
writes `measured/shadcn_nova/slider.rs` and the `.slider-*` rules. Sizes that
layout decides (the length of the root, control and track, and of the range)
are not in them.

`node verify-slider-behaviour.mjs reference` prints the reference's values,
focus, topmost thumb and value text after each step of keys and pointer input,
and fails if a second run differs. With `dom` or `canvas` it takes ours through
the same cases and steps and compares. One difference is expected: the reference keeps a
start value that is off its step (33 with step 10) where ours snaps it.

`node measured/verify.mjs slider` compares every state and position on the DOM
and on the canvas; `slider-cells.mjs` reads the canvas's states, at one and two
device pixels to a CSS pixel. `node verify-slider.mjs` drives the viewer's
Slider examples in all three panes. Ours shows the hover ring for keyboard
focus.

To assistive technology each thumb is a slider: a hidden range input on the DOM
and the canvas, and on macOS an element with increment and decrement. Linux and
Windows read its value and cannot set it.

What the reference does:

- Keyboard focus shows no ring: the classes are on the thumb, and the focus is
  on the range input inside it. Hover and a held press show one.
- A drag pushes the other thumbs and leaves them there; keys stop at them.
- A press on a thumb or its hit area moves nothing. A press on the track moves
  the nearest thumb, the later one of two as near.
- Arrows left and right follow the reading direction, also when vertical.
- A Slider whose box is resized keeps its thumbs at the percentages of the old
  size, up to 2 px off, until its value changes. Ours are placed again.

### Card

The DOM draws the composed Card from the measured values. `node measured/verify.mjs card`
compares its parts' styles on every combination and their places on each sized Card.
A Card with only children has the surface and no box of its own. As in the reference,
a title alone beside an action keeps the 4 px gap of the missing description.

### Separator

All three renderers take its colour and 1 px thickness from the measured values.
Layout gives the length: the one value by hand in the DOM is `width: 100%` of a
horizontal line, and a vertical one has the reference's `align-self: stretch`.
So it starts at the top of its row, also when `h-*` or `max-h-*` keeps it
shorter, and has no height in a column without one of its own.
`node measured/verify.mjs separator` compares its styles and painted fill, and
`node verify-separator.mjs` its boxes, on `viewer-reference/separator-specimens.tsx`
and `src/viewer_separator_specimens.rs`. The Field and the Button Group
place their line in their own way, and the check says by how much: the reference
wraps the Field's line in a 20 px box, and gives the group's line 1 px of margin.

## Capture fixture

A runnable, side-by-side comparison of the production `mikui-web` DOM
renderer against a pinned public shadcn/ui reference, starting with `Card`
and `Button` (#278), then `Input` and `Scroll Area` (#353), and expanded
since. See the [catalogue coverage index](#catalogue-coverage-index-276)
for the current feature scope and its limits; the visual oracle covers a
smaller subset. The DOM/shadcn panes are a pure DOM/CSS fixture,
buildable and screenshottable independently of the wgpu backend. A third,
opt-in pane (#277) renders the *same* fixture through `mikui-graphics`'s
pipeline inside a WebGPU `<canvas>`, falling back to a plain message in a
browser without WebGPU — see `mikui_web::canvas`'s module docs for what
that path does and doesn't cover yet.

- `index.html` — the human-facing side-by-side viewer (three `<iframe>`s,
  theme + viewport toggles). Open this to look at the comparison live.
- `mikui.html` — the `mikui-web` pane. Mounts `src/lib.rs`'s fixture through
  `mikui_web::Mikui`.
- `shadcn.html` — the shadcn/ui reference pane. Static markup using the
  pinned component source's own class strings and `data-slot` attributes,
  compiled with the project's locked Tailwind 4.
- `webgpu.html` (#277) — the WebGPU canvas pane. Feature-detects
  `navigator.gpu` before importing its own wasm build at all; mounts the
  same fixture through `mikui_web::canvas::mount_with_render_mode` (`canvas_start`, built
  with the `webgpu-canvas` Cargo feature into a separate `pkg-canvas/`
  artifact so the DOM pane's `pkg/` stays wgpu-free). The pane requests
  readable sRGB for its opaque page so dark Card elevation survives
  linear-light blending. Use `?canvasRenderMode=direct` to compare with
  direct rendering. See the [Card compositor check](../../docs/studies/precision-464/production-canvas.md).
- `capture.mjs` — the screenshot workflow (below). Covers the DOM/shadcn
  panes only — the canvas pane's own browser smoke test is
  `webgpu-smoke.mjs`.
- `compare-computed-styles.mjs` (#406) — the automated computed-style diff
  workflow (below), covering the same DOM/shadcn panes as `capture.mjs`.
  `parity-targets.mjs` (the per-page selector/property definitions) and
  `compare-lib.mjs` (the pure normalize/diff logic, `node --test`-covered
  in `compare-lib.test.mjs`) are its two supporting modules.
- `measure-input-text.mjs` (#534) — re-measures the Input field's rendered
  text (ink start column, baseline Y, run width) on `webgpu.html` vs
  `shadcn.html`, in both themes, via a background-diff pixel comparison.
  See "Input text re-measurement" below.
- `measure-checkbox.mjs` — real pinned React/Radix Checkbox versus the
  shared Mikui DOM and WebGPU row, with trusted pointer/keyboard input in
  both themes. [Baseline, isolated candidate and production evidence](../../docs/reports/checkbox-276/README.md)
  document the bounded DOM improvement and remaining WebGPU differences.
- `verify-checkbox-focus.mjs` — independently rechecks the opt-in
  [Canvas Checkbox palette/focus candidate](../../docs/reports/checkbox-276/canvas-focus/README.md),
  including actual renderer adapter/device evidence and unchanged 16px geometry.
  Its `--indicators` mode checks the separately opt-in
  [checked/mixed indicator candidate](../../docs/reports/checkbox-276/canvas-indicator/README.md);
  `summarize-checkbox-indicators.mjs` verifies an ignored raw matrix before
  producing the compact per-state and remaining-pixel summary.
- `verify-checkbox-canvas.mjs` — checks the retained real Chrome
  [16px canvas Checkbox candidate](../../docs/reports/checkbox-276/canvas-geometry/README.md)
  in Slug and bitmap text lanes, with explicit painted bounds, color probes,
  trusted input and remaining visual errors. Shared and native defaults stay intact.
- `verify-color-scheme.mjs` (#534) — confirms `crates/web/styles.css`'s
  `color-scheme` rule actually changes the browser's native UI chrome
  (default text-selection color) between themes on `mikui.html`, not just
  that the declaration is present. See "`color-scheme` declaration" below.
- `measure-focus-ring.mjs` (#461) — transition-enabled DOM vs WebGPU
  focus recapture in both themes and motion modes, reusing #534's CDP
  harness. Uses the opt-in `webgpu.html?focusCapture=1` Input-only scene.
  See [measured frames, timing brackets and limitations](../../docs/reports/focus-ring-461/README.md).
  The [post-#706 focused-border alignment](../../docs/reports/focus-border-461/README.md)
  records the confined painter change, normal/reduced recapture and sample verifier for #461/#276.

## Catalogue coverage index (#276)

Historical source audit at `86db6d4c` (2026-12-12, before #687 and #689),
documented in `c720a130`, for the existing public
[tracker #276](https://github.com/mikbry/ui/issues/276). The table records
feature coverage at that snapshot, with later changes documented below.
The visual oracle measures selected rendering states.
WGPU, DOM and console are ADR 0013's three backends. WebGPU canvas shares
WGPU's walker and has its own input dispatcher.

Scope is the **62 named entries** in the official
[pinned new-york-v4 registry](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/_registry.ts),
enumerated below, plus Data Table, Date Picker and Typography as docs/recipe
scope. This avoids the tracker's old approximate count. The
[current component index](https://ui.shadcn.com/docs/components) evolves;
this table uses the same fixed reference as the visual fixture, rather
than claiming to cover every current addition.

`Yes` means a shared builder lowers to `AppTree` and the backend renders
and handles its supported interaction. `Partial` means an integrated
component or recipe with the limitation stated in the row or notes below.
`None` means no integrated catalogue component
was found; a headless state machine or drawing helper alone does not count.
Shared components need not each have a dedicated `NodeKind`: registered
`Custom` types and compositions of existing nodes also count.

| Pinned registry entries / recipe | Shared equivalent | WGPU | DOM | WebGPU canvas | Console |
|---|---|---|---|---|---|
| button, card, input, scroll-area | `Button`, `Card`, `TextField`, `ScrollArea` | Yes | Yes | Yes | Yes |
| button-group | [`ButtonGroup`](../../crates/core/src/components/button_group.rs) with independent Buttons and decorative Separators | Yes | Yes | Partial | Yes |
| badge | `Badge` | Yes | Yes | Yes | Yes |
| [slider](#slider-recipe) | `Slider`, with [measured values](#slider) | Yes | Yes | Yes | Yes |
| switch | [`Switch`](../../crates/core/src/components/switch.rs), with [measured values](#measured-components-1367) | Yes | Yes | Yes | Yes |
| toggle, toggle-group | [`Toggle::pressed`, `ToggleGroup`](#toggle-and-toggle-group) | Yes | Yes | Partial | Yes |
| checkbox, radio-group, separator, label, textarea, tabs | `Checkbox`, `RadioGroup`, `Separator`, `Label`, `Textarea`, `Tabs` (#662) | Yes | Yes | Yes | Yes |
| select | `Select`, with [measured values](#select); the console draws its own popup | Yes | Yes | Yes | Yes |
| spinner | [Spinner](#spinner) | Yes | Yes | Partial | Yes |
| alert, breadcrumb, skeleton, pagination | `Alert`, `Breadcrumb`, `Skeleton`, `Pagination` (#672) | Yes | Yes | Yes | Yes |
| accordion, collapsible | `Accordion`/`AccordionItem`, `Collapsible` via disclosure triggers (#672) | Yes | Yes | Yes | Yes |
| empty | [`Empty`](../../crates/core/src/components/empty.rs), composing `View`, `Text` and caller controls (#276 update) | Yes | Yes | Partial | Yes |
| avatar | [Avatar](#avatar-recipe) with image or initials | Yes | Yes | Partial | Yes |
| input-otp, command | `InputOtp`, `Command` (#672) | Yes | Yes | Partial | Yes |
| context-menu | [ContextMenu](../../crates/core/src/components/context_menu.rs) (#672), labelled trigger and flat actions | Yes | Yes | Partial | Yes |
| alert-dialog | `AlertDialog` (#672), in-flow modal content | Partial | Partial | Partial | Partial |
| hover-card | [`HoverCard`](#hover-card-recipe) (#276), labelled trigger and text preview | Yes | Yes | Partial | Yes |
| table | `Table`, `TableSection`, `TableRow`, `TableCell` (#274) | Yes | Yes | Yes | Yes |
| dropdown-menu | Headless `Dropdown` and overlay bindings | None | None | None | None |
| popover | [`Popover`](../../docs/popover.md) with an anchored, labelled panel and ordinary controls | Yes | Yes | None | Yes |
| combobox | `components::Combobox` using headless `Combobox` (#276) | Yes | Yes | None | Yes |
| menubar | `components::Menubar` using headless `Menubar` (#1034) | None | Yes | None | None |
| dialog, tooltip | WGPU dialog/tooltip helpers and shared overlay primitives; no integrated shared builder | None | None | None | None |
| progress | [`Progress`](../../crates/core/src/components/progress.rs) (#276) | Yes | Yes | Yes | Yes |
| sonner, toast | WGPU `toast_stack` helper; no integrated shared builder | None | None | None | None |
| aspect-ratio, calendar, carousel, drawer, navigation-menu, resizable, sheet, sidebar | No integrated shared builder; [#583](https://github.com/mikbry/ui/issues/583) remains open | None | None | None | None |
| input-group (updated 2026-12-14) | [`InputGroup`](../../crates/core/src/components/input_group.rs) with `TextField` or `Textarea` and `Button` slots | Yes | Yes | Unverified | Yes |
| attachment, bubble, marker, message | [Conversation display](../../crates/core/src/components/conversation.rs) (#276) | Yes | Yes | Partial | Yes |
| chart | [Chart](#chart) with grouped and signed bars, lines and area | Partial | Partial | Partial | Partial |
| direction | [DirectionProvider](#direction) and scoped View | Yes | Yes | Partial | Yes |
| form, message-scroller | No dedicated shared catalogue implementation found | None | None | None | None |
| native-select (updated after the snapshot) | [Native Select](#native-select) via `Select::native` | Yes | Yes | Partial | Yes |
| kbd | [Kbd and KbdGroup](#kbd-recipe) display static keyboard labels | Yes | Yes | Partial | Yes |
| item | [Item and ItemGroup](#item-recipe) with shared Button actions and Separator | Yes | Yes | Unverified | Yes |
| field | [Profile](#field-recipe) uses `Field`, `FieldSet` and `FieldGroup` with five control types | Yes | Yes | None | Yes |
| Data Table (recipe, updated after the snapshot) | [Payments](#data-table-recipe) combines `Table`, `Checkbox`, `TextField` and `Pagination` | Yes | Yes | Partial | Yes |
| Date Picker (recipe) | No integrated date selection/calendar composition | None | None | None | None |
| Typography (docs, updated after the snapshot) | [Typography](#typography-recipes) combines `Text`, rich inline runs and `Table` | Yes | Yes | Partial | Yes |

Qualifications and evidence:

- **Input Group (#276)** follows the [pinned recipe](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/input-group.tsx).
  Use `InputGroup::new(field)` or `InputGroup::textarea(area)`. Both accept
  `.addon(align, text)` and `.action(align, button)`. `InputGroupAlign` supports
  `InlineStart`, `InlineEnd`, `BlockStart` and `BlockEnd`. The layout places
  slots in reading order and preserves insertion order within each position.
  Group disabling covers all controls. Individual controls keep their own
  disabled state otherwise. Add-ons stay outside the editor value and name.
  - DOM and native WGPU forward plain add-on clicks to the editor. Buttons
    use their own focus and activation paths. See the [Chrome check](../web-showcase/README.md#input-group)
    and run `cargo test --locked -p mikui-graphics --lib input_group` for Slug.
    For bitmap, add `--no-default-features --features winit`. For a live window,
    run `cargo run --locked -p components -- input-group`. Below 640 logical
    pixels the native catalogue stacks the inline slots. Run
    `cargo test --locked -p components input_group` in both text lanes to
    check the visible hit bounds and action targets after resizing.
  - `cargo run --locked -p console-showcase --bin console-showcase -- --input-group` uses retained
    terminal output. Inline text flanks the editor, stacked text and actions
    occupy separate rows. The editor scrolls by terminal cells to keep the
    caret visible between the add-ons. Enter starts editing, Esc ends editing and Enter
    inserts a newline in the textarea. Tab and Shift-Tab skip disabled
    controls. In scroll areas Tab retains its scroll switching behavior.
    Activate with Enter or Space and quit with q to see the action log.
    Run `python3 -B crates/console/tests/input_group_pty.py target/debug/console-showcase`
    after building to exercise editing, actions, resize and terminal cleanup.
  - This is interaction coverage. Pixel parity and WebGPU canvas behavior
    have not been measured.

- **Conversation display (#276)** uses [one thread](../showcase-common/src/conversation.rs)
  in the grouped showcases and `cargo run -p components -- conversation`.
  The [Chrome check](../web-showcase/check-conversation.mjs) covers both
  alignments, RTL reactions, title truncation and attachment actions while
  the grouped Combobox has a draft. [Native](../../crates/graphics/src/walker/conversation.rs)
  wraps file groups and keeps reactions and labeled controls in flow. The
  [catalogue test](../components/src/catalogue.rs) checks focus and hit
  targets when switching from Combobox at 520 × 200. Canvas
  shares this walker but has no separate interaction or pixel verification here.
  [Console](../../crates/console/src/components/conversation.rs) wraps graphemes,
  prints file state, and pages enabled controls with the enclosing ScrollArea.
  The [PTY check](../../crates/console/tests/conversation_pty.py) exercises
  grouped and direct routes, including truncated and read-only labels.
  Try `cargo run -p console-showcase --bin console-showcase -- --conversation`.
  File state, media bytes and actions come from the caller. Message Scroller
  follow and anchoring remain separate.

- **Progress (#276)** uses a [shared range](../../crates/core/src/headless/progress.rs)
  and exposes a named, non-focusable status. The [DOM check](../web-showcase/check-progress.mjs)
  covers native values, accessibility, trusted input, pixels and reduced motion.
  The [WGPU renderer](../../crates/graphics/src/components/progress_bar.rs) uses a static
  centered segment for unknown progress in both text lanes. Canvas shares that
  renderer. Its entry reflects source coverage only. The [Console projection](../../crates/console/src/components/progress.rs)
  prints a bounded bar and a percentage or “In progress”. Run
  `cargo run -p components -- progress` for the native preview.

- **Button Group (#276)** follows the [pinned connected edges and orientations](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/button-group.tsx).
  The [shared preview](src/button_group.rs) shows disabled Redo, stacked zoom actions
  and a split Send/Schedule action. Run `cargo run -p components -- button-group`
  or add `--no-default-features` before `--` for bitmap text. Tab visits enabled
  buttons independently. The [DOM check](../web-showcase/README.md#button-group)
  covers trusted keyboard and pointer input. In `cargo run -p console-showcase --bin console-showcase`,
  use Tab to leave the Menubar, arrows to move and Enter or Space to activate.
  Narrow terminals stack the buttons. Use Page Down to see actions below the fold.
  Run `python3 crates/console/tests/button_group_pty.py target/debug/console-showcase`
  after building the Console showcase to check actions and resizing in a PTY.
  Canvas shares the WGPU walker but has no group-specific browser check.
  This preview is outside the pixel comparison fixture.

- **Verified main update (2026-12-12):** merged
  [#687](https://github.com/mikbry/ui/pull/687) (`f72ef830`) aligns WGPU
  Destructive/Ghost Button hover colors in both themes and makes the
  canvas fixture's Keyboard focus button actionable. Its conformance tests
  cover hover/held colors; canvas tests and browser smoke cover forward /
  reverse Tab order and keyboard activation. Merged
  [#689](https://github.com/mikbry/ui/pull/689) (`0940e32b`) adds
  `Text::from_markup` inline formatting for host-sanitized markup in DOM
  and embedded WGPU, with DOM inline tests and WGPU layout/paint tests.
  The [Typography recipes](#typography-recipes) below build on that inline
  subset and update the historical coverage row.
- **Popover (#276)** supports direct and grouped previews in the
  [web showcase](../web-showcase/README.md#popover), [native catalogue](../../docs/popover.md)
  and [Console showcase](../console-showcase/README.md). The [Chrome fixture](../dialog-dom/check.mjs)
  exercises a Combobox inside a Popover inside a Dialog. The [terminal checks](../../crates/console/tests/popover_pty.py)
  cover edits, nested focus restoration and outside dismissal.
- **Combobox (#276):** the [shared builder](../../crates/core/src/components/combobox.rs)
  uses the headless Combobox for substring filtering, wrapping keyboard navigation,
  disabled items and selection. The [grouped web showcase](../web-showcase/README.md#combobox)
  exercises the ordinary DOM renderer. Run `cargo run -p components -- combobox`
  for the [retained native editor and popup](../../crates/graphics/src/app/combobox.rs).
  The [native tests](../../crates/graphics/src/app/combobox/tests.rs) cover keyboard,
  pointer, committed IME input and GPU readback with Slug and bitmap text.
  The [Console showcase](../console-showcase/README.md#combobox) includes grouped
  and direct examples with [PTY checks](../../crates/console/tests/retained_combobox_pty.py).
  WebGPU canvas and pinned visual comparison remain open.
- **Menubar (#1034)** uses the [shared builder](../../crates/core/src/components/menubar.rs)
  and [headless state](../../crates/core/src/headless/menubar.rs). The
  [grouped web showcase check](../web-showcase/README.md#menubar-browser-check)
  covers keyboard and pointer navigation, disabled items, activation and
  dismissal, including focus changes between Menubar and Combobox.
- **Building blocks excluded from component coverage:** shared headless
  [Dropdown](../../crates/core/src/headless/dropdown.rs) requires host composition. The shared
  [MenuList builder](../../crates/core/src/components/menu_list.rs) lowers
  a flat selection list; its backend renderers do not make it a Menubar.
  WGPU has [dialog](../../crates/graphics/src/components/dialog.rs),
  [tooltip](../../crates/graphics/src/components/tooltip.rs) and
  [toast](../../crates/graphics/src/components/toast.rs) scene helpers.
  Its registered `tooltip` renderer also requires caller-owned visibility
  and anchor geometry; there is no shared Tooltip builder/interaction.
  Canvas shares that registry/walker, but does not thereby integrate the
  host scene helpers into catalogue components. DOM and console likewise
  have no integrated equivalents for these entries. Their rows are
  `None` per backend; the helpers, headless tests and overlay
  conformance remain evidence of reusable building blocks.
- **Shared source and dispatch:** [builders](../../crates/core/src/components/mod.rs),
  [runtime node kinds](../../crates/runtime/src/tree.rs),
  [WGPU built-in registry](../../crates/graphics/src/bridge.rs),
  [WGPU walker](../../crates/graphics/src/walker.rs),
  [native input dispatch/tests](../../crates/graphics/src/app.rs),
  [DOM dispatch](../../crates/web/src/render.rs),
  [canvas dispatch/tests](../../crates/web/src/canvas.rs), and
  [console projection](../../crates/console/src/components.rs) /
  [console input/tests](../../crates/console/src/high_level.rs).
  [#662](https://github.com/mikbry/ui/pull/662) and
  [#672](https://github.com/mikbry/ui/pull/672) are merged and present here;
  the old tracker rows saying these components are absent are obsolete.
- **Form controls:** `Switch` supplies checked, disabled and invalid switch
  behavior. The historical comparison fixture still uses `Toggle::checked`,
  which is the same control, and the required
  single selection in `SegmentedSelect`. The interactive catalogue exercises
  the separate pressed button and group recipes below. Slider takes
  pointer and keyboard input in the DOM, on the canvas and in native windows.
  In the DOM `Select::new()` is the reference's Select ([measured](#select)) and
  `Select::native` the browser's `<select>`. Canvas has text editing, selection,
  clipboard, Tab traversal and scrolling; the old deferred #372 text-editing
  claim below is historical. IME and console selection work in
  [#693](https://github.com/mikbry/ui/pull/693) is not shipped here.
- **#672 canvas limits:** `input_otp`, `command_query` and
  `hover_card_trigger` have WGPU renderers, but are absent from canvas's
  focus/keyboard allowlist; it also lacks the native Hover Card timing
  updater. Renderability is not complete interaction coverage. Hover Card
  is absent from both fixture trees. The canvas fixture exercises only
  [Avatar initials](#avatar-recipe). The embedded renderer handles image
  commands (#321), but the encoded Avatar has no canvas visual check here.
- **Context Menu** uses a shared, scoped list of flat commands. In native
  WGPU, DOM and Console the [Document example](../showcase-common/src/context_menu.rs)
  opens a floating menu at the secondary click. Like the pinned Radix
  reference, pointer invocation starts on the menu surface. Shift+F10
  and Menu anchor at the trigger and highlight the first enabled command.
  Arrows skip disabled rows. Escape and selection return to the trigger.
  The explicit tree API still supports in-flow content, including the
  separate canvas dispatcher. Arbitrary trigger content, nested commands,
  checkbox/radio rows and shortcut columns remain outside this builder.
  Run `cargo run -p components -- context-menu` or the
  [Chrome check](../web-showcase/README.md#context-menu).
  The [Console PTY test](../../crates/console/tests/context_menu_pty.py)
  sends SGR mouse reports, Shift+F10 (`CSI 21;2~`) and a distinct CSI-u
  Menu report (`CSI 57363u`). Terminal support and key forwarding vary.
  Enter remains available in `console-showcase --context-menu`.
- **Alert Dialog / Hover Card / overlays:**
  [Alert Dialog](../../crates/core/src/components/alert_dialog.rs) traps
  Cancel/Action focus, blocks outside input and closes/refocuses on Escape;
  console uses highlighted actions rather than per-node focus. It has no
  scrim, floating placement or supported nested dialogs.
  [Hover Card](../../crates/core/src/components/hover_card.rs) uses
  [anchored placement](../../crates/core/src/overlay.rs) on DOM and native.
  The native projection registers a non-modal overlay with its trigger.
  That contract provides placement/stack/dismissal and composed-menu
  conformance, not a complete shared Dialog/Popover/Dropdown/Menubar suite.
  [DOM overlay conformance](../../crates/web/tests/overlay_conformance.rs)
  tests the harness; `menu_triggers()` in this example is explicitly three
  closed Button visuals, not interactive overlay coverage. Canvas's separate
  confirm-dialog controller is exercised by `webgpu.html?testConfirmDialog=1`.
  See also [Alert Dialog DOM tests](../../crates/web/tests/alert_dialog_dom.rs)
  and [Hover Card DOM tests](../../crates/web/tests/hover_card_dom.rs).
- **Table:** [shared builder](../../crates/core/src/components/table.rs)
  supports header/body/footer and arbitrary child nodes in cells.
  [Layout](../../crates/layout/src/flex.rs) negotiates columns across rows;
  console negotiates terminal widths and truncates. The fixture's `table()`
  uses consistent column width hints. See
  [DOM cell tests](../../crates/web/tests/table_cells.rs), WGPU walker tests,
  and console `a_table_row_shows_toggle_slider_segmented_select_and_image_content_not_blank_cells`.
  The basic Table remains separate from the Data Table recipe. Neither
  example virtualizes rows.

### Hover Card recipe

The [shared example](../showcase-common/src/hover_card.rs) shows two
profiles. The existing `HoverCard::new(label).content(text)` builder
supports a label and a single text block. The
[pinned registry](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/hover-card.tsx)
centers the surface 4 px from the anchor. DOM and native use a 256 px
preferred width, flip above the visible trigger when necessary, and
constrain the panel to the viewport. The DOM portal and native overlay
leave surrounding layout and keyboard order unchanged.

- In **Data display → Hover Card** (`cargo run -p components -- hover-card`)
  and **Components → Hover Card** (web `#hover-card-preview`), hover or Tab
  to a trigger for 700 ms. Moving onto the preview keeps it open. Leaving
  both regions with focus elsewhere starts a 300 ms close delay. Escape,
  outside press, switching profiles or losing the anchor dismisses the
  preview. Escape keeps focus in place. The delays are configurable.
- In **Data display → Hover Card** on Console
  (`cargo run -p console-showcase -- --hover-card`), the selected label
  has a width-limited detail row. Up, Down and Tab in this preview switch
  selection immediately. Esc or q exits. The general Console renderer
  reserves Tab for scroll areas and uses arrow keys for row selection.

The [Chrome check](../web-showcase/check-hover-card.mjs), [native tests](../../crates/graphics/src/app/hover_cards.rs)
and [PTY check](../../crates/console/tests/hover_card_pty.py) exercise this
text recipe. Rich children, touch gestures, pixel comparison and interactive
WebGPU canvas coverage remain outside this recipe.

### Slider recipe

The [shared example](../showcase-common/src/slider.rs) uses the single-thumb
values in the [pinned fixture](shadcn.html). Both ranges run from 0 to 100
in steps of one. The first starts at 60 and the disabled one stays at 30.

- **Native WGPU and DOM** — the elements are drawn from the
  [measured values](#slider).
- **Console** — page down to **Inputs → Slider** or use `--slider`.
  Left and Right adjust the enabled row. Up and Down navigate.

The catalogue and Chrome checks cover a 360 × 240 viewport. The PTY checks
both launch paths at 40 × 12. Build the [web showcase](../web-showcase/README.md)
before running the Chrome check.

```sh
cargo test --locked -p components slider
cargo test --locked -p components --no-default-features slider
cargo test --locked -p mikui-graphics --features slug,gpu-tests --lib slider
cargo test --locked -p mikui-graphics --no-default-features --features winit,gpu-tests --lib slider
cargo build --locked -p console-showcase
python3 crates/console/tests/slider_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --slider
```

### Native Select

The [pinned recipe](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/native-select.tsx)
uses the browser's single-selection control. The [shared example](../showcase-common/src/native_select.rs)
uses `Select::native("Fruit")`, with `SelectOption::new(value, label)` and
`group`. Option indices count real choices, including disabled ones.
A prompt has no committed index. Group headings never receive focus.
`on_change` receives the original index and `on_value_change` receives the
form value when a different choice is committed. `Select::new()` is another
control, a Select with a list of its own.

- In the [web showcase](../web-showcase/README.md#native-select), the browser owns
  the popup, typeahead, validation and form submission.
- Choose **Inputs → Native Select** in the native catalogue. Slug and bitmap
  both draw the trigger and expand the list in the layout flow. Enter or
  Space opens and confirms, arrows and Home/End browse, and Escape or
  moving focus away cancels. The shared canvas painter also renders the rows.
  Canvas keyboard scrolling and browser parity remain unverified.
- In the Console showcase, use Up/Down to reach the trigger. Enter or Space
  expands the terminal rows. `>` marks the highlight and `*` the committed
  option. Escape cancels. Left/Right cycle enabled values immediately.
  The terminal and WGPU presentations use their own rendering instead of
  host popup chrome.

```sh
cargo run -p components -- native-select
cargo run -p components --no-default-features -- native-select
cargo run -p console-showcase --bin console-showcase
cargo run -p console-showcase --bin console-showcase -- --native-select
python3 crates/console/tests/native_select_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --native-select
```

### Toggle and Toggle Group

The pinned [Toggle](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/toggle.tsx)
and [Toggle Group](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/toggle-group.tsx)
share a pressed button recipe. The [single](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/examples/toggle-group-single.tsx)
and [multiple](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/examples/toggle-group-demo.tsx)
examples use accessible names for short legends. The [shared Mikui previews](../showcase-common/src/toggles.rs)
use text legends for both font paths and full names in the terminal.

- `Toggle::new().label("Bold").pressed(false)` creates a named button.
  The default and `.checked(...)` retain the existing switch schema.
- `ToggleGroup::single("Alignment")` allows zero or one checked item.
  `ToggleGroup::multiple("Formatting")` allows independent pressed items.
  Append `ToggleGroupItem::new("B").aria_label("Bold")` with `.item(...)`.
  A group's `.on_change(...)` receives the activated index and new boolean
  once. A disabled item or group rejects activation.
- DOM uses a named group with radio buttons and `aria-checked` in single
  mode. Standalone and multiple buttons expose `aria-pressed`. DOM and
  native WGPU have one Tab stop per group. Arrows wrap past disabled
  items, Home and End focus the first and last enabled items, and Enter
  or Space commits. Console keeps Up and Down for row navigation and
  uses Left, Right, Home and End within the group.
- Open **Actions** in the native catalogue and Console, or **Components**
  on the web. The native showcase also includes both previews below
  Progress. The opt-in canvas has no dedicated interaction coverage here.
  This entry tracks functionality, with no pixel comparison for these previews.

```sh
cargo run --locked -p components -- toggle
cargo run --locked -p components --no-default-features -- toggle-group
cargo run --locked -p console-showcase --bin console-showcase -- --toggle
cargo run --locked -p console-showcase --bin console-showcase -- --toggle-group
python3 crates/console/tests/toggles_pty.py target/debug/console-showcase
# After building examples/web-showcase
node examples/dialog-dom/check.mjs --toggles
```

### Spinner

The [pinned Spinner](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/spinner.tsx)
maps to `Spinner::new()`, a passive 16 px status named “Loading”.
Use `.label("Saving changes")` for a task-specific name. Hide the node
or remove it when work finishes.

`.icon(...)` turns a glyph of your own in place of the arc; without `slug`, a
canvas and a native window keep the arc. A loading Button's Spinner is 16 px in
every size, except `inline` and a chosen icon size, which it follows. A Badge's
is 12 px. On the canvas and in native windows `size-N` sets the size, and `w-*`
or `h-*` wins over it.

DOM exposes a named status and uses the inherited foreground. It, native WGPU
(Slug and bitmap) and the canvas turn once a second, as measured. The opt-in
canvas runs no clock: its host turns the Spinner with
`CanvasHandle::set_animation_time`. Under reduced motion the reference keeps
turning; ours stands still on purpose (on the canvas the host stops it). The
opt-in AppKit adapter exposes the name as nonfocusable static text. Screen
readers decide whether to announce it. Console displays the name and adds dots
when space permits.

`node measured/verify.mjs spinner`, from this folder, compares the DOM and the
canvas with the reference: each instance's size, place, colour, angle and
pivot, and in DOM the timing. The Field place is not compared; [Measured
components](#measured-components-1367) gives the tolerances.

Open **Feedback → Spinner** in the catalogue. The window checks exercise
presentation, reduced motion and preview replacement. The [Chrome check](../web-showcase/README.md#spinner)
uses the grouped web showcase.

```sh
cargo run -p components -- spinner
cargo run -p components -- --window-smoke spinner
cargo run -p components --no-default-features -- --window-smoke spinner
cargo build --locked -p console-showcase
python3 -B crates/console/tests/spinner_pty.py target/debug/console-showcase
```

### Avatar recipe

The [shared example](../showcase-common/src/avatar.rs) pairs an encoded
checkerboard with the initials **CN** and a second Avatar with **JD** and
no image. Each wrapper has one child. If `Image::from_encoded` fails,
omit `.image(...)` when building the Avatar. There is no asynchronous
load or retry step.

- **Native WGPU** and **DOM** show the checkerboard and **JD**. The image
  has the accessible name **CN**. Neither Avatar takes focus or has actions.
  The retained accessibility snapshot keeps the image role. AppKit and
  AT-SPI expose the alternative as passive text, and UIA uses an image.
- **Console** displays **CN** and **JD** as text, including in table cells.
  Standalone images keep their `[image WxH]` representation.
- **WebGPU canvas** uses the embedded renderer. Its separate parity
  fixture still shows two text fallbacks. The checks below cover the
  default DOM route, native Slug and bitmap, and Console.

Choose **Data display → Avatar** in the native or Console catalogue,
or **Components → Avatar** in the [web showcase](../web-showcase/README.md).
The native and Console catalogues also accept direct launch commands.

```sh
cargo run --locked -p components -- avatar
cargo run --locked -p console-showcase --bin console-showcase -- --avatar
cargo test --locked -p components avatar
cargo test --locked -p components --no-default-features avatar
cargo run --locked -p components -- --window-smoke avatar
cargo run --locked -p components --no-default-features -- --window-smoke avatar
python3 -B crates/console/tests/avatar_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --avatar
```

### Kbd recipe

The [shared example](../showcase-common/src/kbd.rs) adds a single Enter key
to the [pinned chords](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/examples/kbd-demo.tsx).
Following the [registry component](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/kbd.tsx),
`KbdGroup::new().key("Ctrl").key("B").separator("+")` places the plus
between caps. A literal `.key("+")` puts it inside a cap. Labels are static
text and never register shortcuts.

- **Native WGPU** — choose **Data display → Kbd**. Both Slug and bitmap
  measure each label and center it on a muted cap. The bitmap font includes
  ⌘, ⇧, ⌥ and ⌃ for faces missing those glyphs.
- **DOM** — choose **Components → Kbd**. A group is a `kbd` containing
  individual `kbd` elements with an optional plain separator. Tab skips
  them. The opt-in WebGPU canvas has no separate verification here.
- **Console** — choose **Data display → Kbd** or run the direct preview.
  Brackets identify caps and a plus separates adjacent keys by default.
  An ellipsis replaces keys that don't fit. Press Esc or q to leave the preview.

Run the following checks after building the [web showcase](../web-showcase/README.md).
The native tests check the key labels below the menu at 320 and 360 logical
pixels wide and beside it at 1024×600 and 900×240.
The PTY test resizes both launch paths from 100 columns down to one and
back through the 22-column boundary where the full chord fits.

```sh
cargo run -p components -- kbd
cargo test --locked -p components
cargo test --locked -p components --no-default-features
cargo run --locked -p components -- --window-smoke kbd
cargo run --locked -p components --no-default-features -- --window-smoke kbd
cargo build --locked -p console-showcase
python3 crates/console/tests/kbd_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --kbd
```

### Item recipe

The [shared file list](../showcase-common/src/item.rs) follows the
[pinned Item](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/item.tsx).
[`Item::new(title)`](../../crates/core/src/components/item.rs) accepts
a description, text or icon media, a cover-cropped image, an optional
header and footer, and one or more `Button` actions. The default and
small sizes work with the default, outline and muted variants.
`ItemGroup` puts a decorative `Separator` between rows unless you use
`.separated(false)`.

Choose **Data display → Item** in the native or Console catalogue or
**Components → Item** in the browser. Tab moves from **Open** to
**Refresh**, skipping the disabled **Share** control and the informational
**Offline copy** row. Enter and Space update the action count. Console
also supports Up and Down for action traversal. Page Up and Page Down
scroll the preview without changing the selected action. Esc or q closes it.
The DOM exposes a list and list items. Native uses wrapping flex rows and
places the Item preview below the catalogue at widths under 768 logical
pixels. Both panes scroll independently. Console stacks the parts in
reading order and uses its standard image placeholder.

Run the browser check after building the [web showcase](../web-showcase/README.md).
The checks cover the recipe's controls and layout. Pixel parity and
the optional WebGPU canvas route remain unmeasured.

```sh
cargo run --locked -p components -- item
cargo run --locked -p components -- --window-smoke item
cargo run --locked -p components --no-default-features -- --window-smoke item
cargo build --locked -p console-showcase
python3 crates/console/tests/item_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --item
```

### Field recipe

The [pinned Field source](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/field.tsx)
defines a set with a legend, a group and individual fields. The
[shared builders](../../crates/core/src/components/field.rs) compose these
from ordinary views, labels, text, separators and controls. As in the
[pinned demo](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/examples/field-demo.tsx),
each Field wraps a control. Use `TextField`, `Textarea`, `Select`, `RadioGroup`
or `Checkbox`. The control keeps its own state and callbacks. An explicit
control ID is preserved. Generated IDs are deterministic within a tree.
The DOM assigns unique IDs to generated pairs across independent mounts.
A disabled Field or FieldSet keeps its controls disabled through live state
updates. Distinct nonblank errors appear in order and mark
the control invalid. The application supplies the validation messages.

The [Profile example](../showcase-common/src/field.rs) stacks the Display
name label below 448 logical pixels of available width (28rem in the
browser). Email uses vertical layout and Weekly digest uses horizontal
layout. Focus skips the disabled Plan. After Email, focus moves through
Bio, Language, Visibility and Weekly digest.

- **Native** — Choose **Inputs → Field** or run `cargo run -p components -- field`.
  Add `--no-default-features` before `--` for bitmap. Tab between controls.
  Press Enter to open Language, Down to highlight French and Enter to commit.
  Right changes Visibility and Space toggles Weekly digest.
- **DOM** — Choose **Components → Field** or open `#field-preview`. Native
  labels target inputs, the textarea and the select. Visibility names the
  radio group through `aria-labelledby`. Each option keeps its own label.
  Help and errors use `aria-describedby`. The [Chrome check](../web-showcase/check-field.mjs)
  covers names, descriptions, label activation and keyboard interaction.
  It also checks that long help and validation messages wrap inside a
  standalone responsive Field in fixed-width, fit-content, inline-flex and
  inline-grid hosts, including unbroken text.
- **Console** — Open the Field card or run
  `cargo run -p console-showcase --bin console-showcase -- --field`.
  Use Page Up and Page Down on short terminals. Up and Down move between
  controls. Enter edits Bio, Enter inserts a newline, and Escape ends editing.
  Left and Right cycle choices. Space toggles Weekly digest. Console stacks
  the rows and wraps supporting text for every orientation. A label and
  control move to the next page together if the pair fits on a page.
  If the whole editor is too tall, the label stays with its first row
  whenever those rows fit. While editing, the visible rows follow the caret.
  Escape restores the paged view. After building the Console
  showcase, run `python3 crates/console/tests/field_pty.py target/debug/console-showcase`
  to check both routes at 40×7 and 40×24, narrow to 24 columns and verify
  the edits after resizing to 90 columns.

The [retained accessibility tree](../../crates/a11y/src/lib.rs) and
[native snapshot](../../crates/a11y/src/native.rs) expose `field_relations`
for projected controls and sets. Filtering a snapshot drops relations
owned by removed controls and keeps only references to surviving nodes.
Coverage here excludes pixel comparison, platform screen-reader verification
and WebGPU canvas.

### Typography recipes

The [shared examples](../showcase-common/src/typography.rs) follow the individual
[pinned Typography samples](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/content/docs/components/radix/typography.mdx)
in order. Four heading levels precede a paragraph, quotation, treasury table,
list, inline code, lead, large, small and muted text. The paragraph uses a
strong run to demonstrate inline emphasis.

- **Native WGPU** — choose **Data display → Typography**. The preview has its
  own scroll range. The shared accessibility tree carries heading levels,
  names and table roles. With `MIKUI_APPKIT=1` on macOS, the
  [AppKit owner](../appkit-surface-probe/README.md#owned-wgpu-accessibility)
  exposes visible headings and static text, including cells in row order.
  Slug uses Lato Italic for the quote. Bitmap retains
  size, spacing and indentation with its single face.
- **DOM** — choose **Components → Typography**. The browser uses native
  `h1`–`h4`, `blockquote`, `ul`, `li`, `code`, `small` and table elements.
  Chrome checks keyboard entry, the accessible outline and layout at
  1024 and 360 CSS pixels.
- **Console** — open **Data display → Typography** with Enter. Heading markers
  convey level without color. Use Up, Down, Page Up, Page Down, Home and End
  to read the document. Press q or Esc to return or exit the direct preview.

Run the Chrome check after [building web-showcase](../web-showcase/README.md).
The checks cover the grouped examples. WebGPU canvas and pixel comparison
against the reference remain separate.

```sh
cargo run --locked -p components -- typography
cargo run --locked -p components -- --window-smoke typography
cargo run --locked -p components --no-default-features -- --window-smoke typography
cargo build --locked -p console-showcase
python3 crates/console/tests/typography_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --typography
```

On an unlocked macOS desktop, run both text paths separately. Each test
launches `components` with `MIKUI_APPKIT=smoke` first without arguments and
then with `typography`, `combobox` and `slider`. Keep the window in front. The grouped
run presses Kbd through AppKit, checks its heading, then presses Typography
in the same sidebar. Both Typography runs read the four heading levels and
all 22 labels or values through native child arrays,
check clipped frames and reading order while scrolling, switch back to
Button and check retained elements after removal and close. The Combobox
run posts native click and key events and reads the focused editor’s
filter, highlight, selection and dismissal through AppKit. The Slider run
checks Tab focus, a repeated arrow key, the exposed numeric range and
value, disabled behavior, AX focus requests and route retirement. These checks
cover in-process AppKit queries and actions. Physical IME input and
VoiceOver output are unverified.

```sh
cargo test --locked -p components --test cli -- --ignored --nocapture
cargo test --locked -p components --no-default-features --test cli -- --ignored --nocapture
```

### Direction

The [pinned Direction wrapper](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/direction.tsx)
passes `direction ?? dir` to Radix and exports its direction lookup.
[DirectionProvider](../../crates/core/src/components/direction.rs) accepts
both names with the same precedence and lowers to one ordinary View.
Use `View::direction(Direction::Rtl)` to scope an existing container.
`AppTree::direction(id)` reads the nearest explicit scope, defaulting to
LTR. Passing `None` to `AppTree::set_direction` restores inheritance.
A nested override affects the child's contents. Its parent still places
the child within the outer flow.

The runtime stores explicit scopes in private tree slots. Read one with
`AppTree::local_direction(id)`. The exhaustive `ViewProps` and `NodeSnapshot`
shapes stay unchanged, and structural snapshot JSON omits direction.

- **Placement.** Inline start is left in LTR and right in RTL. End is
  the opposite edge. A `flex justify-between` row places its first child at
  start and its last at end. Wrapped rows mirror independently. Columns
  still flow down. Source order, focus traversal, action IDs and keyboard
  commands stay unchanged. Physical edges and custom widget controls keep
  their own placement rules.
- **DOM.** Explicit scopes set the HTML `dir` attribute. The browser handles
  inherited flow and bidi text, including the surrounding page direction
  for unscoped content. `DomMount::set_direction` updates ordinary Views
  in place under the same ancestry restrictions as text class updates.
- **Native.** The shared layout supplies positions for painting and hit
  testing. Horizontal Button Groups mirror their corners, strokes and touch
  targets together. Text aligns to start unless centered. Eligible opt-in retained
  OpenType labels pass the scoped paragraph direction to the existing
  [bidi planner](../../crates/text/src/shaping/README.md). Unscoped labels
  keep the host's paragraph policy. The ordinary Lato and bitmap catalogue
  paths have limited glyph coverage and do not provide full Arabic shaping.
  Canvas shares layout code but has no dedicated Direction interaction check.
- **Console.** Text aligns to start within the terminal gutters or the
  measured Aspect Ratio frame. Item text aligns after wrapping. Joined
  Button Groups mirror the row and its dividers in RTL. Narrow groups
  stack in source order. The terminal handles glyph shaping and bidi
  display. Unknown widths leave unframed text unpadded.

The [order preview](../showcase-common/src/direction.rs) keeps its invoice
LTR inside both scopes. Edit order and Confirm log the order, scope and
action. Open **Layout → Direction** in the native catalogue, or use the
Direction card in the web and Console showcases.

```sh
cargo run -p components -- direction
cargo run -p components --no-default-features -- direction
cargo run -p console-showcase --bin console-showcase -- --direction
python3 crates/console/tests/direction_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --direction
cargo test --locked -p mikui-graphics --features opentype-shaping --test bidi_text_bridge direction_scopes
```

The Chrome check uses the [built web showcase](../web-showcase/README.md#direction-browser-check).

### Data Table recipe

The [shared payments example](../showcase-common/src/data_table.rs) uses the
[five payments from the registry pin](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/examples/data-table-demo.tsx).
It shows three rows per page and disables selection of the failed payment.
[DataTable](../../crates/core/src/headless/data_table.rs) filters email by
case-insensitive substring, sorts with stable ties, and returns to page one
when either changes. Selection follows payment IDs. The header checkbox
affects only enabled rows on the current page. The count covers all filtered
matches. Column visibility, row menus and WebGPU canvas are outside this
recipe.

- **Native WGPU** — choose Data display → Data Table in `components`.
  Tab to the filter, page checkbox, Email button, row checkboxes and pager.
  Space toggles a checkbox. Enter or Space activates a button. The retained
  preview keeps row identities while updating their visibility and order.
  Paging moves focus to the first enabled pager button. Shift+Tab returns
  to the last enabled row on the new page.
  The shared accessibility model exposes table roles and the sort button
  label. It has no dedicated sort or checked property.
- **DOM** — choose Components → Data Table in [web-showcase](../web-showcase/README.md).
  The same keys operate native controls. The column header exposes
  `aria-sort` and named checkboxes expose checked, mixed and disabled states.
- **Console** — open Data display → Data Table with Enter in the normal
  showcase. Use Up/Down to move, Space to select, `a` for this page,
  `s` to sort and Left/Right for pages. Press `/` to edit the filter,
  Ctrl-U to clear it and Enter or Esc to finish editing. Press `q` or Esc
  to return to the showcase or exit the `--data-table` shortcut.
  The retained terminal shows `[~]` for mixed and `[-]` for disabled.

Run from the repository root with the web showcase built for the Chrome check.

```sh
cargo run --locked -p components -- --window-smoke data-table
cargo run --locked -p components --no-default-features -- --window-smoke data-table
cargo build --locked -p console-showcase
python3 crates/console/tests/data_table_pty.py target/debug/console-showcase
node examples/dialog-dom/check.mjs --data-table
```

### Empty (#276)

The [shared showcase recipe](../showcase-common/src/empty.rs) shows plain,
icon and actionable states. `Empty::new(title)` accepts optional
`.description(...)` and either `.media(component)` or `.icon(Icon)`.
Repeated `.content(component)` calls precede the `.action(button)` row.
Buttons retain their own labels, variants, handlers and focus behavior.
If a child fails to lower, the tree and its action registrations stay unchanged.
The example logs **New project** and **Import** to the host console.

Open **Feedback → Empty** in the native catalogue, or use
`cargo run -p components -- empty`. The catalogue tests check both buttons
against the viewport and preview clip at 320 and 360 logical pixels.
The same examples appear in the native, web and Console showcases. In the
Console, Tab leaves the Menubar on **Data Table**. Press Down through **Kbd**,
**Item**, **Hover Card**, **Typography**, **Avatar**, **Fruit**, **Delivery**,
**Toggle**, **Toggle Group** and **Document** to reach **New project**. The disabled **Region**
and the static statuses are skipped.
At 80×24, press Page Down twice from the first page to reach both actions.
The Console test also checks both buttons at 30 columns and paging between them at 80×15.
The Chrome check exercises trusted clicks, Space and Enter at 1024 and 360 pixels.
Canvas shares the underlying primitives but has no dedicated Empty input
or visual comparison here.

Run these checks from the repository root after building the
[web showcase](../web-showcase/README.md).

```sh
node examples/dialog-dom/check.mjs --empty
cargo test --locked -p components empty_preview
cargo test --locked -p components --no-default-features empty_preview
cargo run --locked -p components -- --window-smoke empty
cargo run --locked -p components --no-default-features -- --window-smoke empty
cargo build --locked -p console-showcase
python3 crates/console/tests/empty_pty.py target/debug/console-showcase
```

### Example and verification routes

The bounded [Primary Button pointer-drag smoke](../../docs/reports/button-drag-276/README.md)
measures held, dragged-out and released paint in pinned shadcn, Mikui DOM
and WebGPU canvas in both themes. All six Chromium conditions cancelled
activation on outside release. WebGPU kept its held fill during drag-out,
with a maximum RGB channel difference from the reference of 23 in light
mode and 22 in dark mode. The comparison covers settled interior fill for
this button.

[`src/lib.rs`](src/lib.rs) is the fixture inventory: `canvas_root()` feeds
the native gallery; the browser canvas derives a 16px Checkbox candidate
from that root, while the DOM `start()` mounts the corresponding
rows. Browse `index.html` for the panes, `mikui.html` for DOM and
`webgpu.html` for canvas. The current native gallery route is
`cargo run -p native-showcase --release`, with native capture documented in
[`examples/wgpu-screenshot`](../wgpu-screenshot/README.md); the tracker's
old `examples/component-gallery` path is absent from this checkout.

The [Checkbox Linux measurement follow-up](../../docs/reports/checkbox-276/canvas-geometry/linux-midline.md)
separates strict live DOM/input checks from screenshot geometry evidence.
`CHECKBOX_REQUIRE_GEOMETRY=1` requires measurable live canvas geometry;
`verify-checkbox-canvas.mjs --retained` independently decodes the retained
real Chrome filmstrips and runs geometry negative controls in CI. A blank
Linux canvas capture is reported as unavailable evidence, with no parity claim.

The generated [visual coverage report](oracle/COVERAGE.md),
[`parity-targets.mjs`](parity-targets.mjs) and
[`src/conformance.rs`](src/conformance.rs) cover selected states/properties,
not every row above. Console `N/A` in that report describes visual-oracle
comparability, not absence of console components. A visible fixture row
alone proves neither interaction nor parity. Tests can be located/run via:

```sh
cargo test -p mikui-core --lib
cargo test -p mikui-graphics --lib
cargo test -p mikui-console --lib
cargo test -p shadcn-parity conformance
wasm-pack test --headless --chrome crates/web --locked
node examples/shadcn-parity/webgpu-smoke.mjs
node examples/shadcn-parity/compare-computed-styles.mjs
```

Build the panes first as described below. The DOM browser tests and canvas
smoke are separate evidence: [CI](../../.github/workflows/ci.yml) builds the
canvas feature but neither test-compiles nor executes its unit suite.
For that suite use `cargo test -p mikui-web --target wasm32-unknown-unknown
--features webgpu --no-run --locked` to compile, or `wasm-pack test --node
crates/web --features webgpu` to execute its pure-function tests. These are
reproduction routes, not a claim that this documentation audit reran them.

The HUD examples exercise host integration.
[`host-embed-wgpu`](../host-embed-wgpu/src/main.rs) composes a health bar,
status, toast and pause menu on a host-owned GPU.
[`host-embed-bevy`](../host-embed-bevy/src/hud.rs) demonstrates engine input
and scene composition. The standalone HUD registers Lato Medium with its
default Slug feature. Bevy uses the built-in bitmap face. The parity fixture
pins Lato across its shadcn, DOM and WebGPU panes.

## Pinned reference

Component source and design tokens are pinned to a single commit so the
comparison doesn't silently drift as shadcn/ui's registry changes:

- Commit: `shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`
- Style: `new-york-v4`, base color: `neutral`
- `Button`: `apps/v4/registry/new-york-v4/ui/button.tsx`
- `Card`: `apps/v4/registry/new-york-v4/ui/card.tsx`
- `Input` (#353): `apps/v4/registry/new-york-v4/ui/input.tsx`
- `Scroll Area` (#353): `apps/v4/registry/new-york-v4/ui/scroll-area.tsx`
- Design tokens: `apps/v4/registry/themes.ts` (the `"neutral"` theme's
  `cssVars`) + the `@theme inline` radius/color mapping from
  `apps/v4/app/globals.css`, with the docs-site-only utilities (code
  blocks, `steps`, etc.) stripped — see `tokens.css` and
  `shadcn-source.css`.

`button.tsx`'s and `card.tsx`'s exact Tailwind class strings and
`data-slot`/`data-variant`/`data-size` attributes are reproduced verbatim
in `shadcn.html`; nothing here was written from memory of what shadcn/ui
"usually" looks like. `input.tsx`'s class string (its three `cn(...)`
fragments, concatenated) is reproduced the same way. `scroll-area.tsx` is a
thin wrapper around Radix UI's `ScrollArea` primitive — `shadcn.html`
reproduces that file's own JSX verbatim (the `Root`/`Viewport`/`ScrollBar`/
`ScrollAreaThumb` `data-slot`s and class strings). #362 closed the one gap
that verbatim-JSX approach couldn't cover on its own: Radix's own
`ResizeObserver`-driven sizing of the thumb isn't in `scroll-area.tsx`'s
source (it's Radix's internal runtime), so `shadcn.html` pairs the real
markup with a small, hand-written vanilla-JS routine that sizes/positions
the thumb proportionally to the content/viewport ratio — see "Behavior and
accessibility comparison" below for exactly what that does and doesn't
cover.

## Build

```sh
examples/shadcn-parity/build.sh
```

The first build runs `npm ci` with development and optional dependencies in
`examples/web-showcase`, `reference/`, and `viewer-reference/` as needed.
Each project keeps a copy of its verified lockfile in its ignored
`node_modules` directory. A lockfile change refreshes only that project.
The build also checks npm's installed package metadata when available, so a
separate install cannot silently substitute a different pinned version.
An installed package from a registry mirror is accepted when its version
and integrity match the lockfile. Without an integrity value the resolved
URL must match too.
Clean installs replace that project's local packages, including manual edits.
They need registry access unless all required packages are cached.

Before compiling WebAssembly, the script checks the dependency trees,
runs esbuild and compiles a small CSS input with Tailwind. A broken native
tool triggers one clean install and a second check. If the affected
`node_modules` is a symlink, the build stops so you can repair the shared
install or unlink it safely.

Set `TAILWIND_NODE_MODULES` to an existing
`node_modules` directory to use its Tailwind CLI and skip the web-showcase
install. The script checks that the override can compile both
`tailwindcss` and `tailwindcss/utilities.css` before installing the references
or compiling WebAssembly. It leaves the override untouched.

The script uses `wasm-pack` to build the DOM pane in `pkg/` and the WebGPU
pane in `pkg-canvas/` with `--features webgpu-canvas`. It also bundles the
viewer reference and compiles `dist/shadcn.css` with the Tailwind 4 CLI.
An ignored `node_modules` symlink lets `shadcn-source.css` resolve
`@import "tailwindcss"` from the selected install.

The Checkbox row in `shadcn.html` mounts the unmodified pinned
[`reference/checkbox.tsx`](reference/checkbox.tsx) with actual React,
Radix and Lucide from its separate lockfile. Its bundle is local; browser
measurements make no CDN requests. Other reference rows retain their
existing static markup. `CHECKBOX_GATE=1 node examples/shadcn-parity/measure-checkbox.mjs`
checks settled DOM pixels and actual input in all three panes.
`PARITY_CAPTURE_OUT` redirects `capture.mjs`'s output without overwriting
the committed screenshot set. `PARITY_CAPTURE_CDP=1` uses real compositor
screenshots and the same in-page self-checks through the shared CDP
harness, for hosts where CLI screenshot capture cannot produce frames.

Checks that start Chrome through `start-browser.mjs` leave no browser behind:
`browser-watcher.mjs`, one small process per browser, ends it with its helper
processes and removes its profile folder when the script that launched it is
gone, also after a `SIGKILL` of that script.
`verify-browser-startup.mjs` proves it in real Chrome (`CHROME_BIN`) for a
normal end, an error, `process.exit`, `SIGTERM`, `SIGINT`, `SIGHUP` and `SIGKILL`,
and for helper processes that outlive their browser.

After building, `node examples/shadcn-parity/verify-browser-startup.mjs`
checks the shared CDP launcher's spawn error, early exit/signal, retained
descendant stderr, port timeout, and stalled HTTP/WebSocket connection paths
using fake executables, and the second start in real Chrome. It checks bounded
stderr, process reaping and temporary-profile cleanup; the retained-stderr
control also verifies that the self-expiring descendant stays alive after the
launcher reports. It requires OS permission to signal its children. CI also runs
the separate `verify-checkbox-readiness.mjs` gate in real Chrome, including late
mounting and missing, throwing, unresolved and blank reference modules. Its
first real Chrome launch (late mount) allows 20 seconds for a cold browser to
publish its DevTools port; other `withPage` launches allow 10 seconds, and every
CDP connection 10 seconds.

A browser that runs out of one of these limits before DevTools is usable is
stopped completely and started once more, with the same limits and a line on
stderr; every other failure ends the check at once, and no fixture is retried.
A page is opened only after its browser has started, so a page that hangs the
browser fails the check at once, and its deadline begins there. Failures include the
binary/arguments, elapsed time, PID, exit code/signal and at most the final
16 KiB of stderr (7 KiB for each start when both failed). The final stream drain
has a 1-second bound before releasing stderr; profile cleanup runs even if signal
cleanup times out. Page readiness and visual checks remain separate gates.

## Run

```sh
python3 -m http.server 8000 --directory examples/shadcn-parity
```

Open `http://localhost:8000/index.html`. Toggle theme (light/dark) and
viewport (desktop/narrow) above the panes; all three update together. The
third pane needs a browser with WebGPU (recent Chrome/Edge); anything else
shows its fallback message instead of a blank canvas.

## Screenshot workflow

For the scoped CSS opacity audit and DOM/WGPU readback results, see
[Translucent token audit (#452)](translucent-token-audit.md).

```sh
node examples/shadcn-parity/capture.mjs
```

Zero additional npm dependencies: it serves this directory with a small
`node:http` server, drives headless Chrome directly (the same
`--screenshot`/`--dump-dom` pattern as
`examples/web-recipe-smoke/check-cascade.mjs`), and writes 24 PNGs plus a
`manifest.json` into `screenshots/`:

- `{mikui,shadcn}-{light,dark}-{desktop,narrow}.png` — the button row's
  fourth button focused (`?focus=button`, the default; #278's original 8).
- `{mikui,shadcn}-{light,dark}-{desktop,narrow}-input-focus.png` — the same
  8 shots again, but with `?focus=input` instead: the input row's fourth
  field focused, the button row's left unfocused (#353's "focused" state).
  Exactly one element is ever focused per page load, never both — see
  "focuses" below.
- `{mikui,shadcn}-{light,dark}-{desktop,narrow}-invalid-focus.png` — the
  same 8 shots again, but with `?focus=invalid` instead: the input row's
  *third* field (the invalid one) focused — the invalid-and-focused
  combination #394's root-cause report said no screenshot ever covered.

`desktop` is 1280px wide. `narrow` is 500px, not the 375px a phone would
use — this Chrome build clamps `--window-size`'s headless viewport to a
500px-wide minimum (verified empirically: `window.innerWidth` reports 500
for every requested width ≤ 500). True mobile-width emulation needs the
DevTools Protocol's `Emulation.setDeviceMetricsOverride`; deferred (see
"Deferred" below), since 500px already exercises the responsive layout
meaningfully against the 1280px desktop baseline.

Each capture is verified two ways before it's accepted: the screenshot
itself, and a separate `--dump-dom` pass asserting the page's own
in-browser self-check (embedded in `mikui.html`/`shadcn.html`, same
`data-smoke` pattern as `web-recipe-smoke`) reports `data-smoke="pass"`.
That self-check asserts, on both panes: the focus target and the disabled
button are both plain `button[type="button"]`; the disabled button carries
the native `disabled` attribute and 50% opacity; the card's border is
present; the disabled input is a plain `input[type="text"]` with the
native `disabled` attribute and 50% opacity; the invalid input sets
`aria-invalid="true"`; and the scroll area's content actually overflows
its bounded height (`scrollHeight > clientHeight`) — the assertion that
proves "bounded height" is real, not just a screenshot that happens to
look right. Re-run `capture.mjs` any time the fixture or CSS changes — the
committed PNGs in `screenshots/` are this example's regression baseline,
reviewable across runs via git's own image diff, on this same machine/
Chrome version (recorded in `screenshots/manifest.json`); a different
machine or Chrome version can shift anti-aliasing and should be judged by
re-running the self-check, not by a raw pixel diff against the baseline.

`capture.mjs` always focuses exactly one element via `.focus()` before
capturing — the button row's fourth button
(`.parity-btn-focus-target` / `#focus-target`, `?focus=button`, the
default), the input row's fourth field
(`.parity-input-focus-target` / `#input-focus-target`, `?focus=input`,
#353), or the input row's *third* field, the invalid one
(`.parity-input-invalid`, `?focus=invalid`, #394) — never more than one of
the three, so every screenshot already shows a `:focus-visible` ring
somewhere. A real, trusted `Tab` keypress is a manual check — open
`mikui.html`/`shadcn.html` directly (not through `index.html`, which has no
`?focus=` toggle of its own and always loads its `<iframe>`s at
`?theme=light` with no `focus` param, so a plain `.focus()`-ed button) —
click into the page, then `Tab`; `.focus()` is this fixture's reproducible
stand-in for CI/headless use, consistent with how `.click()` stands in for
a trusted click in `web-recipe-smoke`.

## Capture matrix (#1214)

One command captures Card, Button, Input, Badge, Scroll Area and Toggle Group
from three sources, after `./build.sh` (needs Chrome, Cargo and a GPU adapter):

```sh
node examples/shadcn-parity/capture-matrix.mjs --out-dir <dir>
```

| Source | What is captured |
|---|---|
| `reference` | [`shadcn.html`](shadcn.html), shadcn/ui `new-york-v4` at the pinned commit, in Chrome |
| `web` | [`mikui.html`](mikui.html), the Web renderer, in Chrome |
| `graphics` | the Graphics renderer, offscreen, by [`shadcn-parity-screenshot`](../wgpu-screenshot/src/bin/shadcn-parity-screenshot.rs) |

States come from one table, `MATRIX_FAMILIES` in
[`parity-targets.mjs`](parity-targets.mjs): `idle` for all six and
`focus-visible` for Button and Input. Each is taken light and dark, at width
1280, scale 1, left to right, in Lato: 48 images. A focused Input is captured
without its caret, in all three sources: the caret stands in the measured text
line and would count as ink.

In these captures only (`?matrix=1`), the Web page removes the `mikui.css`
rules that restyle Button and Badge themselves, and the Input's height,
radius and font size, so the images show the renderer. The production
stylesheet styles a Button only when it has an explicit size; these have none,
so they appear with the browser's own look. Layout rules stay. The manifest
lists what was removed.

`<dir>` receives `manifest.json`, `metrics.json`, `metrics.md`, `images/` and
one contact sheet `<family>.png` per family (rows: state and theme; columns:
source; 1:1). Nothing is measured until every image passes validation: a
missing image, or a font (file digest or resolved face of the measured text,
placeholder included), scale, state, theme,
viewport, direction, text string or line count that differs from the request is
reported by source and field, and the command exits non-zero. So is a browser
bundle that was not built from the current source.

### Metrics

Each image is cropped by the bounds its own source recorded.

- **Text ink**, over the bounds of one named text line per family: the sum of
  `|pixel - background|` divided by `|text colour - background|`, with RGB
  distances. The background is the most frequent colour in the bounds; the
  text colour is the one the source reports, muted or placeholder colours
  included. The result counts fully covered pixels. The ratio is to the
  reference.
- **Corner curvature**, for each corner of one measured box: on each pixel row
  (16 at most, and no more than half the box height), the inset at which the
  edge (border, or fill) first covers 50% of the way from the outside colour,
  measured from the same point on the middle row. The value is the inset per
  row and their sum; the difference is from the reference. Top corners take the
  outside colour beside the box on the same row. Bottom corners take it just
  below the middle of the bottom side, where a downward shadow is darkest, so
  the shadow never counts as the edge.

  Card and Input have a 1px border. Where any of the three sources cannot be
  measured on that outer contour, all three take the border's inner contour for
  that corner (`contour: inner`): from a column clear of text, outward to half
  way from the fill to the border, skipping the row of the horizontal border.
  Its radius is the border radius minus 1px, so inner and outer sums are not
  comparable with each other.

A metric that cannot apply carries a reason, never a blank or 0.

### Limits

- A corner is not measured when edge and outside differ by less than 8 (RGB
  distance), or when a row never reaches 50%.
- The offscreen capture renders into an 8-bit linear target, which rounds dark
  colours: the dark page reads 13 where the pages have 10, and dark fills can
  differ by 1. Dark `graphics` values include that.
- An ink ratio also reflects font size and weight, not only how light the text
  is drawn.
- `mikui.css` also sets the layout of the families, and the border and radius
  of the Scroll Area box and the type of its items, as the reference page does.
  Those rules stay in the `web` capture.
- The Toggle Group box is the selected option as painted: the button in the two
  pages, the inset highlight in the Graphics renderer.
- Scale 1 only. The `graphics` images come from one adapter and are not
  comparable byte for byte across machines. One recorded run is kept in
  [`docs/parity-captures`](../../docs/parity-captures/2026-12-22/README.md); no
  threshold grades it.

## Parity runner result contract (#276)

```sh
./examples/shadcn-parity/build.sh   # needs ~/.cargo/bin before Homebrew rust on PATH
node examples/shadcn-parity/compare-computed-styles.mjs --component input-group --report target/parity/input-group.json
```

`--component` accepts `button`, `input` (alias `text-field`), `input-group`,
`card`, `scroll` (alias `scroll-area`), `badge` and `toggle` (alias
`toggle-group`); omit it to compare everything. `--mode release|discovery`
(default `discovery`) decides what a component without a measurement means:
discovery keeps the unverified-only result and exit 0; release exits 1 and
names the component (a planned page such as `chart` or `popover`, or a
component whose targets captured nothing in a full run). CI runs release mode. The id is checked before the
server starts or Chrome opens: an unknown id exits 2 at once and lists the
supported and planned ids; a known Catalogue page without a fixture (for
example `popover`) writes an unverified-only result (no rows, one
`unverified` entry) and exits 0. A Chrome process failure (killed, null or
non-zero exit) is retried once for that capture only; a failed in-page
self-check or a second failure is still an error. The
matrix is fixed: light and dark, desktop (1280) and narrow (500), and the
`button`, `input` and `input-group` focus modes. Exit 0 means no new gap;
exit 1 means a new gap or a stale `known-gaps.mjs` entry.

`--report` writes `mikui-parity-result/1`: `reference` (pinned shadcn
revision, style, browser), `command`, a `summary`, `results` and
`unverified`. Each result row names `component`, `target`, `state`
(`idle`, `focus-visible`, `disabled`, `invalid`), `theme`, `viewport`,
`direction`, `backend`, the `property` (a CSS longhand or
`bounds.x|y|width|height`), both values and `status` (`pass` or `gap`,
with `known` for allowlisted gaps). Comparisons that were not made are
listed under `unverified` with a reason: the popover-style overlay (no
shared Popover on main), native WGPU, RTL, the invalid Input Group and
Console. Bounding boxes use the same 0.5 px tolerance as lengths; `x`/`y`
are relative to the target's `boundsRoot`. Planned and not implemented:
`--theme`/`--viewport`/`--state`/`--direction` flags, a native WGPU
backend and capture/diff images.

`--out-dir <dir>` (opt-in, local files only) also writes paired PNGs of the
pinned reference and the Mikui DOM for the selected component, plus
`<component>-captures.json` (`mikui-parity-captures/1`). `input-group` and the
six families of the [capture matrix](#capture-matrix-1214) have paired
captures; any other component fails. These pairs keep `mikui.css` as it is,
unlike the matrix. Each pair uses the same theme, viewport width (1280 and 500) and
scripted `?focus=` mode as the measured styles: states `idle` and
`focus-visible`, direction `ltr`, scale 1, DOM backend. Pages load with
`?shot=<selector>` which hides everything outside the component after the
self-check passed, so both images show only that component at the same
position. `pairs[]` give the file names (relative to the manifest) as
`shadcn` and `mikui`; `compared` is always `false`: the images are for
viewing, no pixel diff is made. Without `--out-dir` the run is unchanged.

**Candidate provenance.** Every `--report` result and every capture manifest
carries a `candidate` block so images and numbers cannot be mistaken for
evidence of a different build:

- `source`: the git head, and the committed tree id plus a `dirty` flag, the
  dirty paths and a digest of their bytes, separately for the production
  crates (`production`) and this fixture (`fixture`); `digest` identifies the
  whole tree state (commit ids are ignored, so a rebase of the same content
  keeps it). Uncommitted and untracked overlay files are included.
- `bundle`: sha256 of every file the browser is served (wasm, js, compiled
  CSS, pages, tokens, targets) and one combined `digest`.
- `evidence`: `current` only when the build stamp that `build.sh` writes
  (`pkg/build-stamp.json`) matches the source and the bundle measured now;
  `stale` when either moved after the build; `unknown` when there is no stamp
  or no git. Treat anything other than `current` as unverified.

Capture manifests also record a sha256 per PNG. `verifyCaptureManifest` in
`compare-lib.mjs` is the gate a consumer should run: it fails for a manifest
with no provenance, a recorded non-`current` evidence, a PNG that is missing
or changed since capture, or a manifest produced from a different source or
bundle than the current build. Only `build.sh` can produce `current`
evidence; a bundle built any other way reports `unknown`.

**Fresh verification (`--verify`).** `node examples/shadcn-parity/compare-computed-styles.mjs --verify <captures.json> [--report <path>]`
needs no Chrome or build. It hashes the PNGs next to the manifest, recomputes
the expected source and bundle identity now, and writes
`mikui-parity-verification/1`: `{ status, verifiedAt, component, problems[{code,detail}], files[{file,state,sha256}], checked{manifestSha256, recorded/expected source+bundle digests, expectedEvidence} }`.
`status` is `verified` (everything agrees and the build is stamped current),
`stale` (captured from another source or served bundle), `failed` (a PNG is
missing or changed) or `unverified` (no provenance, no build stamp, no git, or
an unreadable manifest; never `verified` by default). Exit 0 only for
`verified`. A stored result is history: `stillCurrent(stored, fresh)` in
`compare-lib.mjs` is true only if both are `verified` with identical `checked`
and file digests, so a changed PNG, bundle or source never keeps showing as
verified.

**Narrow groups, direction and font.** With `--out-dir`, repeatable
`--group-width <px>` (160, 240, 320) caps the group wrapper on both pages
(`?groupWidth=`) and repeatable `--direction ltr|rtl` sets `dir` on the
wrapper (`?dir=`), the DOM equivalent of the shared Direction provider. Each
pair records the requested `direction` and the `effectiveDirection` each page
resolved (read back from computed style), `groupWidth`, and the manifest and
result carry a `font` block per pane (`family` = computed font-family,
`normalized` = true when the Lato fixture override is in effect, so only
`normalized:false` on both panes means the pinned default stack). In the DOM
the wrapper's own box stays at the start side; native RTL right-aligns it in
the viewport. `native-provenance.mjs` stamps native manifests with the
candidate sha, the overlay revision, production/fixture tree ids, the
binary digest (when known), a `font` block and per-PNG digests; `evidence`
is `baseline` only when the built production tree equals the candidate's.
Capture evidence rules (Sol review of 4b34f4dc): each PNG is a CDP
`Page.captureScreenshot` of the same page instance whose readiness, viewport,
group bounds, resolved direction (group and editor), start/end placement and
focus are read back (`pairs[].observed.<pane>`) and checked against the
requested pair before the file is written; a mismatch aborts the capture.
`--verify` rejects a manifest that is not `mikui-parity-captures/1`, has no
pairs, repeats or path-names files, lacks an observation, fails one, or sits
next to PNGs it does not list; `--out-dir` first removes this component's old
PNGs and manifest so a reused directory cannot mix runs. The bundle digest
covers the served Lato fonts and the checkbox reference bundle, and the source
digest covers `Cargo.toml`, `Cargo.lock`, the toolchain file and the npm
lockfiles. `--theme light|dark|both` limits the captures (rows always cover
both). Result rows carry `focusMode` and a unique `scenarioKey`; a target that
selects the same nodes as an always-present one adds no duplicate idle rows;
`scenario` states that measured rows exist only for the default-width LTR
scenario. `font` records, per pane, the computed family, the declared
`--font-sans` override and the `document.fonts` load status of the Lato faces;
`normalized` is true only when Lato is declared and every Lato face loaded.

Round 2 (Sol, ac58281d): `--verify` validates the manifest shape before
traversing it (a wrong shape is a structured `unverified`, never a throw),
decodes every PNG (signature, chunk CRCs, inflated scanline length) and
checks its real width and height against the pair's viewport; a zero-byte,
text or mis-sized payload is `failed` even when its digest matches. Evidence
is `current` only for a complete bundle (every served file present), served
bytes equal to the hashed bundle (each server records the digest of what it
sent; files never requested are flagged), and the same Tailwind install
(`TAILWIND_NODE_MODULES` or web-showcase: package version, CLI digest and the
shadcn source CSS are part of the build stamp). Each PNG's own page also
reports viewport height and DPR, whether the group *editor* (not any
descendant) holds `:focus-visible`, and its computed editor font and
`document.fonts` status; `font` is per pair and the manifest summary says
`mixed` when pages disagree. On-demand Lato faces may stay `unloaded`;
`normalized` needs one loaded Lato face and none failed. Normalized (Lato
fixture) typography is never reported as the canonical pinned stack.

Round 3 (Sol, 514482ca): `verified` now requires no problems at all,
including a completed served-byte check that is clean (`served-not-checked`
and `served-bytes-unclean` keep it `unverified`); the PNG decoder rejects
illegal scanline filter types; a page observation needs the computed editor
font-family and well-formed font faces, and anything malformed is a
structured problem rather than a throw. The six forced-colors outline rows
are known only at the values measured on the #1150 candidate (Mikui
`solid`/`2px`/transparent against the reference `none`/`3px`/ring colour,
`KNOWN_GAP_VALUE_SCOPES`); a different value is a new mismatch, and on a
stamped candidate tree the keys are required, so removing them is stale.

Measured scenarios (Input Group only): `--direction ltr|rtl` and
`--group-width <px>` (both repeatable) now apply to the measured computed-style
and bounds comparison, not just `--out-dir` captures; `--theme light|dark`
limits the measured themes too (stale known-gap checking is then skipped, since
one theme cannot show a fixed gap). Each case loads `?dir=`/`?groupWidth=`, and
the page's own `scenario-report` (resolved direction, wrapper width) must match
the request or the run fails. Without flags nothing changes: legacy combo keys
(`light-desktop-input-group`) and `known-gaps.mjs`. A non-default scenario uses
`@<id>` combo keys (`@rtl`, `@ltr-gw160`, `@rtl-gw240`), result rows carry
`direction`/`groupWidth` and a scenario-qualified `scenarioKey`, and
`scenarios` lists what was measured. Default/LTR known gaps are never reused for
RTL or a capped width: those findings are NEW until a per-scenario gap map names
them. Other components or the full matrix with these flags exit 2.

Round 4 (Sol, 8483da17): `servedProblem` is the one typed judge of a served-byte
record (completed, both lists arrays of strings, both empty); a malformed
record is a structured problem, never a throw or `verified`. `decodePng` also
rejects illegal colour type/bit depth, compression, filter and interlace
methods, a palette image without PLTE, and checks Adam7 scanline lengths. The
forced-colors gaps need a clean stamped candidate tree and the reference colour
of the row's own theme, in the CLI and in the JSON rows alike. The font block
summarizes the selected targets across every measured combo/scenario, needs
every pane's faces well-typed and loaded, and both pages await
`document.fonts.ready` before reading styles or bounds. The result records
`run` (outcome, exit code, new mismatches, stale keys), the actual command
line, and drops the DOM RTL `unverified` entry only when an RTL scenario was
measured in every theme. An invocation moves an earlier report aside
(`<report>.superseded-<mtime>`, captures into `<out-dir>/superseded/`) and
writes an explicit `incomplete` marker first, so a crash cannot leave an older
passing report; give each run a fresh `--report`/`--out-dir` id to keep runs
side by side.

Reference font modes: the default pane is the labelled same-font Lato
normalization (a diagnostic). `--reference-font geist` loads the pin-faithful
Latin face (Geist v1.10.0, `fonts/geist/PROVENANCE.md`, OFL) in the shadcn pane
only, as the pin's `apps/v4/lib/fonts.ts` names it; the product DOM keeps Lato
and the typography mismatch is reported, not normalized. The staged bytes are
hash-pinned (`REFERENCE_FONTS`) and checked before the run, all four weights are
loaded and served, and the result/manifest record the mode
(`pin-faithful-latin` vs `normalized-lato`). Latin only: the pin switches to Noto
Sans Arabic by `lang`, which is not staged; direction (`dir`) and language are
distinct.

Round 5 (Sol, 5c718e39): one report lifecycle for run and verify. Before any
argument validation or preflight, an invocation moves an older `--report` aside
and writes an `incomplete` marker carrying a fresh `run.invocationId`; the final
result is written (same id) only after every requested product finished (paired
captures, export), classified from the final served-byte provenance of both the
measured and the capture pages. Any exit before that, thrown or not, leaves a
`failed` marker with the same id (verify reports likewise, never `verified`).
The previous captures manifest is moved to `<out-dir>/superseded/` first. The
forced-colors exceptions apply only to a finished build whose evidence is
`current`, with a recorded build stamp and a completed clean served-byte check
on a listed clean production tree; anything else leaves them optional-when-absent
and never blesses the values. An unchecked served record is never rewritten as
checked. Indexed PNGs need a well-formed PLTE; face statuses must be one of
unloaded/loading/loaded/error; a missing pane font observation blocks
`normalized`. The Node suite needs no generated WASM or bundle.

Round 6 (Sol, 3d564c33): a requested `--out-dir` that cannot be produced (a
component without paired screenshots, or the full matrix) fails the invocation
(`failed` report, exit 1) instead of finishing clean. The active capture
manifest for the requested component is moved to `<out-dir>/superseded/` and
replaced by an incomplete marker bound to the same `invocationId` as the
report; the final manifest carries that id and the report lists it under
`run.outputs`. Other run directories are never touched. A served-byte record
counts only with an explicit boolean `checked: true`; any other value is
unchecked and the evidence is not `current`. PNG verification supports only the
producer contract, non-interlaced 8-bit RGB (browser CDP screenshots) and RGBA
(native binary): every one of the 232 archived captures is, so indexed,
grayscale, 16-bit and interlaced files are rejected as unsupported rather than
decoded. Font resolution is exact: the first family of the computed editor
font-family must be the expected face and a loaded face must carry exactly that
name (`system-ui, Geist` and a face named `NotGeist` do not count). A manifest
that declares `reference.font.mode: geist` must observe a loaded Geist
reference and a loaded Lato product on every pair, and its `font.mode` label
must agree; Lato on both sides is the labelled same-font diagnostic.

Round 7 (Sol, daf361c2): the exit hook, the report marker and the active
capture-manifest marker are all in place before any other filesystem work, so a
staging error cannot leave an older passing report or manifest looking active.
A requested `--out-dir` for a planned, unimplemented or full-matrix run exits 2
with a `failed` report and creates nothing. A capture set is current only with
a valid UUID `invocationId`; older archives without one verify as `stale`
(`historical-capture`), never `verified`. In the supported RGB/RGBA streams a
`PLTE` chunk is accepted only as a well-formed suggested palette (whole RGB
triples, 3-768 bytes, once, before the image data); the renderer output is not
changed. Both directions of the font-mode contract are checked offline: the
default (diagnostic) mode must prove an exactly resolved, loaded Lato on both
panes and Geist mode an exact Geist reference with a Lato product. The computed
font summary needs the selected targets' `fontFamily` in every measured
combination, otherwise it is neither `normalized` nor `pinFaithful`
(`incompleteFamilies` lists the holes).

Native identity comes from the binary itself: `examples/wgpu-screenshot/build.rs`
bakes the git head, production and fixture tree ids, dirty-path count and the
stated candidate's production tree (`MIKUI_PARITY_CANDIDATE=<sha>` at build
time) into `shadcn-parity-screenshot`, which writes a `build` block with its
own executable's SHA-256. `native-provenance.mjs` trusts only that block:
`baseline` needs a clean tree, production crates equal to the candidate's and
a hashed executable; a manifest from an older binary, a dirty tree or a
mismatch is `unverified`/`mismatch`. A baseline label never says anything
about typography or visual parity. Capture integrity (`--verify`) is separate from the visual rows: a verified
capture set says nothing about whether the measured differences are gone.

The first run measured the Input Group recipe against the pinned
`input-group.tsx`: the inline group is 43 px high against 36 px, the
add-ons miss the pinned padding and weight, and the editor padding differs.
Those entries are in `known-gaps.mjs`; the production fix is not part of
this change.

## Computed-style diff workflow (#406)

```sh
node examples/shadcn-parity/compare-computed-styles.mjs
```

Every gap in the comparison table below was found by hand: eyeballing
`screenshots/`, pixel-measuring PNGs, and grepping the minified compiled
`dist/shadcn.css` — the last part fragile enough to have produced wrong
guesses mid-session (Tailwind v3→v4's shadow-scale shift, rem-vs-computed-px
confusion) before #406. This workflow automates that comparison instead:
it reuses `capture.mjs`'s own serve-the-directory-over-HTTP-and-drive-
headless-Chrome-with-`--dump-dom` pattern, but rather than reading the
page's `data-smoke` self-check it reads back a JSON report of
`getComputedStyle()` values — computed in-browser by `parity-targets.mjs`'s
`captureReport`, gated behind each page's own `?computed=1` param so a
normal `capture.mjs`/`index.html` load never pays for it — at every
{light, dark} x {1280, 500} x {button, input} combination (the same matrix
`capture.mjs` screenshots), and diffs mikui's values against shadcn's per
pinned element per property.

**What's pinned** (`parity-targets.mjs`'s `TARGETS`): the card and its
header/title/description/content/footer slots, all six buttons (the card
footer's two plus the button row's four), all four input variants, the
scroll area's root and thumb, and one representative scroll row,
each an *explicit* `{ mikui: "...", shadcn: "..." }` selector pair, never a
shared `.parity-*` class matched by document order: three of these targets
have no `.parity-*` counterpart on one side at all (the card's title/
description/content slots are `data-slot`-only on the shadcn side), and an
order-based match would silently pair the wrong two elements if a target
were ever added or removed on just one side. `captureReport` hard-fails if
a selector matches zero or more than one element, for the same reason.

**What's captured** (`parity-targets.mjs`'s `PROPERTIES`): `font-size`,
`line-height`, padding/border-width/border-radius per side or corner (never
the shorthand — Chrome's shorthand serialization isn't reliable when the
four sides/corners differ), `height`, `box-shadow`, `background-color`, and
`color` — the same fully-resolved-px values #406's own proposal asked for,
sidestepping the `rem`/`calc()`/unit-confusion class of bug that produced
wrong manual conclusions pre-#406. The button/input focus-target's
`:focus-visible` recipe is captured for free: `capture.mjs`'s own
`?focus=button`/`?focus=input` convention already gives exactly one element
real keyboard focus per page load, so that element's computed style already
reflects its focus-visible state, no pseudo-class simulation needed.
`captureReport` hard-fails instead if that element doesn't actually match
`:focus-visible` when it's supposed to — asserting its *unfocused* values
under a mismatched focus mode would otherwise silently report a false
"match" instead of no data at all.

**No transition in flight, not guessed-finished** (review round 5,
PR #412): the focus target's `box-shadow`/`border-color` (or `outline`,
for the input/scroll-area recipe) are mid-`transition` for a little while
after `.focus()` fires, and reading them back too early would capture a
value neither side's settled recipe ever actually renders. Rounds 3-4
guessed a fixed delay was long enough, then replaced that with
`waitForStyleSettle`: polling the focus target's own computed style every
20ms until five consecutive reads came back byte-identical. Round 4 found
that comparison vacuous on its own (a shape mismatch let "changed from
baseline" pass regardless of whether the ring actually changed — fixed by
comparing via `focusRingSignature` on both sides), and round 5 found a
deeper problem with the poll itself: instrumenting it with
`document.timeline.currentTime` showed this sandbox's headless Chrome,
under `--dump-dom --virtual-time-budget`, can freeze the animation/
transition clock at an arbitrary intermediate frame for the whole poll
window — repeated-identical reads can't tell "finished" from "frozen"
(measured on shadcn.html's button-focus-target at desktop width: roughly
1 in 13 runs). No amount of extra polling time fixes this, since the
clock itself might not be advancing at all.

Round 5's fix removes the thing being guessed about instead of guessing
harder: `?computed=1`'s capture path (only — not the plain screenshot
path) injects a `*, *::before, *::after { transition: none !important;
animation: none !important; }` override and forces a style flush
*before* `.focus()` runs (`parity-targets.mjs`'s
`disableTransitionsForCapture`), so there is no transition left to
finish — the computed value read immediately after `.focus()` already is
the final one, under any clock behavior.
`document.getAnimations().length === 0` is asserted right after focus as
direct proof nothing is mid-flight that could freeze. The override only
affects this capture step's own measurement reliability, not what #406
actually compares: `PROPERTIES` never reads a `transition-*` property, so
it can't mask the real gap #427 tracks (mikui-web's text-field/
scroll-area CSS having no transitions at all).

A second, independent check closes a gap every round since round 1 left
open: comparing the settled value against its *unfocused* baseline only
proves it changed, not that it changed to the *correct* value — exactly
the kind of bug a shape mismatch could hide for two rounds.
`captureExpectedFocusRingSignature` builds an independently-authored probe
per side (mikui: a literal copy of the `.btn.parity-btn:focus-visible`/
`.text-field:focus-visible` declaration text, applied with no focus
needed at all; shadcn: a fresh element carrying only the focus-ring-
relevant utility classes copied from button.tsx's/input.tsx's own class
strings, given its own real keyboard focus since Tailwind's ring
composite needs a real `:focus-visible` match to resolve) and reads that
probe's own `focusRingSignature` back as the known-correct value, derived
live from the same theme-scoped CSS cascade rather than a hardcoded
color/spread that would need its own copy per theme. The shadcn probe is
focused only *after* `captureReport` has already read the real target —
focusing it earlier would steal `document.activeElement` away from the
target `captureReport` itself still needs to match `:focus-visible`.
mikui.html/shadcn.html's own self-check asserts the real target's value
both differs from its pre-focus baseline and equals this probe-derived
expected value. `waitForStyleSettle` and its `SETTLE_POLL_INTERVAL_MS`/
`SETTLE_STABLE_READS`/`SETTLE_MAX_WAIT_MS` tuning (rounds 3-4) are removed
entirely — the two approaches don't coexist.

**Normalization** (`compare-lib.mjs`, `node --test`-covered in
`compare-lib.test.mjs`): two corrections keep "any difference is a finding"
from drowning in noise that isn't actually a visual gap —
- `box-shadow`: Tailwind 4's `shadow-*`/`ring-*` utilities always emit the
  *full* multi-layer composite (inset-shadow, inset-ring, ring, shadow-color,
  shadow) with every unused slot zeroed out (`rgba(0, 0, 0, 0) 0px 0px 0px
  0px`), while mikui's hand-matched recipes only ever write the layer(s)
  actually in use. `normalizeBoxShadow` strips every zero-geometry layer
  (all four lengths `0px`, any color) before comparing, since such a layer
  paints nothing on either side regardless of its stated color.
- `border-*-color`: invisible whenever the matching `border-*-width` is
  `0px` on *both* sides — comparing it anyway would flag nearly every
  borderless element, since an element with no border still resolves to
  *some* `border-color`, just never a painted one.
- Everything else is compared as Chrome resolved it: both pages share the
  exact same `tokens.css` custom properties, so a color or length pulled
  from `var(--x)` already serializes byte-identically between the two pages
  when both sides use the same token — a reported mismatch means one side
  used a different token, a hardcoded fallback, or (as several of this
  run's own findings below show) a different color space (`oklch`/`oklab`
  vs `rgb`/`rgba`) for what's meant to be the same color, not a
  serialization artifact.

**Not comparable** (`parity-targets.mjs`'s `NOT_COMPARABLE`, printed, not
silently skipped): the scroll area's scrollbar track. Both pages show a 10px
track with a 7px thumb, but the reference page makes the 1px around the thumb
with the track's padding and transparent border, and mikui by placing the
thumb. The thumb itself is compared.

**Verified against a real regression**: deliberately reintroducing #399's
input-height bug (`height: 2.25rem` → `1.75rem` in `mikui.css`) makes every
input variant's `height` finding read `"28px" vs "36px"` across all eight
combinations; restoring the fix makes that finding disappear again.

Reports every mismatch found (component, property, mikui value, shadcn
value), the same level of detail a manual investigation would produce — not
just a boolean. It exits non-zero on a *new* mismatch: `compare-lib.mjs`'s
`partitionFindings` partitions every finding against `known-gaps.mjs`'s
`KNOWN_GAPS` allowlist (#411) first, and the exit code reflects only the
unlisted remainder (plus any allowlist entry that matched nothing this run —
a stale entry, printed separately, that should be removed so a regression of
that exact gap is caught again). Printed output still shows every finding,
known or new, with the known ones annotated with their allowlisted reason.
#411 first ran this against this fixture's own `main` and found 34 real,
previously-undocumented gaps, every one allowlisted (zero new, zero stale —
see "Known gaps" below): every button's `line-height`/vertical `padding`
versus button.tsx's own recipe; every input's `line-height`, vertical
`padding`, `box-shadow`, and `background-color` versus input.tsx's own
recipe; and the already-documented Card corner-radius gap (see the
comparison table below) confirmed computationally rather than by eye. #647
fixed all 34 of them (the actual CSS fixes; #411 was CI infrastructure
only), so `KNOWN_GAPS` is empty again — any *new* run finding a mismatch now
means a real regression, not a known gap getting re-confirmed. (An earlier
draft of #411's own list also named the input focus-target's `border-color`
mismatching its own ring color — review round 5, PR #412 found that finding
no longer reproduces under the round 5 capture fix, likely an artifact of
the settle-poll mechanism that fix replaced, not a real gap; removed from
that list accordingly.)

**Known gaps / CI allowlist (#411).** `known-gaps.mjs`'s `KNOWN_GAPS` map
(keyed `${target}/${property}`, one entry covers every {theme, width, focus}
combination the same gap reproduces across) is both this allowlist and the
#590 conformance harness's `KnownGaps` source (see "Conformance harness"
below) — the same entries serve both consumers (empty as of #647; see the
map's own doc comment for what it used to carry). Wired into CI as the
`shadcn-parity-browser` job's gating step: run `node
examples/shadcn-parity/compare-computed-styles.mjs` and the exit code is 0
unless it finds a mismatch not already named there.

## Conformance harness (#590)

#577 shipped two shadcn/ui-parity *extraction* primitives (`TreeSnapshot`'s
computed-layout/theme fields, `mikui_runtime::interact`) but not the
parity-*comparison tool* its own issue body also proposed: extracting the
same structured data from a real shadcn/ui render and from each mikui
backend's render of the same fixture, diffing programmatically, and
producing a coverage table so gaps are enumerable rather than discovered by
someone happening to look. #590 is that tool, built on #406's own
computed-style diff workflow above (the web/DOM half) plus `mikui-graphics`'s
`conformance_snapshot` (#577, the wgpu half), both checked through the
shared `mikui_conformance` pin-oracle/extract/gen-tests/track-gaps harness
(#591).

```sh
node examples/shadcn-parity/compare-computed-styles.mjs --export examples/shadcn-parity/oracle/web-report.json
cargo test -p shadcn-parity conformance
cargo test -p mikui-graphics --test shadcn_token_parity   # #407: WgpuTheme geometry tokens vs the same shadcn_raw
```

- `--export <path>` (new on #406's existing diff workflow): in addition to
  the printed report above (unchanged), writes every captured (combo,
  target, property) comparable pair — not just mismatches — to `path` as a
  flat `{ case_id, outcome, detail }` list (`compare-lib.mjs`'s
  `buildCases`), alongside the pinned `Oracle` metadata and every raw
  shadcn-side value (`shadcn_raw`). `oracle/web-report.json` is this
  export, committed — refreshed manually by re-running the command above
  (same "last captured" convention as `screenshots/manifest.json`; `--export`
  itself isn't part of the `shadcn-parity-browser` CI job below — only the
  plain gating run is — so this stays a manual refresh).
- `known-gaps.mjs`: whichever (target, property) gaps `--export`'s own run
  already finds, named explicitly with a reason each, so a future refresh
  can tell "a known gap, still open" from "a new regression" (empty as of
  #647, which fixed the 34 pre-existing gaps this map used to carry). Its
  entries are duplicated (not loaded) as Rust `&'static str` literals in
  `src/conformance.rs`'s `web_known_gaps` — `mikui_conformance::KnownGaps::new`
  needs `&'static str`, which a JSON-parsed `String` can't provide without
  leaking; the two existing #591 consumers (`crates/style/src/tokens.rs`,
  `crates/graphics/tests/conformance_known_gaps.rs`) hardcode their own
  manifests the same way.
- `src/conformance.rs` (`#[cfg(test)]`, `cargo test -p shadcn-parity
  conformance`): reads `oracle/web-report.json` back into a
  `mikui_conformance::Report` for the web backend (no browser needed —
  the comparison already happened when `--export` wrote the file), and
  independently builds a *second* `Report` for the wgpu backend from
  `conformance_snapshot`'s real Button (idle and disabled)/Card/Text/
  TextField colors and font size (#589 extended this past #590's original
  idle-only Button/Card/Text scope; `TextField`'s `focus:` is tree-intrinsic
  so it's exercised right here (`input-focus-target`), but `Button`'s
  `hover:`/`active:` class overrides and `focus:` are not — the former are
  exercised by `mikui-graphics`'s own `conformance_known_gaps.rs` instead
  since this fixture's buttons carry no such classes, and the latter has
  no color override to compare at all, in either harness), checked
  against the same oracle file's `shadcn_raw` `oklch(...)`/`oklab(...)`
  strings via a from-scratch OKLab→linear-sRGB conversion (not
  `mikui-graphics`'s own private `oklch_to_color`). **What this does and
  doesn't prove**: Chrome never exposes its own *converted* display bytes
  for a plain `var(--token)` color through `getComputedStyle` (confirmed
  empirically — it passes the `oklch()` function form straight through),
  so a match here is evidence that `WgpuTheme`'s variant→token mapping
  selects the same token shadcn's real recipe does, and that this
  from-scratch conversion agrees with `mikui-graphics`'s own, both anchored to
  the oracle's resolved token values — not that Chrome's rasterizer and
  `mikui-graphics`'s renderer agree pixel-for-pixel, which neither this test
  nor `getComputedStyle` can observe. Most of this fixture's colors are
  achromatic (shadcn's neutral theme uses `C = 0` throughout); `input-invalid`'s
  border (`--destructive`, `oklch(0.577 0.245 27.325)`) is the one
  chromatic value compared, added by #589. Scope is otherwise deliberately
  narrow: only the values `conformance_snapshot`'s own module doc promises
  are compared; every other `TARGETS` row still gets an explicit
  `Outcome::Unsupported` case (not left out of the `Report`) — a disabled
  control's dimmed color has no comparable oracle value (CSS `opacity` is
  invisible to `getComputedStyle`), an `Input`'s `placeholder` has no
  comparable oracle value at all (no `::placeholder` capture), and
  `card-header`/`card-footer` (plain containers, no theme value of
  their own) /`ScrollArea` (no resolver at all) are out of
  `conformance_snapshot`'s own documented scope (#577/#589) — the card
  footer's own `Cancel`/`Invite` buttons, by contrast, *are* resolved,
  the same as the standalone fixture buttons above. `Input`/`Outline`-
  button fill is compared in every theme too now: light theme's real
  `Input` paints no background at all (a literal `rgba(0, 0, 0, 0)`
  oracle value), and two fully transparent colors with different RGB
  count as equal since they paint identically; dark theme's raw
  `oklab()` tint parses for both controls. Five real, pre-existing gaps
  this surfaced (previously only a comment in `crates/graphics/src/theme.rs`,
  now a machine-checked, enumerable finding): `Card`'s dark-mode fill
  alpha (0.92, a deliberate HUD-panel translucency choice, not shadcn's
  opaque 1.0), `Card`'s border (a hand-picked overlay technique, not the
  `--border`/`--input` token shadcn's real `Card` resolves),
  `destructive`'s dark-mode alpha (also 0.92, the same deliberate choice,
  surfaced by `input-invalid`'s now-comparable border), and (#589, across
  `button-outline`/`card-footer-cancel`'s `fill`) two more:
  `ButtonVariant::Outline`'s `idle_fill` shares its exact formula with
  `TextField`'s own `InputStyle::fill` (`theme.rs`'s doc comment on that
  variant) — light theme's `input_idle_fill_opacity = 0.0` deliberately
  collapses that shared formula to fully transparent, matching shadcn's
  real light `Input` exactly but *not* its real light `Outline` button
  (an opaque `bg-background`, not transparent); and, separately, dark
  theme's alpha for that same shared formula (affecting the Outline
  button *and* every `input-*` fill) is `linear_alpha_for_srgb_blend`'s
  deliberate linear-light-blend compensation (`theme.rs`'s
  `input_resolve` doc comment) differing from shadcn's own raw,
  uncompensated sRGB alpha — not an imprecision, the same category of
  deliberate choice as `Card`'s own dark-mode fill alpha. All five
  tracked in `wgpu_known_gaps`.
- `oracle/COVERAGE.md`: the component × state × backend coverage table
  #590 itself asks for — one row per `parity-targets.mjs` `TARGETS` entry
  (component + state, e.g. `button-outline`, `input-invalid`), one column
  per backend (`web`, `wgpu-light`, `wgpu-dark`, an explicit N/A `console`
  column), each cell the row's worst outcome for that column (`PASS` /
  `GAP` — a known gap / `FAIL` — an unlisted regression / `UNSUPPORTED` /
  `N/A`), with every individual case's own detail underneath as a
  per-case appendix. Committed, not just printed:
  `coverage_table_matches_the_committed_artifact` regenerates it and
  asserts equality, so a change to either backend's `Report` that doesn't
  also update this file fails loudly instead of letting it rot. Run with
  `UPDATE_COVERAGE=1` to write the regenerated table back instead of
  asserting against it:
  ```sh
  UPDATE_COVERAGE=1 cargo test -p shadcn-parity coverage_table_matches_the_committed_artifact
  ```
- Item 4 of #590 ("reserve LLM/vision judgment for genuinely subjective
  calls") needed no code: every check above is a deterministic numeric or
  string comparison against a pinned oracle, so there's no subjective call
  for a model to make here in the first place.

Deferred, same "ship the load-bearing minimum" reason as `capture.mjs`'s
own CI-wiring deferral above: wiring the `--export` regeneration + `cargo
test -p shadcn-parity conformance` + `COVERAGE.md` refresh into CI — #411's
`shadcn-parity-browser` job (headless Chrome's first CI job) runs the plain
`compare-computed-styles.mjs` gate only, not `--export`, so `oracle/
web-report.json` stays a manual refresh (see "Computed-style diff
workflow" above); and a console-backend extractor (no DOM/CSS or GPU scene
to extract from today). #589 closed the other item that used to be listed
here (extending the wgpu-backend check past Button/Card idle colors to
`TextField` and `Text` color) — `render_button`'s own `focus:` state has
no color override to extract at all (only a ring), which is why
`button-focus-target`'s colors stay `Unsupported` rather than becoming a
fourth deferred item.

## Host-side contract test

`src/lib.rs`'s `#[cfg(test)]` module asserts the fixture's shape against
the shared `mikui-core` `AppTree` directly — one `Card`, six `Button`s,
exactly one disabled, the expected label/variant/disabled combinations,
four `TextField`s (default/disabled/invalid, matching
`examples/showcase-common`'s own matrix, plus a fourth "Keyboard focus"
field mirroring the button row's), and one `ScrollArea` with ten rows —
with no browser, as part of `cargo test --workspace`.

## Behavior and accessibility comparison

| Check | mikui-web | shadcn/ui (pinned) |
|---|---|---|
| Button element | `<button type="button">` | `<button data-slot="button" data-variant="…" data-size="…" type="button">` (same native semantics; shadcn additionally exposes variant/size as data attributes for styling hooks, mikui-web does not) |
| Disabled semantics | Native `disabled` attribute. `opacity: 0.5`. | Native `disabled` attribute. `opacity: 0.5`. |
| Disabled + overlap (**intentional difference**, see `crates/web/styles.css`) | `pointer-events: auto` — the painted (dimmed) button still blocks clicks to anything beneath it. | `disabled:pointer-events-none` — clicks pass through to whatever is underneath. |
| Keyboard focus | `:focus-visible` → `border-color` + `0 0 0 3px` ring in `--ring` at 50% opacity (hand-matched in `mikui.css`). | `focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50` (same visual recipe, Tailwind-generated). |
| Tab order | Native; no `tabindex` set. | Native; no `tabindex` set. |
| Card DOM structure (**known gap**, tracked in #276) | One flat `<div class="card">`; header/description/content/footer are plain nested `<div>`/`<p>` this fixture's own classes target — no dedicated sub-component API. | `data-slot="card"` plus distinct `card-header`/`card-title`/`card-description`/`card-content`/`card-footer` slot elements, each independently stylable. |
| Card corner radius (#647) | `crates/web/styles.css`'s `DEFAULT_COMPONENT_CSS` reads `--radius-xl` (fixed in #647, was the flat `--radius` of `0.625rem`): `0.875rem`. Computed-style verified: zero `compare-computed-styles.mjs` mismatches on all four corners. | Tailwind's `rounded-xl`, mapped to `--radius-xl: calc(var(--radius) * 1.4)` = `0.875rem`. |
| Button chrome CSS | `mikui-web` ships none (`DEFAULT_COMPONENT_CSS` only covers `Card` + disabled opacity, see `crates/web/styles.css`) — this fixture's `mikui.css` is a hand-matched approximation of the pinned recipe below, not generated from it. `line-height`/vertical `padding` (#647) are now byte-identical to the compiled recipe (`line-height: calc(1.25/.875)`, `padding: 0.5rem 1rem` — was `line-height: normal`/no vertical padding, absorbed into the fixed `h-9` height instead). | Generated by Tailwind 4 from `button.tsx`'s `cva` string, compiled via `shadcn-source.css`. |
| Button dark-mode outline fill (#376) | `.dark .btn-outline.parity-btn` in `mikui.css` mirrors the pinned recipe: `color-mix(in oklab, var(--input) 30%, transparent)` fill (50% on hover), `border-color: var(--input)`. | `dark:border-input dark:bg-input/30 dark:hover:bg-input/50` gives the outline variant a faint fill in dark mode that `light` mode doesn't have. |
| Theming mechanism | `mikui_web::WebApp` applies its own `dark` class to `<body>` from `ThemeMode::System`/`prefers-color-scheme` *during* wasm init, before this fixture's page script runs — `mikui.html`'s `setTheme()` re-applies the requested `?theme=`/`postMessage` value to `<body>` *after* `init()` resolves so it wins the cascade. See the comment in `mikui.html`. | Plain `.dark` class on `<html>`, toggled directly by this fixture's own script; no competing framework-level logic. |
| Input element (#353) | `<input type="text" class="text-field …">` — native `disabled` attribute, `aria-invalid="true"` on invalid. | `<input data-slot="input" type="text" class="…">` (same native semantics; shadcn additionally exposes a `data-slot` styling hook, mikui-web does not). |
| Input chrome CSS (#353, #403, #404, #647) | `mikui_web::DEFAULT_COMPONENT_CSS`'s `.text-field` recipe: `border-radius: var(--radius-md, 8px)` (0.5rem, shadcn's `rounded-md` tier — fixed in #403, was the flat `--radius` of 0.625rem), `padding: 0.25rem 0.75rem` (shadcn's `px-3 py-1` — fixed in #403, was `0.375rem 0.75rem`), no explicit height (padding+line-height-derived), one border color/opacity, placeholder color inherited from the browser default (no `::placeholder` rule), `box-shadow: 0 1px 2px 0 rgb(0 0 0 / 0.05)` (shadcn's `shadow-xs` — fixed in #647, was `none`; the `:focus-visible` rule layers this behind the ring (ring first, `shadow-xs` second — `--tw-ring-shadow` before `--tw-shadow` in Tailwind's own composite, not the reverse) — order changes the serialized `box-shadow` value `compare-computed-styles.mjs` compares even though both layers paint the same either way), `dark:bg-input/30`-equivalent fill via a `.dark .text-field` rule (fixed in #647, was no dark-mode-specific fill at all; light mode stays `background-color: transparent`, shadcn's own `bg-transparent` base) — this fixture's `mikui.css` overrides `.text-field.parity-input` with `height: 2.25rem` to match shadcn's `h-9` (#399, the same way it already overrides font-size/line-height, #393/#404); its `border-radius: var(--radius-md)` override is now redundant with the library default above but kept for clarity alongside the height override it sits next to. `crates/web/styles.css`'s own recipe still takes no height, font-size, or line-height opinion of its own, deliberately. | Tailwind-generated from `input.tsx`'s `cn(...)` string: `h-9` (36px), `rounded-md` (0.5rem), `px-3 py-1`, `shadow-xs`, `placeholder:text-muted-foreground`, `dark:bg-input/30` fill, and `text-base md:text-sm` — `1rem`/`line-height: 1.5` below the `md:` breakpoint, `0.875rem`/`line-height: calc(1.25/.875)` (≈1.4286) at/above it, both rem-relative and unitless per `dist/shadcn.css`'s compiled `--text-base`/`--text-sm` custom properties (this fixture's `mikui.css` mirrors the same breakpoint and exact unitless ratios on `.text-field.parity-input` as of #393, #404 — `crates/web/styles.css`'s own `.text-field` recipe still takes no font-size or line-height opinion of its own, deliberately). Computed-style verified (#647): zero `compare-computed-styles.mjs` mismatches on `boxShadow`/`backgroundColor` across default/disabled/invalid/focus-target × all 8 theme/width/focus combinations. |
| Input keyboard focus (#353, fixed by #394, #647) | `:focus-visible` → `border-color` + `0 0 0 3px` ring in `--ring` at 50% opacity, layered ahead of the base `shadow-xs` layer (`box-shadow: <ring>, <shadow-xs>` — fixed in #647, the ring previously replaced `shadow-xs` outright instead of sitting alongside it), plus a transparent `2px solid` `outline` (invisible in normal rendering, present for `forced-colors: active` to recolor — see "Accessibility" note below) (`crates/web/styles.css`'s `.text-field:focus-visible`, same border-color/outline convention `mikui.css`'s `.btn.parity-btn:focus-visible` already hand-matched for Button — Button has no `shadow-xs` layer to preserve, so its own `box-shadow` stays single-layer). Previously this row documented a solid, fully-opaque 2px `outline` — visibly darker/heavier than shadcn's translucent ring even at the same `--ring` color; #394 switched the technique to match. | `focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50` layered with the base `shadow-xs` (same visual recipe Button uses for the ring, Tailwind-generated; Button carries no `shadow-xs` of its own). Both panes' screenshots show this on the input row's fourth field at `?focus=input` (default/omitted: the button row's fourth button instead — see "Screenshot workflow" above). |
| Input invalid state (#353, fixed by #394, #647) | `border-color: var(--destructive)` unconditionally while `aria-invalid="true"`; a `:where(.text-field:focus-visible[aria-invalid="true"])` rule also switches the ring itself to `--destructive` at 20% opacity once focused (plus the base `shadow-xs` layer, fixed in #647 — was dropped outright by this rule, since real shadcn's `aria-invalid:ring-destructive/20` only overrides `--tw-ring-color`, never clears `--tw-shadow`), brightened to 40% under `.dark` via a `:where(.dark .text-field:focus-visible[aria-invalid="true"])` rule (`crates/web/styles.css`) — previously this combination painted the ordinary `--ring`-colored ring on top of the red border, since no focus-aware override existed at all. First combination with real committed-screenshot coverage via `?focus=invalid` (see "Screenshot workflow" above), rather than this issue's manual repro alone. | `aria-invalid:border-destructive` unconditionally, `aria-invalid:ring-destructive/20` (`dark:aria-invalid:ring-destructive/40`) once also `focus-visible:ring-[3px]` applies, alongside the base `shadow-xs`. Unfocused, both panes show only a destructive border; `?focus=invalid`'s screenshots are the first to show the ring on it. |
| Input disabled + overlap (**intentional difference**, same rationale as Button's row above) | `pointer-events: auto` — the dimmed input still blocks clicks to anything beneath it. | `disabled:pointer-events-none disabled:cursor-not-allowed` — clicks pass through, cursor signals non-interactivity. |
| Scroll Area DOM structure (#353, #1428) | `div.scroll-area` (`data-slot="scroll-area"`) around a `div.scroll-area-viewport` that scrolls on both axes, with the drawn bars beside it. Classes that lay out children go to the viewport, the others to the root. The areas inside built-in panels (`Frameless`) are still one `div.scroll-area` that scrolls itself. | `data-slot="scroll-area"` (a plain `position: relative` wrapper) around a separate `data-slot="scroll-area-viewport"` (the actual `overflow` box) — Radix's `Root`/`Viewport` split, reproduced here per `scroll-area.tsx`'s own JSX. |
| Scroll Area scrollbar chrome (#362, #1428) | The browser's own bar is hidden on the viewport and `crates/web/src/render/scroll_area.rs` draws `scroll-area-scrollbar`/`scroll-area-thumb`: a 10px track with a 7px thumb, shown while its axis overflows. The horizontal one is opt-in (`ScrollArea::horizontal_scrollbar()`). `Frameless` areas keep the browser's themed bar. | `data-slot="scroll-area-scrollbar"`/`scroll-area-thumb` divs (`scroll-area.tsx`'s own class strings), sized and positioned by a small, hand-written vanilla-JS routine in `shadcn.html` — no React/Radix runtime dependency, just the same `scrollHeight`/`clientHeight`/`scrollTop` inputs Radix's own `ResizeObserver`-driven JS reads, fed into the same proportional-thumb formula, re-run on `scroll` and on `ResizeObserver`. The native scrollbar is hidden on the viewport (`scrollbar-width: none` + a `::-webkit-scrollbar` rule — see `shadcn.html`'s comment) so only the custom thumb paints, same as real Radix. **Not** reproduced (out of scope per #362, intentionally): Radix's `type`/`scrollHideDelay` hover-driven show/hide — this fixture's thumb is always visible rather than fading in/out. No `data-slot="scroll-area-corner"` div either: with this fixture's content only ever overflowing vertically, real Radix's `Corner` renders no DOM node under those conditions (it only appears when both scrollbars are visible at once), so omitting it here is the faithful choice, not a cut corner. Moot for the committed screenshots either way: `capture.mjs` passes Chrome `--hide-scrollbars`, which only affects the *native* scrollbar (already hidden on the shadcn pane regardless) — the custom thumb is an ordinary styled `<div>`, unaffected by that flag, and shows in every shot. |
| Scroll Area `Tab` reachability (#353) | Reachable; the viewport is the Tab stop. | Reachable. Both sides report `element.tabIndex === -1` and set no explicit `tabindex` anywhere, yet both are genuinely included in the real sequential `Tab` order — confirmed empirically with a CDP-driven walk of actual dispatched `Tab` keypresses (not just a script `.focus()` call) on both pages, landing on the scroll box right after the input row on each. This is Chrome's "[keyboard-focusable scrollers](https://developer.chrome.com/blog/keyboard-focusable-scrollers)" feature (shipped ~Chrome 132): any scrollable overflow box with no focusable descendant becomes a `Tab` stop by default, *regardless* of its reported `tabIndex`. A `-1` does **not** exclude it here — an earlier draft of this table asserted the opposite without checking real keyboard navigation, which this re-verification corrected. |
| Scroll Area focus ring once `Tab`-reached (#353, fixed by #387, ring technique updated by #394) | Visible — paints a themed `--ring`-colored ring via the `.scroll-area-viewport:focus-visible` rule in `DEFAULT_COMPONENT_CSS` (`crates/web/styles.css`), the same `border-color` + `0 0 0 3px` box-shadow ring at 50% opacity recipe `.text-field:focus-visible` uses, plus a transparent `2px solid` `outline` (invisible normally, a required fallback for `forced-colors: active`/Windows High Contrast, which strips `box-shadow` entirely — not `outline: none`, which would leave keyboard users there with no focus indicator at all). #387 originally gave this rule a solid, fully-opaque 2px `outline`; #394 switched both `.scroll-area` and `.text-field` from that `outline` recipe to the translucent box-shadow ring (keeping a transparent outline alongside it), since a solid opaque outline reads visibly darker/heavier than shadcn's `ring-ring/50`. Previously this row documented the browser's own default blue outline painting instead, since `.scroll-area` carried no override at all. The underlying `Tab`-reachability mechanism (confirmed via a real screenshot in the row above) is unchanged — only the ring's technique/color changed — but this specific row hasn't been re-verified with a fresh `Tab`-plus-screenshot walk since #394 landed; treat it as expected-from-the-CSS-change until that re-capture happens. | Not visible, despite `scroll-area-viewport` carrying `focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-1` in its own pinned class string — confirmed via the same real-`Tab`-plus-screenshot method: the box looks identical to its unfocused state. `getComputedStyle`/`:matches(':focus-visible')` read back inconsistently for this specific focus path in headless Chrome (even on elements a real screenshot confirms *do* show a ring), so this row is screenshot-verified, not computed-style-verified. Likely cause: real Radix sets its own explicit `tabIndex` on the mounted viewport at runtime (Chromium's focus-visible heuristic treats an explicitly-tabindexed keyboard focus differently than the browser's own native scroller-focusability fallback this static reproduction falls back to) — not visible in `scroll-area.tsx`'s own source, so not something this fixture's "pin the file's own JSX verbatim" approach would ever reproduce without running real Radix. **Net effect of #387**: this reference pane's own blank ring is unrelated to and unaffected by #387's mikui-web-side fix, so the two panes now diverge on this row — mikui-web paints a visible themed ring, this reference pane still paints none — the opposite of #387's goal of visually matching this pane. Re-verify both sides together on the next screenshot-capture run before treating this as settled. |
| Badge DOM structure/CSS (#580/#598) | `<span class="badge badge-{variant}[ badge-sm]">` — variant color recipes live in this fixture's own `mikui.css` (`crates/web/src/render.rs`'s own doc: application-level, not library-level). Computed-style verified: zero `compare-computed-styles.mjs` mismatches across all 6 variants and all 8 theme/width/focus combinations, including the `line-height: calc(1/.75)` and `border-radius: calc(infinity * 1px)` formulas Tailwind v4's `text-xs`/`rounded-full` utilities actually compile to (not `9999px` — a literal `9999px` and `calc(infinity * 1px)` report as different `getComputedStyle` values despite rendering identically). | `<span data-slot="badge" data-variant="{variant}" class="{cva output}">` (`badge.tsx`). `dark:bg-destructive/60` gives the `destructive` variant a softer fill in dark mode; mirrored on the mikui side via `color-mix(in oklab, var(--destructive) 60%, transparent)`. |
| Switch DOM structure (**structural difference**, #580/#598 — not expected to converge) | `<input type="checkbox" class="switch" role="switch">`, with a `<label>` around it only when the control has its own text. A native checkbox drives the interaction, and a pseudo-element draws the thumb, so `switch (#580/#598)` stays in `NOT_COMPARABLE`; `measured/verify.mjs` compares it instead (#1367). | `<button type="button" role="switch" aria-checked="…" data-state="checked"\|"unchecked" data-slot="switch">` wrapping a `<span data-slot="switch-thumb">` (`switch.tsx`) — Radix's track/thumb split, no native form control involved at all (the hidden form-bubble `<input>` Radix mounts only while `isFormControl` is true unmounts itself once `button.closest('form')` resolves `null`, which it always does here — no `<form>` ancestor). |
| Slider DOM structure (**structural difference**, #580/#598 — not expected to converge) | A `<div class="slider-root w-full" data-slot="slider">` with its control, track, range and thumbs, each thumb holding a visually hidden `<input type="range">`. These are not paired with this page's static markup, so `slider (#580/#598)` is listed in `NOT_COMPARABLE`; `measured/verify.mjs slider` compares them with the reference. | `<span data-slot="slider">` wrapping Track/Range spans plus an absolutely-positioned Thumb wrapper (`slider.tsx`) whose `left: calc({percent}% + {offset}px)` uses Radix's own `getThumbInBoundsOffset` formula: `halfWidth - (halfWidth * percent / 50)` for `direction=1`/ltr, where `halfWidth` is half the thumb's own width (`size-4` = 16px, so `halfWidth = 8`). This fixture's two sliders (`value=60`/`100`, `value=30`/`100` disabled) resolve to `offset = 8 - 9.6 = -1.6px` and `offset = 8 - 4.8 = 3.2px` respectively — see `shadcn.html`'s own comment at the slider row for the full derivation. |
| ToggleGroup DOM structure/CSS (#580/#598) | `<div class="segmented-select[ extraclass]" role="radiogroup"><button class="segmented-select-option" role="radio" aria-checked="…" [disabled]>text</button>…</div>`. Computed-style verified: zero `compare-computed-styles.mjs` mismatches for every item across all 8 combinations, once `crates/web/styles.css`'s `.segmented-select-option` rule was corrected to match real `toggleVariants`' `size="default"` box model (`height: 2.25rem; padding: 0 0.75rem; font-size: 0.875rem; line-height: calc(1.25/.875)` — previously had unwanted vertical padding and an inherited, not explicit, font-size). | `<div data-slot="toggle-group" role="group" data-spacing="0">` wrapping `<button data-slot="toggle-group-item" role="radio" aria-checked="…" data-state="on"\|"off">` (`toggle-group.tsx`). No `data-variant`/`data-size` attributes anywhere: both are plain destructured props with no default value, so when this fixture never passes them they come through as `undefined` and React omits the attribute entirely — confirmed by reading the real Radix dist, not assumed. `role="group"` on the root (not `"radiogroup"`); items get `role="radio"` with **no** `aria-pressed` at all (`ToggleGroupItemImpl`'s own `aria-pressed: void 0` cancels the base `Toggle` primitive's `aria-pressed={pressed}` — confirmed via reading `radix-ui-react-toggle`'s dist). |
| Dropdown/Select/Combobox trigger row (#271, deliberately not compared) | `shadcn_parity::menu_triggers()`: three plain outline buttons ("Dropdown"/"Select an option"/"Search options"), no `parity-*` marker class, no `data-slot`/structural pairing with `shadcn.html` at all. | No counterpart in `shadcn.html` — this row does not exist on the reference pane. A pinned source exists for all three (`select.tsx`/`dropdown-menu.tsx`/`combobox.tsx` are each single registry files at this fixture's pinned commit) and #580 already proved `NodeKind::Custom` + per-backend-renderer + vendored-markup treatment doesn't need a dedicated `NodeKind`, so this is not a "can't be done" row — #580's own CHANGELOG entry deferred this exact component family's full treatment until after #271 (this PR) landed. Not built here; see `menu_triggers()`'s own doc comment. |

Record further intentional differences you notice here as you extend this
fixture — this table, not a follow-up issue, is the source of truth for
"the two sides disagree here on purpose."

## WebGPU canvas pane (#277)

`webgpu.html` renders the *same* `card()`/`buttons()`/`inputs()`/
`scroll_area()`/`badges()`/`toggles()`/`sliders()`/`toggle_groups()`
fixture the other two panes show, through `mikui-graphics`'s
pipeline (`mikui_web::canvas::mount`, ADR 0012's host-owned-GPU path —
the same one `examples/host-embed-wgpu` drives natively) inside a
WebGPU-backed `<canvas>`. It responds to `index.html`'s theme toggle in
real time (its own `postMessage` listener, wired by `canvas_start` itself)
and to the width toggle (a `window` `resize` listener re-reads the
canvas's layout box + `devicePixelRatio` and reconfigures the WebGPU
surface — the HiDPI/resize half of #277's acceptance criteria). Pointer
input (hover, click, wheel-scroll) routes through the same backend-neutral
state machines (`PointerState`, `ScrollState`) the native `InputRouter`
(#176) is itself built from — see `crates/web/src/canvas.rs`'s module docs
for exactly what is and isn't reused, and why.

**Layout + fonts (#374, #381, width/max-width #380).** The shared
`card()`/`buttons()`/`inputs()`/`scroll_area()`/`badges()`/`toggles()`/
`sliders()`/`toggle_groups()` fixture's `parity-*` classes carry
`mikui-layout`-native utility tokens (`flex`, `gap-*`,
`items-center`, `h-48`, and now `w-80`/`max-w-80`/`max-w-96`) alongside the
semantic names `mikui.css` styles the DOM pane with — pixel-matched to that
file's own rules — so the canvas pane's card header/content/footer,
button rows, and `ScrollArea` actually lay out (side-by-side rows, real
gaps, a bounded/clipped scroll box, and now the card/input-row/scroll-area
width constraints #374 explicitly left out of scope) instead of
block-stacking every node full-width top to bottom in raw tree order.
`canvas_start` also registers a real SFNT face, routed through
`mikui_web::canvas::mount`'s `CompositeTextSystem` + `FontId` parameters —
real anti-aliased glyphs instead of the pre-#374 bare `BitmapTextSystem`
default. #374 first wired in the same condensed-display Abel face
`examples/host-embed-wgpu` registers for the native Slug lane; that
cleared the "blocky bitmap glyph, garbled characters" bug, but Abel
didn't match shadcn/ui's own sans-serif typeface shape (the comparison
table above is DOM-vs-shadcn only and doesn't cover the canvas pane, so
this wasn't listed there). #381 resolved that by swapping the canvas-pane
fixture to Lato (Google Fonts, SIL Open Font License 1.1); #568 later
brought `native-showcase` onto the same Lato fixture too
(`examples/host-embed-wgpu` is the one native example still on Abel).
Lato is a non-condensed,
general-purpose sans and a much closer shape match. The issue's suggested
Inter/Geist were ruled out — at the time, `mikui-text`'s narrow SFNT
decoder (ADR 0002's "own the stack") rejected composite `glyf` glyphs
outright, and both faces' default instances render their `i`, `j`, and `·`
(U+00B7, used in this fixture's "3 members · 2 pending invites") as
composite glyphs, confirmed by decoding each one with this exact decoder.
Lato's static build decodes entirely through that decoder for every glyph
this fixture renders (see `crates/text/tests/fixtures/lato/PROVENANCE.md`
and `sfnt_lato.rs`). #660 later added composite-glyph decoding for the
common explicit-offset component shape (not point-matching placement),
which may or may not be the shape Inter's/Geist's own dotted-letter
components use — neither font was re-decoded to check. Inter/Geist
weren't revisited regardless, since Lato's shape match was the deciding
factor either way. `tokens.css`'s `--font-sans` now self-hosts these same
Lato files for the DOM and `shadcn.html` reference panes too (not the
system-font stack originally pinned from shadcn/ui's own registry
source), so all three panes render identical glyphs while other parity
gaps are diagnosed — see `fonts/lato/PROVENANCE.md` for why, and revisit
once those are settled.

**`ScrollArea` scrollbar mis-sizing (#414).** Before #380/#419 landed the
`w-*` width scale above, a flex-column child with no explicit width
stretched to the column's full cross-axis size by default (the same
default `h-48`'s own height axis would hit without an explicit height).
`scroll_area()`'s canvas fixture had no width class, so its box stretched
to the whole canvas instead of the DOM pane's 320px (`width: 20rem`) box,
and the scrollbar track `render_scroll_area` paints landed at the canvas's
far-right edge instead of right after the item rows — confirmed via
`screenshots/webgpu-scroll-area-414-{before,after}.png`. The fixture's own
`w-80` class above (landed with #419, same fix this issue called for)
already resolves it; this issue's own contribution is the scrollbar/
scene-primitive regression tests confirming the track sits at the box's
own right edge, not the canvas's.

**Focused `TextField` border almost invisible in the light theme (#424).**
`WgpuTheme::input(active)`'s focus `stroke` resolved from `tokens.primary`,
which `light_theme()` never overrode — the dark palette's near-white
default against this palette's near-white `surface`/`card_fill`, a likely
WCAG 1.4.11 non-text-contrast failure. `ThemeTokens` gained a dedicated
`input_focus_stroke` token (split off `primary` so the many other, unrelated
`primary` consumers — progress/slider fill, switch "on" state, checkbox
fill, segmented-control active label — stay untouched); `light_theme()`
overrides it to `primary_ring`, the focus-ring color every other
focus-visible resolver in this file already uses. Confirmed via
`screenshots/webgpu-light-input-focus-424-{before,after}.png` (the "Email"
field clicked into focus with `?theme=light`): the before shot shows no
perceptible border change on focus, the after shot shows a clear gray
ring.

**Card not left-aligned with its siblings (#483).** The DOM pane
(`mikui.html`/`shadcn.html`) gets a uniform page margin for every root
element — Card included — for free from `body { padding: 24px }` in each
page's own CSS. The canvas pane has no DOM box to inherit that from: the
`card()`/`buttons()`/`inputs()`/`scroll_area()` fixture used to mount
directly, so `mikui-graphics`'s walker laid every root sibling out flush
against the canvas's own `(0, 0)` origin — consistent with each other, but
missing the whole pane's page margin, not just the Card's (the Card's
strong border/shadow made the missing margin visually obvious there; the
other rows' fainter strokes and inset text made theirs easy to miss by
eye). `canvas_root()` now wraps the fixture in a `flex flex-col p-6` `View`
(`p-6` = 1.5rem = 24px, matching `body`'s own padding) for the canvas path
only — the DOM pane keeps mounting the fixture directly, since it already
has its own CSS inset and `mikui.css` has no `.flex`/`.p-*` selectors for
this wrapper's utility classes to collide with. Confirmed via the
host-side `canvas_walker_lays_out_the_footer_buttons_side_by_side_with_a_
bounded_scroll_area` test (re-pinned to the new, `+24`-shifted coordinates)
and a manual screenshot comparison against `shadcn_reference.png`.

**`ScrollArea.shrink-0` (#374 review round 2).** Real CSS-pixel-matched
spacing on the card/button-row/input-row above the `ScrollArea` means that
column's unshrinkable content (`layout_container`'s doc: a plain `View`/
`Card` child's floor is its own natural height) can exceed a short canvas
on its own. `mikui-layout`'s `ScrollArea` shrink-to-zero floor (#328,
`min-height: auto` for a scroll container) would otherwise squeeze the
explicit-`h-48` `ScrollArea` — the column's only shrinkable child — all the
way to a literal zero-height, unreachable box once that happens, not just
a smaller one. `scroll_area()`'s own `shrink-0` class opts it out of that
floor (same new `mikui-layout`/`mikui-runtime` utility token as Tailwind's
real `shrink-0`), keeping it at its full explicit 192px regardless; the
accepted trade-off is that the page as a whole can overflow a too-short
canvas instead. `shrink-0` also needed a row-axis fix of its own (review
round 3, below) — it kept its #338 min-content floor there until then,
not the natural-width never-shrinks floor `shrink-0` is supposed to mean.

**The *row*-axis half of the `shrink-0` fix (#374 review round 3).**
`shrink-0`'s height-axis floor (above) fell out of the column-layout
`ScrollArea.shrink_to_zero` mechanism almost for free, but the row-axis
floor (`layout_row_children`'s `line_min`, `crates/layout/src/flex.rs`)
still used the #338 min-content floor regardless of `shrink-0` — the
asymmetry review round 3 found and fixed, so `shrink-0` now means "never
shrinks" on whichever axis is actually the flex main axis, matching real
CSS `flex-shrink: 0`.

**The canvas element grows to its content's natural height (#374 review
round 5).** Round 2 fixed the `ScrollArea`'s own collapsed *height*, but
not reachability: at a canvas shorter than the card/button-row/input-row
column's full natural height, that box's content still rendered entirely
below the fold, with nothing able to reach it — unlike the DOM/shadcn
panes, which get ordinary browser page scroll for free once their own
content overflows (verified via a manual screenshot: the DOM pane needs
comparably as much space before reaching its own `.scroll-area` at an
equivalently short window too), a `<canvas>` has no scroll chrome of its
own to fall back on. Rounds 2-4 tried emulating that page scroll *inside*
the canvas (an extra outer `ScrollArea` wrapper, `mikui-graphics`'s nested-
scroll support, depth-aware wheel routing) but kept surfacing new edge
cases — content-height double-counting past a nested `ScrollArea`'s own
clip boundary, and wheel targeting breaking once the outer wrapper shrank
smaller than the inner box. Round 5 abandons that mechanism entirely:
`mikui_web::canvas::CanvasApp::rebuild_and_render` now measures the
mounted tree's real, unclamped content height from the same layout pass
it already runs for painting (`mikui-layout`'s column layout never clips a
child to its own parent's box — only an explicit `ScrollArea` does, so
every rect in `WalkOutput::layouts` already reports its true position
even at a too-short viewport; a `ScrollArea`'s own descendants are
excluded from this measurement, since that box clips and scrolls them
independently) and, if that height exceeds the `<canvas>` element's
current CSS height, writes a taller inline `height` directly onto it —
which overrides only the stylesheet's `height` property, not
`min-height` (that keeps applying as a floor on top of it regardless).
That write is picked up by the same `ResizeObserver` the element already
has (`wire_listeners`), which reconfigures the GPU surface the normal way
— no second "measure at a huge height" layout pass, no new per-frame
hook, and no page-scroll emulation needed at all, since nothing inside
the canvas ever has to overflow it in the first place.
`webgpu.html`'s own `#mikui-canvas` CSS rule pairs a definite
`height: 100vh` with a `min-height: 100vh` of the same value: the
`height` avoids the auto-height loop below on the very first render, and
the `min-height` is what still lets the canvas grow back toward a taller
viewport on a later resize even after this grow-only write has pinned
its `height` below that (the write never shrinks, so with no
`min-height` of its own the canvas would otherwise stay pinned at
whatever height it last grew to, no longer filling a taller viewport).
The loop itself: a `<canvas>` with no definite height at all is a
replaced element whose auto-height derives from its own `width`/`height`
HTML attributes' ratio — the exact attributes `resize()` keeps rewriting
to match whatever height that very algorithm just produced, a
self-referential loop with no connection to the mounted content's real
height (confirmed empirically: it settles on the browser's unrelated
default 300×150 canvas ratio instead, not this fixture's own content).

Growing the canvas to cover the whole page surfaced one more real bug in
the process: `CanvasApp`'s `wheel` listener used to call
`WheelEvent::prevent_default()` on every wheel event unconditionally,
which this design depends on it *not* doing any more — with the canvas
now covering the whole page, that swallowed every wheel event with
nothing left for the browser's own native page scroll to ever fire for,
reintroducing unreachability by another route. `CanvasApp::on_wheel` now
reports whether a `ScrollArea`'s real, clamped offset actually changed,
and the listener calls `prevent_default()` only then — a wheel event
with no `ScrollArea` under the cursor, or one already at its real scroll
limit, falls through to the page, the same way a real nested
`overflow: auto` box lets wheel input chain upward once it's scrolled
all the way. `webgpu-smoke.mjs`'s check 7 (`?testWheelConsumption=1`)
covers this directly.

**The growth has a ceiling (#374 review follow-up).** `rebuild_and_render`'s
content-driven growth had no ceiling of its own, but a GPU surface does —
`wgpu::Limits::max_texture_dimension_2d` (commonly `8192` physical px; a
realistic 300-text-row page comfortably exceeds that at
`devicePixelRatio: 2`). `wgpu::Surface::configure` rejects an oversized
request outright rather than clamping it itself, so content alone could
drive `CanvasApp::resize` into an invalid surface configuration — something
a fixed-viewport-size canvas could never hit before this round. Two new
`mikui-graphics` helpers, `clamped_physical_size` and `growth_target`, fix
this (pure functions with real `cargo test -p mikui-graphics` coverage,
deliberately *not* `crates/web/src/canvas.rs`'s own `#[wasm_bindgen_test]`
pattern — those compile in CI but never actually run there, no
chromedriver): the growth write never asks for more height than the
device can actually render, and `resize` independently clamps physical
dimensions to the same limit no matter what triggered it (including
`mount`'s own initial configure, which had the same latent gap).
**Defined fallback:** content past that ceiling is clipped — never drawn,
but never a `configure` panic either — not independently reachable on
the growth path specifically; real pagination/viewport culling (see the
"Deliberately *not* built here" note already in `rebuild_and_render`'s
own doc comment) is the eventual fix once content regularly gets this
long. (A host CSS box or `min-height` taller than the ceiling, or a
`devicePixelRatio` increase after an earlier grow-only write already
pinned a smaller height, instead hits `resize`'s own clamp on a *valid*
surface — that content is uniformly downscaled to fit the CSS box's
display size, not clipped.)

**The clamp must be uniform across axes, not per-axis (#374 review
follow-up, round 2).** `clamped_physical_size`'s first cut clamped width
and height independently — correct in isolation, but wrong once you
follow where the numbers go next. Every CSS-to-physical conversion past
that point (`scissor_rect_px`, tessellation's device-pixel snap, the
Slug/backdrop adapters) recovers a single `device_pixel_ratio` scalar
from the physical surface size vs. the logical scene viewport, derived
from the *width* axis alone, and reuses that same number for height too.
Clamping only the height axis (the common case here, since growth only
ever changes height) desynced that scalar between axes: a `ScrollArea`'s
content and the scissor rect clipping it would land at different
physical y-coordinates past the point the axes diverged — silently
misclipped or invisible content, not a crash, so nothing short of
checking the actual pixel math would have caught it. Pointer/hit-testing
was never affected (it round-trips through the nominal, unclamped ratio
on both the multiply and divide side) — only the physical-surface
geometry path was. Fixed by scaling both axes down together by the same
factor whenever either would overflow, so the physical/logical ratio
stays identical on both axes and that one recovered scalar is valid
everywhere it's used. The cost of an oversized page is a uniformly
lower-resolution backing store, never skew.

**That recovered scalar still wasn't exact — integer rounding, not
clamping, this time (#374 review follow-up, round 3).** Round 2's fix
made the *pre-rounding* scale identical on both axes, but
`physical_width`/`physical_height` are each rounded to their own
nearest integer independently (a GPU surface needs integer pixel
dimensions), and reconstructing a ratio by dividing one of those rounded
integers back by its own logical dimension doesn't exactly match doing
the same for the other axis. For a 390×6000 CSS page at
`devicePixelRatio: 2` against an `8192` limit: `physical_width` rounds
to `532`, so `532 / 390 ≈ 1.3641` — close to, but not exactly,
`8192 / 6000 ≈ 1.3653`. Reusing the width-derived value for the y-axis
in `scissor_rect_px` (as the single `device_pixel_ratio` always did)
still misplaced a clip at logical y=4500 by about 6 physical px —
the same misclipping-content failure mode as round 2, just from
rounding drift instead of per-axis clamping, not a crash either time.
Fixed by giving `scissor_rect_px` **two** ratios instead of one —
`device_pixel_ratio_x` and `device_pixel_ratio_y`, each computed the
same way the shared scalar always was (`target_dimension /
viewport_dimension`), just per axis rather than reused across axes. This
matches exactly how content is actually drawn: the GPU's own NDC →
viewport transform maps each axis through its own `target_dimension /
viewport_dimension`, so the scissor rect and the content it clips now
share the identical per-axis math instead of one axis reconstructing
the other's. Scoped to `scissor_rect_px` alone — the hard,
content-visibility-affecting clip boundary — not to tessellation's
device-pixel snap or the Slug adapter's baseline snap/dilation, which
stay on the shared scalar: those are sub-pixel cosmetic nudges (at most
~0.5 physical px of snap-grid drift), not a visibility bug, and fixing
them would mean changing `mikui-vector2d-wgpu`'s public API for no
correctness gain.

**Known gaps** include the missing `Backdrop` blur and `Image` primitive
lane (#250). In `webgpu.html`, `#mikui-canvas` uses `touch-action: pinch-zoom`.
The browser handles pinch zoom and the canvas handles one-finger input.
Native one-finger page panning remains limited over the canvas. The wheel
fix in #374 covers mouse wheel input. The [Navigation Menu browser test](verify-navigation-menu.mjs)
checks two-finger zoom over both links and canvas gaps, and one-finger
scrolling within a clipped menu. Real-device mobile testing remains
separate (#180). The DOM and shadcn/ui panes use their own touch handling.

### Browser smoke test

```sh
node examples/shadcn-parity/webgpu-smoke.mjs
```

Same `node:http` + headless-Chrome pattern as `capture.mjs`/
`web-recipe-smoke/check-cascade.mjs` — deliberately *not* `--disable-gpu`
(every other pure-DOM/CSS smoke test in this repo passes that; this one
needs the opposite). Each check below is its own headless Chrome launch,
retried with a larger `--virtual-time-budget` if the page hasn't settled
yet — real WebGPU adapter/device negotiation is cross-process IPC to the
GPU process, and under load (several of these launches back to back) it
can occasionally outrun one budget window with nothing actually wrong:

1. **WebGPU available** (the default on a recent headless Chrome): the
   canvas pane reports `data-smoke="pass"` with a positive canvas
   backing-store size, `data-has-slug-font="true"` (a `FontId` was
   selected), and `data-last-frame-slug-bytes` > 0 (#374 — the stronger of
   the two: the mounted frame's `EmbeddedRenderer::render_into` actually
   allocated GPU buffer bytes for at least one real Slug glyph, not just
   that `mount` was told to use one; asserted via `debug_has_slug_font()`/
   `debug_last_frame_slug_bytes()`, the same test-only-export pattern
   checks 4/5 below use). This doesn't check the resulting *pixels* — a
   WebGPU canvas's pixels aren't reliably readable from outside the page
   (see check 4's own note) — only that a real font got negotiated,
   selected, and actually drew; the exact per-button layout rects and
   glyph-expansion assertions (no leftover bitmap text for real fixture
   content) live in this crate's host-side `canvas_walker_lays_out_the_footer_buttons_side_by_side_with_a_bounded_scroll_area`
   test instead (`cargo test -p shadcn-parity`, no browser needed).
2. **`?simulateUnsupportedWebgpu=1`** (`webgpu.html`'s own deterministic
   override — see its comment on why this is a query param rather than a
   Chrome flag or a CDP init script): the fallback message renders and the
   page reports `data-smoke="unsupported"`.
3. **HiDPI**: the "available" check again at `deviceScaleFactor: 2`,
   confirming the canvas's backing store actually scales with it (1x
   width/height strictly smaller than 2x), not just that the page still
   mounts.
4. **Pointer-input edge cases** (`?testInput=1`): a synthetic tap
   (`pointerdown`+`pointerup`) dispatched with no preceding `pointermove`
   still arms correctly, and a synthetic non-primary-button
   (`button: 2`) press never arms anything — both asserted via
   `debug_is_armed()`, a test-only introspection export (see
   `mikui_web::canvas::CanvasHandle::debug_is_armed`'s doc), since a WebGPU
   canvas's actual pixels aren't a reliable thing to read back from outside
   the page (`toDataURL`/`drawImage`-based copies of this exact pane came
   back blank in manual testing even on a frame that visibly rendered).
5. **The canvas grows to its content's natural height, at this suite's
   *original* short `--window-size=1280,500`** (#374 review round 5):
   asserts the canvas's own backing-store height (read back from the
   `<canvas>` element's `width`/`height` attributes) grows past that
   500px viewport once the mounted fixture's content needs more room —
   `data-smoke="pass"` alone wouldn't catch a canvas that mounted fine but
   stayed pinned to a too-short box. On `main` before this fix the canvas
   pane's own box stayed pinned to the viewport regardless of content;
   rounds 2-4's emulated-page-scroll approach (see above) kept surfacing
   new edge cases instead.
6. **`DOM_DELTA_PAGE` wheel-scroll regression** (`?testWheel=zero` /
   `quarter` / `full`, at `--window-size=1280,690` — taller than check 5's
   window, deliberately: this check is about the `scroll_area()`'s own
   deltaY-to-pixels conversion specifically, which needs that
   `ScrollArea`'s own *origin* comfortably reachable in the visible
   canvas directly, not just "the canvas grew" the way check 5 above is —
   this column's ~424px of unshrinkable content above it places that
   origin at y≈424 regardless of viewport): a zero `deltaY` scrolls
   nothing, and a quarter-page `deltaY` scrolls a proportional quarter —
   not a full page — asserted via `debug_scroll_offset_sum()`, the same
   test-only-export pattern as `debug_is_armed()` above.
   `crates/web/src/canvas.rs` also has `#[wasm_bindgen_test]` unit coverage
   of the pure conversion (`CanvasApp::wheel_delta`) directly; this
   script's version is the one that's actually *run* in this sandbox (no
   chromedriver available here for `wasm-pack test --headless --chrome`)
   and is what caught the original bug when deliberately reintroduced: a
   `f64::signum()`-based "round up to whole pages" conversion scrolled a
   full page on both a zero delta (`signum(0.0) == 1.0`, never `0.0`) and
   a quarter-page delta (`.max(1.0)` rounds every nonzero fraction up to
   one whole page).
7. **Wheel-event ownership** (`?testWheelConsumption=1`, #374 review
   round 5): with the canvas now covering the whole page, its own `wheel`
   listener must not call `preventDefault()` unconditionally — only when
   a `ScrollArea` under the cursor actually consumed the scroll — or the
   browser's own native page scroll (this fixture's only way to reach
   below-the-fold content now) would never fire. Asserts, via
   `EventTarget.dispatchEvent`'s own return value (`false` only if a
   `cancelable` event's `preventDefault()` was called), that a wheel
   event over the card falls through while one over the `ScrollArea` (at
   a fixed offset known to fall inside its box regardless of how tall the
   canvas has grown) is claimed.

**Verified manually, not by this script**: the canvas's `ResizeObserver`
(container-driven resizes with no `window` resize event, e.g. an
`<iframe>` whose `width` attribute a host page toggles — exactly
`index.html`'s own viewport-toggle scenario). Real, confirmed-working
behavior — re-confirmed against this exact iframe-attribute scenario,
twice, end to end: an iframe's `width` shrunk from 1200 to 500 with no
window resize, and the canvas's backing store followed — but its
browser-internal callback timing is gated to real rendering-step
opportunities that `--virtual-time-budget`'s virtualized clock doesn't
reliably drive in headless Chrome: an automated check here flaked (timed
out) in roughly half of repeated local runs even with a 30s budget, which
would just make CI noisy without catching a real regression. Not wired
in; a future CDP-driven (not `--dump-dom`-driven) smoke test could cover
it properly.

### Input text re-measurement (#534, follow-up to item 532)

Item 532 shipped two independent Input text fixes — a horizontal
border-outside-padding inset and a missing CSS half-leading distribution
in `CompositeTextSystem::layout_local` — verified against the real shipped
Lato font, but only in light theme, and without ever touching
glyph-advance/run-width math. Its own top-level report had also flagged a
~2px run-width delta (142px vs 140px) on the Input's fixed
"disabled@example.com" field, left unexplained. #534 re-measures both
gaps with `measure-input-text.mjs` (below) against the pane as it ships on
`main` today (item 532 fully merged):

- **Dark theme**: item 532's own investigation used an absolute luma
  threshold to separate text ink from background, which only works
  against a light background — dark theme's own near-black background
  sits in the same low-luma region the threshold was tuned to call
  "background" in light theme. `measure-input-text.mjs` instead samples
  each screenshot's own interior background pixels directly (a strip
  clear of the rendered text) and classifies ink as "far enough from that
  sample" — correct in either theme by construction. Re-measured this
  way, dark theme shows the *identical* residual item 532's commit
  already named and explained (ink starting ~2px higher than shadcn's own
  DOM reference, matching Lato's own ascent/descent/half-leading split
  rather than a further box-model miss) — not a new or theme-specific
  regression, and the horizontal start column matches shadcn exactly in
  both themes.
- **Run-width delta**: re-measured at **0px** in both themes (both panes
  land on a 142px ink bounding box for "disabled@example.com") — the
  142-vs-140px gap item 532's original report measured is not
  reproducible against the pane as it ships today. A plausible mechanism:
  the box-model/baseline bugs item 532 fixed could themselves have shifted
  where each pane's glyphs landed on the device-pixel grid differently
  before the fix, producing an apparent width difference once each run
  snapped to whole pixels independently — but this wasn't re-derived from
  the pre-532 pane (no longer buildable from the same commit without
  reverting), so it's a hypothesis, not a confirmed root cause.

  A genuine, independently-confirmed gap *was* found while chasing this:
  `SfntFace::kerning` (`crates/text/src/sfnt.rs`) only reads the legacy
  OpenType `kern` table — there is no `GPOS` pair-positioning support
  anywhere in this crate. The shipped Lato fixture carries a real `GPOS`
  table (which a browser's own shaper consults under the default
  `font-kerning: normal`) but no `kern` table at all, so every glyph pair
  kerns to exactly `0` here regardless of what Lato's own `GPOS` data
  says — confirmed for every adjacent pair in "disabled@example.com" by
  `crates/text/tests/sfnt_lato_kerning.rs`, which also pins that
  `CompositeTextSystem`'s laid-out run width for this string is exactly
  the unkerned sum of Lato's `hmtx` advances (143.13px at the field's real
  14px computed font-size) — matching a real browser's own *unkerned*
  `CanvasRenderingContext2D.measureText` for the identical string/font to
  within 0.01px. But measured against the same browser's normal (kerned)
  `measureText`, Lato's real `GPOS` kerning only closes this specific
  string up by **0.22px** — real, but two orders of magnitude too small
  to be the ~2px delta item 532's report measured, and small enough that
  it rounds away entirely once text is rendered to discrete device
  pixels (both panes' ink bounding boxes land on the same 142px either
  way). Missing `GPOS` kerning is accordingly named here as a real,
  independently-confirmed gap in this crate's font-shaping completeness —
  not the explanation for #534's run-width delta, and implementing a full
  OpenType `GPOS` parser is out of this (re-measurement-only) issue's
  scope.

```sh
./build.sh   # once, if pkg/pkg-canvas/dist aren't already built
node examples/shadcn-parity/measure-input-text.mjs
```

### `color-scheme` declaration (#534)

Found during #534's manual dark-theme verification, not in item 532's or
#534's own original scope: `crates/web/styles.css` never declared the CSS
`color-scheme` property anywhere. A page rendering the dark theme (`.dark`
toggled onto `<body>` by `WebApp`, or `mikui.html`'s own matching script —
see `:where(.dark .text-field)`'s doc comment) still got the browser's
default *light* assumption for every bit of native UI chrome this library
doesn't paint itself: text-selection highlight, native scrollbars
(anywhere `scrollbar-color` isn't themed per-element), and native
form-control chrome.

Fixed with two rules:

```css
:where(.dark) {
  color-scheme: dark;
}
:where(html:has(body.dark)) {
  color-scheme: dark;
}
```

The first is keyed off the same `.dark` ancestor class every other
theme-scoped rule in that file already uses — but **review round 1** found
it was incomplete: `WebApp::apply_theme` (`crates/web/src/app.rs`) only
ever toggles `.dark` on `<body>`, never on `<html>` (`<html>` only ever
gets an unrelated `ColorTheme` accent-palette class), and the CSS Color
Adjustment spec resolves the *viewport's own* scrollbar/UA chrome from the
document's root element specifically, not from `<body>` — unlike
`background-color`, `color-scheme` has no body-to-canvas propagation. The
second rule reaches `<html>` from `<body>`'s own class via `:has()`
(already an assumed baseline here — shadcn's own `has-[>svg]:px-3` recipe
compiles to the same selector) without changing where `WebApp` puts the
class. No light-mode counterpart: the browser's own un-annotated default
already *is* light, so there's nothing to correct there.

Verified against a real rendered page, not just the CSS source or a
`getComputedStyle` read — but **review round 1** also found the first
version of this check compared a single pixel between `mikui.html`'s real
light/dark renders, which already differ in page background and text
color for reasons unrelated to `color-scheme`: it could have passed even
if selection were never painted at all. `verify-color-scheme.mjs` now
serves a synthetic fixture with every page color held *fixed* across both
conditions (reading this file's own CSS text from disk, so it exercises
the real shipped rule rather than a hand-copy), toggling only `.dark` on
`<body>` — then selects real text via `window.getSelection()`, screenshots
both conditions, and checks that an unselected reference pixel is
identical across them (proving the background really was held constant)
while the selection-highlight pixel is not (proving `color-scheme`, and
only `color-scheme`, changed the rendering) — alongside confirming
`getComputedStyle` reports `"dark"` on *both* `<html>` and `<body>` in the
dark condition. It also launches without `--hide-scrollbars` and dispatches
a real scroll against a deliberately overflowing page to sample the
viewport scrollbar's own pixels — reported as a soft, non-gating signal
only, since headless Chrome's overlay-scrollbar rendering isn't reliably
screenshot-capturable in this environment (confirmed inconclusive, not
silently skipped).

```sh
./build.sh   # once, if pkg/dist aren't already built
node examples/shadcn-parity/verify-color-scheme.mjs
```

## Deferred

Out of scope for #278's acceptance criteria, filed as follow-up candidates
rather than blocking this PR:

- Automated pixel diffing between `screenshots/` runs (today: self-check
  assertions + manual visual review).
- ~~Wiring `capture.mjs` into CI~~ — done in #411 (the `shadcn-parity-
  browser` job), as a non-gating smoke: it asserts the self-check only,
  never diffs the PNGs it writes against the committed baseline.
- True mobile-width (375px) viewport emulation via the DevTools Protocol,
  instead of headless Chrome's 500px `--window-size` floor.

Out of scope for #353, deferred for the same "ship the load-bearing
minimum" reason, since resolved by #362 (see the comparison table row
above for what shipped and what's still intentionally not reproduced):

- ~~Reproducing Radix's `ScrollArea` scrollbar/thumb markup with real
  `ResizeObserver`-driven sizing~~ — done in #362 with a hand-written
  vanilla-JS sizing routine.
- A live `?focus=` toggle in `index.html` (today: only `mikui.html`/
  `shadcn.html` read it directly; `index.html`'s iframes always load at
  the `?focus=button` default). `capture.mjs` and the host test cover all
  three focus states without it.

Originally deferred from #277, since resolved:

- Canvas `TextField` keyboard editing and `TextEditState` ↔ `AppTree`
  synchronization shipped in #372; selection and clipboard paths also
  exist now. See the [canvas module](../../crates/web/src/canvas.rs).
- The main-tree traversal still composes lower-level pointer/scroll/focus
  primitives, but the canvas confirm-dialog controller uses `InputRouter`
  (#385). `webgpu.html?testConfirmDialog=1` exercises its modal focus and
  gesture ownership; the pane no longer lacks a modal surface.

Out of scope for #277, unrelated to this pane specifically:

- `Primitive::Backdrop`/`Primitive::Image` support in
  `EmbeddedRenderer::render_into` — already tracked by #250.
- ~~Wiring `webgpu-smoke.mjs` into CI~~ — done in #411 (the
  `shadcn-parity-browser` job), as a real gate, same as
  `compare-computed-styles.mjs` above. An earlier revision of that PR made
  this step `continue-on-error` after the script's retry loop kept
  reporting `data-smoke` unset across several CI runs; PR review caught
  that the diagnosis was wrong on two counts — blanket `continue-on-error`
  would have suppressed genuine regressions too, and the "hang" evidence
  itself was invalid: `dumpDomOnce`'s escalating `--virtual-time-budget`
  (10s/20s/30s) is a timer *fast-forward* ("as fast as possible" per
  Chrome's own docs), not a real-time wait, so every retry exhausting in
  ~2 real seconds proved nothing, and `--timeout` (tried next) turned out
  to only ever be a real-time ceiling on initial navigation, never a
  floor that extends waiting for later async JS. The actual fix:
  `dumpDomOnce` now drives the page over a real Chrome DevTools Protocol
  WebSocket connection, polling `data-smoke` against a real wall-clock
  deadline — bypassing Chrome's virtual-time machinery entirely; see that
  function's own doc comment. That, in turn, uncovered a second, unrelated
  bug once the adapter negotiation finally got genuine time to complete:
  `canvasSize()`'s regex was matching `data-content-height`'s value
  instead of the real `height=` attribute about half the time — a
  test-helper bug, not a Rust/rendering one — now fixed in the same
  commit.

~~Out of scope for #406... filed as #411~~ — done. #411's `shadcn-parity-
browser` CI job runs `compare-computed-styles.mjs` as a gate, partitioned
through `known-gaps.mjs`'s allowlist (`compare-lib.mjs`'s
`partitionFindings`) so a real, pre-existing gap this run already knows
about doesn't fail the build, while a *new* mismatch — or a stale allowlist
entry that stops matching anything — does. #411 itself found 34 such
pre-existing gaps; #647 fixed every one of them, so the allowlist is empty
again as of that PR. See "Computed-style diff workflow" above for the exact
exit-code rule.

## Chart

The [pinned container, legend and tooltip API](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/chart.tsx)
informs the [shared builder](../../crates/core/src/components/chart.rs).
[ChartData](../../crates/core/src/headless/chart.rs) pairs ordered categories
with named series. Each series has a unique key, a label, an sRGB color
and one finite value per category. Construction rejects missing values and
duplicate keys. The shared scale includes zero and both signed extrema.

The registry entry wraps Recharts and depends on Card. Mikui uses its
own renderers and shared Card. The [previews](../showcase-common/src/chart.rs)
preserve the six ordered January–June samples in each of these
[pinned recipes](https://github.com/shadcn-ui/ui/tree/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/charts).

| Recipe | DOM and native WGPU |
|---|---|
| `chart-bar-multiple` | Desktop and Mobile share a domain and occupy separate slots per month. |
| `chart-bar-negative` | Visitors uses the first swatch above zero and the second otherwise. March (−207) and May (−209) extend below zero. |
| `chart-line-multiple` | Two monotone curves with markers at the selected month. |
| `chart-area-default` | A natural cubic curve for Desktop with a 40% fill to zero. |

Hover or click a category band or use arrow keys while focused. Home and
End reach the first and last months. The readout stays in the card and
retains the selection. The adjacent `Chart::table` provides the values in
reading order. Curves use sampled segments clipped to the plot. Only the
original data points drive selection, readouts and table rows. In an RTL
scope the horizontal axis keeps the same source order as the plot.

On macOS, set `MIKUI_APPKIT=1` for the owned window. Each visible chart
exposes a named, focusable group with the selected category and series
values. Set accessibility focus or Tab to the group, then use the same
navigation keys. Hover updates the readout without moving focus.

Console shows the same four datasets as sparklines with one exact readout
per series. The selected Visitors value determines its row color. Page
Down through the grouped showcase to reach Chart after Conversation.
Up and Down choose a chart. Left and Right choose a category. Home and
End jump to the endpoints. Console uses these text rows in place of
geometric plots and separate data tables.

Run the grouped [Chrome check](../web-showcase/README.md#chart), or use
the following checks for native and Console.

```sh
cargo run -p components -- chart
cargo run -p components --no-default-features -- chart
cargo build --locked -p console-showcase
python3 crates/console/tests/chart_pty.py target/debug/console-showcase
```

Coverage is partial. Pie and donut, radar, radial, horizontal and stacked
variants, range filtering and custom formatters are outside these recipes.
The fixed sRGB palette, card content, sizing, grid, abbreviated axis labels
(including signed bars), selection band and docked readout differ from the
reference. Theme overrides, icons, floating tooltip indicator variants,
per-bar label placement and animation are unsupported. The opt-in WebGPU
canvas shares the WGPU painter. Its interaction and accessibility paths
and pixel comparisons against Recharts remain unverified.
