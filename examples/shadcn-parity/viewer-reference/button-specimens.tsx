// The combinations of the Button, for ../measured. It is not an example: no
// viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"

import { Button, buttonVariants } from "./ui/button"
import { Button as ButtonRtl, buttonVariants as buttonVariantsRtl } from "./ui/button-rtl"
import { ButtonGroup } from "./ui/button-group"
import { ButtonGroup as ButtonGroupRtl } from "./button-group-rtl"
import { Field, FieldLabel } from "./ui/field"
import { Input } from "./ui/input"
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "./ui/input-group"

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

// Links drawn as buttons, with the classes unmerged, as button-render has them.
const linkLooks = variants.flatMap(variant => flags.flatMap(invalid =>
  flags.flatMap(popup => flags.map(expanded => ({ variant, invalid, popup, expanded })))))
const linkMeasures = sizes.flatMap(size => (["none", "start", "end"] as const).map(icon => ({ size, icon })))

// A Button inside a Field, a Button Group or an Input Group, all of one width.
const mixes = (["field-invalid", "field-disabled", "group-invalid", "input-action-invalid",
  "input-group-invalid"] as const).flatMap(mix =>
  (["default", "outline"] as const).map(variant => ({ mix, variant })))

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
  const Group = rtl ? ButtonGroupRtl : ButtonGroup
  const dir = rtl ? "rtl" : "ltr"
  const classes = rtl ? buttonVariantsRtl : buttonVariants
  const content = (size: string, icon: string) => (
    <>
      {icon === "start" && <Mark at="start" />}
      {!size.startsWith("icon") && "Button"}
      {icon === "end" && <Mark at="end" />}
      {icon === "none" && <Mark />}
    </>
  )
  const mixed = (mix: (typeof mixes)[number]["mix"], variant: "default" | "outline") => {
    if (mix === "field-invalid" || mix === "field-disabled") {
      const disabled = mix === "field-disabled"
      return (
        <Field data-invalid={!disabled || undefined} data-disabled={disabled || undefined}>
          <FieldLabel>Label</FieldLabel>
          <Group>
            <Input aria-label="Value" aria-invalid={!disabled || undefined} disabled={disabled} />
            <Control variant={variant} disabled={disabled}>Button</Control>
          </Group>
        </Field>
      )
    }
    if (mix === "group-invalid") {
      return (
        <Group>
          <Control variant={variant}>Button</Control>
          <Control variant={variant} aria-invalid>Button</Control>
          <Control variant={variant}>Button</Control>
        </Group>
      )
    }
    const action = mix === "input-action-invalid"
    return (
      <InputGroup>
        <InputGroupInput aria-label="Value" aria-invalid={!action || undefined} />
        <InputGroupAddon align="inline-end">
          <InputGroupButton variant={variant} aria-invalid={action || undefined}>Button</InputGroupButton>
        </InputGroupAddon>
      </InputGroup>
    )
  }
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
              {group ? <Group>{button}</Group> : button}
            </div>
          )
        })}
        {places.map(({ position, orientation }) => {
          const measured = <Control variant="outline" data-measured="">Button</Control>
          const other = <Control variant="outline">Button</Control>
          return (
            <div key={`${position}-${orientation}`} data-specimen-position={position}
              data-specimen-orientation={orientation}>
              <Group orientation={orientation}>
                {(position === "middle" || position === "last") && other}
                {measured}
                {(position === "first" || position === "middle") && other}
              </Group>
            </div>
          )
        })}
        {pairs.map(({ variant, size }) => (
          <div key={`${variant}-${size}`} data-pair-variant={variant} data-pair-size={size}>
            <Control variant={variant} size={size}>{content(size, "none")}</Control>
          </div>
        ))}
        {linkLooks.map(({ variant, invalid, popup, expanded }) => (
          <div key={`link-${variant}-${invalid}-${popup}-${expanded}`} data-link-variant={variant}
            data-link-invalid={invalid} data-link-popup={popup} data-link-expanded={expanded}>
            <a href="#" className={classes({ variant })} aria-invalid={invalid || undefined}
              aria-haspopup={popup ? "menu" : undefined} aria-expanded={expanded}>
              Button
            </a>
          </div>
        ))}
        {linkMeasures.map(({ size, icon }) => (
          <div key={`link-${size}-${icon}`} data-link-size={size} data-link-icon={icon}>
            <a href="#" className={classes({ size })} data-size={size}>{content(size, icon)}</a>
          </div>
        ))}
        {mixes.map(({ mix, variant }) => (
          <div key={`${mix}-${variant}`} data-mix={mix} data-mix-variant={variant}
            style={{ gridColumn: "1 / -1", width: 320 }}>
            {mixed(mix, variant)}
          </div>
        ))}
        {(["ghost", "outline", "default"] as const).map(variant => (
          <div key={`action-${variant}`} data-action-variant={variant} style={{ gridColumn: "1 / -1", width: 320 }}>
            <InputGroup>
              <InputGroupInput aria-label="Value" />
              <InputGroupAddon align="inline-end">
                <InputGroupButton variant={variant}>Button</InputGroupButton>
              </InputGroupAddon>
            </InputGroup>
          </div>
        ))}
      </div>
    </DirectionProvider>
  )
}
