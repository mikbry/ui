import { ContextMenuBasic } from "./examples/context-menu-basic"
import { ContextMenuCheckboxes } from "./examples/context-menu-checkboxes"
import { ContextMenuDemo } from "./examples/context-menu-demo"
import { ContextMenuDestructive } from "./examples/context-menu-destructive"
import { ContextMenuGroups } from "./examples/context-menu-groups"
import { ContextMenuIcons } from "./examples/context-menu-icons"
import { ContextMenuRadio } from "./examples/context-menu-radio"
import { ContextMenuRtl } from "./examples/context-menu-rtl"
import { ContextMenuShortcuts } from "./examples/context-menu-shortcuts"
import { ContextMenuSides } from "./examples/context-menu-sides"
import { ContextMenuSubmenu } from "./examples/context-menu-submenu"
import type { ReactNode } from "react"

export function contextMenuExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <ContextMenuDemo />,
    basic: <ContextMenuBasic />,
    submenu: <ContextMenuSubmenu />,
    shortcuts: <ContextMenuShortcuts />,
    groups: <ContextMenuGroups />,
    icons: <ContextMenuIcons />,
    checkboxes: <ContextMenuCheckboxes />,
    radio: <ContextMenuRadio />,
    destructive: <ContextMenuDestructive />,
    sides: <ContextMenuSides />,
    rtl: withLanguage(<ContextMenuRtl />),
  }
}
