import type { ReactNode } from "react"

import PaginationDemo from "./examples/pagination-demo"
import { PaginationIconsOnly } from "./examples/pagination-icons-only"
import { PaginationRtl } from "./examples/pagination-rtl"
import { PaginationSimple } from "./examples/pagination-simple"
import { useLanguageContext } from "./language-selector"

function LocalizedPagination() {
  const { language } = useLanguageContext()!
  const dir = language === "en" ? "ltr" : "rtl"
  return (
    <div dir={dir} data-lang={dir === "rtl" ? language : undefined}>
      <PaginationRtl />
    </div>
  )
}

export function paginationExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <PaginationDemo />,
    simple: <PaginationSimple />,
    "icons-only": <PaginationIconsOnly />,
    rtl: withLanguage(<LocalizedPagination />),
  }
}
