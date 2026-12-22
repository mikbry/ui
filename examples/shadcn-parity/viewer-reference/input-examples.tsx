import type { ReactNode } from "react"

import { InputBadge } from "./examples/input-badge"
import { InputBasic } from "./examples/input-basic"
import { InputButtonGroup } from "./examples/input-button-group"
import { InputDemo } from "./examples/input-demo"
import { InputDisabled } from "./examples/input-disabled"
import { InputField } from "./examples/input-field"
import { InputFieldgroup } from "./examples/input-fieldgroup"
import { InputFile } from "./examples/input-file"
import { InputForm } from "./examples/input-form"
import { InputGrid } from "./examples/input-grid"
import { InputInline } from "./examples/input-inline"
import { InputInputGroup } from "./examples/input-input-group"
import { InputInvalid } from "./examples/input-invalid"
import { InputRequired } from "./examples/input-required"
import { InputRtl } from "./examples/input-rtl"

function narrow(child: ReactNode) {
  return <div className="w-full max-w-xs">{child}</div>
}

export function inputExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: narrow(<InputDemo />),
    basic: narrow(<InputBasic />),
    field: narrow(<InputField />),
    fieldgroup: narrow(<InputFieldgroup />),
    disabled: narrow(<InputDisabled />),
    invalid: narrow(<InputInvalid />),
    file: narrow(<InputFile />),
    inline: narrow(<InputInline />),
    grid: <InputGrid />,
    required: narrow(<InputRequired />),
    badge: narrow(<InputBadge />),
    "input-group": narrow(<InputInputGroup />),
    "button-group": narrow(<InputButtonGroup />),
    form: <InputForm />,
    rtl: narrow(withLanguage(<InputRtl />)),
  }
}
