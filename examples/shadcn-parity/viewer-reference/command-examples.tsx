import { CommandDemo } from "./examples/command-demo"
import { CommandBasic } from "./examples/command-basic"
import { CommandWithGroups } from "./examples/command-groups"
import { CommandManyItems } from "./examples/command-scrollable"
import { CommandWithShortcuts } from "./examples/command-shortcuts"
import { CommandRtl } from "./examples/command-rtl"

export const commandExamples = {
  demo: <CommandDemo />,
  basic: <CommandBasic />,
  shortcuts: <CommandWithShortcuts />,
  groups: <CommandWithGroups />,
  scrollable: <CommandManyItems />,
  rtl: <CommandRtl />,
}
