import CalendarBasic from "./examples/calendar-basic"
import { CalendarBookedDates } from "./examples/calendar-booked-dates"
import { CalendarCaption } from "./examples/calendar-caption"
import { CalendarCustomDays } from "./examples/calendar-custom-days"
import CalendarDemo from "./examples/calendar-demo"
import CalendarHijri from "./examples/calendar-hijri"
import { CalendarWithPresets } from "./examples/calendar-presets"
import { CalendarRange } from "./examples/calendar-range"
import { CalendarRtl } from "./examples/calendar-rtl"
import { CalendarWithTime } from "./examples/calendar-time"
import { CalendarWeekNumbers } from "./examples/calendar-week-numbers"
import type { ReactNode } from "react"

export function calendarExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <CalendarDemo />,
    hijri: <CalendarHijri />,
    basic: <CalendarBasic />,
    range: <CalendarRange />,
    caption: <CalendarCaption />,
    presets: <CalendarWithPresets />,
    time: <CalendarWithTime />,
    "booked-dates": <CalendarBookedDates />,
    "custom-days": <CalendarCustomDays />,
    "week-numbers": <CalendarWeekNumbers />,
    rtl: withLanguage(<CalendarRtl />),
  }
}
