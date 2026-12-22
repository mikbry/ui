import type { ReactNode } from "react"

import { ProgressControlled } from "./examples/progress-controlled"
import ProgressDemo from "./examples/progress-demo"
import { ProgressWithLabel } from "./examples/progress-label"
import { ProgressRtl } from "./examples/progress-rtl"

export function progressExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <ProgressDemo />,
    label: <ProgressWithLabel />,
    controlled: <ProgressControlled />,
    rtl: <div className="w-full">{withLanguage(<ProgressRtl />)}</div>,
  }
}
