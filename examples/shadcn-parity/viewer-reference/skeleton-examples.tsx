import type { ReactNode } from "react"

import { SkeletonAvatar } from "./examples/skeleton-avatar"
import { SkeletonCard } from "./examples/skeleton-card"
import { SkeletonDemo } from "./examples/skeleton-demo"
import { SkeletonForm } from "./examples/skeleton-form"
import { SkeletonRtl } from "./examples/skeleton-rtl"
import { SkeletonTable } from "./examples/skeleton-table"
import { SkeletonText } from "./examples/skeleton-text"

export function skeletonExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <SkeletonDemo />,
    avatar: <SkeletonAvatar />,
    card: <SkeletonCard />,
    text: <SkeletonText />,
    form: <SkeletonForm />,
    table: <SkeletonTable />,
    rtl: withLanguage(<SkeletonRtl />),
  }
}
