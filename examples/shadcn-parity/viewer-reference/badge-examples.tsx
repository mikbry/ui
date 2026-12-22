import type { ReactNode } from "react"
import BadgeDemo from "./examples/badge-demo"
import { BadgeVariants } from "./examples/badge-variants"
import { BadgeWithIconLeft } from "./examples/badge-icon"
import { BadgeWithSpinner } from "./examples/badge-spinner"
import { BadgeAsLink } from "./examples/badge-link"
import { BadgeCustomColors } from "./examples/badge-colors"
import { BadgeRtl } from "./examples/badge-rtl"

export function badgeExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <BadgeDemo />,
    variants: <BadgeVariants />,
    icon: <BadgeWithIconLeft />,
    spinner: <BadgeWithSpinner />,
    link: <BadgeAsLink />,
    colors: <BadgeCustomColors />,
    rtl: withLanguage(<BadgeRtl />),
  }
}
