import AvatarBasic from "./examples/avatar-basic"
import { AvatarWithBadge } from "./examples/avatar-badge"
import { AvatarBadgeIconExample } from "./examples/avatar-badge-icon"
import AvatarDemo from "./examples/avatar-demo"
import { AvatarDropdown } from "./examples/avatar-dropdown"
import { AvatarGroupExample } from "./examples/avatar-group"
import { AvatarGroupCountExample } from "./examples/avatar-group-count"
import { AvatarGroupCountIconExample } from "./examples/avatar-group-count-icon"
import { AvatarRtl } from "./examples/avatar-rtl"
import { AvatarSizeExample } from "./examples/avatar-size"
import type { ReactNode } from "react"

export function avatarExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <AvatarDemo />,
    basic: <AvatarBasic />,
    badge: <AvatarWithBadge />,
    "badge-with-icon": <AvatarBadgeIconExample />,
    group: <AvatarGroupExample />,
    "group-count": <AvatarGroupCountExample />,
    "group-count-icon": <AvatarGroupCountIconExample />,
    sizes: <AvatarSizeExample />,
    dropdown: <AvatarDropdown />,
    rtl: withLanguage(<AvatarRtl />),
  }
}
