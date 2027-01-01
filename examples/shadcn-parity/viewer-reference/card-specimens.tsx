// Every combination of the Card for ../measured, and one Card that the positions
// script sizes. It is not an example: no viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"
import type { ReactNode } from "react"

import {
  Card, CardAction, CardContent, CardDescription, CardFooter, CardHeader, CardTitle,
} from "./ui/card"

const sizes = ["default", "sm"] as const
const flags = [false, true]
const specimens = sizes.flatMap(size => flags.flatMap(footer => flags.flatMap(cover =>
  flags.flatMap(action => flags.map(description => ({ size, footer, cover, action, description }))))))

const descriptions: Record<string, string> = {
  short: "Description",
  long: "A description long enough to wrap onto a second line, both in the wide Card and in the narrow one.",
}

function Directed({ children }: { children: ReactNode }) {
  const dir = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en" ? "rtl" : "ltr"
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir}>{children}</div>
    </DirectionProvider>
  )
}

type Props = {
  size: "default" | "sm"
  footer: boolean
  cover?: boolean
  action: boolean
  description?: string
}

function Specimen({ size, footer, cover, action, description }: Props) {
  return (
    <Card size={size}>
      {/* The first child, so that the component's own cover rules apply. */}
      {cover && <img src="../assets/shadcn1.png" alt="" style={{ width: "100%", height: 96, objectFit: "cover" }} />}
      <CardHeader>
        <CardTitle>Title</CardTitle>
        {description && <CardDescription>{description}</CardDescription>}
        {action && <CardAction>Action</CardAction>}
      </CardHeader>
      <CardContent>Content</CardContent>
      {footer && <CardFooter>Footer</CardFooter>}
    </Card>
  )
}

// Laid out inline: the reference's style sheet only has the classes its own
// components and examples use.
export function CardSpecimens() {
  return (
    <Directed>
      <div style={{ display: "flex", flexWrap: "wrap", alignItems: "flex-start", gap: 48, padding: 48 }}>
        {specimens.map(({ size, footer, cover, action, description }) => (
          <div key={`${size}-${footer}-${cover}-${action}-${description}`} style={{ width: 320 }}
            data-specimen-size={size} data-specimen-footer={footer} data-specimen-cover={cover}
            data-specimen-action={action} data-specimen-description={description}>
            <Specimen size={size} footer={footer} cover={cover} action={action}
              description={description ? descriptions.short : undefined} />
          </div>
        ))}
      </div>
    </Directed>
  )
}

export function CardPlaced() {
  const query = new URLSearchParams(location.search)
  return (
    <Directed>
      <div data-placed style={{ position: "fixed", top: 100, left: 400, width: Number(query.get("width") ?? 384) }}>
        <Specimen size={query.get("size") === "sm" ? "sm" : "default"} action={query.get("action") === "true"}
          footer={query.get("footer") === "true"} description={descriptions[query.get("description") ?? "none"]} />
      </div>
    </Directed>
  )
}
