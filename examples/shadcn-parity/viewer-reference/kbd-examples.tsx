import type { ReactNode } from "react"

import KbdButton from "./examples/kbd-button"
import KbdDemo from "./examples/kbd-demo"
import KbdGroupExample from "./examples/kbd-group"
import KbdInputGroup from "./examples/kbd-input-group"
import { KbdRtl } from "./examples/kbd-rtl"
import KbdTooltip from "./examples/kbd-tooltip"

export function kbdExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <KbdDemo />,
    group: <KbdGroupExample />,
    button: <KbdButton />,
    tooltip: <KbdTooltip />,
    "input-group": <KbdInputGroup />,
    rtl: withLanguage(<KbdRtl />),
  }
}
