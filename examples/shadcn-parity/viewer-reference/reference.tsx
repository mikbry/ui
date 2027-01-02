import { DirectionProvider } from "@base-ui/react/direction-provider"
import { useEffect } from "react"
import type { ReactNode } from "react"
import { createRoot } from "react-dom/client"

import aspectRatioRows from "../viewer-aspect-ratio-rows.json"
import AspectRatioDemo from "./examples/aspect-ratio-demo"
import { AspectRatioPortrait } from "./examples/aspect-ratio-portrait"
import { AspectRatioSquare } from "./examples/aspect-ratio-square"
import { AspectRatioRtl } from "./examples/aspect-ratio-rtl"
import accordionRows from "../viewer-accordion-rows.json"
import alertDialogRows from "../viewer-alert-dialog-rows.json"
import alertRows from "../viewer-alert-rows.json"
import attachmentRows from "../viewer-attachment-rows.json"
import avatarRows from "../viewer-avatar-rows.json"
import { avatarExamples } from "./avatar-examples"
import badgeRows from "../viewer-badge-rows.json"
import { badgeExamples } from "./badge-examples"
import breadcrumbRows from "../viewer-breadcrumb-rows.json"
import { BreadcrumbDemo } from "./examples/breadcrumb-demo"
import { BreadcrumbBasic } from "./examples/breadcrumb-basic"
import { BreadcrumbSeparatorDemo } from "./examples/breadcrumb-separator"
import { BreadcrumbDropdown } from "./examples/breadcrumb-dropdown"
import { BreadcrumbEllipsisDemo } from "./examples/breadcrumb-ellipsis"
import { BreadcrumbLinkDemo } from "./examples/breadcrumb-link"
import { BreadcrumbRtl } from "./examples/breadcrumb-rtl"
import { Toaster } from "sonner"
import { bubbleExamples } from "./bubble-examples"
import bubbleRows from "../viewer-bubble-rows.json"
import { calendarExamples } from "./calendar-examples"
import { chartExamples } from "./chart-examples"
import chartRows from "../viewer-chart-rows.json"
import { checkboxExamples } from "./checkbox-examples"
import checkboxRows from "../viewer-checkbox-rows.json"
import { codeBlockExamples } from "./code-block-examples"
import codeBlockRows from "../viewer-code-block-rows.json"
import { collapsibleExamples } from "./collapsible-examples"
import collapsibleRows from "../viewer-collapsible-rows.json"
import { comboboxExamples } from "./combobox-examples"
import comboboxRows from "../viewer-combobox-rows.json"
import { commandExamples } from "./command-examples"
import commandRows from "../viewer-command-rows.json"
import { dataTableExamples } from "./data-table-examples"
import dataTableRows from "../viewer-data-table-rows.json"
import directionRows from "../viewer-direction-rows.json"
import { contextMenuExamples } from "./context-menu-examples"
import contextMenuRows from "../viewer-context-menu-rows.json"
import { dropdownMenuExamples } from "./dropdown-menu-examples"
import dropdownMenuRows from "../viewer-dropdown-menu-rows.json"
import { drawerExamples } from "./drawer-examples"
import drawerRows from "../viewer-drawer-rows.json"
import { emptyExamples } from "./empty-examples"
import emptyRows from "../viewer-empty-rows.json"
import { fieldExamples } from "./field-examples"
import fieldRows from "../viewer-field-rows.json"
import { hoverCardExamples } from "./hover-card-examples"
import hoverCardRows from "../viewer-hover-card-rows.json"
import { inputExamples } from "./input-examples"
import inputRows from "../viewer-input-rows.json"
import { inputGroupExamples } from "./input-group-examples"
import inputGroupRows from "../viewer-input-group-rows.json"
import { inputOtpExamples } from "./input-otp-examples"
import inputOtpRows from "../viewer-input-otp-rows.json"
import { itemExamples } from "./item-examples"
import itemRows from "../viewer-item-rows.json"
import { kbdExamples } from "./kbd-examples"
import kbdRows from "../viewer-kbd-rows.json"
import { labelExamples } from "./label-examples"
import labelRows from "../viewer-label-rows.json"
import { markerExamples } from "./marker-examples"
import markerRows from "../viewer-marker-rows.json"
import { menubarExamples } from "./menubar-examples"
import menubarRows from "../viewer-menubar-rows.json"
import { messageExamples } from "./message-examples"
import messageRows from "../viewer-message-rows.json"
import { messageScrollerExamples } from "./message-scroller-examples"
import messageScrollerRows from "../viewer-message-scroller-rows.json"
import { nativeSelectExamples } from "./native-select-examples"
import nativeSelectRows from "../viewer-native-select-rows.json"
import { navigationMenuExamples } from "./navigation-menu-examples"
import navigationMenuRows from "../viewer-navigation-menu-rows.json"
import { paginationExamples } from "./pagination-examples"
import paginationRows from "../viewer-pagination-rows.json"
import { popoverExamples } from "./popover-examples"
import popoverRows from "../viewer-popover-rows.json"
import { progressExamples } from "./progress-examples"
import progressRows from "../viewer-progress-rows.json"
import { questionnaireExamples } from "./questionnaire-examples"
import questionnaireRows from "../viewer-questionnaire-rows.json"
import { radioGroupExamples } from "./radio-group-examples"
import radioGroupRows from "../viewer-radio-group-rows.json"
import { spinnerExamples } from "./spinner-examples"
import spinnerRows from "../viewer-spinner-rows.json"
import { switchExamples } from "./switch-examples"
import { SwitchSpecimens } from "./switch-specimens"
import { TabsSpecimens } from "./tabs-specimens"
import { TabsPlaced } from "./tabs-placed"
import { tabsExamples } from "./tabs-examples"
import tabsRows from "../viewer-tabs-rows.json"
import { ButtonSpecimens } from "./button-specimens"
import { BadgeSpecimens } from "./badge-specimens"
import { SpinnerSpecimens } from "./spinner-specimens"
import switchRows from "../viewer-switch-rows.json"
import { sliderExamples } from "./slider-examples"
import sliderRows from "../viewer-slider-rows.json"
import { SliderPlaced, SliderSpecimens } from "./slider-specimens"
import { TablePlaced, TableSpecimens } from "./table-specimens"
import { skeletonExamples } from "./skeleton-examples"
import skeletonRows from "../viewer-skeleton-rows.json"
import { sidebarExamples } from "./sidebar-examples"
import sidebarRows from "../viewer-sidebar-rows.json"
import { sheetExamples } from "./sheet-examples"
import sheetRows from "../viewer-sheet-rows.json"
import { separatorExamples } from "./separator-examples"
import separatorRows from "../viewer-separator-rows.json"
import { SeparatorSpecimens } from "./separator-specimens"
import { tableExamples } from "./table-examples"
import tableRows from "../viewer-table-rows.json"
import { selectExamples } from "./select-examples"
import selectRows from "../viewer-select-rows.json"
import { SelectPlaced, SelectSpecimens } from "./select-specimens"
import { scrollAreaExamples } from "./scroll-area-examples"
import scrollAreaRows from "../viewer-scroll-area-rows.json"
import { resizableExamples } from "./resizable-examples"
import resizableRows from "../viewer-resizable-rows.json"
import { dialogExamples } from "./dialog-examples"
import dialogRows from "../viewer-dialog-rows.json"
import { datePickerExamples } from "./date-picker-examples"
import datePickerRows from "../viewer-date-picker-rows.json"
import calendarRows from "../viewer-calendar-rows.json"
import { cardExamples } from "./card-examples"
import { CardPlaced, CardSpecimens } from "./card-specimens"
import cardRows from "../viewer-card-rows.json"
import carouselRows from "../viewer-carousel-rows.json"
import CarouselDemo from "./examples/carousel-demo"
import CarouselSize from "./examples/carousel-size"
import CarouselSpacing from "./examples/carousel-spacing"
import CarouselOrientation from "./examples/carousel-orientation"
import CarouselApi from "./examples/carousel-api"
import CarouselPlugin from "./examples/carousel-plugin"
import { CarouselRtl } from "./examples/carousel-rtl"
import buttonRows from "../viewer-button-rows.json"
import { AccordionBasic } from "./examples/accordion-basic"
import AccordionBorders from "./examples/accordion-borders"
import AccordionCard from "./examples/accordion-card"
import AccordionDemo from "./examples/accordion-demo"
import AccordionDisabled from "./examples/accordion-disabled"
import { AccordionMultiple } from "./examples/accordion-multiple"
import { AccordionRtl } from "./examples/accordion-rtl"
import AlertAction from "./examples/alert-action"
import AlertBasic from "./examples/alert-basic"
import AlertColors from "./examples/alert-colors"
import AlertDemo from "./examples/alert-demo"
import AlertDestructive from "./examples/alert-destructive"
import { AlertDialogBasic } from "./examples/alert-dialog-basic"
import AlertDialogDemo from "./examples/alert-dialog-demo"
import { AlertDialogDestructive } from "./examples/alert-dialog-destructive"
import { AlertDialogRtl } from "./examples/alert-dialog-rtl"
import { AlertDialogSmall } from "./examples/alert-dialog-small"
import { AlertDialogSmallWithMedia } from "./examples/alert-dialog-small-media"
import { AlertDialogWithMedia } from "./examples/alert-dialog-media"
import { AlertRtl } from "./examples/alert-rtl"
import { AttachmentDemo } from "./examples/attachment-demo"
import { AttachmentGroupDemo } from "./examples/attachment-group"
import { AttachmentImage } from "./examples/attachment-image"
import { AttachmentSizes } from "./examples/attachment-sizes"
import { AttachmentStates } from "./examples/attachment-states"
import { AttachmentTriggerDemo } from "./examples/attachment-trigger"
import ButtonDefault from "./examples/button-default"
import ButtonDemo from "./examples/button-demo"
import ButtonDestructive from "./examples/button-destructive"
import ButtonGhost from "./examples/button-ghost"
import ButtonGroupDemo from "./examples/button-group-demo"
import ButtonIcon from "./examples/button-icon"
import ButtonLink from "./examples/button-link"
import ButtonOutline from "./examples/button-outline"
import ButtonRender from "./examples/button-render"
import ButtonRounded from "./examples/button-rounded"
import { ButtonRtl } from "./examples/button-rtl"
import ButtonSecondary from "./examples/button-secondary"
import ButtonSize from "./examples/button-size"
import ButtonLoading from "./examples/button-spinner"
import ButtonWithIcon from "./examples/button-with-icon"
import {
  LanguageProvider,
  LanguageSelector,
  useLanguageContext,
} from "./language-selector"
import { loadFonts } from "../viewer-pane.mjs"

function LanguagePreview({ children }: { children: ReactNode }) {
  const { language, setLanguage } = useLanguageContext()!
  return (
    <div className="rtl-example">
      <LanguageSelector value={language} onValueChange={setLanguage} />
      <DirectionProvider direction={language === "en" ? "ltr" : "rtl"}>
        {children}
      </DirectionProvider>
    </div>
  )
}

function RtlExample({ children }: { children: ReactNode }) {
  const language = new URLSearchParams(location.search).get("lang")
  return (
    <LanguageProvider defaultLanguage={language === "he" || language === "en" ? language : "ar"}>
      <LanguagePreview>{children}</LanguagePreview>
    </LanguageProvider>
  )
}

const buttonExamples = {
  demo: <ButtonDemo />,
  size: <ButtonSize />,
  default: <ButtonDefault />,
  outline: <ButtonOutline />,
  secondary: <ButtonSecondary />,
  ghost: <ButtonGhost />,
  destructive: <ButtonDestructive />,
  link: <ButtonLink />,
  icon: <ButtonIcon />,
  "with-icon": <ButtonWithIcon />,
  rounded: <ButtonRounded />,
  spinner: <ButtonLoading />,
  "button-group": <ButtonGroupDemo />,
  "as-link": <ButtonRender />,
  rtl: <RtlExample><ButtonRtl /></RtlExample>,
}

const aspectRatioExamples = {
  demo: <AspectRatioDemo />,
  square: <AspectRatioSquare />,
  portrait: <AspectRatioPortrait />,
  rtl: <RtlExample><AspectRatioRtl /></RtlExample>,
}

const accordionExamples = {
  demo: <AccordionDemo />,
  basic: <AccordionBasic />,
  multiple: <AccordionMultiple />,
  disabled: <AccordionDisabled />,
  borders: <AccordionBorders />,
  card: <AccordionCard />,
  rtl: <RtlExample><AccordionRtl /></RtlExample>,
}

const alertExamples = {
  demo: <AlertDemo />,
  basic: <AlertBasic />,
  destructive: <AlertDestructive />,
  action: <AlertAction />,
  "custom-colors": <AlertColors />,
  rtl: <RtlExample><AlertRtl /></RtlExample>,
}

const alertDialogExamples = {
  demo: <AlertDialogDemo />,
  basic: <AlertDialogBasic />,
  small: <AlertDialogSmall />,
  media: <AlertDialogWithMedia />,
  "small-with-media": <AlertDialogSmallWithMedia />,
  destructive: <AlertDialogDestructive />,
  rtl: <RtlExample><AlertDialogRtl /></RtlExample>,
}

const attachmentExamples = {
  demo: <AttachmentDemo />,
  image: <AttachmentImage />,
  states: <AttachmentStates />,
  sizes: <AttachmentSizes />,
  group: <AttachmentGroupDemo />,
  trigger: <AttachmentTriggerDemo />,
}

type ExampleRowsProps = {
  rows: ReadonlyArray<{ id: string; label: string; height: number; frame?: string; anchor?: string }>
  examples: Readonly<Record<string, ReactNode>>
}

function ExampleRows({ rows, examples }: ExampleRowsProps) {
  // #1303: only some examples, the same as in the other two panes.
  const only = new URLSearchParams(location.search).get("rows")?.split(",")
  return rows.filter(({ id }) => !only || only.includes(id)).map(({ id, label, height, frame, anchor }) => (
    <section
      id={anchor}
      aria-label={label}
      data-example={id}
      key={id}
      style={{ height, alignItems: frame === "center" ? "center" : undefined }}
    >
      {examples[id]}
    </section>
  ))
}

const documented = new Map<string, ExampleRowsProps>([
  ["bubble", { rows: bubbleRows, examples: bubbleExamples() }],
  ["chart", { rows: chartRows, examples: chartExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["checkbox", { rows: checkboxRows, examples: { ...checkboxExamples, rtl: <RtlExample>{checkboxExamples.rtl}</RtlExample> } }],
  ["code-block", { rows: codeBlockRows, examples: { ...codeBlockExamples, rtl: <RtlExample>{codeBlockExamples.rtl}</RtlExample> } }],
  ["collapsible", { rows: collapsibleRows, examples: collapsibleExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["combobox", { rows: comboboxRows, examples: comboboxExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["command", { rows: commandRows, examples: { ...commandExamples, rtl: <RtlExample>{commandExamples.rtl}</RtlExample> } }],
  ["data-table", { rows: dataTableRows, examples: { ...dataTableExamples, rtl: <RtlExample>{dataTableExamples.rtl}</RtlExample> } }],
  ["direction", { rows: directionRows, examples: { rtl: <RtlExample>{cardExamples.rtl}</RtlExample> } }],
  ["context-menu", { rows: contextMenuRows, examples: contextMenuExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["dropdown-menu", { rows: dropdownMenuRows, examples: dropdownMenuExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["drawer", { rows: drawerRows, examples: drawerExamples }],
  ["empty", { rows: emptyRows, examples: emptyExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["field", { rows: fieldRows, examples: fieldExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["hover-card", { rows: hoverCardRows, examples: hoverCardExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["input", { rows: inputRows, examples: inputExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["input-group", { rows: inputGroupRows, examples: inputGroupExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["input-otp", { rows: inputOtpRows, examples: inputOtpExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["item", { rows: itemRows, examples: itemExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["kbd", { rows: kbdRows, examples: kbdExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["label", { rows: labelRows, examples: labelExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["marker", { rows: markerRows, examples: markerExamples }],
  ["menubar", { rows: menubarRows, examples: menubarExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["message", { rows: messageRows, examples: messageExamples }],
  ["message-scroller", { rows: messageScrollerRows, examples: messageScrollerExamples }],
  ["native-select", { rows: nativeSelectRows, examples: nativeSelectExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["navigation-menu", { rows: navigationMenuRows, examples: navigationMenuExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["pagination", { rows: paginationRows, examples: paginationExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["popover", { rows: popoverRows, examples: popoverExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["progress", { rows: progressRows, examples: progressExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["questionnaire", { rows: questionnaireRows, examples: questionnaireExamples }],
  ["radio-group", { rows: radioGroupRows, examples: radioGroupExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["resizable", { rows: resizableRows, examples: resizableExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["scroll-area", { rows: scrollAreaRows, examples: scrollAreaExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["select", { rows: selectRows, examples: selectExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["table", { rows: tableRows, examples: tableExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["separator", { rows: separatorRows, examples: separatorExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["sheet", { rows: sheetRows, examples: sheetExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["sidebar", { rows: sidebarRows, examples: sidebarExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["skeleton", { rows: skeletonRows, examples: skeletonExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["slider", { rows: sliderRows, examples: sliderExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["switch", { rows: switchRows, examples: switchExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["tabs", { rows: tabsRows, examples: tabsExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["spinner", { rows: spinnerRows, examples: spinnerExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["dialog", { rows: dialogRows, examples: dialogExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["date-picker", { rows: datePickerRows, examples: { ...datePickerExamples, rtl: <RtlExample>{datePickerExamples.rtl}</RtlExample> } }],
  ["calendar", { rows: calendarRows, examples: calendarExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["card", { rows: cardRows, examples: { ...cardExamples, rtl: <RtlExample>{cardExamples.rtl}</RtlExample> } }],
  ["carousel", { rows: carouselRows, examples: {
    demo: <CarouselDemo />,
    size: <CarouselSize />,
    spacing: <CarouselSpacing />,
    orientation: <CarouselOrientation />,
    api: <CarouselApi />,
    plugin: <CarouselPlugin />,
    rtl: <RtlExample><CarouselRtl /></RtlExample>,
  } }],
  ["button", { rows: buttonRows, examples: buttonExamples }],
  ["aspect-ratio", { rows: aspectRatioRows, examples: aspectRatioExamples }],
  ["accordion", { rows: accordionRows, examples: accordionExamples }],
  ["alert", { rows: alertRows, examples: alertExamples }],
  ["alert-dialog", { rows: alertDialogRows, examples: alertDialogExamples }],
  ["attachment", { rows: attachmentRows, examples: attachmentExamples }],
  ["breadcrumb", { rows: breadcrumbRows, examples: {
    demo: <BreadcrumbDemo />,
    basic: <BreadcrumbBasic />,
    separator: <BreadcrumbSeparatorDemo />,
    dropdown: <BreadcrumbDropdown />,
    ellipsis: <BreadcrumbEllipsisDemo />,
    link: <BreadcrumbLinkDemo />,
    rtl: <RtlExample><BreadcrumbRtl /></RtlExample>,
  } }],
  ["badge", { rows: badgeRows, examples: badgeExamples(child => <RtlExample>{child}</RtlExample>) }],
  ["avatar", { rows: avatarRows, examples: avatarExamples(child => <RtlExample>{child}</RtlExample>) }],
])

const previews: ReadonlyMap<string, ReactNode> = new Map([
  // Measured by ../measured, and listed nowhere.
  ["button-specimens", <ButtonSpecimens />],
  ["badge-specimens", <BadgeSpecimens />],
  ["spinner-specimens", <SpinnerSpecimens />],
  ["switch-specimens", <SwitchSpecimens />],
  ["card-specimens", <CardSpecimens />],
  ["card-placed", <CardPlaced />],
  ["select-specimens", <SelectSpecimens />],
  ["select-placed", <SelectPlaced />],
  ["slider-specimens", <SliderSpecimens />],
  ["slider-placed", <SliderPlaced />],
  ["separator-specimens", <SeparatorSpecimens />],
  ["table-specimens", <TableSpecimens />],
  ["table-placed", <TablePlaced />],
  ["tabs-specimens", <TabsSpecimens />],
  ["tabs-placed", <TabsPlaced />],
])

function Reference({ children }: { children: ReactNode }) {
  useEffect(() => {
    document.documentElement.dataset.smoke = "pass"
  }, [])

  if (component === "message-scroller") {
    return (
      <DirectionProvider direction={document.documentElement.dir === "rtl" ? "rtl" : "ltr"}>
        {children}
      </DirectionProvider>
    )
  }
  return children
}

const params = new URLSearchParams(location.search)
const requested = params.get("component") ?? "button"
const component = documented.has(requested) || previews.has(requested) ? requested : "button"
const rows = documented.get(component)
const root = document.querySelector<HTMLElement>("[data-viewer-content]")!
document.documentElement.dataset.component = component
if (rows) root.dataset.rowLayout = ["button", "empty", "hover-card", "input", "input-group", "input-otp", "item"].includes(component) ? "center" : "start"
if (component === "chart") document.body.classList.add("theme-blue")
if (["attachment", "bubble", "code-block", "drawer", "marker", "message", "message-scroller"].includes(component)) {
  document.body.classList.add("theme-blue")
  root.classList.add("bg-surface", "dark:bg-background")
}
if (component === "message-scroller" && params.get("dir") === "rtl") {
  document.documentElement.dir = "rtl"
}

// Before the first render, as in the other panes.
await loadFonts()

createRoot(root).render(
  <Reference>
    {rows ? <ExampleRows {...rows} /> : previews.get(component)}
    {["bubble", "drawer", "marker", "message-scroller", "questionnaire"].includes(component) && <Toaster theme={document.documentElement.classList.contains("dark") ? "dark" : "light"} />}
  </Reference>
)
