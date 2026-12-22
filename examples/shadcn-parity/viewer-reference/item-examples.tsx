import type { ReactNode } from "react"

import { ItemAvatar } from "./examples/item-avatar"
import { ItemDemo } from "./examples/item-demo"
import { ItemDropdown } from "./examples/item-dropdown"
import { ItemGroupExample } from "./examples/item-group"
import { ItemHeaderDemo } from "./examples/item-header"
import { ItemIcon } from "./examples/item-icon"
import { ItemImage } from "./examples/item-image"
import { ItemLink } from "./examples/item-link"
import { ItemRtl } from "./examples/item-rtl"
import { ItemSizeDemo } from "./examples/item-size"
import { ItemVariant } from "./examples/item-variant"

export function itemExamples(withLanguage: (child: ReactNode) => ReactNode) {
  return {
    demo: <ItemDemo />,
    variant: <ItemVariant />,
    size: <ItemSizeDemo />,
    icon: <ItemIcon />,
    avatar: <ItemAvatar />,
    image: <ItemImage />,
    group: <ItemGroupExample />,
    header: <ItemHeaderDemo />,
    link: <ItemLink />,
    dropdown: <ItemDropdown />,
    rtl: withLanguage(<div className="w-full max-w-md"><ItemRtl /></div>),
  }
}
