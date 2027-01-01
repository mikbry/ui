// One Tabs in a fixed place, for ../measured and ../verify-tabs-behaviour. It is
// not an example: no viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"

import * as rtl from "./tabs-rtl"
import * as ltr from "./ui/tabs"

// Labels of clearly different length, and boxes that need no font.
const labels = ["One", "Settings and privacy", "Billing", "Notification preferences", "Go"]
const boxes = [20, 60, 35, 50, 25]
const block = (width: number, height: number) =>
  <span style={{ display: "inline-block", width, height }} />

export function TabsPlaced() {
  const query = new URLSearchParams(location.search)
  const right = (query.get("lang") ?? "en") !== "en"
  const { Tabs, TabsList, TabsTrigger, TabsContent } = right ? rtl : ltr
  const dir = right ? "rtl" : "ltr"
  const number = (name: string) => query.has(name) ? Number(query.get(name)) : undefined
  const count = number("tabs") ?? 3
  const tabs = Array.from({ length: count }, (_, i) => i)
  const disabled = (query.get("disabled") ?? "").split(",").filter(Boolean).map(Number)
  const boxed = query.get("content") === "box"
  // A number that no tab has selects a value that matches none.
  const selected = query.has("selected") ? `tab-${query.get("selected")}` : undefined
  const width = number("width")
  const height = number("height")
  const stop = (name: string, top: number) =>
    <button type="button" data-stop={name} style={{ position: "fixed", right: 0, top }}>{name}</button>
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir}>
        {stop("before", 0)}
        {/* A grid, so that a stated size reaches the root without growing to its content. */}
        <div data-placed style={{
          position: "fixed", top: 200, left: 400, display: "grid", width, height,
          // Without a width the box takes the place it has.
          right: width === undefined ? 400 : undefined,
          gridTemplateColumns: "minmax(0, 1fr)",
          gridTemplateRows: height === undefined ? undefined : "minmax(0, 1fr)",
        }}>
          <Tabs orientation={query.get("orientation") === "vertical" ? "vertical" : "horizontal"}
            {...(query.get("controlled") === "true" ? { value: selected ?? null } : { defaultValue: selected })}>
            <TabsList variant={query.get("variant") === "line" ? "line" : "default"}
              activateOnFocus={query.has("activate") ? query.get("activate") === "true" : undefined}>
              {tabs.map(i => (
                <TabsTrigger key={i} value={`tab-${i}`} data-tab={i} disabled={disabled.includes(i)}>
                  {boxed ? block(boxes[i % boxes.length], 20) : labels[i % labels.length]}
                </TabsTrigger>
              ))}
            </TabsList>
            {query.get("panels") !== "false" && tabs.map(i => (
              <TabsContent key={i} value={`tab-${i}`} data-panel={i}>
                {/* The first panel holds something to focus. */}
                {i === 0
                  ? <button type="button" data-inside style={boxed ? { display: "block", width: 80, height: 40, padding: 0 } : undefined}>
                      {boxed ? null : "Inside"}
                    </button>
                  : boxed ? <div style={{ width: 80, height: 40 }} /> : "Only text"}
              </TabsContent>
            ))}
          </Tabs>
        </div>
        {stop("after", 40)}
      </div>
    </DirectionProvider>
  )
}
