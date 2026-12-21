import type { ReactNode } from "react"
import { DialogCloseButton } from "./examples/dialog-close-button"
import { DialogDemo } from "./examples/dialog-demo"
import { DialogNoCloseButton } from "./examples/dialog-no-close-button"
import { DialogRtl } from "./examples/dialog-rtl"
import { DialogScrollableContent } from "./examples/dialog-scrollable-content"
import { DialogStickyFooter } from "./examples/dialog-sticky-footer"

export function dialogExamples(withLanguage: (child: ReactNode) => ReactNode): Record<string, ReactNode> {
  return {
    demo: <DialogDemo />,
    "close-button": <DialogCloseButton />,
    "no-close-button": <DialogNoCloseButton />,
    "sticky-footer": <DialogStickyFooter />,
    "scrollable-content": <DialogScrollableContent />,
    rtl: withLanguage(<DialogRtl />),
  }
}
