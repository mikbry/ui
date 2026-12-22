import { CollapsibleBasic } from "./examples/collapsible-basic"
import CollapsibleDemo from "./examples/collapsible-demo"
import { CollapsibleFileTree } from "./examples/collapsible-file-tree"
import { CollapsibleRtl } from "./examples/collapsible-rtl"
import { CollapsibleSettings } from "./examples/collapsible-settings"
import type { ReactNode } from "react"

export function collapsibleExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <CollapsibleDemo />,
    basic: <CollapsibleBasic />,
    settings: <CollapsibleSettings />,
    "file-tree": <CollapsibleFileTree />,
    rtl: withLanguage(<CollapsibleRtl />),
  }
}
