import type { ReactNode } from "react"

import { ScrollAreaDemo } from "./examples/scroll-area-demo"
import { ScrollAreaHorizontalDemo } from "./examples/scroll-area-horizontal-demo"
import { ScrollAreaRtl } from "./examples/scroll-area-rtl"

export function scrollAreaExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <ScrollAreaDemo />,
    "horizontal-demo": <ScrollAreaHorizontalDemo />,
    rtl: withLanguage(<ScrollAreaRtl />),
  }
}
