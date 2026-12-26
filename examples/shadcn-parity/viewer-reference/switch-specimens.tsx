// Every combination of the Switch, on its own and in a choice card, for
// ../measured. It is not an example: no viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"

import { Field, FieldContent, FieldDescription, FieldLabel, FieldTitle } from "./ui/field"
import { Switch } from "./ui/switch"
import { Switch as SwitchRtl } from "./ui/switch-rtl"

const flags = [false, true]
const specimens = (["default", "sm"] as const).flatMap(size =>
  flags.flatMap(checked => flags.flatMap(disabled => flags.flatMap(invalid => flags.map(card =>
    ({ size, checked, disabled, invalid, card }))))))

export function SwitchSpecimens() {
  const rtl = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en"
  const Control = rtl ? SwitchRtl : Switch
  const dir = rtl ? "rtl" : "ltr"
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir} className="grid grid-cols-4 gap-12 p-12">
        {specimens.map(({ size, checked, disabled, invalid, card }) => {
          const id = `s-${size}-${checked}-${disabled}-${invalid}-${card}`
          const control = (
            <Control id={id} size={size} defaultChecked={checked} disabled={disabled}
              aria-invalid={invalid || undefined} aria-label={card ? undefined : id} />
          )
          return (
            <div key={id} data-specimen-size={size} data-specimen-checked={checked}
              data-specimen-disabled={disabled} data-specimen-invalid={invalid} data-specimen-card={card}>
              {card ? (
                <FieldLabel htmlFor={id}>
                  <Field orientation="horizontal" data-disabled={disabled || undefined}
                    data-invalid={invalid || undefined}>
                    <FieldContent>
                      <FieldTitle>Title</FieldTitle>
                      <FieldDescription>Description</FieldDescription>
                    </FieldContent>
                    {control}
                  </Field>
                </FieldLabel>
              ) : control}
            </div>
          )
        })}
      </div>
    </DirectionProvider>
  )
}
