# Open Alert Dialog: reference and Graphics canvas

In each image the reference is on the left and the Mik/ui WebGPU canvas on the
right, divided by a red bar. Each is the open panel with 16 px around it, in a
window 420 or 700 px wide.

| Files | Dialog | Shows |
|---|---|---|
| `demo-<width>-<theme>.png` | default | line breaks, outline, footer; at 420 px a centred header and stacked buttons, at 700 px a header at the start and buttons in a row |
| `media-<width>-<theme>.png` | with media | the 40 px media box and its 24 px icon |
| `rtl-<width>-<theme>.png` | Arabic, right to left | the mirrored layout |

Known visible differences:

- Arabic, in these pictures only: the reference ones use the machine's Arabic
  font, the canvas ones Amiri, so glyph shapes and line widths differ. All panes
  have since taken the same Noto Sans Arabic files.
- Filled buttons: the reference's transparent 1 px border leaves 30 px of its
  32 px button filled; the canvas fills all 32 px.
