import type { ReactNode } from "react"

import { InputGroupBlockEnd } from "./examples/input-group-block-end"
import { InputGroupBlockStart } from "./examples/input-group-block-start"
import InputGroupButton from "./examples/input-group-button"
import InputGroupCustom from "./examples/input-group-custom"
import { InputGroupDemo } from "./examples/input-group-demo"
import { InputGroupDropdown } from "./examples/input-group-dropdown"
import InputGroupIcon from "./examples/input-group-icon"
import { InputGroupInlineEnd } from "./examples/input-group-inline-end"
import { InputGroupInlineStart } from "./examples/input-group-inline-start"
import { InputGroupKbd } from "./examples/input-group-kbd"
import { InputGroupRtl } from "./examples/input-group-rtl"
import InputGroupSpinner from "./examples/input-group-spinner"
import InputGroupText from "./examples/input-group-text"
import InputGroupTextarea from "./examples/input-group-textarea"

export function inputGroupExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <InputGroupDemo />,
    "inline-start": <InputGroupInlineStart />,
    "inline-end": <InputGroupInlineEnd />,
    "block-start": <InputGroupBlockStart />,
    "block-end": <InputGroupBlockEnd />,
    icon: <InputGroupIcon />,
    text: <InputGroupText />,
    button: <InputGroupButton />,
    kbd: <InputGroupKbd />,
    dropdown: <InputGroupDropdown />,
    spinner: <InputGroupSpinner />,
    textarea: <InputGroupTextarea />,
    custom: <InputGroupCustom />,
    rtl: <div className="w-full max-w-sm">{withLanguage(<InputGroupRtl />)}</div>,
  }
}
