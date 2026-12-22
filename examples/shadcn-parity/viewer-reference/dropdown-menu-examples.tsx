import type { ReactNode } from "react"

import { DropdownMenuAvatar } from "./examples/dropdown-menu-avatar"
import { DropdownMenuBasic } from "./examples/dropdown-menu-basic"
import { DropdownMenuCheckboxesIcons } from "./examples/dropdown-menu-checkboxes-icons"
import { DropdownMenuCheckboxes } from "./examples/dropdown-menu-checkboxes"
import { DropdownMenuComplex } from "./examples/dropdown-menu-complex"
import { DropdownMenuDemo } from "./examples/dropdown-menu-demo"
import { DropdownMenuDestructive } from "./examples/dropdown-menu-destructive"
import { DropdownMenuIcons } from "./examples/dropdown-menu-icons"
import { DropdownMenuRadioGroupDemo } from "./examples/dropdown-menu-radio-group"
import { DropdownMenuRadioIcons } from "./examples/dropdown-menu-radio-icons"
import { DropdownMenuRtl } from "./examples/dropdown-menu-rtl"
import { DropdownMenuShortcuts } from "./examples/dropdown-menu-shortcuts"
import { DropdownMenuSubmenu } from "./examples/dropdown-menu-submenu"

export function dropdownMenuExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <DropdownMenuDemo />,
    basic: <DropdownMenuBasic />,
    submenu: <DropdownMenuSubmenu />,
    shortcuts: <DropdownMenuShortcuts />,
    icons: <DropdownMenuIcons />,
    checkboxes: <DropdownMenuCheckboxes />,
    "checkboxes-icons": <DropdownMenuCheckboxesIcons />,
    "radio-group": <DropdownMenuRadioGroupDemo />,
    "radio-icons": <DropdownMenuRadioIcons />,
    destructive: <DropdownMenuDestructive />,
    avatar: <DropdownMenuAvatar />,
    complex: <DropdownMenuComplex />,
    rtl: withLanguage(<DropdownMenuRtl />),
  }
}
