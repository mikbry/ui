import type { ReactNode } from "react"

import FieldDemo from "./examples/field-demo"
import LabelDemo from "./examples/label-demo"
import { LabelRtl } from "./examples/label-rtl"

export function labelExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <LabelDemo />,
    field: <FieldDemo />,
    rtl: withLanguage(<LabelRtl />),
  }
}
