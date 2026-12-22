import type { ReactNode } from "react"

import { FieldCheckbox } from "./examples/field-checkbox"
import FieldChoiceCard from "./examples/field-choice-card"
import FieldDemo from "./examples/field-demo"
import { FieldFieldset } from "./examples/field-fieldset"
import FieldGroupExample from "./examples/field-group"
import FieldInput from "./examples/field-input"
import { FieldRadio } from "./examples/field-radio"
import { FieldResponsive } from "./examples/field-responsive"
import { FieldRtl } from "./examples/field-rtl"
import FieldSelect from "./examples/field-select"
import FieldSlider from "./examples/field-slider"
import FieldSwitch from "./examples/field-switch"
import FieldTextarea from "./examples/field-textarea"

export function fieldExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <FieldDemo />,
    input: <FieldInput />,
    textarea: <FieldTextarea />,
    select: <FieldSelect />,
    slider: <FieldSlider />,
    fieldset: <FieldFieldset />,
    checkbox: <FieldCheckbox />,
    radio: <FieldRadio />,
    switch: <FieldSwitch />,
    "choice-card": <FieldChoiceCard />,
    group: <FieldGroupExample />,
    rtl: withLanguage(<FieldRtl />),
    responsive: <FieldResponsive />,
  }
}
