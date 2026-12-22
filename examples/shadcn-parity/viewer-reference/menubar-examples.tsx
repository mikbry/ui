import type { ReactNode } from "react"

import { MenubarCheckbox } from "./examples/menubar-checkbox"
import MenubarDemo from "./examples/menubar-demo"
import { MenubarIcons } from "./examples/menubar-icons"
import { MenubarRadio } from "./examples/menubar-radio"
import { MenubarRtl } from "./examples/menubar-rtl"
import { MenubarSubmenu } from "./examples/menubar-submenu"

export function menubarExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <MenubarDemo />,
    checkbox: <MenubarCheckbox />,
    radio: <MenubarRadio />,
    submenu: <MenubarSubmenu />,
    icons: <MenubarIcons />,
    // Keep the frame's centering rule off the menu's own direction scope.
    rtl: withLanguage(<div><MenubarRtl /></div>),
  }
}
