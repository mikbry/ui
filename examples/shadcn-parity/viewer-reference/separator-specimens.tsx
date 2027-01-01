// Every Separator layout for ../measured and ../verify-separator.mjs. It is not
// an example: no viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"
import type { CSSProperties, ReactNode } from "react"

import { ButtonGroup, ButtonGroupSeparator } from "./ui/button-group"
import { Button } from "./ui/button"
import { FieldGroup, FieldSeparator } from "./ui/field"
import { Separator } from "./ui/separator"

const box = (height = 20) => <div style={{ width: 64, height }} />

const row: CSSProperties = { display: "flex", alignItems: "center", gap: 8, width: 240 }
const column: CSSProperties = { display: "flex", flexDirection: "column", gap: 8, width: 240 }

const pair = (style: CSSProperties, line: ReactNode, height?: number) => (
  <div style={style}>{box(height)}{line}{box(height)}</div>
)
const upright = (className?: string) => <Separator orientation="vertical" className={className} />

const specimens: [string, ReactNode][] = [
  ["horizontal", pair(column, <Separator />)],
  ["margin", pair(column, <Separator className="my-2" />)],
  ["vertical", pair({ ...row, height: 20 }, upright())],
  ["row-auto", pair(row, upright())],
  ["row-padding", pair({ ...row, paddingTop: 12, paddingBottom: 12 }, upright())],
  ["row-wrap", (
    <div style={{ ...row, width: 192, flexWrap: "wrap" }}>
      {box()}{upright()}{box()}{upright()}{box()}{upright()}{box()}
    </div>
  )],
  ["row-h4", pair({ ...row, height: 40 }, upright("h-4"))],
  ["row-max-h4", pair({ ...row, height: 40 }, upright("max-h-4"))],
  ["row-max-h10", pair({ ...row, maxHeight: 40 }, upright(), 64)],
  ["in-column", pair({ ...column, height: 96 }, upright())],
  ["field", <div style={{ width: 240 }}><FieldGroup><FieldSeparator /></FieldGroup></div>],
  ["button-group", (
    <ButtonGroup>
      <Button variant="outline" style={{ width: 64 }}>A</Button>
      <ButtonGroupSeparator />
      <Button variant="outline" style={{ width: 64 }}>B</Button>
    </ButtonGroup>
  )],
]

export function SeparatorSpecimens() {
  const dir = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en" ? "rtl" : "ltr"
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir} style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 16, padding: 16 }}>
        {specimens.map(([id, specimen]) => <div data-example={id} key={id}><div>{specimen}</div></div>)}
      </div>
    </DirectionProvider>
  )
}
