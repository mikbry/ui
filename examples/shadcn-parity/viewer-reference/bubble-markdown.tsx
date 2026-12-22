import { Streamdown, type ExtraProps } from "streamdown"
import type { ComponentProps } from "react"
import { cn } from "cn"

function InlineCode({ node: _node, className, ...props }: ComponentProps<"code"> & ExtraProps) {
  return <code className={cn("rounded-sm bg-muted px-1 py-0.5 font-mono text-[0.9em]", className)} {...props} />
}

const components = { code: InlineCode }

export function Markdown({ children }: { children: string }) {
  return <Streamdown data-slot="markdown" className="cn-markdown w-full min-w-0 overflow-hidden" mode="static" controls={false} components={components}>{children}</Streamdown>
}
