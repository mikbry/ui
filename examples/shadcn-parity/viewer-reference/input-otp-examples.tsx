import type { ReactNode } from "react"

import { InputOTPAlphanumeric } from "./examples/input-otp-alphanumeric"
import InputOTPControlled from "./examples/input-otp-controlled"
import { InputOTPDemo } from "./examples/input-otp-demo"
import { InputOTPDisabled } from "./examples/input-otp-disabled"
import { InputOTPForm } from "./examples/input-otp-form"
import { InputOTPFourDigits } from "./examples/input-otp-four-digits"
import { InputOTPInvalid } from "./examples/input-otp-invalid"
import { InputOTPPattern } from "./examples/input-otp-pattern"
import { InputOTPRtl } from "./examples/input-otp-rtl"
import InputOTPWithSeparator from "./examples/input-otp-separator"

export function inputOtpExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <InputOTPDemo />,
    pattern: <InputOTPPattern />,
    separator: <InputOTPWithSeparator />,
    disabled: <InputOTPDisabled />,
    controlled: <InputOTPControlled />,
    invalid: <InputOTPInvalid />,
    "four-digits": <InputOTPFourDigits />,
    alphanumeric: <InputOTPAlphanumeric />,
    form: <InputOTPForm />,
    rtl: withLanguage(<InputOTPRtl />),
  }
}
