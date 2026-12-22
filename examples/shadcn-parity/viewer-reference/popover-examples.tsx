import type { ReactNode } from "react"

import { PopoverAlignments } from "./examples/popover-alignments"
import { PopoverBasic } from "./examples/popover-basic"
import PopoverDemo from "./examples/popover-demo"
import { PopoverForm } from "./examples/popover-form"
import { PopoverRtl } from "./examples/popover-rtl"
import { useLanguageContext } from "./language-selector"

function LocalizedPopover() {
  const { language } = useLanguageContext()!
  const dir = language === "en" ? "ltr" : "rtl"
  return (
    <div dir={dir} data-lang={dir === "rtl" ? language : undefined}>
      <PopoverRtl />
    </div>
  )
}

export function popoverExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <PopoverDemo />,
    basic: <PopoverBasic />,
    alignments: <PopoverAlignments />,
    form: <PopoverForm />,
    rtl: withLanguage(<LocalizedPopover />),
  }
}
