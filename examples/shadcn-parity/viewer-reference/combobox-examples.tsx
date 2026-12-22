import type { ReactNode } from "react"
import { ComboboxAutoHighlight } from "./examples/combobox-auto-highlight"
import ComboboxBasic from "./examples/combobox-basic"
import { ComboboxWithClear } from "./examples/combobox-clear"
import { ComboboxWithCustomItems } from "./examples/combobox-custom"
import ComboboxDemo from "./examples/combobox-demo"
import { ComboboxDisabled } from "./examples/combobox-disabled"
import { ComboboxWithGroupsAndSeparator } from "./examples/combobox-groups"
import { ComboxboxInputGroup } from "./examples/combobox-input-group"
import { ComboboxInvalid } from "./examples/combobox-invalid"
import { ComboboxMultiple } from "./examples/combobox-multiple"
import { ComboboxPopup } from "./examples/combobox-popup"
import { ComboboxRtl } from "./examples/combobox-rtl"

export function comboboxExamples(withLanguage: (child: ReactNode) => ReactNode): Record<string, ReactNode> {
  return {
    demo: <ComboboxDemo />,
    basic: <ComboboxBasic />,
    multiple: <ComboboxMultiple />,
    clear: <ComboboxWithClear />,
    groups: <ComboboxWithGroupsAndSeparator />,
    custom: <ComboboxWithCustomItems />,
    invalid: <ComboboxInvalid />,
    disabled: <ComboboxDisabled />,
    "auto-highlight": <ComboboxAutoHighlight />,
    popup: <ComboboxPopup />,
    "input-group": <ComboxboxInputGroup />,
    rtl: withLanguage(<ComboboxRtl />),
  }
}
