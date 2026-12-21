import type { ReactNode } from "react"

import HoverCardDemo from "./examples/hover-card-demo"
import { HoverCardRtl } from "./examples/hover-card-rtl"
import { HoverCardSides } from "./examples/hover-card-sides"

export function hoverCardExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <HoverCardDemo />,
    basic: <HoverCardDemo />,
    sides: <HoverCardSides />,
    rtl: withLanguage(<HoverCardRtl />),
  }
}
