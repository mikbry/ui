// Every combination of the Tabs, for ../measured. It is not an example: no
// viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"
import { AppWindowIcon } from "lucide-react"

import * as rtl from "./tabs-rtl"
import * as ltr from "./ui/tabs"

const flags = [false, true]
const icons = ["none", "plain", "inline-start", "inline-end"] as const
const specimens = (["default", "line"] as const).flatMap(variant =>
  (["horizontal", "vertical"] as const).flatMap(orientation => flags.flatMap(selected =>
    flags.flatMap(disabled => icons.map(icon =>
      ({ variant, orientation, selected, disabled, icon }))))))

export function TabsSpecimens() {
  const right = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en"
  const { Tabs, TabsList, TabsTrigger, TabsContent } = right ? rtl : ltr
  const dir = right ? "rtl" : "ltr"
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir} className="grid grid-cols-4 gap-12 p-12">
        {specimens.map(({ variant, orientation, selected, disabled, icon }) => (
          <div key={`${variant}-${orientation}-${selected}-${disabled}-${icon}`}
            data-specimen-variant={variant} data-specimen-orientation={orientation}
            data-specimen-selected={selected} data-specimen-disabled={disabled} data-specimen-icon={icon}>
            {/* One trigger to a list, so that the Tab key reaches it whether it is
                selected or not: the list alone would give the others no stop. */}
            <Tabs orientation={orientation} value={selected ? "one" : "none"}>
              <TabsList variant={variant}>
                <TabsTrigger value="one" disabled={disabled} tabIndex={0}>
                  {icon === "plain" && <AppWindowIcon />}
                  {icon === "inline-start" && <AppWindowIcon data-icon="inline-start" />}
                  Label
                  {icon === "inline-end" && <AppWindowIcon data-icon="inline-end" />}
                </TabsTrigger>
              </TabsList>
              <TabsContent value="one">Panel</TabsContent>
            </Tabs>
          </div>
        ))}
      </div>
    </DirectionProvider>
  )
}
