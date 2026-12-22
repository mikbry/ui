import type { ReactNode } from "react"

import NavigationMenuDemo from "./examples/navigation-menu-demo"
import { NavigationMenuRtl } from "./examples/navigation-menu-rtl"
import { useLanguageContext } from "./language-selector"

function LocalizedNavigationMenu() {
  const { language } = useLanguageContext()!
  const dir = language === "en" ? "ltr" : "rtl"
  return (
    <div dir={dir} data-lang={dir === "rtl" ? language : undefined}>
      <NavigationMenuRtl />
    </div>
  )
}

export function navigationMenuExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <NavigationMenuDemo />,
    rtl: withLanguage(<LocalizedNavigationMenu />),
  }
}
