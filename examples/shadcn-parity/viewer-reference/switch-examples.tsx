import type { ReactNode } from "react"

import { SwitchChoiceCard } from "./examples/switch-choice-card"
import { SwitchDemo } from "./examples/switch-demo"
import { SwitchDescription } from "./examples/switch-description"
import { SwitchDisabled } from "./examples/switch-disabled"
import { SwitchInvalid } from "./examples/switch-invalid"
import { SwitchRtl } from "./examples/switch-rtl"
import { SwitchSizes } from "./examples/switch-sizes"

export function switchExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <SwitchDemo />,
    description: <SwitchDescription />,
    "choice-card": <SwitchChoiceCard />,
    disabled: <SwitchDisabled />,
    invalid: <SwitchInvalid />,
    sizes: <SwitchSizes />,
    rtl: withLanguage(<SwitchRtl />),
  }
}
