// Every combination of the Table's rows and cells for ../measured, and one Table
// that the positions script sizes. They are not examples: no viewer list names them.
import { DirectionProvider } from "@base-ui/react/direction-provider"
import { MoreHorizontalIcon } from "lucide-react"
import type { CSSProperties, ReactNode } from "react"

import { Button } from "./ui/button"
import { Checkbox } from "./ui/checkbox"
import {
  Table, TableBody, TableCaption, TableCell, TableFooter, TableHead, TableHeader, TableRow,
} from "./ui/table"

const flags = [false, true]
const sections = ["header", "body", "footer"] as const
const rows = sections.flatMap(section => flags.flatMap(last => flags.flatMap(selected =>
  flags.map(open => ({ section, last, selected, open })))))
const cells = (["body", "footer"] as const).flatMap(section => flags.map(checkbox => ({ section, checkbox })))

function Directed({ children }: { children: ReactNode }) {
  const dir = (new URLSearchParams(location.search).get("lang") ?? "en") !== "en" ? "rtl" : "ltr"
  return (
    <DirectionProvider direction={dir}>
      <div dir={dir}>{children}</div>
    </DirectionProvider>
  )
}

const page: CSSProperties = { display: "flex", flexWrap: "wrap", alignItems: "flex-start", gap: 48, padding: 48 }

function RowSpecimen({ section, last, selected, open }: typeof rows[number]) {
  const Section = { header: TableHeader, body: TableBody, footer: TableFooter }[section]
  const Cell = section === "header" ? TableHead : TableCell
  return (
    <Table>
      <Section>
        {[false, true].map(end => (
          // The pointer is sent to the middle, which holds text and no control.
          <TableRow key={String(end)} data-measured={end === last ? "" : undefined}
            data-state={end === last && selected ? "selected" : undefined}>
            <Cell>One</Cell>
            <Cell>A cell of text in the middle</Cell>
            <Cell>{end === last && open ? <button type="button" aria-expanded="true">Open</button> : "Two"}</Cell>
          </TableRow>
        ))}
      </Section>
    </Table>
  )
}

function CellSpecimen({ section, checkbox }: typeof cells[number]) {
  const content = (text: string) => checkbox ? <Checkbox aria-label={text} /> : text
  return (
    <Table>
      <TableCaption>Caption</TableCaption>
      <TableHeader>
        <TableRow>
          <TableHead data-measured="">{content("Head")}</TableHead>
          <TableHead>Other</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        <TableRow>
          <TableCell data-measured={section === "body" ? "" : undefined}>{content("Body")}</TableCell>
          <TableCell>Other</TableCell>
        </TableRow>
      </TableBody>
      <TableFooter>
        <TableRow>
          <TableCell data-measured={section === "footer" ? "" : undefined}>{content("Footer")}</TableCell>
          <TableCell>Other</TableCell>
        </TableRow>
      </TableFooter>
    </Table>
  )
}

// Laid out inline: the reference's style sheet only has the classes its own
// components and examples use.
export function TableSpecimens() {
  return (
    <Directed>
      <div style={page}>
        {rows.map(row => (
          <div key={Object.values(row).join("-")} style={{ width: 400 }} data-specimen-section={row.section}
            data-specimen-last={row.last} data-specimen-selected={row.selected} data-specimen-open={row.open}>
            <RowSpecimen {...row} />
          </div>
        ))}
        {cells.map(cell => (
          <div key={Object.values(cell).join("-")} style={{ width: 400 }} data-specimen-cell={cell.section}
            data-specimen-checkbox={cell.checkbox}>
            <CellSpecimen {...cell} />
          </div>
        ))}
      </div>
    </Directed>
  )
}

type Cell = {
  text?: string
  control?: "checkbox" | "button"
  className?: string
  style?: CSSProperties
  span?: number
}
type Content = { head: Cell[]; body: Cell[][]; foot?: Cell[][]; caption?: string; wrap?: boolean }

const invoices: string[][] = [
  ["INV001", "Paid", "Credit Card", "$250.00"],
  ["INV002", "Pending", "PayPal", "$150.00"],
  ["INV003", "Unpaid", "Bank Transfer", "$350.00"],
  ["INV004", "Paid", "Credit Card", "$450.00"],
  ["INV005", "Paid", "PayPal", "$550.00"],
  ["INV006", "Pending", "Bank Transfer", "$200.00"],
  ["INV007", "Unpaid", "Credit Card", "$300.00"],
]
const text = (...values: string[]): Cell[] => values.map(value => ({ text: value }))
const right = "text-right"
const medium = "font-medium"
const check: Cell = { control: "checkbox" }

const contents: Record<string, Content> = {
  demo: {
    caption: "A list of your recent invoices.",
    head: [{ text: "Invoice", className: "w-[100px]" }, ...text("Status", "Method"), { text: "Amount", className: right }],
    body: invoices.map(([id, status, method, amount]) =>
      [{ text: id, className: medium }, ...text(status, method), { text: amount, className: right }]),
    foot: [[{ text: "Total", span: 3 }, { text: "$2,500.00", className: right }]],
  },
  actions: {
    head: [...text("Product", "Price"), { text: "Actions", className: right }],
    body: [["Wireless Mouse", "$29.99"], ["Mechanical Keyboard", "$129.99"], ["USB-C Hub", "$49.99"]].map(
      ([name, price]) => [{ text: name, className: medium }, { text: price }, { control: "button", className: right }]),
  },
  plain: {
    head: text("Name", "Price", "Updates", "Id"),
    body: [1, 2, 3, 4].map(n => text(`Item 00${n}`, `10${n}`, String(n - 1), String(n))),
  },
  check: {
    head: [check, ...text("Name", "Email", "Role")],
    body: [["Ada", "ada@example.com", "Owner"], ["Grace", "grace@example.com", "Member"]].map(
      values => [check, ...text(...values)]),
  },
  fixed: {
    head: [80, 120, 200].map((width, i) => ({ text: ["One", "Two", "Three"][i], style: { width } })),
    body: [text("a", "b", "c"), text("d", "e", "f")],
  },
  two: {
    head: [{ text: "Code", style: { width: 60 } }, { text: "Name" }, { text: "Price", style: { width: 140 } }, { text: "Status" }],
    body: [text("A1", "Wireless Mouse", "$29.99", "In stock"), text("B2", "USB-C Hub", "$49.99", "Sold")],
  },
  wrap: {
    wrap: true,
    head: text("Description", "Summary", "Id"),
    body: [text(
      "The quick brown fox jumps over the lazy dog and then keeps running across the wide green field until sunset.",
      "A short note of six words.", "42")],
  },
  span: {
    head: text("Name", "Price", "Stock"),
    body: [text("Pen", "$2", "12"), text("Ink", "$5", "7"),
      [{ text: "A total line that is much wider than the two columns above it", span: 2 }, { text: "19" }]],
  },
}

// The texts once more, outside the Table: how wide each is on one line, and how
// narrow it gets where it may wrap.
function Probes({ content }: { content: Content }) {
  const list = [
    ...content.head.map(cell => ({ cell, weight: 500 })),
    ...content.body.flat().map(cell => ({ cell, weight: cell.className === medium ? 500 : 400 })),
    ...(content.foot ?? []).flat().map(cell => ({ cell, weight: 500 })),
  ].filter(({ cell }) => cell.text !== undefined)
  return (
    <div style={{ position: "fixed", top: 0, left: 0, visibility: "hidden", fontSize: 14, lineHeight: "20px" }}>
      {(["max-content", "min-content"] as const).map(width => list.map(({ cell, weight }, i) => (
        <div key={`${width}-${i}`} style={{ position: "absolute", width, fontWeight: weight, whiteSpace: content.wrap ? "normal" : "nowrap" }}>
          <span {...{ [`data-probe-${width}`]: "" }}>{cell.text}</span>
        </div>
      )))}
    </div>
  )
}

export function TablePlaced() {
  const query = new URLSearchParams(location.search)
  const content = contents[query.get("kind") ?? "demo"]
  const wrap: CSSProperties | undefined = content.wrap ? { whiteSpace: "normal" } : undefined
  const draw = (Part: typeof TableHead | typeof TableCell, row: Cell[]) => row.map((cell, i) => (
    <Part key={i} className={cell.className} colSpan={cell.span} style={{ ...wrap, ...cell.style }}>
      {cell.control === "checkbox" && <Checkbox aria-label="Select" />}
      {cell.control === "button" && (
        <Button variant="ghost" size="icon" className="size-8">
          <MoreHorizontalIcon />
          <span className="sr-only">Open menu</span>
        </Button>
      )}
      {cell.text !== undefined && <span data-text="">{cell.text}</span>}
    </Part>
  ))
  return (
    <Directed>
      <div data-placed style={{ position: "fixed", top: 40, left: 40, width: Number(query.get("width") ?? 480) }}>
        <Table>
          {content.caption && <TableCaption>{content.caption}</TableCaption>}
          <TableHeader>
            <TableRow>{draw(TableHead, content.head)}</TableRow>
          </TableHeader>
          <TableBody>
            {content.body.map((row, i) => <TableRow key={i}>{draw(TableCell, row)}</TableRow>)}
          </TableBody>
          {content.foot && (
            <TableFooter>
              {content.foot.map((row, i) => <TableRow key={i}>{draw(TableCell, row)}</TableRow>)}
            </TableFooter>
          )}
        </Table>
      </div>
      <Probes content={content} />
    </Directed>
  )
}
