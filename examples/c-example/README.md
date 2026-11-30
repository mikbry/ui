# mikui C Example

This example demonstrates how to use mikui from C code to create a cross-platform console application.

## Features

- Pure C implementation using the mikui C API
- Cross-platform console UI
- Error handling with detailed messages
- Memory management with proper cleanup
- Multiple UI components (views, text, buttons)

## Building

### Prerequisites

- Rust toolchain (to build the mikui library)
- C compiler (gcc, clang, etc.)
- Make (optional)

### Using Make

```bash
# Build and run
make run

# Just build
make

# Clean
make clean
```

### Manual Build

```bash
# First, build the Rust library
cd ../..
cargo build --release -p mikui-c

# Then build the C example
cd examples/c-example
gcc -std=c11 -Wall -Wextra -O2 \
    -I../../crates/c/include \
    main.c \
    -L../../target/release \
    -lmikui_c -ldl -lpthread -lm \
    -o mikui_c_example
```

## Code Structure

The example creates a complete UI application with:

1. **Application initialization**: `mikui_app_new()`
2. **UI component hierarchy**:
   - Main container view
   - Header with title and subtitle
   - Hero section with large text
   - Button showcase with different variants
3. **Error handling**: Comprehensive error checking
4. **Resource cleanup**: Proper memory management

## Key Concepts

### Error Handling

```c
void check_result(MikuiResult result, const char* operation) {
    if (result.code != 0) {
        fprintf(stderr, "Error in %s: %s\n", operation, result.message);
        if (result.message) {
            mikui_free_error_message((char*)result.message);
        }
        exit(1);
    }
}
```

### Component Creation (Sprint 4 handle-based API)

The pre-Sprint-4 flat `mikui_app_add_*` shape (returning `MikuiResult` with no
nesting) was replaced by the nested handle API: every constructor takes a
parent `MikuiNodeId` and returns the new child's id. See `main.c` for the
full example.

```c
MikuiNodeId root = mikui_app_root(app);
MikuiNodeId container = mikui_app_view_child(app, root, "flex-1 container mx-auto");
mikui_app_text_child(app, container, "Hello, World!",
                    MIKUI_TEXT_HEADING_1, "text-xl font-bold");

MikuiActionId on_click = mikui_app_register_callback(app, &on_button_press, NULL);
mikui_app_button_child(app, container, "Click me!", MIKUI_BUTTON_PRIMARY, "", on_click);
```

The returned `MikuiNodeId` carries an `(index, generation)` pair — passing a
stale or fabricated handle to a later `*_child` call returns
`MikuiNodeId{UINT32_MAX, UINT32_MAX}` (the `invalid_node` sentinel) instead
of aborting across the FFI boundary.

### Resource Management

```c
// Create application
MikuiApp* app = mikui_app_new();
if (!app) {
    fprintf(stderr, "Failed to create mikui application\n");
    return 1;
}

// ... use application ...

// Always clean up
mikui_app_free(app);
```

## Button Variants

The example demonstrates all button variants:

- `MIKUI_BUTTON_PRIMARY` - Primary action button
- `MIKUI_BUTTON_SECONDARY` - Secondary action button  
- `MIKUI_BUTTON_DESTRUCTIVE` - Destructive action (delete, etc.)
- `MIKUI_BUTTON_OUTLINE` - Outlined button
- `MIKUI_BUTTON_GHOST` - Minimal ghost button
- `MIKUI_BUTTON_LINK` - Link-style button

## CSS Classes

The example uses Tailwind-style CSS classes for styling:

- **Layout**: `flex-1`, `container`, `mx-auto`
- **Spacing**: `px-4`, `py-8`, `mb-12`, `gap-4`
- **Typography**: `text-xl`, `text-4xl`, `font-bold`, `font-semibold`
- **Colors**: `text-foreground`, `text-muted-foreground`
- **Borders**: `border-b`, `rounded-lg`, `border`

## Running

```bash
./mikui_c_example
```

The application will display a terminal-based UI with navigation using arrow keys, Enter to interact, and 'q' to quit.

## Troubleshooting

### Build Issues

1. **Missing header**: Make sure to build the Rust library first
2. **Linking errors**: Check library paths and ensure all dependencies are available
3. **Runtime errors**: Verify the library was built with the correct features

### Platform-Specific Notes

- **Linux**: May need to install `build-essential` package
- **macOS**: Requires Xcode command line tools
- **Windows**: MSVC or MinGW-w64 required (coming soon)