# Hover effects

Each image shows one control with the pointer on it: the reference (Base UI,
Nova), the Mik/ui DOM pane and the Mik/ui canvas, left to right.

| Images | Control | What to see |
| --- | --- | --- |
| `accordion-light.png`, `accordion-dark.png` | The first trigger | Its label is underlined. |
| `code-block-light.png`, `code-block-dark.png` | A header's copy button | A small tint of the foreground behind it, and a brighter icon. The reference's tint is round; Mik/ui's is a rounded square. |
| `combobox-light.png`, `combobox-dark.png` | The button that opens the list | The muted fill behind a chevron that stays muted. In dark, the reference's field also has a fill of its own at rest, which Mik/ui does not. |

`examples/shadcn-parity/verify-hover-effects.mjs` compares the values and lists
the differences that remain, each with its cause.
