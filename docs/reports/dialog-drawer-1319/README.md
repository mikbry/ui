# Dialog and Drawer beside the reference (#1319)

Each picture shows one open example: **reference | DOM | canvas**, with a pink
line between them. Names are `<component>-<example>-<theme>-<window width>.png`;
the examples are numbered in the order the pages show them. The window is 820 px
high. Pictures 448 px wide are scaled to 0.6, pictures 800 px wide to 0.5.

`verify-dialog-parity.mjs` and `verify-drawer-parity.mjs` in
`examples/shadcn-parity/` compare the geometry, the text lines and the paint.
Both list what still differs, and fail when an entry stops differing.

## Remaining differences

| Where | Difference | Cause |
|---|---|---|
| Input fields in both components | Inputs, and labels on the canvas, have other heights, fills and corners. Panels and footers that follow them differ by the same amount, in the DOM Dialog only in the "Share" example (Drawer "Edit Profile": the DOM panel is 16 px shorter on the bottom edge and 8 px shorter when centered; the canvas panel is 8.5 px taller when centered). | Input fields are not part of this change. |
| Drawer delivery times | The panel is up to 8 px shorter and its buttons sit up to 8 px off; the first button is 32 px high, not 34. | Radio Cards are 1 px lower each. The reference's example sets its first button's height itself. |
| Drawer delivery times | The DOM shows the "Fastest" badge as plain text. | The badge of Radio Cards has no style in the DOM stylesheet. |
| Drawer snap points | The reference's panel runs past the window, so its footer is out of sight; ours ends in the window and shows it. From 640 px its placeholder is 320 px high, ours up to 20 px more. | The panel is as high as the visible part, which was equal before and is kept. |
| Drawer snap points | At the compact stop the reference's backdrop is half as strong. | The reference fades its backdrop with the snap position; ours has one backdrop. Not compared by the check. |
| Drawer shadows on the canvas | Fainter than CSS's beside a side or centered panel. | The canvas mixes a shadow's soft tail in linear light. |
| Dialog, Arabic example | The reference's panel sits mostly outside the window at 448 px; ours is centered. | The reference centers it with a physical offset, which its right-to-left container turns around. |
| Dialog, Arabic example on the canvas | Some lines start or end a little elsewhere. | A browser takes spaces and punctuation from the Latin font. |
| Dialog close button on the canvas | Hover and focus colors at its edge. | No transparent border around the fill; the focus ring is mixed in linear light. |

A bottom panel's shadow is compared as computed style only: there is no page
beside it to measure it against.

In the DOM renderer the padding and gaps of the panel, header, body and footer
come from the recipe. The border, shadows, ring, font sizes and line heights,
the handle's offset, the placeholder's height and the close button's inset are
written in `styles.css`.
