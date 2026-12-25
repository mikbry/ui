import type { ReactNode } from "react"

import SheetDemo from "./examples/sheet-demo"
import SheetNoCloseButton from "./examples/sheet-no-close-button"
import { SheetRtl } from "./examples/sheet-rtl"
import SheetSide from "./examples/sheet-side"

export function sheetExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <SheetDemo />,
    side: <SheetSide />,
    "no-close-button": <SheetNoCloseButton />,
    rtl: withLanguage(<SheetRtl />),
  }
}
