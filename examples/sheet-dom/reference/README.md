# Pinned public Sheet reference

`sheet.tsx`, `globals.css` and `LICENSE` are unmodified bytes from
[shadcn-ui/ui at 0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4](https://github.com/shadcn-ui/ui/tree/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4).
The exact public URLs and SHA-256 digests are recorded in `sources.json`.
`build.mjs` verifies those digests before compiling anything.

The build extracts the upstream globals' `:root`, `.dark` and `@theme inline`
blocks. It compiles the actual Sheet classes with Tailwind and tw-animate-css,
omitting unrelated docs layout, font downloads and docs-only imports. The
archived originals are never rewritten. `cn.ts` uses real clsx/tailwind-merge.
`entry.tsx` supplies the standalone fixture's labels and ordinary DOM content;
it uses the upstream Sheet, SheetContent, SheetTitle and SheetTrigger with
their default styles and Radix behavior. No classes are added to SheetContent
to adjust width, scroll, padding, Close or focus behavior.

The fixture restores ordinary host content styles after Tailwind preflight.
The Mikui pane retains its existing browser defaults and host CSS; the reference
retains Tailwind's baseline. Host form controls and heading typography are
therefore context, not independent Input/Button/Title parity claims.

React, Radix, Lucide, Tailwind, bundler and PNG decoder versions are fixed in
`package.json` and `package-lock.json`. These are reproducibility choices,
not an assertion about the upstream docs deployment's dependency versions.
There is no CDN, runtime network dependency or shared parity-harness import.

From the repository root:

```sh
npm ci --prefix examples/sheet-dom/reference
node examples/sheet-dom/reference/build.mjs
```

Generated files live under `target/sheet-reference/` and local `dist/`.
