# shadcn/ui Base Nova reference

The comparison viewer embeds `index.html?component=button&theme=light`.
With the parity directory served over HTTP, the same URL can be opened
directly. See [reference.tsx](reference.tsx) for registered pages and previews. The `theme` parameter accepts `light`
and `dark`.
The reference builds locally from the vendored recipes, the npm lockfile, and the shared
theme and Lato font files in the parity directory.

```sh
npm ci --prefix examples/shadcn-parity/viewer-reference
npm run build --prefix examples/shadcn-parity/viewer-reference
python3 -m http.server 8000 --directory examples/shadcn-parity
```

## Upstream sources

The Button, Accordion, Alert and Alert Dialog docs select the **Base UI**
implementation and the **Nova** style. The example sources and language
selector are pinned to shadcn/ui revision `b37b8de86abf8da35698ac8a0249118959330ed6`. The original license
is included. [Button docs at the pinned revision](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/button.mdx)
[Example source](https://github.com/shadcn-ui/ui/tree/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/examples/base)
[Language selector source](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/components/language-selector.tsx)

The vendored `ui/` files come from the published Base Nova registry with
its Nova Tailwind classes expanded into the recipes. The pinned source
stores the primitive wrappers and Nova classes separately. The lockfile
pins Base UI 1.6.0 and the React, icon and compiler versions used to render
the examples. The legacy parity build's `new-york-v4` fixture uses the
earlier Radix implementation. [Published Button recipe](https://ui.shadcn.com/r/styles/base-nova/button.json)
[Base UI registry at the pinned revision](https://github.com/shadcn-ui/ui/tree/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui)
[Nova style at the pinned revision](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/styles/style-nova.css)

## Viewer adaptations

- The embed sets row heights from the shared viewer descriptor. The Size examples stack inside the comparison columns. Go Back stays visible in the Button Group at both comparison widths.
- The standalone icon and round arrow examples have accessible names. The RTL language picker is labeled and starts in Arabic. The RTL Button uses the upstream logical padding mapping.
- Imports resolve locally. The registry's icon placeholders resolve to Lucide as in the Nova preview. The `cn` import uses the parity fixture's clsx and tailwind-merge helper.
- The shared parity theme fixes the same tokens, font and starting cursor across the columns. The Menu and Select popovers use the shared card colors as their neutral popover palette.

## Accordion, Alert and Alert Dialog

These routes show every live example from the pinned documentation.
The comparison reserves the same heading and side space as Button and
aligns the examples at the top of each row. This keeps the accordion
headings in place as their panels open. The RTL scenes share the language
selector. The Accordion Card example uses the Nova Card recipe.
[Accordion docs](https://ui.shadcn.com/docs/components/base/accordion)
[Alert docs](https://ui.shadcn.com/docs/components/base/alert)
[Alert Dialog docs](https://ui.shadcn.com/docs/components/base/alert-dialog)

## Attachment

The six Attachment rows use the pinned Base Rhea components and blue
preview theme. Image thumbnails use local WebP versions of the three
photographs in the upstream examples. The image preview links retain their
upstream destinations. [Attachment docs](https://ui.shadcn.com/docs/components/base/attachment)
[Published Rhea Attachment recipe](https://ui.shadcn.com/r/styles/base-rhea/attachment.json)
[Photograph provenance](../images/attachment/README.md)

## Select and other previews

[Select recipe](https://ui.shadcn.com/r/styles/base-nova/select.json)

The [row inventory](../viewer-examples.json) tracks all pages at the same revision.
Calendar uses react-day-picker, Carousel uses Embla, Chart uses Recharts and
Data Table uses TanStack Table. RTL examples share a DirectionProvider and
a language selector. The Combobox RTL recipe reuses Nova with logical spacing.

Bubble and Code Block use the Rhea recipes where the documentation selects
that style. Code Block uses the local Shiki language modules and GitHub themes.
Its Markdown example replays a recorded answer from the example source with
a local timer. No AI service is contacted. The shared viewer row reserves
space for expansion and keeps the corresponding examples aligned.

The shared Rust icons use the [Lucide](LICENSE-lucide.txt) and [Tabler](LICENSE-tabler.txt) licenses.

## Aspect Ratio

The four [Aspect Ratio examples](https://ui.shadcn.com/docs/components/base/aspect-ratio)
use the pinned source and the [Base Nova recipe](https://ui.shadcn.com/r/styles/base-nova/aspect-ratio.json).
The standalone reference replaces Next Image fill with an absolutely positioned
HTML image. All three renderers read the same local copy of the
[example image](https://avatar.vercel.sh/shadcn1) in `../assets/shadcn1.png`.

## Avatar

The ten [Avatar examples](https://ui.shadcn.com/docs/components/base/avatar)
use the pinned source and [Base Nova recipe](https://ui.shadcn.com/r/styles/base-nova/avatar.json).
The Avatar badge uses logical inline-end placement. The menu trigger is labeled
“Account menu.” All three panes use local copies of the profile pictures in
`../assets/avatar`. The shadcn profile picture was converted from JPEG to PNG.
[shadcn](https://github.com/shadcn.png?size=160),
[evilrabbit](https://github.com/evilrabbit.png?size=160),
[maxleiter](https://github.com/maxleiter.png?size=160),
[pranathip](https://github.com/pranathip.png?size=160).

## Breadcrumb

The [Base UI demos](https://ui.shadcn.com/docs/components/base/breadcrumb)
use the [Nova recipe](https://ui.shadcn.com/r/styles/base-nova/breadcrumb.json).
Standalone anchors preserve the Next.js link destinations. DirectionProvider
supplies the locale to the dropdown. The chevron uses the RTL rotation utility.

## Card

The six [Card examples](https://ui.shadcn.com/docs/components/base/card)
use the pinned source, [Base Nova Card recipe](https://ui.shadcn.com/r/styles/base-nova/card.json),
and existing local event cover shared with Aspect Ratio. The RTL example
uses the shared language selector.

## Checkbox

The eight [Checkbox demos](https://ui.shadcn.com/docs/components/base/checkbox)
use the pinned source and the [Base Nova recipe](https://ui.shadcn.com/r/styles/base-nova/checkbox.json).
The table checkboxes have accessible names that identify the rows they select.

## Code Block

The 25 [Code Block demos](https://ui.shadcn.com/docs/components/base/code-block)
use the pinned source, [Base Rhea Code Block recipe](https://ui.shadcn.com/r/styles/base-rhea/code-block.json),
and the Nova variant for RTL. The vendored Shiki hook and grammars tokenize
locally. The Markdown replay streams the example's recorded answer in the
browser. Code snippets that mention AI SDK calls are displayed as text.

## Command

The six [Command demos](https://ui.shadcn.com/docs/components/base/command)
use the pinned source and [Base Nova recipe](https://ui.shadcn.com/r/styles/base-nova/command.json).
The command dialogs use the published Base Nova Dialog recipe. Filtering
and keyboard navigation use the locked cmdk dependency.

## Calendar

The eleven [Calendar examples](https://ui.shadcn.com/docs/components/base/calendar)
use the [Base Nova recipe](https://ui.shadcn.com/r/styles/base-nova/calendar.json)
with React DayPicker and date-fns pinned to the upstream lockfile. The day button
passes its existing focus ref through to the underlying Button. The Persian
example uses the local browser font stack in the standalone embed.

## Collapsible

The five [Collapsible examples](https://ui.shadcn.com/docs/components/base/collapsible)
use the [Base Nova wrapper](https://ui.shadcn.com/r/styles/base-nova/collapsible.json).
Order details fit the comparison pane. The settings controls have unique label
associations and a named disclosure trigger. The folder chevron follows Base UI's
`data-panel-open` state.

## Date Picker

The eight [Date Picker demos](https://ui.shadcn.com/docs/components/base/date-picker)
use the pinned source and [Base Nova Popover recipe](https://ui.shadcn.com/r/styles/base-nova/popover.json)
with the existing Base Nova Calendar. Natural-language parsing uses the locked
chrono-node dependency in the browser.

## Context Menu

The eleven [Context Menu examples](https://ui.shadcn.com/docs/components/base/context-menu)
use the [Base Nova recipe](https://ui.shadcn.com/r/styles/base-nova/context-menu.json).
Menu rows and labels follow the pinned source. The triggers respond to right click
and touch hold, and the RTL example uses the shared language selector.

## Drawer

The seven [Drawer examples](https://ui.shadcn.com/docs/components/base/drawer)
use the pinned React sources with the [Base Rhea recipe](https://ui.shadcn.com/r/styles/base-rhea/drawer.json).
Imports resolve locally to the Rhea controls and mobile hook. The viewer mounts
the examples in [documentation order](drawer-examples.tsx), selects the blue
theme and provides the Sonner toaster for delivery confirmations. The responsive
profile uses the Rhea Dialog on desktop.

## Dropdown Menu

The thirteen [Dropdown Menu examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/dropdown-menu.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md)
and the existing [Base Nova recipe](https://ui.shadcn.com/r/styles/base-nova/dropdown-menu.json).
The RTL example keeps the upstream English, Arabic, and Hebrew translations.
It uses the shared language selector and a Nova recipe with logical inline
spacing and submenu placement. The avatar trigger has an accessible name and
uses the shared local copy of the shadcn profile image.

## Empty

The seven [Empty examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/empty.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md).
The [Empty](https://ui.shadcn.com/r/styles/base-nova/empty.json) and
[Kbd](https://ui.shadcn.com/r/styles/base-nova/kbd.json) recipes use the
Base Nova styles from the pin. The avatar previews use the shared local copies
of the upstream images. The search field has an accessible name, and the RTL
example keeps the pinned translations and shared language selector.
The viewer centers the previews, keeps the outline preview's responsive
inset, and reserves additional row space for the RTL selector.

The reference language provider accepts the same initial `?lang=he`, `?lang=ar`
and `?lang=en` as the Mik/ui panes. Without an explicit selection it starts
in Arabic. The reference selector remains interactive.

## Field

The thirteen [Field examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/field.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md).
The examples use the [Base Nova Field](https://ui.shadcn.com/r/styles/base-nova/field.json),
[Radio Group](https://ui.shadcn.com/r/styles/base-nova/radio-group.json),
[Slider](https://ui.shadcn.com/r/styles/base-nova/slider.json), and
[Switch](https://ui.shadcn.com/r/styles/base-nova/switch.json) recipes.
The Responsive Layout sample switches orientation using the original container
queries. The RTL sample uses the shared language selector, the pinned English,
Arabic, and Hebrew translations, and logical alignment for descriptions and
selects. Forms preserve browser validation and keep successful submission inside
the preview.

## Hover Card

The four [Hover Card examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/hover-card.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md) and
the [Base Nova Hover Card recipe](https://ui.shadcn.com/r/styles/base-nova/hover-card.json).
Preview and Basic use the same component, as in the pinned documentation.
The viewer centers the triggers in the comparison rows and keeps the original
delays, sides, and alignment. The RTL example uses the shared language selector
with the original English, Arabic, and Hebrew translations.

## Input

The fifteen [Input examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/input.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md) and
the existing [Base Nova Input recipe](https://ui.shadcn.com/r/styles/base-nova/input.json).
The viewer centers the previews, preserves the documented widths and reuses the
shared language selector. The Basic and Inline editors have accessible names.
File uses the native file chooser. Input Form retains browser constraint
validation and keeps successful submissions in the preview.

## Input Group

The fourteen [Input Group examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/input-group.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md) and
the existing [Base Nova Input Group recipe](https://ui.shadcn.com/r/styles/base-nova/input-group.json).
The reference packages the pinned `react-textarea-autosize` and clipboard hook
locally. The connection popover uses its native icon button as the trigger, and
the favorite button exposes its pressed state. The original RTL translations
use the shared language selector and logical inline spacing.

## Input OTP

The ten [Input OTP examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/input-otp.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md).
The recipe expands the pinned Base classes with the pinned Nova style and uses
Lucide's Minus icon. Logical slot borders and corners follow the active
direction. `input-otp` is locked locally at the upstream version `1.4.2` and
provides the real input, selection, pattern matching, and paste behavior. The
RTL example uses the shared language selector and the original translations.
The Form example composes the pinned Card, Field, and Button recipes. Its
352 px intrinsic card extends beyond a 320 px preview pane.

## Item

The eleven [Item examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/item.mdx)
use the pinned React sources under the upstream [MIT license](LICENSE.md).
The reference expands the Base Item recipe with the Nova utilities and uses
logical text alignment for the English, Arabic, and Hebrew previews. Base UI's
render prop produces real anchors with the original fragment and new-tab
targets. The dropdown uses the shared Base Nova menu.

The examples use the existing local GitHub avatars. Native images load the
original header photos and music artwork from `assets/item/`, shared with the
Mik/ui examples. The [Unsplash](https://unsplash.com/license) photos use lossless
WebP encoding.

- `v0-1.5-sm.webp` is the [Valeria Reverdo photo](https://images.unsplash.com/photo-1650804068570-7fb2e3dbf888).
- `v0-1.5-lg.webp` is the [Michael Oeser photo](https://images.unsplash.com/photo-1610280777472-54133d004c8c).
- `v0-2.0-mini.webp` is the [Cherry Laithang photo](https://images.unsplash.com/photo-1602146057681-08560aee8cde).
- The three covers are the original Vercel avatar responses for [Midnight City Lights](https://avatar.vercel.sh/Midnight%20City%20Lights), [Coffee Shop Conversations](https://avatar.vercel.sh/Coffee%20Shop%20Conversations), and [Digital Rain](https://avatar.vercel.sh/Digital%20Rain).

## Kbd

The six [Kbd examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/kbd.mdx)
use the pinned Base Nova recipes under the upstream [MIT license](LICENSE.md).
The examples use actual `kbd` elements and the existing Button, Button Group,
and Input Group. Save and Print use the pinned Base UI Tooltip with the Nova
style. The RTL example uses the shared language selector.

## Label

The three [Label examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/label.mdx)
pair the existing Base Nova Label and Checkbox using native label associations.
Label in Field reuses the checkout form shown on the Field page. The RTL example
uses the original translations and shared language selector.

## Marker

The eight [Marker examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/marker.mdx)
use the pinned Base Rhea recipe and blue preview palette under the upstream
[MIT license](LICENSE.md). The reference uses the existing Rhea Spinner and
the pinned `shimmer` utility with its reduced-motion behavior. The link keeps
its original fragment. The Revert button shows the original local Sonner toast.

## Menubar

The six [Menubar examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/menubar.mdx)
use the pinned Base Nova sources under the upstream [MIT license](LICENSE.md).
The reference reuses the Nova Dropdown Menu recipe with logical inline spacing
and submenu placement, and resolves the registry's checkmark placeholders to
Lucide icons. The RTL example uses the original translations and shared
language selector. The fixed checked and selected values and the stateful radio
groups follow the pinned React examples.

## Message

The six [Message examples](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/message.mdx)
use the pinned Base Rhea recipe and blue preview palette under the upstream
[MIT license](LICENSE.md). The shared Avatar recipe matches both Nova and Rhea.
The original repository avatars `02.png`, `03.png`, and `10.png` are served
locally from `assets/avatars/`. The Attachment example reuses the Workspace
image from the Attachment page. The footer and download controls retain the
pinned accessible names and titles. Their examples supply no action handlers.

## Message Scroller

The reference includes all eleven examples from the pinned
[Message Scroller documentation](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/content/docs/components/base/message-scroller.mdx).
The reference uses the Base Rhea recipe and blue preview palette. The
[Message Scroller](https://github.com/shadcn-ui/ui/tree/b37b8de86abf8da35698ac8a0249118959330ed6/packages/react/src/message-scroller)
and [render helper](https://github.com/shadcn-ui/ui/tree/b37b8de86abf8da35698ac8a0249118959330ed6/packages/react/src/use-render)
sources are vendored at the same revision under the upstream [MIT license](LICENSE.md).
Preview, Keeping Context Visible, Following the Live Edge, and Animating New
Messages use the pinned AI SDK React hook and
[local scripted transport](https://github.com/shadcn-ui/ui/tree/b37b8de86abf8da35698ac8a0249118959330ed6/packages/helpers/src).
Each reply waits 1,000 ms, then streams one word plus its trailing whitespace
per chunk. The chunk interval is 35 ms for Keeping Context Visible, 15 ms for
Animating New Messages, and 20 ms for the other two. The transport runs in the
browser without network requests. The composer uses the pinned Base Input Group
with Rhea utilities. Following the Live Edge enables `autoScroll` and resumes
following when the reader selects Scroll to end. The original import aliases
resolve to local copies of the recipes and chat import bridge.
Keeping Context Visible uses the pinned Base Rhea Slider. It starts with one
exchange and reset restores that exchange and the 64 px peek. Animating New
Messages uses the pinned Base Rhea Select and seven upstream Motion presets.
The selected preset stays in place after reset. User messages honor the
browser's reduced-motion preference.
Anchoring Turns uses the Base Empty, Toggle Group and Toggle templates
with their [pinned Rhea utilities](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/styles/style-rhea.css).
The animated row uses the same pinned
Motion preset as Scrollable. Reset clears the transcript and preserves the
selected role. The Group Chat join marker anchors the turn using the pinned
Marker recipe. The reply preserves the marker's position, and reset restores
the initial three messages at the top of the transcript.
The chat builder supplies the pinned static transcripts locally. Opening Saved
Threads uses the pinned Rhea Tabs and scroll commands. The frame passes
`?dir=rtl` to Base UI's direction provider for keyboard navigation. The last
anchor reaches the end of the available scroll range at 320 px and 840 px.
Loading Earlier Messages uses the pinned Marker and Tooltip recipes and the
viewer's Sonner host. The pinned reset remounts the viewport inside the existing
provider, restoring the five-message slice at the top. The Scrollable example
reuses the Rhea wrappers in the upstream animated row and uses the pinned
Motion release for entry animation and reduced-motion behavior.
The upstream outline trigger sits outside its card and clips at a 320 px pane
width. At that width the Scrollable footer can keep its middle-position copy
after the viewport reaches the bottom. Both examples work at desktop width.

## Native Select

The five examples and [Base Native Select template](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui/native-select.tsx)
use the upstream [MIT license](LICENSE.md). The reference uses the pinned
Base Nova utilities and Lucide chevron. Both directions share logical padding
and chevron positioning. The RTL frame passes the selected language's
direction to the native control and its wrapper, matching the documentation
preview. The browser handles the popup, including option groups and native
keyboard navigation.

## Navigation Menu

The two examples use the pinned [Base Navigation Menu template](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui/navigation-menu.tsx)
and Nova utilities under the upstream [MIT license](LICENSE.md). Both directions
share the template with logical spacing and the pinned Base UI portal, focus,
and positioning behavior. The Components trigger appears at 768px. The
standalone frame uses ordinary anchors for Next.js links, preserving the
upstream destinations without fetching pages in advance. The fixture serves
the examples and their menu interactions locally.

## Pagination

The four examples use the pinned [Base Pagination template](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui/pagination.tsx)
and Nova utilities under the upstream [MIT license](LICENSE.md). The reference
shares the logical Button recipe, including mirrored chevrons in Arabic and
Hebrew. The Previous and Next labels appear at 640px. The Icons Only example
uses the Base Field and Select recipes and retains the authored default of 25.
The links retain their same-page destinations and the authored current page.

## Popover

The five examples share the existing pinned [Base Popover template](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui/popover.tsx)
and Nova utilities under the upstream [MIT license](LICENSE.md). Demo and
Form use distinct editor IDs so their labels remain associated during
overlapping close and open transitions. The controls retain the original
default values, and reopening an unmounted panel restores those defaults.
At 320px the Demo panel's authored 320px width clips its trailing 5px.
Its inputs stay visible. Base UI places the RTL example's horizontal
popovers below their triggers when the pane is too narrow for side placement.

## Progress

The four examples use the pinned [Base Progress template](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui/progress.tsx)
and Nova utilities under the upstream [MIT license](LICENSE.md). Both
directions share the template with a logical margin on the value. The
Preview retains its one-time 500 ms update from 13% to 66%. The viewer passes
Controlled's scalar through a one-entry array so the pinned Base Slider
renders one interactive thumb. The [original example](upstream/progress-controlled.tsx)
is included for comparison. The language selector switches the RTL example
between Arabic, Hebrew and English, with Arabic numerals in Arabic.

## Questionnaire

The fourteen examples use the pinned [Base Questionnaire template](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui/questionnaire.tsx)
and Nova utilities. The [unstyled React implementation](https://github.com/shadcn-ui/ui/tree/b37b8de86abf8da35698ac8a0249118959330ed6/packages/react/src/questionnaire)
is vendored at the same revision under the upstream [MIT license](LICENSE.md).
The examples use the real form, controlled state and navigation, plus the
existing Zod validation and Sonner toast dependencies. Their source changes
are local import paths. The shared viewer rows reserve the documented
minimum preview height plus room for the headings.

## Radio Group

The seven examples reuse the pinned [Base Radio Group template](https://github.com/shadcn-ui/ui/blob/b37b8de86abf8da35698ac8a0249118959330ed6/apps/v4/registry/bases/base/ui/radio-group.tsx)
and Nova utilities under the upstream [MIT license](LICENSE.md).
The examples use the original Field, Fieldset and Label compositions,
including the checked, disabled and invalid states. Both directions use
the same radio recipe with its centered indicator. The language selector
passes the selected direction to Base UI for keyboard navigation.

## Resizable

The four Resizable rows use the Base registry wrapper from the pinned
revision with the Nova handle classes expanded from its `style-nova.css`,
and the examples from that revision. `react-resizable-panels` is pinned to
4.5.8, the version in the upstream lockfile. The viewer resolves imports
locally and removes the RTL registry path. [Resizable docs](https://ui.shadcn.com/docs/components/base/resizable)

The RTL row imports the `-rtl` wrapper, the same file with the class rules of
the pinned `packages/registry/src/transformers/transform-rtl.ts` applied.

## Scroll Area

The three rows use the Base registry wrapper with the Nova scrollbar classes
expanded, and the pinned examples. The horizontal gallery uses `img` in
place of `next/image`, with [local copies](../images/scroll-area/README.md)
of its photographs. [Scroll Area docs](https://ui.shadcn.com/docs/components/base/scroll-area)

The RTL row imports the `-rtl` wrapper, the same file with the class rules of
the pinned `packages/registry/src/transformers/transform-rtl.ts` applied.

## Select

The seven rows use the Base Nova Select recipe with the pinned examples.
Imports resolve locally, including the RTL registry path. These rows replace
the earlier single Select preview. [Select docs](https://ui.shadcn.com/docs/components/base/select)

## Separator

The five rows use the Base Nova Separator recipe with the pinned examples.
[Separator docs](https://ui.shadcn.com/docs/components/base/separator)

## Sheet

The four rows use the Base registry wrapper with the Nova classes expanded
and the pinned examples. The close icon placeholder resolves to Lucide.
[Sheet docs](https://ui.shadcn.com/docs/components/base/sheet)

The RTL row imports the `-rtl` wrapper, the same file with the class rules of
the pinned `packages/registry/src/transformers/transform-rtl.ts` applied.

## Sidebar

The row uses the Base registry wrapper with the Nova classes expanded and the
pinned block. The trigger icon placeholder resolves to Lucide, the avatar uses
the local copy, and the existing mobile hook keeps the upstream breakpoint.
`reference.css` adds the neutral Sidebar tokens from the pinned
`apps/v4/registry/themes.ts` and their theme mapping from `app/globals.css`.
[Sidebar docs](https://ui.shadcn.com/docs/components/base/sidebar)

## Skeleton

The seven rows use the Base registry wrapper with the Nova classes expanded and
the pinned examples.
[Skeleton docs](https://ui.shadcn.com/docs/components/base/skeleton)

## Slider

The seven rows use the Base registry wrapper with the Nova classes expanded and
the pinned examples.
[Slider docs](https://ui.shadcn.com/docs/components/base/slider)

## Switch

The seven rows use the Base registry wrapper with the Nova classes expanded and
the pinned examples.
[Switch docs](https://ui.shadcn.com/docs/components/base/switch)

The RTL row imports the `-rtl` wrapper, the same file with the class rules of
the pinned `packages/registry/src/transformers/transform-rtl.ts` applied.

## Table

The four rows use the Base Nova Table recipe with the pinned examples. Imports
resolve locally, and Actions uses the shared Button and Dropdown Menu recipes.
[Table docs](https://ui.shadcn.com/docs/components/base/table)
[Table recipe](https://ui.shadcn.com/r/styles/base-nova/table.json)

The RTL row imports `ui/table-rtl`, the same file with the class rules of
the pinned `packages/registry/src/transformers/transform-rtl.ts` applied.

## Tabs

The six rows use the Base registry wrapper with the Nova classes expanded and
the pinned examples. The icons resolve to Lucide, as in the pinned examples.
[Tabs docs](https://ui.shadcn.com/docs/components/base/tabs)

The RTL row imports `tabs-rtl.tsx`, the same file with the class rules of the
pinned `transform-rtl.ts` applied, and the Card wrapper as it is.

## Spinner

The eight rows use the Base registry wrappers with the Nova classes expanded and
the pinned examples. The Customization example defines its own glyph.
[Spinner docs](https://ui.shadcn.com/docs/components/base/spinner)
