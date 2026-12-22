# Parity captures, 2026-12-22

Recorded by the [capture matrix](../../../examples/shadcn-parity/README.md#capture-matrix-1214)
for [issue #1214](https://github.com/mikbry/ui/issues/1214). Six component
families from the pinned reference, the Web renderer and the Graphics renderer.

- [metrics.md](metrics.md): text ink and corner curvature, with the reason
  wherever a value is missing. [metrics.json](metrics.json) has every row.
- [manifest.json](manifest.json): what each image was taken with. Its commit is
  the pull request's, before it was squashed; `cratesTree` identifies the
  library sources.
- Contact sheets (light and dark; reference, Web, Graphics):
  [Card](card.png), [Button](button.png), [Input](input.png),
  [Badge](badge.png), [Scroll Area](scroll.png), [Toggle Group](toggle.png).

The numbers include #1277 (Card radius and shadow) and #1278 (text weight).
They are a record, not a threshold: nothing compares later runs with them.
