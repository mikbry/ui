# shadcn/ui parity coverage (#590)

Oracle: shadcn-ui shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 (examples/shadcn-parity/oracle/web-report.json (captured by compare-computed-styles.mjs --export))

`web` aggregates every {theme, width, focus} combination `compare-computed-styles.mjs` captures into one cell per row (see "per-case detail" below for
the exact combo/property a FAIL or GAP came from); `wgpu-light`/`wgpu-dark`
are `conformance_snapshot`'s own per-theme checks (idle, disabled, invalid,
and focused colors, plus font size — this fixture exercises no hover:/active:
classes; see mikui-wgpu's own conformance_known_gaps.rs for those).

| component / state | web | wgpu-light | wgpu-dark | console |
|---|---|---|---|---|
| card | GAP | GAP | GAP | N/A |
| card-header | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| card-title | PASS | PASS | PASS | N/A |
| card-description | GAP | PASS | PASS | N/A |
| card-content | PASS | PASS | PASS | N/A |
| card-footer | PASS | UNSUPPORTED | UNSUPPORTED | N/A |
| card-footer-cancel (button, outline) | GAP | GAP | GAP | N/A |
| card-footer-invite (button, default) | GAP | PASS | PASS | N/A |
| button-default | GAP | PASS | PASS | N/A |
| button-outline | GAP | GAP | GAP | N/A |
| button-disabled | GAP | PARTIAL | PARTIAL | N/A |
| button-focus-target | GAP | PARTIAL | PARTIAL | N/A |
| input-default | GAP | PARTIAL | GAP | N/A |
| input-disabled | GAP | PARTIAL | PARTIAL | N/A |
| input-invalid | GAP | PARTIAL | GAP | N/A |
| input-focus-target | GAP | PARTIAL | GAP | N/A |
| scroll-area | PASS | UNSUPPORTED | UNSUPPORTED | N/A |
| scroll-item (representative) | PASS | UNSUPPORTED | UNSUPPORTED | N/A |

N/A (console): mikui-console renders glyphs to a terminal grid, with no DOM/CSS or GPU scene to extract structured layout/theme data from comparable to a browser oracle; tracked as not-yet-covered, not silently omitted.

## per-case detail: web backend (mikui-web DOM)

```
shadcn-ui shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 (examples/shadcn-parity/oracle/web-report.json (captured by compare-computed-styles.mjs --export))
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ light-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ light-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ light-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ light-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ light-desktop-button: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ light-desktop-button: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ light-desktop-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ light-desktop-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ light-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ light-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ light-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ light-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ light-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ light-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ light-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ light-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ light-desktop-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ light-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ light-desktop-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ light-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ light-desktop-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ light-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ light-desktop-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ light-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ light-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ light-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ light-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ light-desktop-input: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ light-desktop-input: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ light-desktop-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ light-desktop-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ light-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ light-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ light-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ light-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ light-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ light-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ light-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ light-desktop-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ light-desktop-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ light-desktop-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ light-desktop-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ light-desktop-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ light-desktop-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ light-desktop-input: mikui "oklab(0.708 0 0 / 0.5) 0px 0px 0px 3px" vs shadcn "oklab(0.708 0 0 / 0.5) 0px 0px 0px 3px, rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ light-desktop-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ dark-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ dark-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ dark-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ dark-desktop-button: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ dark-desktop-button: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ dark-desktop-button: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ dark-desktop-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ dark-desktop-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ dark-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ dark-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ dark-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ dark-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ dark-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ dark-desktop-button: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ dark-desktop-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ dark-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ dark-desktop-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ dark-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ dark-desktop-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ dark-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ dark-desktop-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ dark-desktop-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ dark-desktop-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ dark-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ dark-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ dark-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ dark-desktop-input: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ dark-desktop-input: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ dark-desktop-input: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ dark-desktop-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ dark-desktop-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ dark-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ dark-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ dark-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ dark-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ dark-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ dark-desktop-input: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ dark-desktop-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ dark-desktop-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ dark-desktop-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ dark-desktop-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ dark-desktop-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ dark-desktop-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ dark-desktop-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ dark-desktop-input: mikui "oklab(0.556 0 0 / 0.5) 0px 0px 0px 3px" vs shadcn "oklab(0.556 0 0 / 0.5) 0px 0px 0px 3px, rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ dark-desktop-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ light-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ light-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ light-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ light-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ light-narrow-button: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ light-narrow-button: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ light-narrow-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ light-narrow-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ light-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ light-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ light-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ light-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ light-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ light-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ light-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ light-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ light-narrow-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ light-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ light-narrow-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ light-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ light-narrow-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ light-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ light-narrow-button: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ light-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ light-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ light-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ light-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ light-narrow-input: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ light-narrow-input: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ light-narrow-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ light-narrow-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ light-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ light-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ light-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ light-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ light-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ light-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ light-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ light-narrow-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ light-narrow-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ light-narrow-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ light-narrow-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ light-narrow-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ light-narrow-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ light-narrow-input: mikui "oklab(0.708 0 0 / 0.5) 0px 0px 0px 3px" vs shadcn "oklab(0.708 0 0 / 0.5) 0px 0px 0px 3px, rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ light-narrow-input: mikui "oklch(1 0 0)" vs shadcn "rgba(0, 0, 0, 0)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ dark-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ dark-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ dark-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ dark-narrow-button: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ dark-narrow-button: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ dark-narrow-button: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ dark-narrow-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ dark-narrow-button: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ dark-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ dark-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ dark-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ dark-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ dark-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ dark-narrow-button: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ dark-narrow-button: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ dark-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ dark-narrow-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ dark-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ dark-narrow-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ dark-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ dark-narrow-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ dark-narrow-button: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ dark-narrow-button: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius — @ dark-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderTopRightRadius — @ dark-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomRightRadius — @ dark-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/borderBottomLeftRadius — @ dark-narrow-input: mikui "10px" vs shadcn "14px"
  FAIL  card/height — @ dark-narrow-input: mikui "198px" vs shadcn "197px"
  PASS  card/borderTopWidth
  PASS  card/borderRightWidth
  PASS  card/borderBottomWidth
  PASS  card/borderLeftWidth
  PASS  card/borderTopColor
  PASS  card/borderRightColor
  PASS  card/borderBottomColor
  PASS  card/borderLeftColor
  PASS  card/boxShadow
  PASS  card/backgroundColor
  PASS  card/color
  PASS  card-header/fontSize
  PASS  card-header/lineHeight
  PASS  card-header/paddingTop
  PASS  card-header/paddingRight
  PASS  card-header/paddingBottom
  PASS  card-header/paddingLeft
  PASS  card-header/borderTopLeftRadius
  PASS  card-header/borderTopRightRadius
  PASS  card-header/borderBottomRightRadius
  PASS  card-header/borderBottomLeftRadius
  FAIL  card-header/height — @ dark-narrow-input: mikui "43px" vs shadcn "42px"
  PASS  card-header/borderTopWidth
  PASS  card-header/borderRightWidth
  PASS  card-header/borderBottomWidth
  PASS  card-header/borderLeftWidth
  PASS  card-header/boxShadow
  PASS  card-header/backgroundColor
  PASS  card-header/color
  PASS  card-title/fontSize
  PASS  card-title/lineHeight
  PASS  card-title/paddingTop
  PASS  card-title/paddingRight
  PASS  card-title/paddingBottom
  PASS  card-title/paddingLeft
  PASS  card-title/borderTopLeftRadius
  PASS  card-title/borderTopRightRadius
  PASS  card-title/borderBottomRightRadius
  PASS  card-title/borderBottomLeftRadius
  PASS  card-title/height
  PASS  card-title/borderTopWidth
  PASS  card-title/borderRightWidth
  PASS  card-title/borderBottomWidth
  PASS  card-title/borderLeftWidth
  PASS  card-title/boxShadow
  PASS  card-title/backgroundColor
  PASS  card-title/color
  PASS  card-description/fontSize
  FAIL  card-description/lineHeight — @ dark-narrow-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height — @ dark-narrow-input: mikui "21px" vs shadcn "20px"
  PASS  card-description/borderTopWidth
  PASS  card-description/borderRightWidth
  PASS  card-description/borderBottomWidth
  PASS  card-description/borderLeftWidth
  PASS  card-description/boxShadow
  PASS  card-description/backgroundColor
  PASS  card-description/color
  PASS  card-content/fontSize
  PASS  card-content/lineHeight
  PASS  card-content/paddingTop
  PASS  card-content/paddingRight
  PASS  card-content/paddingBottom
  PASS  card-content/paddingLeft
  PASS  card-content/borderTopLeftRadius
  PASS  card-content/borderTopRightRadius
  PASS  card-content/borderBottomRightRadius
  PASS  card-content/borderBottomLeftRadius
  PASS  card-content/height
  PASS  card-content/borderTopWidth
  PASS  card-content/borderRightWidth
  PASS  card-content/borderBottomWidth
  PASS  card-content/borderLeftWidth
  PASS  card-content/boxShadow
  PASS  card-content/backgroundColor
  PASS  card-content/color
  PASS  card-footer/fontSize
  PASS  card-footer/lineHeight
  PASS  card-footer/paddingTop
  PASS  card-footer/paddingRight
  PASS  card-footer/paddingBottom
  PASS  card-footer/paddingLeft
  PASS  card-footer/borderTopLeftRadius
  PASS  card-footer/borderTopRightRadius
  PASS  card-footer/borderBottomRightRadius
  PASS  card-footer/borderBottomLeftRadius
  PASS  card-footer/height
  PASS  card-footer/borderTopWidth
  PASS  card-footer/borderRightWidth
  PASS  card-footer/borderBottomWidth
  PASS  card-footer/borderLeftWidth
  PASS  card-footer/boxShadow
  PASS  card-footer/backgroundColor
  PASS  card-footer/color
  PASS  card-footer-cancel (button, outline)/fontSize
  FAIL  card-footer-cancel (button, outline)/lineHeight — @ dark-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-cancel (button, outline)/paddingTop — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-cancel (button, outline)/paddingLeft
  PASS  card-footer-cancel (button, outline)/borderTopLeftRadius
  PASS  card-footer-cancel (button, outline)/borderTopRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomRightRadius
  PASS  card-footer-cancel (button, outline)/borderBottomLeftRadius
  PASS  card-footer-cancel (button, outline)/height
  PASS  card-footer-cancel (button, outline)/borderTopWidth
  PASS  card-footer-cancel (button, outline)/borderRightWidth
  PASS  card-footer-cancel (button, outline)/borderBottomWidth
  PASS  card-footer-cancel (button, outline)/borderLeftWidth
  PASS  card-footer-cancel (button, outline)/borderTopColor
  PASS  card-footer-cancel (button, outline)/borderRightColor
  PASS  card-footer-cancel (button, outline)/borderBottomColor
  PASS  card-footer-cancel (button, outline)/borderLeftColor
  PASS  card-footer-cancel (button, outline)/boxShadow
  PASS  card-footer-cancel (button, outline)/backgroundColor
  PASS  card-footer-cancel (button, outline)/color
  PASS  card-footer-invite (button, default)/fontSize
  FAIL  card-footer-invite (button, default)/lineHeight — @ dark-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  card-footer-invite (button, default)/paddingTop — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  card-footer-invite (button, default)/paddingLeft
  PASS  card-footer-invite (button, default)/borderTopLeftRadius
  PASS  card-footer-invite (button, default)/borderTopRightRadius
  PASS  card-footer-invite (button, default)/borderBottomRightRadius
  PASS  card-footer-invite (button, default)/borderBottomLeftRadius
  PASS  card-footer-invite (button, default)/height
  PASS  card-footer-invite (button, default)/borderTopWidth
  PASS  card-footer-invite (button, default)/borderRightWidth
  PASS  card-footer-invite (button, default)/borderBottomWidth
  PASS  card-footer-invite (button, default)/borderLeftWidth
  PASS  card-footer-invite (button, default)/boxShadow
  PASS  card-footer-invite (button, default)/backgroundColor
  PASS  card-footer-invite (button, default)/color
  PASS  button-default/fontSize
  FAIL  button-default/lineHeight — @ dark-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-default/paddingTop — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-default/paddingLeft
  PASS  button-default/borderTopLeftRadius
  PASS  button-default/borderTopRightRadius
  PASS  button-default/borderBottomRightRadius
  PASS  button-default/borderBottomLeftRadius
  PASS  button-default/height
  PASS  button-default/borderTopWidth
  PASS  button-default/borderRightWidth
  PASS  button-default/borderBottomWidth
  PASS  button-default/borderLeftWidth
  PASS  button-default/boxShadow
  PASS  button-default/backgroundColor
  PASS  button-default/color
  PASS  button-outline/fontSize
  FAIL  button-outline/lineHeight — @ dark-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-outline/paddingTop — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-outline/paddingLeft
  PASS  button-outline/borderTopLeftRadius
  PASS  button-outline/borderTopRightRadius
  PASS  button-outline/borderBottomRightRadius
  PASS  button-outline/borderBottomLeftRadius
  PASS  button-outline/height
  PASS  button-outline/borderTopWidth
  PASS  button-outline/borderRightWidth
  PASS  button-outline/borderBottomWidth
  PASS  button-outline/borderLeftWidth
  PASS  button-outline/borderTopColor
  PASS  button-outline/borderRightColor
  PASS  button-outline/borderBottomColor
  PASS  button-outline/borderLeftColor
  PASS  button-outline/boxShadow
  PASS  button-outline/backgroundColor
  PASS  button-outline/color
  PASS  button-disabled/fontSize
  FAIL  button-disabled/lineHeight — @ dark-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-disabled/paddingTop — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-disabled/paddingLeft
  PASS  button-disabled/borderTopLeftRadius
  PASS  button-disabled/borderTopRightRadius
  PASS  button-disabled/borderBottomRightRadius
  PASS  button-disabled/borderBottomLeftRadius
  PASS  button-disabled/height
  PASS  button-disabled/borderTopWidth
  PASS  button-disabled/borderRightWidth
  PASS  button-disabled/borderBottomWidth
  PASS  button-disabled/borderLeftWidth
  PASS  button-disabled/boxShadow
  PASS  button-disabled/backgroundColor
  PASS  button-disabled/color
  PASS  button-focus-target/fontSize
  FAIL  button-focus-target/lineHeight — @ dark-narrow-input: mikui "normal" vs shadcn "20px"
  FAIL  button-focus-target/paddingTop — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom — @ dark-narrow-input: mikui "0px" vs shadcn "8px"
  PASS  button-focus-target/paddingLeft
  PASS  button-focus-target/borderTopLeftRadius
  PASS  button-focus-target/borderTopRightRadius
  PASS  button-focus-target/borderBottomRightRadius
  PASS  button-focus-target/borderBottomLeftRadius
  PASS  button-focus-target/height
  PASS  button-focus-target/borderTopWidth
  PASS  button-focus-target/borderRightWidth
  PASS  button-focus-target/borderBottomWidth
  PASS  button-focus-target/borderLeftWidth
  PASS  button-focus-target/boxShadow
  PASS  button-focus-target/backgroundColor
  PASS  button-focus-target/color
  PASS  input-default/fontSize
  PASS  input-default/lineHeight
  PASS  input-default/paddingTop
  PASS  input-default/paddingRight
  PASS  input-default/paddingBottom
  PASS  input-default/paddingLeft
  PASS  input-default/borderTopLeftRadius
  PASS  input-default/borderTopRightRadius
  PASS  input-default/borderBottomRightRadius
  PASS  input-default/borderBottomLeftRadius
  PASS  input-default/height
  PASS  input-default/borderTopWidth
  PASS  input-default/borderRightWidth
  PASS  input-default/borderBottomWidth
  PASS  input-default/borderLeftWidth
  PASS  input-default/borderTopColor
  PASS  input-default/borderRightColor
  PASS  input-default/borderBottomColor
  PASS  input-default/borderLeftColor
  FAIL  input-default/boxShadow — @ dark-narrow-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-default/backgroundColor — @ dark-narrow-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-default/color
  PASS  input-disabled/fontSize
  PASS  input-disabled/lineHeight
  PASS  input-disabled/paddingTop
  PASS  input-disabled/paddingRight
  PASS  input-disabled/paddingBottom
  PASS  input-disabled/paddingLeft
  PASS  input-disabled/borderTopLeftRadius
  PASS  input-disabled/borderTopRightRadius
  PASS  input-disabled/borderBottomRightRadius
  PASS  input-disabled/borderBottomLeftRadius
  PASS  input-disabled/height
  PASS  input-disabled/borderTopWidth
  PASS  input-disabled/borderRightWidth
  PASS  input-disabled/borderBottomWidth
  PASS  input-disabled/borderLeftWidth
  PASS  input-disabled/borderTopColor
  PASS  input-disabled/borderRightColor
  PASS  input-disabled/borderBottomColor
  PASS  input-disabled/borderLeftColor
  FAIL  input-disabled/boxShadow — @ dark-narrow-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-disabled/backgroundColor — @ dark-narrow-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-disabled/color
  PASS  input-invalid/fontSize
  PASS  input-invalid/lineHeight
  PASS  input-invalid/paddingTop
  PASS  input-invalid/paddingRight
  PASS  input-invalid/paddingBottom
  PASS  input-invalid/paddingLeft
  PASS  input-invalid/borderTopLeftRadius
  PASS  input-invalid/borderTopRightRadius
  PASS  input-invalid/borderBottomRightRadius
  PASS  input-invalid/borderBottomLeftRadius
  PASS  input-invalid/height
  PASS  input-invalid/borderTopWidth
  PASS  input-invalid/borderRightWidth
  PASS  input-invalid/borderBottomWidth
  PASS  input-invalid/borderLeftWidth
  PASS  input-invalid/borderTopColor
  PASS  input-invalid/borderRightColor
  PASS  input-invalid/borderBottomColor
  PASS  input-invalid/borderLeftColor
  FAIL  input-invalid/boxShadow — @ dark-narrow-input: mikui "none" vs shadcn "rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-invalid/backgroundColor — @ dark-narrow-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-invalid/color
  PASS  input-focus-target/fontSize
  PASS  input-focus-target/lineHeight
  PASS  input-focus-target/paddingTop
  PASS  input-focus-target/paddingRight
  PASS  input-focus-target/paddingBottom
  PASS  input-focus-target/paddingLeft
  PASS  input-focus-target/borderTopLeftRadius
  PASS  input-focus-target/borderTopRightRadius
  PASS  input-focus-target/borderBottomRightRadius
  PASS  input-focus-target/borderBottomLeftRadius
  PASS  input-focus-target/height
  PASS  input-focus-target/borderTopWidth
  PASS  input-focus-target/borderRightWidth
  PASS  input-focus-target/borderBottomWidth
  PASS  input-focus-target/borderLeftWidth
  PASS  input-focus-target/borderTopColor
  PASS  input-focus-target/borderRightColor
  PASS  input-focus-target/borderBottomColor
  PASS  input-focus-target/borderLeftColor
  FAIL  input-focus-target/boxShadow — @ dark-narrow-input: mikui "oklab(0.556 0 0 / 0.5) 0px 0px 0px 3px" vs shadcn "oklab(0.556 0 0 / 0.5) 0px 0px 0px 3px, rgba(0, 0, 0, 0.05) 0px 1px 2px 0px"
  FAIL  input-focus-target/backgroundColor — @ dark-narrow-input: mikui "oklch(0.145 0 0)" vs shadcn "oklab(1 0 0 / 0.045)"
  PASS  input-focus-target/color
  PASS  scroll-area/fontSize
  PASS  scroll-area/lineHeight
  PASS  scroll-area/paddingTop
  PASS  scroll-area/paddingRight
  PASS  scroll-area/paddingBottom
  PASS  scroll-area/paddingLeft
  PASS  scroll-area/borderTopLeftRadius
  PASS  scroll-area/borderTopRightRadius
  PASS  scroll-area/borderBottomRightRadius
  PASS  scroll-area/borderBottomLeftRadius
  PASS  scroll-area/height
  PASS  scroll-area/borderTopWidth
  PASS  scroll-area/borderRightWidth
  PASS  scroll-area/borderBottomWidth
  PASS  scroll-area/borderLeftWidth
  PASS  scroll-area/borderTopColor
  PASS  scroll-area/borderRightColor
  PASS  scroll-area/borderBottomColor
  PASS  scroll-area/borderLeftColor
  PASS  scroll-area/boxShadow
  PASS  scroll-area/backgroundColor
  PASS  scroll-area/color
  PASS  scroll-item (representative)/fontSize
  PASS  scroll-item (representative)/lineHeight
  PASS  scroll-item (representative)/paddingTop
  PASS  scroll-item (representative)/paddingRight
  PASS  scroll-item (representative)/paddingBottom
  PASS  scroll-item (representative)/paddingLeft
  PASS  scroll-item (representative)/borderTopLeftRadius
  PASS  scroll-item (representative)/borderTopRightRadius
  PASS  scroll-item (representative)/borderBottomRightRadius
  PASS  scroll-item (representative)/borderBottomLeftRadius
  PASS  scroll-item (representative)/height
  PASS  scroll-item (representative)/borderTopWidth
  PASS  scroll-item (representative)/borderRightWidth
  PASS  scroll-item (representative)/borderBottomWidth
  PASS  scroll-item (representative)/borderLeftWidth
  PASS  scroll-item (representative)/borderBottomColor
  PASS  scroll-item (representative)/boxShadow
  PASS  scroll-item (representative)/backgroundColor
  PASS  scroll-item (representative)/color
  PASS  badge-default/fontSize
  PASS  badge-default/lineHeight
  PASS  badge-default/paddingTop
  PASS  badge-default/paddingRight
  PASS  badge-default/paddingBottom
  PASS  badge-default/paddingLeft
  PASS  badge-default/borderTopLeftRadius
  PASS  badge-default/borderTopRightRadius
  PASS  badge-default/borderBottomRightRadius
  PASS  badge-default/borderBottomLeftRadius
  PASS  badge-default/height
  PASS  badge-default/borderTopWidth
  PASS  badge-default/borderRightWidth
  PASS  badge-default/borderBottomWidth
  PASS  badge-default/borderLeftWidth
  PASS  badge-default/borderTopColor
  PASS  badge-default/borderRightColor
  PASS  badge-default/borderBottomColor
  PASS  badge-default/borderLeftColor
  PASS  badge-default/boxShadow
  PASS  badge-default/backgroundColor
  PASS  badge-default/color
  PASS  badge-secondary/fontSize
  PASS  badge-secondary/lineHeight
  PASS  badge-secondary/paddingTop
  PASS  badge-secondary/paddingRight
  PASS  badge-secondary/paddingBottom
  PASS  badge-secondary/paddingLeft
  PASS  badge-secondary/borderTopLeftRadius
  PASS  badge-secondary/borderTopRightRadius
  PASS  badge-secondary/borderBottomRightRadius
  PASS  badge-secondary/borderBottomLeftRadius
  PASS  badge-secondary/height
  PASS  badge-secondary/borderTopWidth
  PASS  badge-secondary/borderRightWidth
  PASS  badge-secondary/borderBottomWidth
  PASS  badge-secondary/borderLeftWidth
  PASS  badge-secondary/borderTopColor
  PASS  badge-secondary/borderRightColor
  PASS  badge-secondary/borderBottomColor
  PASS  badge-secondary/borderLeftColor
  PASS  badge-secondary/boxShadow
  PASS  badge-secondary/backgroundColor
  PASS  badge-secondary/color
  PASS  badge-destructive/fontSize
  PASS  badge-destructive/lineHeight
  PASS  badge-destructive/paddingTop
  PASS  badge-destructive/paddingRight
  PASS  badge-destructive/paddingBottom
  PASS  badge-destructive/paddingLeft
  PASS  badge-destructive/borderTopLeftRadius
  PASS  badge-destructive/borderTopRightRadius
  PASS  badge-destructive/borderBottomRightRadius
  PASS  badge-destructive/borderBottomLeftRadius
  PASS  badge-destructive/height
  PASS  badge-destructive/borderTopWidth
  PASS  badge-destructive/borderRightWidth
  PASS  badge-destructive/borderBottomWidth
  PASS  badge-destructive/borderLeftWidth
  PASS  badge-destructive/borderTopColor
  PASS  badge-destructive/borderRightColor
  PASS  badge-destructive/borderBottomColor
  PASS  badge-destructive/borderLeftColor
  PASS  badge-destructive/boxShadow
  PASS  badge-destructive/backgroundColor
  PASS  badge-destructive/color
  PASS  badge-outline/fontSize
  PASS  badge-outline/lineHeight
  PASS  badge-outline/paddingTop
  PASS  badge-outline/paddingRight
  PASS  badge-outline/paddingBottom
  PASS  badge-outline/paddingLeft
  PASS  badge-outline/borderTopLeftRadius
  PASS  badge-outline/borderTopRightRadius
  PASS  badge-outline/borderBottomRightRadius
  PASS  badge-outline/borderBottomLeftRadius
  PASS  badge-outline/height
  PASS  badge-outline/borderTopWidth
  PASS  badge-outline/borderRightWidth
  PASS  badge-outline/borderBottomWidth
  PASS  badge-outline/borderLeftWidth
  PASS  badge-outline/borderTopColor
  PASS  badge-outline/borderRightColor
  PASS  badge-outline/borderBottomColor
  PASS  badge-outline/borderLeftColor
  PASS  badge-outline/boxShadow
  PASS  badge-outline/backgroundColor
  PASS  badge-outline/color
  PASS  badge-ghost/fontSize
  PASS  badge-ghost/lineHeight
  PASS  badge-ghost/paddingTop
  PASS  badge-ghost/paddingRight
  PASS  badge-ghost/paddingBottom
  PASS  badge-ghost/paddingLeft
  PASS  badge-ghost/borderTopLeftRadius
  PASS  badge-ghost/borderTopRightRadius
  PASS  badge-ghost/borderBottomRightRadius
  PASS  badge-ghost/borderBottomLeftRadius
  PASS  badge-ghost/height
  PASS  badge-ghost/borderTopWidth
  PASS  badge-ghost/borderRightWidth
  PASS  badge-ghost/borderBottomWidth
  PASS  badge-ghost/borderLeftWidth
  PASS  badge-ghost/borderTopColor
  PASS  badge-ghost/borderRightColor
  PASS  badge-ghost/borderBottomColor
  PASS  badge-ghost/borderLeftColor
  PASS  badge-ghost/boxShadow
  PASS  badge-ghost/backgroundColor
  PASS  badge-ghost/color
  PASS  badge-link/fontSize
  PASS  badge-link/lineHeight
  PASS  badge-link/paddingTop
  PASS  badge-link/paddingRight
  PASS  badge-link/paddingBottom
  PASS  badge-link/paddingLeft
  PASS  badge-link/borderTopLeftRadius
  PASS  badge-link/borderTopRightRadius
  PASS  badge-link/borderBottomRightRadius
  PASS  badge-link/borderBottomLeftRadius
  PASS  badge-link/height
  PASS  badge-link/borderTopWidth
  PASS  badge-link/borderRightWidth
  PASS  badge-link/borderBottomWidth
  PASS  badge-link/borderLeftWidth
  PASS  badge-link/borderTopColor
  PASS  badge-link/borderRightColor
  PASS  badge-link/borderBottomColor
  PASS  badge-link/borderLeftColor
  PASS  badge-link/boxShadow
  PASS  badge-link/backgroundColor
  PASS  badge-link/color
  PASS  toggle-group-item-1-selected (list)/fontSize
  PASS  toggle-group-item-1-selected (list)/lineHeight
  PASS  toggle-group-item-1-selected (list)/paddingTop
  PASS  toggle-group-item-1-selected (list)/paddingRight
  PASS  toggle-group-item-1-selected (list)/paddingBottom
  PASS  toggle-group-item-1-selected (list)/paddingLeft
  PASS  toggle-group-item-1-selected (list)/borderTopLeftRadius
  PASS  toggle-group-item-1-selected (list)/borderTopRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomRightRadius
  PASS  toggle-group-item-1-selected (list)/borderBottomLeftRadius
  PASS  toggle-group-item-1-selected (list)/height
  PASS  toggle-group-item-1-selected (list)/borderTopWidth
  PASS  toggle-group-item-1-selected (list)/borderRightWidth
  PASS  toggle-group-item-1-selected (list)/borderBottomWidth
  PASS  toggle-group-item-1-selected (list)/borderLeftWidth
  PASS  toggle-group-item-1-selected (list)/boxShadow
  PASS  toggle-group-item-1-selected (list)/backgroundColor
  PASS  toggle-group-item-1-selected (list)/color
  PASS  toggle-group-item-2 (board)/fontSize
  PASS  toggle-group-item-2 (board)/lineHeight
  PASS  toggle-group-item-2 (board)/paddingTop
  PASS  toggle-group-item-2 (board)/paddingRight
  PASS  toggle-group-item-2 (board)/paddingBottom
  PASS  toggle-group-item-2 (board)/paddingLeft
  PASS  toggle-group-item-2 (board)/borderTopLeftRadius
  PASS  toggle-group-item-2 (board)/borderTopRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomRightRadius
  PASS  toggle-group-item-2 (board)/borderBottomLeftRadius
  PASS  toggle-group-item-2 (board)/height
  PASS  toggle-group-item-2 (board)/borderTopWidth
  PASS  toggle-group-item-2 (board)/borderRightWidth
  PASS  toggle-group-item-2 (board)/borderBottomWidth
  PASS  toggle-group-item-2 (board)/borderLeftWidth
  PASS  toggle-group-item-2 (board)/boxShadow
  PASS  toggle-group-item-2 (board)/backgroundColor
  PASS  toggle-group-item-2 (board)/color
  PASS  toggle-group-item-3 (table)/fontSize
  PASS  toggle-group-item-3 (table)/lineHeight
  PASS  toggle-group-item-3 (table)/paddingTop
  PASS  toggle-group-item-3 (table)/paddingRight
  PASS  toggle-group-item-3 (table)/paddingBottom
  PASS  toggle-group-item-3 (table)/paddingLeft
  PASS  toggle-group-item-3 (table)/borderTopLeftRadius
  PASS  toggle-group-item-3 (table)/borderTopRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomRightRadius
  PASS  toggle-group-item-3 (table)/borderBottomLeftRadius
  PASS  toggle-group-item-3 (table)/height
  PASS  toggle-group-item-3 (table)/borderTopWidth
  PASS  toggle-group-item-3 (table)/borderRightWidth
  PASS  toggle-group-item-3 (table)/borderBottomWidth
  PASS  toggle-group-item-3 (table)/borderLeftWidth
  PASS  toggle-group-item-3 (table)/boxShadow
  PASS  toggle-group-item-3 (table)/backgroundColor
  PASS  toggle-group-item-3 (table)/color
  PASS  toggle-group-item-disabled/fontSize
  PASS  toggle-group-item-disabled/lineHeight
  PASS  toggle-group-item-disabled/paddingTop
  PASS  toggle-group-item-disabled/paddingRight
  PASS  toggle-group-item-disabled/paddingBottom
  PASS  toggle-group-item-disabled/paddingLeft
  PASS  toggle-group-item-disabled/borderTopLeftRadius
  PASS  toggle-group-item-disabled/borderTopRightRadius
  PASS  toggle-group-item-disabled/borderBottomRightRadius
  PASS  toggle-group-item-disabled/borderBottomLeftRadius
  PASS  toggle-group-item-disabled/height
  PASS  toggle-group-item-disabled/borderTopWidth
  PASS  toggle-group-item-disabled/borderRightWidth
  PASS  toggle-group-item-disabled/borderBottomWidth
  PASS  toggle-group-item-disabled/borderLeftWidth
  PASS  toggle-group-item-disabled/boxShadow
  PASS  toggle-group-item-disabled/backgroundColor
  PASS  toggle-group-item-disabled/color
```

## per-case detail: wgpu backend (mikui-wgpu)

```
shadcn-ui shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 (examples/shadcn-parity/oracle/web-report.json (captured by compare-computed-styles.mjs --export))
  PASS  wgpu/light/button-default/fill
  PASS  wgpu/light/button-default/text
  PASS  wgpu/light/button-default/font-size
  PASS  wgpu/light/button-outline/border
  PASS  wgpu/light/button-outline/text
  PASS  wgpu/light/button-outline/font-size
  FAIL  wgpu/light/button-outline/fill — conformance_snapshot Rgba { r: 229, g: 229, b: 229, a: 0 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 255 }
  PASS  wgpu/light/button-disabled/font-size
  UNSUPPORTED  wgpu/light/button-disabled/fill — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/light/button-disabled/border — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/light/button-disabled/text — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  PASS  wgpu/light/button-focus-target/font-size
  UNSUPPORTED  wgpu/light/button-focus-target/fill — render_button paints no focus: color override at all — only a focus ring, outside ResolvedTheme's own fields (see conformance.rs's "Interaction state" doc section) — so there is nothing for conformance_snapshot to extract and compare against shadcn's real focus-visible:border-ring switch here (#589)
  UNSUPPORTED  wgpu/light/button-focus-target/border — render_button paints no focus: color override at all — only a focus ring, outside ResolvedTheme's own fields (see conformance.rs's "Interaction state" doc section) — so there is nothing for conformance_snapshot to extract and compare against shadcn's real focus-visible:border-ring switch here (#589)
  UNSUPPORTED  wgpu/light/button-focus-target/text — render_button paints no focus: color override at all — only a focus ring, outside ResolvedTheme's own fields (see conformance.rs's "Interaction state" doc section) — so there is nothing for conformance_snapshot to extract and compare against shadcn's real focus-visible:border-ring switch here (#589)
  PASS  wgpu/light/card/fill
  FAIL  wgpu/light/card/border — conformance_snapshot Rgba { r: 0, g: 0, b: 0, a: 31 } vs shadcn/ui oracle Rgba { r: 229, g: 229, b: 229, a: 255 }
  PASS  wgpu/light/card-title/text
  PASS  wgpu/light/card-title/font-size
  PASS  wgpu/light/card-description/text
  PASS  wgpu/light/card-description/font-size
  PASS  wgpu/light/card-content/text
  PASS  wgpu/light/card-content/font-size
  PASS  wgpu/light/input-default/text
  PASS  wgpu/light/input-default/border
  PASS  wgpu/light/input-default/font-size
  PASS  wgpu/light/input-default/fill
  UNSUPPORTED  wgpu/light/input-default/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/light/input-disabled/font-size
  UNSUPPORTED  wgpu/light/input-disabled/fill — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/light/input-disabled/border — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/light/input-disabled/text — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/light/input-disabled/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/light/input-invalid/text
  PASS  wgpu/light/input-invalid/border
  PASS  wgpu/light/input-invalid/font-size
  PASS  wgpu/light/input-invalid/fill
  UNSUPPORTED  wgpu/light/input-invalid/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/light/input-focus-target/text
  PASS  wgpu/light/input-focus-target/border
  PASS  wgpu/light/input-focus-target/font-size
  PASS  wgpu/light/input-focus-target/fill
  UNSUPPORTED  wgpu/light/input-focus-target/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/light/card-footer-cancel (button, outline)/border
  PASS  wgpu/light/card-footer-cancel (button, outline)/text
  PASS  wgpu/light/card-footer-cancel (button, outline)/font-size
  FAIL  wgpu/light/card-footer-cancel (button, outline)/fill — conformance_snapshot Rgba { r: 229, g: 229, b: 229, a: 0 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 255 }
  PASS  wgpu/light/card-footer-invite (button, default)/fill
  PASS  wgpu/light/card-footer-invite (button, default)/text
  PASS  wgpu/light/card-footer-invite (button, default)/font-size
  UNSUPPORTED  wgpu/light/card-header — card-header/card-footer are plain containers (a View, not a themed NodeKind) — conformance_snapshot only themes Button/Card/Text/TextField; a container only ever contributes to its children's ambient cascade, never a theme value of its own
  UNSUPPORTED  wgpu/light/card-footer — card-header/card-footer are plain containers (a View, not a themed NodeKind) — conformance_snapshot only themes Button/Card/Text/TextField; a container only ever contributes to its children's ambient cascade, never a theme value of its own
  UNSUPPORTED  wgpu/light/scroll-area — conformance_snapshot has no resolver for ScrollArea's own theme at all — outside #589's spec, not a deferral
  UNSUPPORTED  wgpu/light/scroll-item (representative) — conformance_snapshot has no resolver for ScrollArea's own theme at all — outside #589's spec, not a deferral
  PASS  wgpu/dark/button-default/fill
  PASS  wgpu/dark/button-default/text
  PASS  wgpu/dark/button-default/font-size
  PASS  wgpu/dark/button-outline/border
  PASS  wgpu/dark/button-outline/text
  PASS  wgpu/dark/button-outline/font-size
  FAIL  wgpu/dark/button-outline/fill — conformance_snapshot Rgba { r: 255, g: 255, b: 255, a: 1 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 11 }
  PASS  wgpu/dark/button-disabled/font-size
  UNSUPPORTED  wgpu/dark/button-disabled/fill — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/dark/button-disabled/border — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/dark/button-disabled/text — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  PASS  wgpu/dark/button-focus-target/font-size
  UNSUPPORTED  wgpu/dark/button-focus-target/fill — render_button paints no focus: color override at all — only a focus ring, outside ResolvedTheme's own fields (see conformance.rs's "Interaction state" doc section) — so there is nothing for conformance_snapshot to extract and compare against shadcn's real focus-visible:border-ring switch here (#589)
  UNSUPPORTED  wgpu/dark/button-focus-target/border — render_button paints no focus: color override at all — only a focus ring, outside ResolvedTheme's own fields (see conformance.rs's "Interaction state" doc section) — so there is nothing for conformance_snapshot to extract and compare against shadcn's real focus-visible:border-ring switch here (#589)
  UNSUPPORTED  wgpu/dark/button-focus-target/text — render_button paints no focus: color override at all — only a focus ring, outside ResolvedTheme's own fields (see conformance.rs's "Interaction state" doc section) — so there is nothing for conformance_snapshot to extract and compare against shadcn's real focus-visible:border-ring switch here (#589)
  FAIL  wgpu/dark/card/fill — conformance_snapshot Rgba { r: 23, g: 23, b: 23, a: 235 } vs shadcn/ui oracle Rgba { r: 23, g: 23, b: 23, a: 255 }
  FAIL  wgpu/dark/card/border — conformance_snapshot Rgba { r: 255, g: 255, b: 255, a: 20 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 26 }
  PASS  wgpu/dark/card-title/text
  PASS  wgpu/dark/card-title/font-size
  PASS  wgpu/dark/card-description/text
  PASS  wgpu/dark/card-description/font-size
  PASS  wgpu/dark/card-content/text
  PASS  wgpu/dark/card-content/font-size
  PASS  wgpu/dark/input-default/text
  PASS  wgpu/dark/input-default/border
  PASS  wgpu/dark/input-default/font-size
  FAIL  wgpu/dark/input-default/fill — conformance_snapshot Rgba { r: 255, g: 255, b: 255, a: 1 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 11 }
  UNSUPPORTED  wgpu/dark/input-default/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/dark/input-disabled/font-size
  UNSUPPORTED  wgpu/dark/input-disabled/fill — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/dark/input-disabled/border — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/dark/input-disabled/text — the browser's computed style for a disabled control reports the same pre-opacity color an enabled one would (`opacity` is a compositing effect getComputedStyle never reflects), while conformance_snapshot reports the real, already-dimmed color render_button/render_text_field actually paint — not a comparable pair (#589)
  UNSUPPORTED  wgpu/dark/input-disabled/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/dark/input-invalid/text
  FAIL  wgpu/dark/input-invalid/border — conformance_snapshot Rgba { r: 255, g: 100, b: 103, a: 235 } vs shadcn/ui oracle Rgba { r: 255, g: 100, b: 103, a: 255 }
  PASS  wgpu/dark/input-invalid/font-size
  FAIL  wgpu/dark/input-invalid/fill — conformance_snapshot Rgba { r: 255, g: 255, b: 255, a: 1 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 11 }
  UNSUPPORTED  wgpu/dark/input-invalid/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/dark/input-focus-target/text
  PASS  wgpu/dark/input-focus-target/border
  PASS  wgpu/dark/input-focus-target/font-size
  FAIL  wgpu/dark/input-focus-target/fill — conformance_snapshot Rgba { r: 255, g: 255, b: 255, a: 1 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 11 }
  UNSUPPORTED  wgpu/dark/input-focus-target/placeholder — the oracle export never captures getComputedStyle on the ::placeholder pseudo-element — there is no comparable value to check TextField's new placeholder color against here (#589)
  PASS  wgpu/dark/card-footer-cancel (button, outline)/border
  PASS  wgpu/dark/card-footer-cancel (button, outline)/text
  PASS  wgpu/dark/card-footer-cancel (button, outline)/font-size
  FAIL  wgpu/dark/card-footer-cancel (button, outline)/fill — conformance_snapshot Rgba { r: 255, g: 255, b: 255, a: 2 } vs shadcn/ui oracle Rgba { r: 255, g: 255, b: 255, a: 11 }
  PASS  wgpu/dark/card-footer-invite (button, default)/fill
  PASS  wgpu/dark/card-footer-invite (button, default)/text
  PASS  wgpu/dark/card-footer-invite (button, default)/font-size
  UNSUPPORTED  wgpu/dark/card-header — card-header/card-footer are plain containers (a View, not a themed NodeKind) — conformance_snapshot only themes Button/Card/Text/TextField; a container only ever contributes to its children's ambient cascade, never a theme value of its own
  UNSUPPORTED  wgpu/dark/card-footer — card-header/card-footer are plain containers (a View, not a themed NodeKind) — conformance_snapshot only themes Button/Card/Text/TextField; a container only ever contributes to its children's ambient cascade, never a theme value of its own
  UNSUPPORTED  wgpu/dark/scroll-area — conformance_snapshot has no resolver for ScrollArea's own theme at all — outside #589's spec, not a deferral
  UNSUPPORTED  wgpu/dark/scroll-item (representative) — conformance_snapshot has no resolver for ScrollArea's own theme at all — outside #589's spec, not a deferral
```
