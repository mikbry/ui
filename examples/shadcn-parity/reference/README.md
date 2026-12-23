This is the actual Checkbox recipe from
`shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`,
`apps/v4/registry/new-york-v4/ui/checkbox.tsx`, copied without edits.
Its MIT license is included. `cn.ts` supplies the recipe's `cn` import
using real clsx/tailwind-merge. The entry point mounts the same four
construction states as the shared Mikui fixture. React, Radix, Lucide,
and the bundler are locked in `package-lock.json`; their version numbers
are reproducibility choices, not a claim about the upstream docs runtime.

Run `examples/shadcn-parity/build.sh` from the repository root. It installs
the locked dependencies when needed. No runtime CDN or manually simulated
reference clicks are used. The pinned source intentionally paints
CheckIcon for its indeterminate state too.
