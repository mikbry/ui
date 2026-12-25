import type { ReactNode } from "react"

import ResizableDemo from "./examples/resizable-demo"
import ResizableHandleDemo from "./examples/resizable-handle"
import { ResizableRtl } from "./examples/resizable-rtl"
import { ResizableVertical } from "./examples/resizable-vertical"

export function resizableExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <ResizableDemo />,
    vertical: <ResizableVertical />,
    handle: <ResizableHandleDemo />,
    rtl: withLanguage(<ResizableRtl />),
  }
}
