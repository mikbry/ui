import { Button } from "../ui/button"
import { Field } from "../ui/field"
import { Input } from "../ui/input"

export function InputInline() {
  return (
    <Field orientation="horizontal">
      <Input type="search" aria-label="Search" placeholder="Search..." />
      <Button>Search</Button>
    </Field>
  )
}
