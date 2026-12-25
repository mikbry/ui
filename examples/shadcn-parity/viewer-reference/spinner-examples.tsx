import type { ReactNode } from "react"

import { SpinnerBadge } from "./examples/spinner-badge"
import { SpinnerButton } from "./examples/spinner-button"
import { SpinnerCustom } from "./examples/spinner-custom"
import { SpinnerDemo } from "./examples/spinner-demo"
import { SpinnerEmpty } from "./examples/spinner-empty"
import { SpinnerInputGroup } from "./examples/spinner-input-group"
import { SpinnerRtl } from "./examples/spinner-rtl"
import { SpinnerSize } from "./examples/spinner-size"

export function spinnerExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <SpinnerDemo />,
    custom: <SpinnerCustom />,
    size: <SpinnerSize />,
    button: <SpinnerButton />,
    badge: <SpinnerBadge />,
    "input-group": <SpinnerInputGroup />,
    empty: <SpinnerEmpty />,
    rtl: withLanguage(<SpinnerRtl />),
  }
}
