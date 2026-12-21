import { CircleFadingArrowUpIcon } from "lucide-react"

import { Button } from "../ui/button"

export default function ButtonIcon() {
  return (
    <Button variant="outline" size="icon" aria-label="Upload">
      <CircleFadingArrowUpIcon />
    </Button>
  )
}
