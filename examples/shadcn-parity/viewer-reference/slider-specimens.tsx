// Every combination of the Slider for ../measured, each with one thumb since
// more change no style, and one Slider that the positions and behaviour scripts
// size and drive. It is not an example: no viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"
import type { ReactNode } from "react"

import { Slider } from "./ui/slider"

const flags = [false, true]
const specimens = (["horizontal", "vertical"] as const).flatMap(orientation =>
  flags.map(disabled => ({ orientation, disabled })))

function direction() {
  const rtl = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en"
  return rtl ? "rtl" : "ltr"
}

function Directed({ children }: { children: ReactNode }) {
  return (
    <DirectionProvider direction={direction()}>
      <div dir={direction()}>{children}</div>
    </DirectionProvider>
  )
}

// Laid out inline: the reference's style sheet only has the classes its own
// components and examples use.
export function SliderSpecimens() {
  return (
    <Directed>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 96, padding: 96 }}>
        {specimens.map(({ orientation, disabled }) => (
          <div key={`${orientation}-${disabled}`}
            style={{ display: "flex", alignItems: "center", justifyContent: "center", width: 240, height: 240 }}
            data-specimen-orientation={orientation} data-specimen-disabled={disabled}>
            <Slider orientation={orientation} disabled={disabled} dir={direction()}
              defaultValue={[50]} aria-label={`${orientation} ${disabled}`} />
          </div>
        ))}
      </div>
    </Directed>
  )
}

export function SliderPlaced() {
  const query = new URLSearchParams(location.search)
  const number = (name: string, otherwise: number) => Number(query.get(name) ?? otherwise)
  const values = (query.get("values") ?? "50").split(",").map(Number)
  return (
    <Directed>
      {/* Sized from the start: the Slider keeps its thumbs' percentages when its box is resized. */}
      <div data-placed style={{ position: "fixed", top: 200, left: 400, display: "flex", alignItems: "center", width: number("width", 320), height: number("height", 240) }}>
        <Slider dir={direction()} defaultValue={values} min={number("min", 0)} max={number("max", 100)}
          step={number("step", 1)} disabled={query.get("disabled") === "true"}
          orientation={query.get("orientation") === "vertical" ? "vertical" : "horizontal"}
          aria-label={query.get("label") ?? undefined} />
      </div>
    </Directed>
  )
}
