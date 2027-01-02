import type { ReactNode } from "react"

import { TableActions } from "./examples/table-actions"
import { TableDemo } from "./examples/table-demo"
import { TableFooterExample } from "./examples/table-footer"
import { TableRtl } from "./examples/table-rtl"

export function tableExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <TableDemo />,
    footer: <TableFooterExample />,
    actions: <TableActions />,
    rtl: withLanguage(<TableRtl />),
  }
}
