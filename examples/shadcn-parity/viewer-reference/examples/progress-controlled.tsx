"use client"

import * as React from "react"

import { Progress } from "../ui/progress"
import { Slider } from "../ui/slider"

export function ProgressControlled() {
  const [value, setValue] = React.useState(50)
  // The pinned wrapper needs one array entry to render a single thumb.
  const sliderValue = [value]

  return (
    <div className="flex w-full max-w-sm flex-col gap-4">
      <Progress value={value} className="w-full" />
      <Slider
        value={sliderValue}
        onValueChange={(next) => setValue(typeof next === "number" ? next : next[0])}
        min={0}
        max={100}
        step={1}
      />
    </div>
  )
}
