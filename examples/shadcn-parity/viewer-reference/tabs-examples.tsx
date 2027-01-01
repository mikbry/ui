import type { ReactNode } from "react"

import { TabsDemo } from "./examples/tabs-demo"
import { TabsDisabled } from "./examples/tabs-disabled"
import { TabsIcons } from "./examples/tabs-icons"
import { TabsLine } from "./examples/tabs-line"
import { TabsRtl } from "./examples/tabs-rtl"
import { TabsVertical } from "./examples/tabs-vertical"

export function tabsExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <TabsDemo />,
    line: <TabsLine />,
    vertical: <TabsVertical />,
    disabled: <TabsDisabled />,
    icons: <TabsIcons />,
    rtl: withLanguage(<TabsRtl />),
  }
}
