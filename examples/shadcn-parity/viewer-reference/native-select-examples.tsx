import type { ReactNode } from "react"

import NativeSelectDemo from "./examples/native-select-demo"
import { NativeSelectDisabled } from "./examples/native-select-disabled"
import NativeSelectGroups from "./examples/native-select-groups"
import { NativeSelectInvalid } from "./examples/native-select-invalid"
import { NativeSelectRtl } from "./examples/native-select-rtl"
import { useLanguageContext } from "./language-selector"

function LocalizedNativeSelect() {
  const { language } = useLanguageContext()!
  const dir = language === "en" ? "ltr" : "rtl"
  return (
    <div dir={dir} data-lang={dir === "rtl" ? language : undefined}>
      <NativeSelectRtl />
    </div>
  )
}

export function nativeSelectExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <NativeSelectDemo />,
    groups: <NativeSelectGroups />,
    disabled: <NativeSelectDisabled />,
    invalid: <NativeSelectInvalid />,
    rtl: withLanguage(<LocalizedNativeSelect />),
  }
}
