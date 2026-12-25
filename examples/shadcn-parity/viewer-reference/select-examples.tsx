import type { ReactNode } from "react"

import { SelectAlignItem } from "./examples/select-align-item"
import { SelectDemo } from "./examples/select-demo"
import { SelectDisabled } from "./examples/select-disabled"
import { SelectGroups } from "./examples/select-groups"
import { SelectInvalid } from "./examples/select-invalid"
import { SelectRtl } from "./examples/select-rtl"
import { SelectScrollable } from "./examples/select-scrollable"

export function selectExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <SelectDemo />,
    "align-item": <SelectAlignItem />,
    groups: <SelectGroups />,
    scrollable: <SelectScrollable />,
    disabled: <SelectDisabled />,
    invalid: <SelectInvalid />,
    rtl: withLanguage(<SelectRtl />),
  }
}
