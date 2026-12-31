// Every combination of the Card's surface and of its header, for ../measured.
// It is not an example: no viewer list names it.
import { DirectionProvider } from "@base-ui/react/direction-provider"

import {
  Card, CardAction, CardContent, CardDescription, CardFooter, CardHeader, CardTitle,
} from "./ui/card"

const sizes = ["default", "sm"] as const
const flags = [false, true]
const surfaces = sizes.flatMap(size => flags.flatMap(footer => flags.flatMap(cover =>
  flags.map(edge => ({ size, footer, cover, edge })))))
const headers = sizes.flatMap(size => flags.flatMap(action => flags.map(description =>
  ({ size, action, description }))))

export function CardSpecimens() {
  const dir = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en" ? "rtl" : "ltr"
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir} className="grid grid-cols-4 items-start gap-12 p-12">
        {surfaces.map(({ size, footer, cover, edge }) => (
          <div key={`${size}-${footer}-${cover}-${edge}`} data-specimen="surface" data-specimen-size={size}
            data-specimen-footer={footer} data-specimen-cover={cover} data-specimen-edge={edge}>
            <Card size={size}>
              {/* The first child, so that the component's own cover rules apply. */}
              {cover && <img src="../assets/shadcn1.png" alt="" className="h-24 w-full object-cover" />}
              {edge ? (
                // Edge to edge is the caller's markup, as in the edge-to-edge example.
                <CardContent className="-mb-(--card-spacing)">
                  <div data-specimen-bleed="" className="-mx-(--card-spacing) border-t bg-muted/50 px-(--card-spacing) py-4">
                    Content
                  </div>
                </CardContent>
              ) : <CardContent>Content</CardContent>}
              {footer && <CardFooter>Footer</CardFooter>}
            </Card>
          </div>
        ))}
        {headers.map(({ size, action, description }) => (
          <div key={`${size}-${action}-${description}`} data-specimen="header" data-specimen-size={size}
            data-specimen-action={action} data-specimen-description={description}>
            <Card size={size}>
              <CardHeader>
                <CardTitle>Title</CardTitle>
                {description && <CardDescription>Description</CardDescription>}
                {action && <CardAction>Action</CardAction>}
              </CardHeader>
            </Card>
          </div>
        ))}
      </div>
    </DirectionProvider>
  )
}
