# Responsive Sidebar

`mikui_core::headless::Sidebar` stores the physical edge and independent
desktop and mobile expansion values. It defaults to an expanded left desktop
panel and a closed mobile panel. Hosts select the current presentation with
`set_mode` and update its expansion with `set_open`.

`mikui_web::sidebar::WebSidebar` takes the document's shared
`WebDialogLayer`, a mounted scope, an HTML button inside that scope, a
navigation label, and caller-supplied content. Give the scope's main child
`flex: 1; min-width: 0` so it fills the space released by desktop collapse.
Set `--sidebar-width` and `--sidebar-width-mobile` on the scope to override
the default widths of 16rem and 18rem.

Below 768 CSS pixels, the Sidebar uses a labelled native modal with the
shared Dialog behavior for Tab, Escape, backdrop dismissal and focus return.
The same navigation element moves between desktop and mobile, and the button
keeps pointing to it via `aria-controls`. Its descendants retain their node
identity, values and listeners. Focus follows a moved control when it remains
available, or returns to the live button if the control becomes hidden.

Cmd+B or Ctrl+B toggles the Sidebar when focus is in its scope and the button
can act. Editable controls and other modal or Sidebar scopes retain the
keystroke. Keep the owner alive while mounted. Dropping it closes and removes
the modal, detaches the navigation, and restores the button's attributes.

See the [Web Showcase](../examples/web-showcase/README.md#sidebar-browser-check)
for left and right examples and the Chromium interaction probe.
