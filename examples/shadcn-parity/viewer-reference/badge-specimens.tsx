// The combinations of the Badge, for ../measured. It is not an example: no
// viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"

import { Badge } from "./ui/badge"
import { Badge as BadgeRtl } from "./ui/badge-rtl"

const flags = [false, true]
const variants = ["default", "secondary", "destructive", "outline", "ghost", "link"] as const

const looks = variants.flatMap(variant => flags.flatMap(linked =>
  flags.map(invalid => ({ variant, linked, invalid }))))
const measures = flags.flatMap(start => flags.map(end => ({ start, end })))
// A few variants with icons, to show that the two do not meet.
const pairs = (["outline", "destructive", "ghost", "link"] as const).flatMap(variant =>
  flags.flatMap(linked => measures.map(icons => ({ variant, linked, ...icons }))))

function Mark({ at }: { at: "start" | "end" }) {
  return (
    <svg data-icon={`inline-${at}`} viewBox="0 0 24 24" fill="none" stroke="currentColor">
      <path d="M5 12h14" />
    </svg>
  )
}

export function BadgeSpecimens() {
  const rtl = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en"
  const Control = rtl ? BadgeRtl : Badge
  const dir = rtl ? "rtl" : "ltr"
  const link = (linked: boolean) => linked ? <a href="#" /> : undefined
  const content = (start: boolean, end: boolean) => (
    <>
      {start && <Mark at="start" />}
      Badge
      {end && <Mark at="end" />}
    </>
  )
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir} className="grid grid-cols-8 items-start gap-8 p-8">
        {looks.map(({ variant, linked, invalid }) => (
          <div key={`${variant}-${linked}-${invalid}`} data-specimen-variant={variant}
            data-specimen-linked={linked} data-specimen-invalid={invalid}>
            <Control variant={variant} render={link(linked)} aria-invalid={invalid || undefined}>
              Badge
            </Control>
          </div>
        ))}
        {measures.map(({ start, end }) => (
          <div key={`${start}-${end}`} data-specimen-start={start} data-specimen-end={end}>
            <Control>{content(start, end)}</Control>
          </div>
        ))}
        {pairs.map(({ variant, linked, start, end }) => (
          <div key={`${variant}-${linked}-${start}-${end}`} data-pair-variant={variant}
            data-pair-linked={linked} data-pair-start={start} data-pair-end={end}>
            <Control variant={variant} render={link(linked)}>{content(start, end)}</Control>
          </div>
        ))}
      </div>
    </DirectionProvider>
  )
}
