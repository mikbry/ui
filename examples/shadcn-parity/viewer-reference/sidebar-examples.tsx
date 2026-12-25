import type { ReactNode } from "react"

import AppSidebar from "./examples/sidebar-demo"

export function sidebarExamples(_withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <AppSidebar />,
  }
}
