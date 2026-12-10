# shadcn/ui parity coverage (#590)

Oracle: shadcn-ui shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 (examples/shadcn-parity/oracle/web-report.json (captured by compare-computed-styles.mjs --export))

`web` aggregates every {theme, width, focus} combination `compare-computed-styles.mjs` captures into one cell per row (see "per-case detail" below for
the exact combo/property a FAIL or GAP came from); `wgpu-light`/`wgpu-dark`
are `conformance_snapshot`'s own per-theme idle-color/font-size checks.

| component / state | web | wgpu-light | wgpu-dark | console |
|---|---|---|---|---|
| card | GAP | GAP | GAP | N/A |
| card-header | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| card-title | PASS | PASS | PASS | N/A |
| card-description | GAP | PASS | PASS | N/A |
| card-content | PASS | PASS | PASS | N/A |
| card-footer | PASS | UNSUPPORTED | UNSUPPORTED | N/A |
| card-footer-cancel (button, outline) | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| card-footer-invite (button, default) | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| button-default | GAP | PASS | PASS | N/A |
| button-outline | GAP | PARTIAL | PARTIAL | N/A |
| button-disabled | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| button-focus-target | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| input-default | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| input-disabled | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| input-invalid | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| input-focus-target | GAP | UNSUPPORTED | UNSUPPORTED | N/A |
| scroll-area | PASS | UNSUPPORTED | UNSUPPORTED | N/A |
| scroll-item (representative) | PASS | UNSUPPORTED | UNSUPPORTED | N/A |

N/A (console): mikui-console renders glyphs to a terminal grid, with no DOM/CSS or GPU scene to extract structured layout/theme data from comparable to a browser oracle; tracked as not-yet-covered, not silently omitted.

## per-case detail: web backend (mikui-web DOM)

shadcn-ui shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 (examples/shadcn-parity/oracle/web-report.json (captured by compare-computed-styles.mjs --export))
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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
  PASS  card/fontSize
  PASS  card/lineHeight
  PASS  card/paddingTop
  PASS  card/paddingRight
  PASS  card/paddingBottom
  PASS  card/paddingLeft
  FAIL  card/borderTopLeftRadius
  FAIL  card/borderTopRightRadius
  FAIL  card/borderBottomRightRadius
  FAIL  card/borderBottomLeftRadius
  FAIL  card/height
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
  FAIL  card-header/height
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
  FAIL  card-description/lineHeight
  PASS  card-description/paddingTop
  PASS  card-description/paddingRight
  PASS  card-description/paddingBottom
  PASS  card-description/paddingLeft
  PASS  card-description/borderTopLeftRadius
  PASS  card-description/borderTopRightRadius
  PASS  card-description/borderBottomRightRadius
  PASS  card-description/borderBottomLeftRadius
  FAIL  card-description/height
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
  FAIL  card-footer-cancel (button, outline)/lineHeight
  FAIL  card-footer-cancel (button, outline)/paddingTop
  PASS  card-footer-cancel (button, outline)/paddingRight
  FAIL  card-footer-cancel (button, outline)/paddingBottom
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
  FAIL  card-footer-invite (button, default)/lineHeight
  FAIL  card-footer-invite (button, default)/paddingTop
  PASS  card-footer-invite (button, default)/paddingRight
  FAIL  card-footer-invite (button, default)/paddingBottom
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
  FAIL  button-default/lineHeight
  FAIL  button-default/paddingTop
  PASS  button-default/paddingRight
  FAIL  button-default/paddingBottom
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
  FAIL  button-outline/lineHeight
  FAIL  button-outline/paddingTop
  PASS  button-outline/paddingRight
  FAIL  button-outline/paddingBottom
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
  FAIL  button-disabled/lineHeight
  FAIL  button-disabled/paddingTop
  PASS  button-disabled/paddingRight
  FAIL  button-disabled/paddingBottom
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
  FAIL  button-focus-target/lineHeight
  FAIL  button-focus-target/paddingTop
  PASS  button-focus-target/paddingRight
  FAIL  button-focus-target/paddingBottom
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
  FAIL  input-default/boxShadow
  FAIL  input-default/backgroundColor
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
  FAIL  input-disabled/boxShadow
  FAIL  input-disabled/backgroundColor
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
  FAIL  input-invalid/boxShadow
  FAIL  input-invalid/backgroundColor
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
  FAIL  input-focus-target/boxShadow
  FAIL  input-focus-target/backgroundColor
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

## per-case detail: wgpu backend (mikui-wgpu)

shadcn-ui shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4 (examples/shadcn-parity/oracle/web-report.json (captured by compare-computed-styles.mjs --export))
  PASS  wgpu/light/button-default/fill
  PASS  wgpu/light/button-default/text
  PASS  wgpu/light/button-default/font-size
  PASS  wgpu/light/button-outline/border
  PASS  wgpu/light/button-outline/text
  PASS  wgpu/light/button-outline/font-size
  UNSUPPORTED  wgpu/light/button-outline/fill
  PASS  wgpu/light/card/fill
  FAIL  wgpu/light/card/border
  PASS  wgpu/light/card-title/font-size
  PASS  wgpu/light/card-description/font-size
  PASS  wgpu/light/card-content/font-size
  UNSUPPORTED  wgpu/light/card-header
  UNSUPPORTED  wgpu/light/card-footer
  UNSUPPORTED  wgpu/light/card-footer-cancel (button, outline)
  UNSUPPORTED  wgpu/light/card-footer-invite (button, default)
  UNSUPPORTED  wgpu/light/button-disabled
  UNSUPPORTED  wgpu/light/button-focus-target
  UNSUPPORTED  wgpu/light/input-default
  UNSUPPORTED  wgpu/light/input-disabled
  UNSUPPORTED  wgpu/light/input-invalid
  UNSUPPORTED  wgpu/light/input-focus-target
  UNSUPPORTED  wgpu/light/scroll-area
  UNSUPPORTED  wgpu/light/scroll-item (representative)
  PASS  wgpu/dark/button-default/fill
  PASS  wgpu/dark/button-default/text
  PASS  wgpu/dark/button-default/font-size
  PASS  wgpu/dark/button-outline/border
  PASS  wgpu/dark/button-outline/text
  PASS  wgpu/dark/button-outline/font-size
  UNSUPPORTED  wgpu/dark/button-outline/fill
  FAIL  wgpu/dark/card/fill
  FAIL  wgpu/dark/card/border
  PASS  wgpu/dark/card-title/font-size
  PASS  wgpu/dark/card-description/font-size
  PASS  wgpu/dark/card-content/font-size
  UNSUPPORTED  wgpu/dark/card-header
  UNSUPPORTED  wgpu/dark/card-footer
  UNSUPPORTED  wgpu/dark/card-footer-cancel (button, outline)
  UNSUPPORTED  wgpu/dark/card-footer-invite (button, default)
  UNSUPPORTED  wgpu/dark/button-disabled
  UNSUPPORTED  wgpu/dark/button-focus-target
  UNSUPPORTED  wgpu/dark/input-default
  UNSUPPORTED  wgpu/dark/input-disabled
  UNSUPPORTED  wgpu/dark/input-invalid
  UNSUPPORTED  wgpu/dark/input-focus-target
  UNSUPPORTED  wgpu/dark/scroll-area
  UNSUPPORTED  wgpu/dark/scroll-item (representative)
