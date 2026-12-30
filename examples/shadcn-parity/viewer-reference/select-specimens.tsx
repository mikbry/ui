// Every combination of the Select for ../measured: closed triggers, lists to
// open, and one list that the positions script places. It is not an example:
// no viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"
import type { ReactNode } from "react"

import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "./ui/select"
import { Field } from "./ui/field"

const flags = [false, true]
const sides = ["bottom", "top", "left", "right", "inline-start", "inline-end"] as const

type Entry = { value: string; label: string; disabled?: boolean; item?: string }
const fruits: Entry[] = [
  { value: "apple", label: "Apple", item: "other" },
  { value: "banana", label: "Banana", item: "chosen" },
  { value: "grapes", label: "Grapes", item: "disabled", disabled: true },
]
const vegetables: Entry[] = [
  { value: "carrot", label: "Carrot" },
  { value: "broccoli", label: "Broccoli" },
]
const long: Entry[] = Array.from({ length: 40 }, (_, i) => ({ value: `n${i}`, label: `Number ${i + 1}` }))

function direction() {
  const rtl = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en"
  return rtl ? "rtl" : "ltr"
}

const items = (list: Entry[]) => list.map(entry => (
  <SelectItem key={entry.value} value={entry.value} disabled={entry.disabled} data-item={entry.item}>
    {entry.label}
  </SelectItem>
))

function Groups() {
  return (
    <>
      <SelectGroup data-group="first">
        <SelectLabel data-heading="first">Fruits</SelectLabel>
        {items(fruits)}
      </SelectGroup>
      <SelectSeparator />
      <SelectGroup>
        <SelectLabel>Vegetables</SelectLabel>
        {items(vegetables)}
      </SelectGroup>
    </>
  )
}

type Specimen = {
  data: Record<string, string>
  list: "groups" | "long"
  value: string | null
  align?: boolean
  side?: (typeof sides)[number]
  size?: "default" | "sm"
  width?: string
  disabled?: boolean
  invalid?: boolean
  field?: boolean
}

// The data attributes are on the trigger's wrapper and on the list, which is
// drawn in a portal.
function One({ data, list, value, align = false, side, size, width, disabled, invalid }: Specimen) {
  const dir = direction()
  const entries = list === "long" ? long : [...fruits, ...vegetables]
  return (
    <Select items={entries} defaultValue={value} disabled={disabled}>
      <SelectTrigger size={size} className={width} dir={dir} aria-invalid={invalid || undefined}
        aria-label={Object.values(data).join(" ")}>
        <SelectValue placeholder="Choose one" />
      </SelectTrigger>
      <SelectContent dir={dir} alignItemWithTrigger={align} side={side} {...data}>
        {list === "long" ? <SelectGroup data-group="first">{items(long)}</SelectGroup> : <Groups />}
      </SelectContent>
    </Select>
  )
}

const specimens: Specimen[] = [
  ...(["default", "sm"] as const).flatMap(size => ["chosen", "placeholder"].flatMap(value =>
    flags.flatMap(disabled => flags.flatMap(invalid => (invalid ? flags : [false]).map(field => ({
      data: {
        "data-trigger-size": size, "data-trigger-value": value,
        "data-trigger-disabled": String(disabled), "data-trigger-invalid": String(invalid),
        "data-trigger-field": String(field),
      },
      list: "groups" as const,
      value: value === "chosen" ? "banana" : null,
      size, disabled, invalid, field,
    })))))),
  ...(["groups", "long"] as const).flatMap(list => flags.map(align => ({
    data: { "data-list": list, "data-list-align": String(align) },
    list, align,
    value: list === "long" ? "n20" : "banana",
    width: "w-48",
  }))),
  ...sides.flatMap(side => flags.map(align => ({
    data: { "data-side-wanted": side, "data-side-align": String(align) },
    list: "groups" as const, side, align,
    value: "banana",
    width: "w-48",
  }))),
]

function Directed({ children }: { children: ReactNode }) {
  return (
    <DirectionProvider direction={direction()}>
      <div dir={direction()}>{children}</div>
    </DirectionProvider>
  )
}

const place = (specimen: Specimen) => {
  const id = Object.values(specimen.data).join("-")
  const one = <One {...specimen} />
  return <div key={id} {...specimen.data}>{specimen.field ? <Field data-invalid><div>{one}</div></Field> : one}</div>
}

export function SelectSpecimens() {
  const closed = specimens.filter(({ data }) => "data-trigger-size" in data)
  const listed = specimens.filter(({ data }) => !("data-trigger-size" in data))
  return (
    <Directed>
      <div className="grid grid-cols-4 justify-items-center gap-12 px-72 pt-96">{closed.map(place)}</div>
      {/* In the middle, with room above and below, so that no side is flipped. */}
      <div className="flex flex-col items-center gap-96 py-96">{listed.map(place)}</div>
    </Directed>
  )
}

export function SelectPlaced() {
  const query = new URLSearchParams(location.search)
  const list = query.get("list") === "long" ? "long" : "groups"
  const entries = list === "long" ? long : [...fruits, ...vegetables]
  const at = { first: 0, middle: Math.floor(entries.length / 2), last: entries.length - 1 }[query.get("chosen") ?? ""]
  return (
    <Directed>
      {/* The script moves this box before it opens the list. */}
      <div data-placed style={{ position: "fixed" }}>
        <One data={{ "data-placed-list": list }} list={list} width="w-48"
          align={query.get("align") === "true"} value={at === undefined ? null : entries[at].value} />
      </div>
    </Directed>
  )
}
