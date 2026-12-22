import type { ReactNode } from "react"

import { RadioGroupChoiceCard } from "./examples/radio-group-choice-card"
import { RadioGroupDemo } from "./examples/radio-group-demo"
import { RadioGroupDescription } from "./examples/radio-group-description"
import { RadioGroupDisabled } from "./examples/radio-group-disabled"
import { RadioGroupFieldset } from "./examples/radio-group-fieldset"
import { RadioGroupInvalid } from "./examples/radio-group-invalid"
import { RadioGroupRtl } from "./examples/radio-group-rtl"

export function radioGroupExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <RadioGroupDemo />,
    description: <RadioGroupDescription />,
    "choice-card": <RadioGroupChoiceCard />,
    fieldset: <RadioGroupFieldset />,
    disabled: <RadioGroupDisabled />,
    invalid: <RadioGroupInvalid />,
    rtl: withLanguage(<RadioGroupRtl />),
  }
}
