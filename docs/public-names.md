# The public names of `mikui` 0.11

Use mikui through the `mikui` crate: `use mikui::prelude::*;`, or the same names
at `mikui::`. The other crates of the workspace (`mikui-core`, `mikui-runtime`
and the rest) are internal parts of mikui. Their names can change in any release.

This page lists every name that `mikui` exports. `graphics::` names need the
`wgpu` feature, which is a default feature, and `console::` names the `console`
feature. CI compares the
lists with the crate (`node .github/scripts/public-names.mjs`).

## Kept in 0.11.x

A 0.11.x release does not remove or rename these.
A function that takes or returns a name of the next section, such as
`Drawer::recipe`, can change with that name.

On the Web (wasm32) there are no threads to block: `Blocking`, `BlockingError`,
`spawn_blocking` and `Stop` are not available there.

### Application and state

- `Application`
- `Blocking`
- `BlockingError`
- `Cx`
- `MikuiError`
- `Panicked`
- `Remote`
- `Resource`
- `ResourceError`
- `run`
- `Scope`
- `spawn_blocking`
- `State`
- `StateError`
- `Stop`
- `Task`
- `TaskError`
- `Window`

### Components

- `Accordion`
- `Alert`
- `AlertDialog`
- `AspectRatio`
- `Attachment`
- `AttachmentGroup`
- `Avatar`
- `AvatarGroup`
- `Badge`
- `Breadcrumb`
- `Bubble`
- `BubbleGroup`
- `Button`
- `ButtonGroup`
- `Calendar`
- `CalendarPresets`
- `Card`
- `Carousel`
- `Chart`
- `ChartTooltip`
- `Checkbox`
- `CodeBlock`
- `Collapsible`
- `CollapsibleContent`
- `CollapsibleTrigger`
- `Combobox`
- `Command`
- `Component`
- `ContextMenu`
- `ControlledProgress`
- `DataTableView`
- `Dialog`
- `DirectionProvider`
- `Drawer`
- `DropdownMenu`
- `Empty`
- `Field`
- `FieldGroup`
- `FieldSet`
- `Form`
- `HoverCard`
- `Icon`
- `Image`
- `InputButtonGroup`
- `InputGroup`
- `InputOtp`
- `Item`
- `ItemGroup`
- `Kbd`
- `KbdGroup`
- `Label`
- `Marker`
- `MarkerGroup`
- `Menubar`
- `MenuList`
- `Message`
- `MessageGroup`
- `MessageThread`
- `NavigationMenu`
- `Pagination`
- `PaginationLinks`
- `Popover`
- `PopoverContent`
- `Progress`
- `Questionnaire`
- `RadioCards`
- `RadioFields`
- `RadioGroup`
- `RangeSlider`
- `ScrollArea`
- `SegmentedSelect`
- `Select`
- `Separator`
- `ShortcutTooltip`
- `Skeleton`
- `Slider`
- `Spinner`
- `Switch`
- `Table`
- `Tabs`
- `Text`
- `Textarea`
- `TextField`
- `ToastViewport`
- `Toggle`
- `ToggleGroup`
- `Tooltip`
- `View`

### Options and data of the components

- `AccordionItem`
- `AlertColors`
- `AlertDialogSize`
- `AlertPalette`
- `AlertVariant`
- `AnchorSide`
- `AttachmentOrientation`
- `AttachmentSize`
- `AttachmentState`
- `AvatarBadge`
- `AvatarBadgeVariant`
- `AvatarGroupCount`
- `AvatarSize`
- `BadgeColors`
- `BadgePalette`
- `BadgeSize`
- `BadgeVariant`
- `BreadcrumbList`
- `BubbleVariant`
- `ButtonGroupChild`
- `ButtonGroupOrientation`
- `ButtonIconPosition`
- `ButtonSize`
- `ButtonVariant`
- `ButtonVariantParseError`
- `CalendarDate`
- `CalendarLocale`
- `CalendarRange`
- `CardContent`
- `CardFooter`
- `CardHeader`
- `CardSize`
- `CarouselOrientation`
- `ChartCurve`
- `ChartData`
- `ChartDisplay`
- `ChartError`
- `ChartIndicator`
- `ChartKind`
- `ChartSelection`
- `ChartSeries`
- `ChartTooltipItem`
- `ClassParseError`
- `CodeAction`
- `CodeLine`
- `CodeLineVariant`
- `CodeTone`
- `ColorRole`
- `ColorTheme`
- `ComboboxAppearance`
- `CommandGroup`
- `CommandItem`
- `ContextEntry`
- `DialogWidth`
- `Direction`
- `FieldControl`
- `FieldOrientation`
- `FieldWidth`
- `IconColor`
- `IconDocument`
- `IconLabel`
- `IconStatus`
- `ImageDecodeError`
- `ImageFit`
- `ImageFitParseError`
- `ImageFormat`
- `ImageSource`
- `InputGroupAlign`
- `InputOtpKey`
- `InputOtpPattern`
- `ItemMedia`
- `ItemSize`
- `ItemSpacing`
- `ItemVariant`
- `ItemWidth`
- `MarkerVariant`
- `MenubarMenu`
- `MenubarPanel`
- `MenubarSelection`
- `MenuEntry`
- `MenuWidth`
- `MessageAlign`
- `MessageFooter`
- `NavigationMenuGroup`
- `NavigationMenuLink`
- `NavigationPanel`
- `NodeKey`
- `PaginationLink`
- `parse_svg`
- `ParseColorThemeError`
- `Point`
- `PopoverAlign`
- `PopoverFormWidth`
- `QuestionnaireAnswer`
- `QuestionnaireChoice`
- `QuestionnaireItem`
- `QuestionnaireLayout`
- `QuestionnaireShortcuts`
- `QuestionnaireStatus`
- `QuestionnaireSubmission`
- `RadioItem`
- `ReactionSide`
- `Rect`
- `SelectOption`
- `SeparatorOrientation`
- `Side`
- `Size`
- `SliderOrientation`
- `SnapPoint`
- `StyleClass`
- `SurfaceEdge`
- `SvgError`
- `SwitchSize`
- `TabItem`
- `TableAction`
- `TableCell`
- `TableController`
- `TableRow`
- `TabsOrientation`
- `TabsReading`
- `TabsVariant`
- `TextAlign`
- `TextError`
- `TextFieldKind`
- `TextSize`
- `TextSmoothing`
- `TextureHandle`
- `TextVariant`
- `TextVariantParseError`
- `TextWeight`
- `Theme`
- `ThemeMode`
- `Toast`
- `ToastId`
- `ToastPlacement`
- `ToastStack`
- `ToastTarget`
- `ToastVariant`
- `ToggleGroupItem`
- `VectorDocument`

## Exported, may change in 0.11.x

### Test helpers

- `MenuFocus`
- `MenuHarness`
- `MenuObservation`
- `run_menu_conformance`

### The one-column `DataTable` and its data

- `DataTable`
- `DataTableRow`
- `PageSelection`
- `TableSort`

### Logic without a look

The state and behavior of a component, with no drawing.

- `AccordionBuilder`
- `ButtonBuilder`
- `CarouselBuilder`
- `CarouselEvent`
- `CarouselState`
- `CheckboxBuilder`
- `ComboboxBuilder`
- `ComponentState`
- `DialogClosed`
- `DialogCloseReason`
- `DialogCloseRequest`
- `DialogOpened`
- `DialogOpenReason`
- `DrawerDrag`
- `DrawerDragSettled`
- `DropdownBuilder`
- `Event`
- `Focusable`
- `HeadlessAccordion`
- `HeadlessButton`
- `HeadlessButtonSize`
- `HeadlessCarousel`
- `HeadlessCheckbox`
- `HeadlessCombobox`
- `HeadlessDialog`
- `HeadlessDrawer`
- `HeadlessDropdown`
- `HeadlessInputOtp`
- `HeadlessMenubar`
- `HeadlessMenuList`
- `HeadlessNavigationMenu`
- `HeadlessRadioGroup`
- `HeadlessResizable`
- `HeadlessSegmentedSelect`
- `HeadlessSelect`
- `HeadlessSheet`
- `HeadlessSidebar`
- `HeadlessSlider`
- `HeadlessTabs`
- `HeadlessText`
- `HeadlessToggle`
- `InputOtpEdit`
- `KeyboardInteractable`
- `MenubarFocus`
- `MenubarKeyResult`
- `MenuListBuilder`
- `MenuListItem`
- `NavigationItem`
- `NavigationKey`
- `NavigationLayout`
- `NavigationLink`
- `NavigationOutcome`
- `NavigationTarget`
- `pagination_items`
- `PaginationItem`
- `PanelLimits`
- `RadioGroupBuilder`
- `ResizableError`
- `ResizableOrientation`
- `SegmentedSelectBuilder`
- `SelectBuilder`
- `SidebarMode`
- `SidebarSide`
- `SliderBuilder`
- `TabsBuilder`
- `TextareaEditState`
- `TextBuilder`
- `TextEditState`
- `ToggleBuilder`
- `ToggleGroupMode`
- `ToggleGroupState`
- `ToggleItemState`
- `TooltipState`

### For renderers and hosts

- `advance`
- `advance_decorative`
- `Align`
- `Anchor`
- `Animation`
- `caret_blink`
- `CARET_BLINK_HALF_PERIOD_MS`
- `caret_visible`
- `console::ConsoleResizable`
- `DismissOn`
- `DrawerRecipe`
- `ease_in_quad`
- `ease_out_quad`
- `Easing`
- `Edges`
- `EmptyRecipe`
- `FlexDirection`
- `graphics::CompositeTextSystem`
- `graphics::FontId`
- `graphics::WgpuSidebar`
- `InputEvent`
- `Justify`
- `Key`
- `Layout`
- `linear`
- `MenuRecipe`
- `NavigationDelegate`
- `NavigationIntent`
- `NodeId`
- `NoopPlatformHost`
- `OverlayEntry`
- `OverlayStack`
- `page_query` (root only)
- `place_anchored`
- `PlatformError`
- `PlatformHost`
- `PointerButton`
- `PopoverState`
- `reduced_motion`
- `replace_page_query` (root only)
- `ResolvedStyle`
- `Routed`
- `set_reduced_motion`
- `ShareRequest`
- `Style`

### Deprecated entry points

Use `Application` and `Window`.

- `app`
- `Mikui`
- `run!`

## Not exported

Public items of the workspace that `mikui` does not export, each with the reason.
A path that starts with another crate name is where the item is defined.

### Components

- `mikui_core::components::MessageScroller`: it does not keep its state in a view yet.

### Types for renderers and hosts

- `mikui_runtime::tree::AppTree`: the live tree that renderers read (`ToastViewport::placement`, `lower_to_tree`).
- `mikui_core::components::LoweringRegistry`: turns components into the live tree; `mikui::Application` cannot register a component of your own.
- `mikui_runtime::conversation::ConversationSlot`: says which part of a conversation a class styles (`StyleClass`); the conversation components set it and renderers read it.
- `mikui_runtime::semantics::AccessSemantics`: accessibility data that a renderer projects (`HeadlessRadioGroup`).
- `mikui_runtime::style::Leading`: the resolved line height, read when painting (`ResolvedStyle`).
- `mikui_style::element::Surface`: the paint colors of a menu panel (`MenuRecipe`).
- `mikui_core::headless::HeadlessComponent`: the trait behind `state` and `handle_event` of the logic without a look; each logic type also has methods of its own.
- `mikui::application::IntoWindow`: what `mikui::run` accepts: a component or a view function. An application does not name it.
- `mikui_text::composite::FontSource`: for renderers that draw text (`CompositeTextSystem::font_source`).
- `mikui_text::composite::SfntRegisterError`: the error of `CompositeTextSystem::register_sfnt_face`; `?` passes it on without the name.
- `mikui_text::fallback::FallbackError`: for renderers that draw text (`CompositeTextSystem::set_fallback_chain`).
- `mikui_text::layout_store::LayoutStore`: for renderers that draw text (`CompositeTextSystem::layout_store`).
- `mikui_text::outline::GlyphOutline`: for renderers that draw text (`CompositeTextSystem::glyph_outline`).
- `mikui_text::outline::OutlineKey`: for renderers that draw text (`CompositeTextSystem::glyph_outline`).
- `mikui_text::sfnt::SfntFace`: for renderers that draw text (`CompositeTextSystem::sfnt_face`).
- `mikui_text::system::FontQuery`: for renderers that draw text (`CompositeTextSystem::resolve_font`).
- `mikui_text::system::FontRegistryRevision`: for renderers that draw text (`CompositeTextSystem::font_registry_revision`).
- `mikui_text::system::GlyphCacheKey`: for renderers that draw text (`CompositeTextSystem::rasterize`).
- `mikui_text::system::GlyphImage`: for renderers that draw text (`CompositeTextSystem::rasterize`).
- `mikui_text::system::LayoutRun`: for renderers that draw text (`CompositeTextSystem::layout`).
- `mikui_text::system::LayoutSpec`: for renderers that draw text (`CompositeTextSystem::layout`).
- `mikui_text::system::PartLayout`: for renderers that draw text (`CompositeTextSystem::layout_parts`).
- `mikui_text::system::TextCluster`: for renderers that draw text (`CompositeTextSystem::layout_with_clusters`).
- `mikui_text::system::TextRenderClass`: for renderers that draw text (`CompositeTextSystem::render_class`).
- `mikui_text::system_fonts::MissingGlyphHook`: for renderers that draw text (`CompositeTextSystem::set_missing_glyph_hook`).
- `mikui_text::system_fonts::SystemFonts`: for renderers that draw text (`CompositeTextSystem::attach_system_fonts`).
- `mikui_text::system_fonts::SystemPicture`: for renderers that draw text (`CompositeTextSystem::system_picture`).

### State and events of the logic without a look

These are reached only through `HeadlessComponent`, which is not exported. Call
the methods of each logic type instead.

- `mikui_core::headless::accordion::AccordionEvent`: the events that `HeadlessAccordion::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::accordion::AccordionState`: what `HeadlessAccordion::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::button::ButtonEvent`: the events that `HeadlessButton::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::button::ButtonState`: what `HeadlessButton::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::checkbox::CheckboxEvent`: the events that `HeadlessCheckbox::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::checkbox::CheckboxState`: what `HeadlessCheckbox::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::menu_list::MenuListEvent`: the events that `HeadlessMenuList::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::menu_list::MenuListState`: what `HeadlessMenuList::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::radio_group::RadioGroupEvent`: the events that `HeadlessRadioGroup::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::radio_group::RadioGroupState`: what `HeadlessRadioGroup::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::segmented_select::SegmentedSelectEvent`: the events that `HeadlessSegmentedSelect::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::segmented_select::SegmentedSelectState`: what `HeadlessSegmentedSelect::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::select::SelectEvent`: the events that `HeadlessSelect::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::select::SelectState`: what `HeadlessSelect::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::slider::SliderEvent`: the events that `HeadlessSlider::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::slider::SliderState`: what `HeadlessSlider::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::tabs::TabsEvent`: the events that `HeadlessTabs::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::tabs::TabsState`: what `HeadlessTabs::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::text::TextEvent`: the events that `HeadlessText::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::text::TextState`: what `HeadlessText::state` returns, through `HeadlessComponent`.
- `mikui_core::headless::text_edit::TextEditEvent`: the events that `TextEditState::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::textarea::TextareaEditEvent`: the events that `TextareaEditState::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::toggle::ToggleEvent`: the events that `HeadlessToggle::handle_event` takes, through `HeadlessComponent`.
- `mikui_core::headless::toggle::ToggleState`: what `HeadlessToggle::state` returns, through `HeadlessComponent`.
