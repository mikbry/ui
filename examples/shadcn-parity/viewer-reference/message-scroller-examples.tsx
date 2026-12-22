import { MessageScrollerAnchoring } from "./examples/message-scroller-anchoring"
import { MessageScrollerCommands } from "./examples/message-scroller-commands"
import { MessageScrollerDemo } from "./examples/message-scroller-demo"
import { MessageScrollerGroupChat } from "./examples/message-scroller-group-chat"
import { MessageScrollerLoadHistory } from "./examples/message-scroller-load-history"
import { MessageScrollerOpeningPosition } from "./examples/message-scroller-opening-position"
import { MessageScrollerScrollable } from "./examples/message-scroller-scrollable"
import { MessageScrollerStreaming } from "./examples/message-scroller-streaming"
import { MessageScrollerVisibility } from "./examples/message-scroller-visibility"
import { TooltipProvider } from "./ui/rhea/tooltip"

export const messageScrollerExamples = {
  demo: (
    <TooltipProvider>
      <MessageScrollerDemo />
    </TooltipProvider>
  ),
  anchoring: <MessageScrollerAnchoring />,
  "group-chat": (
    <TooltipProvider>
      <MessageScrollerGroupChat />
    </TooltipProvider>
  ),
  streaming: (
    <TooltipProvider>
      <MessageScrollerStreaming />
    </TooltipProvider>
  ),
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
