// The combinations of the Button, for ../measured. It is not an example: no
// viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"

import { Button } from "./ui/button"
import { Button as ButtonRtl } from "./ui/button-rtl"
import { ButtonGroup } from "./ui/button-group"

const flags = [false, true]
const variants = ["default", "outline", "secondary", "ghost", "destructive", "link"] as const
const sizes = ["default", "xs", "sm", "lg", "icon", "icon-xs", "icon-sm", "icon-lg"] as const

const looks = variants.flatMap(variant => flags.flatMap(disabled => flags.flatMap(invalid =>
  flags.flatMap(popup => flags.map(expanded => ({ variant, disabled, invalid, popup, expanded }))))))
const measures = sizes.flatMap(size => (["none", "start", "end"] as const).flatMap(icon =>
  flags.map(group => ({ size, icon, group }))))
const places = (["first", "middle", "last", "only"] as const).flatMap(position =>
  (["horizontal", "vertical"] as const).map(orientation => ({ position, orientation })))
// A few sizes under other variants, to show that the two do not meet.
const pairs = (["outline", "destructive", "link"] as const).flatMap(variant =>
  (["xs", "lg", "icon-sm"] as const).map(size => ({ variant, size })))

function Mark({ at }: { at?: "start" | "end" }) {
  return (
    <svg data-icon={at && `inline-${at}`} viewBox="0 0 24 24" fill="none" stroke="currentColor">
      <path d="M5 12h14" />
    </svg>
  )
}

export function ButtonSpecimens() {
  const rtl = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en"
  const Control = rtl ? ButtonRtl : Button
  const dir = rtl ? "rtl" : "ltr"
  const content = (size: string, icon: string) => (
    <>
      {icon === "start" && <Mark at="start" />}
      {!size.startsWith("icon") && "Button"}
      {icon === "end" && <Mark at="end" />}
      {icon === "none" && <Mark />}
    </>
  )
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir} className="grid grid-cols-8 items-start gap-8 p-8">
        {looks.map(({ variant, disabled, invalid, popup, expanded }) => (
          <div key={`${variant}-${disabled}-${invalid}-${popup}-${expanded}`} data-specimen-variant={variant}
            data-specimen-disabled={disabled} data-specimen-invalid={invalid} data-specimen-popup={popup}
            data-specimen-expanded={expanded}>
            <Control variant={variant} disabled={disabled} aria-invalid={invalid || undefined}
              aria-haspopup={popup ? "menu" : undefined} aria-expanded={expanded}>
              Button
            </Control>
          </div>
        ))}
        {measures.map(({ size, icon, group }) => {
          const button = <Control size={size}>{content(size, icon)}</Control>
          return (
            <div key={`${size}-${icon}-${group}`} data-specimen-size={size} data-specimen-icon={icon}
              data-specimen-group={group}>
              {group ? <ButtonGroup>{button}</ButtonGroup> : button}
            </div>
          )
        })}
        {places.map(({ position, orientation }) => {
          const measured = <Control variant="outline" data-measured="">Button</Control>
          const other = <Control variant="outline">Button</Control>
          return (
            <div key={`${position}-${orientation}`} data-specimen-position={position}
              data-specimen-orientation={orientation}>
              <ButtonGroup orientation={orientation}>
                {(position === "middle" || position === "last") && other}
                {measured}
                {(position === "first" || position === "middle") && other}
              </ButtonGroup>
            </div>
          )
        })}
        {pairs.map(({ variant, size }) => (
          <div key={`${variant}-${size}`} data-pair-variant={variant} data-pair-size={size}>
            <Control variant={variant} size={size}>{content(size, "none")}</Control>
          </div>
        ))}
      </div>
    </DirectionProvider>
  )
}
