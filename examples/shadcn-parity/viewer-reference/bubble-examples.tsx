import type { ReactNode } from "react"
import { BubbleAlignmentDemo } from "./examples/bubble-alignment"
import { BubbleCollapsible } from "./examples/bubble-collapsible"
import { BubbleDemo } from "./examples/bubble-demo"
import { BubbleGroupDemo } from "./examples/bubble-group-demo"
import { BubbleLinkButtonDemo } from "./examples/bubble-link-button"
import { BubblePopoverDemo } from "./examples/bubble-popover"
import { BubbleReactionsDemo } from "./examples/bubble-reactions"
import { BubbleTooltipDemo } from "./examples/bubble-tooltip"
import { BubbleVariantsDemo } from "./examples/bubble-variants"
import { TooltipProvider } from "./ui/rhea/tooltip"

export function bubbleExamples(): Record<string, ReactNode> {
  return {
    demo: <BubbleDemo />,
    variants: <BubbleVariantsDemo />,
    alignment: <BubbleAlignmentDemo />,
    group: <BubbleGroupDemo />,
    "link-button": <BubbleLinkButtonDemo />,
    reactions: <BubbleReactionsDemo />,
    collapsible: <BubbleCollapsible />,
    tooltip: <TooltipProvider><BubbleTooltipDemo /></TooltipProvider>,
    popover: <BubblePopoverDemo />,
  }
}
