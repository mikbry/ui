// The places of the Spinner, for ../measured. It is not an example: no viewer
// list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"

import { Badge } from "./ui/badge"
import { Badge as BadgeRtl } from "./ui/badge-rtl"
import { Button } from "./ui/button"
import { Button as ButtonRtl } from "./ui/button-rtl"
import { ButtonGroup } from "./ui/button-group"
import { ButtonGroup as ButtonGroupRtl } from "./button-group-rtl"
import { Field, FieldLabel } from "./ui/field"
import { Field as FieldRtl, FieldLabel as FieldLabelRtl } from "./ui/field-rtl"
import { Spinner } from "./ui/spinner"

const textSizes = ["default", "xs", "sm", "lg"] as const
const iconSizes = ["icon-xs", "icon-sm", "icon", "icon-lg"] as const

export function SpinnerSpecimens() {
  const rtl = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en"
  const Control = rtl ? ButtonRtl : Button
  const Mark = rtl ? BadgeRtl : Badge
  const Group = rtl ? ButtonGroupRtl : ButtonGroup
  const Box = rtl ? FieldRtl : Field
  const Label = rtl ? FieldLabelRtl : FieldLabel
  const dir = rtl ? "rtl" : "ltr"
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir} className="grid grid-cols-4 items-start gap-8 p-8">
        <div data-specimen-place="alone">
          <Spinner />
        </div>
        {textSizes.map(size => (
          <div key={size} data-specimen-place={size}>
            <Control size={size}>
              <Spinner data-icon="inline-start" />
              Button
            </Control>
          </div>
        ))}
        {textSizes.map(size => (
          <div key={size} data-specimen-end={size}>
            <Control size={size}>
              Button
              <Spinner data-icon="inline-end" />
            </Control>
          </div>
        ))}
        {iconSizes.map(size => (
          <div key={size} data-specimen-place={size}>
            <Control size={size}>
              <Spinner />
            </Control>
          </div>
        ))}
        <div data-specimen-place="badge">
          <Mark>
            <Spinner data-icon="inline-start" />
            Badge
          </Mark>
        </div>
        <div data-specimen-place="group">
          <Group>
            <Control variant="outline">
              <Spinner data-icon="inline-start" />
              Button
            </Control>
            <Control variant="outline">Button</Control>
          </Group>
        </div>
        <div data-specimen-place="field" style={{ width: 320 }}>
          <Box>
            <Label>Label</Label>
            <Spinner />
          </Box>
        </div>
      </div>
    </DirectionProvider>
  )
}
