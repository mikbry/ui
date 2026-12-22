import type { ReactNode } from "react"

import EmptyAvatarGroup from "./examples/empty-avatar-group"
import EmptyAvatar from "./examples/empty-avatar"
import { EmptyMuted } from "./examples/empty-background"
import EmptyDemo from "./examples/empty-demo"
import EmptyInputGroup from "./examples/empty-input-group"
import EmptyOutline from "./examples/empty-outline"
import { EmptyRtl } from "./examples/empty-rtl"

export function emptyExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <EmptyDemo />,
    outline: <div className="flex size-full items-center p-6 md:p-10"><EmptyOutline /></div>,
    background: <EmptyMuted />,
    avatar: <EmptyAvatar />,
    "avatar-group": <EmptyAvatarGroup />,
    "input-group": <EmptyInputGroup />,
    rtl: withLanguage(<EmptyRtl />),
  }
}
