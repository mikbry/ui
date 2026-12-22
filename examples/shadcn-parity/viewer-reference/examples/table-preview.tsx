import {
  Table,
  TableBody,
  TableCell,
  TableFooter,
  TableHead,
  TableHeader,
  TableRow,
} from "../ui/table"

const members = [
  { name: "Ada Lovelace", status: "Active", role: "Admin" },
  { name: "Grace Hopper", status: "Invited", role: "Member" },
  { name: "Alan Turing", status: "Active", role: "Member" },
]

export function TablePreview() {
  return (
    <div data-example="preview">
      <Table aria-label="Members">
        <TableHeader>
          <TableRow>
            <TableHead className="w-40">Name</TableHead>
            <TableHead className="w-24">Status</TableHead>
            <TableHead>Role</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {members.map(({ name, status, role }) => (
            <TableRow key={name}>
              <TableCell>{name}</TableCell>
              <TableCell>{status}</TableCell>
              <TableCell>{role}</TableCell>
            </TableRow>
          ))}
        </TableBody>
        <TableFooter>
          <TableRow>
            <TableCell>Total</TableCell>
            <TableCell />
            <TableCell>{members.length} members</TableCell>
          </TableRow>
        </TableFooter>
      </Table>
    </div>
  )
}
