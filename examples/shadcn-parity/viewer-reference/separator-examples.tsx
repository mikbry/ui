import type { ReactNode } from "react"

import SeparatorDemo from "./examples/separator-demo"
import { SeparatorList } from "./examples/separator-list"
import { SeparatorMenu } from "./examples/separator-menu"
import { SeparatorRtl } from "./examples/separator-rtl"
import { SeparatorVertical } from "./examples/separator-vertical"

export function separatorExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <SeparatorDemo />,
    vertical: <SeparatorVertical />,
    menu: <SeparatorMenu />,
    list: <SeparatorList />,
    rtl: withLanguage(<SeparatorRtl />),
  }
}
