// Areas with both bars, and a very long one: no viewer example has them.
// verify-scroll-area-bars.mjs builds and measures this page.
import { DirectionProvider } from "@base-ui/react/direction-provider"
import { createRoot } from "react-dom/client"

import { ScrollArea, ScrollBar } from "./ui/scroll-area-rtl"

const direction = new URLSearchParams(location.search).get("dir") === "rtl" ? "rtl" : "ltr"
const area = (name: string, width: number, height: number) => (
  <div data-example={name}>
    <ScrollArea className="h-72 w-48 rounded-md border" dir={direction}>
      <div style={{ width, height }} />
      {name === "both" && <ScrollBar orientation="horizontal" />}
    </ScrollArea>
  </div>
)

// The caller's padding is on the viewport in our page. The reference's class
// goes to its root: the HTML file gives its viewport the padding.
const padded = (name: string, deep: boolean) => (
  <div data-example={name}>
    <ScrollArea className="h-72 w-48 rounded-md border" dir={direction}>
      {deep
        ? <div style={{ width: 96, height: 96 }}><div style={{ width: 500, height: 600 }} /></div>
        : <div style={{ width: 500, height: 600 }} />}
      <ScrollBar orientation="horizontal" />
    </ScrollArea>
  </div>
)

createRoot(document.querySelector("main")!).render(
  <DirectionProvider direction={direction}>
    {area("both", 500, 600)}
    {area("long", 100, 20000)}
    {padded("padded", false)}
    {padded("deep", true)}
  </DirectionProvider>
)
requestAnimationFrame(() => requestAnimationFrame(() => { document.documentElement.dataset.smoke = "pass" }))
