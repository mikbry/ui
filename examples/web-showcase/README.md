# mikui Web Showcase

Interactive demo of mikui components running in the browser via WebAssembly.

## Prerequisites

- Rust toolchain
- wasm-pack (will be installed automatically by build script)

## Build

```bash
./build.sh
```

## Run

After building, serve the files locally:

```bash
# Using Python
python3 -m http.server 8000

# Or using Node.js
npx serve .

# Or any other static file server
```

Then open http://localhost:8000 in your browser.

## Sidebar browser check

The grouped showcase includes a left workspace Sidebar and a right project
Sidebar. After building the showcase, run the trusted keyboard and pointer
probe from the repository root with Node 22+ and Chrome.

```sh
node examples/dialog-dom/check.mjs --sidebar
```

Set `CHROME_BIN` to use a different Chromium executable. See the
[Sidebar API](../../docs/sidebar.md) for the mounting and layout contract.

## Development

The showcase demonstrates:
- Headless component architecture
- Web rendering via DOM manipulation
- State management
- Event handling
- Tailwind-like styling system
