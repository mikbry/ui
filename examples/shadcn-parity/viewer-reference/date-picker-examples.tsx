import { DatePickerDemo } from "./examples/date-picker-demo"
import { DatePickerSimple as DatePickerBasic } from "./examples/date-picker-basic"
import { DatePickerWithRange } from "./examples/date-picker-range"
import { DatePickerSimple as DatePickerDob } from "./examples/date-picker-dob"
import { DatePickerInput } from "./examples/date-picker-input"
import { DatePickerTime } from "./examples/date-picker-time"
import { DatePickerNaturalLanguage } from "./examples/date-picker-natural-language"
import { DatePickerRtl } from "./examples/date-picker-rtl"

export const datePickerExamples = {
  demo: <DatePickerDemo />,
  basic: <DatePickerBasic />,
  range: <DatePickerWithRange />,
  dob: <DatePickerDob />,
  input: <DatePickerInput />,
  time: <DatePickerTime />,
  "natural-language": <DatePickerNaturalLanguage />,
  rtl: <DatePickerRtl />,
}
