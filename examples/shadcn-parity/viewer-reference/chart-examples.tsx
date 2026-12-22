import type { ReactNode } from "react"
import { ChartDemo } from "./examples/chart-demo"
import { ChartBarDemoAxis } from "./examples/chart-example-axis"
import { ChartBarDemoGrid } from "./examples/chart-example-grid"
import { ChartBarDemoLegend } from "./examples/chart-example-legend"
import { ChartBarDemoTooltip } from "./examples/chart-example-tooltip"
import { ChartExample } from "./examples/chart-example"
import { ChartRtl } from "./examples/chart-rtl"
import { ChartTooltipDemo } from "./examples/chart-tooltip"

export function chartExamples(withLanguage: (child: ReactNode) => ReactNode): Record<string, ReactNode> {
  return {
    demo: <ChartDemo />,
    basic: <ChartExample />,
    grid: <ChartBarDemoGrid />,
    axis: <ChartBarDemoAxis />,
    tooltip: <ChartBarDemoTooltip />,
    legend: <ChartBarDemoLegend />,
    "tooltip-anatomy": <ChartTooltipDemo />,
    rtl: withLanguage(<ChartRtl />),
  }
}
