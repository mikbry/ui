import { ArrowUpIcon } from "lucide-react"

import { Button } from "../ui/button"

export default function ButtonRounded() {
  return (
    <div className="flex gap-2">
      <Button className="rounded-full">Get Started</Button>
      <Button variant="outline" size="icon" aria-label="Submit" className="rounded-full">
        <ArrowUpIcon />
      </Button>
    </div>
  )
}
