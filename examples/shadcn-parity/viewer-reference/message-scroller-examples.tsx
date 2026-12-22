import { MessageScrollerCommands } from "./examples/message-scroller-commands"
import { MessageScrollerLoadHistory } from "./examples/message-scroller-load-history"
import { MessageScrollerOpeningPosition } from "./examples/message-scroller-opening-position"
import { MessageScrollerScrollable } from "./examples/message-scroller-scrollable"
import { MessageScrollerVisibility } from "./examples/message-scroller-visibility"
import { TooltipProvider } from "./ui/rhea/tooltip"

export const messageScrollerExamples = {
  "opening-position": <MessageScrollerOpeningPosition />,
  "load-history": (
    <TooltipProvider>
      <MessageScrollerLoadHistory />
    </TooltipProvider>
  ),
  commands: <MessageScrollerCommands />,
  visibility: <MessageScrollerVisibility />,
  scrollable: <MessageScrollerScrollable />,
}
