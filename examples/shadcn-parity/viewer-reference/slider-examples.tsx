import type { ReactNode } from "react"

import { SliderControlled } from "./examples/slider-controlled"
import { SliderDemo } from "./examples/slider-demo"
import { SliderDisabled } from "./examples/slider-disabled"
import { SliderMultiple } from "./examples/slider-multiple"
import { SliderRange } from "./examples/slider-range"
import { SliderRtl } from "./examples/slider-rtl"
import { SliderVertical } from "./examples/slider-vertical"

export function sliderExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <SliderDemo />,
    range: <SliderRange />,
    multiple: <SliderMultiple />,
    vertical: <SliderVertical />,
    controlled: <SliderControlled />,
    disabled: <SliderDisabled />,
    rtl: withLanguage(<SliderRtl />),
  }
}
