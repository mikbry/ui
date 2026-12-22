import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from "../ui/combobox"

const frameworks = [
  "Leptos",
  "Dioxus",
  "Yew",
  "Sycamore",
  "React",
  "Svelte",
  "Vue",
  "Solid",
]

export function ComboboxPreview() {
  return (
    <div className="grid max-w-64 gap-2" data-example="preview">
      <label htmlFor="project-framework">Project framework</label>
      <Combobox items={frameworks} defaultValue="Yew" openOnInputClick>
        <ComboboxInput id="project-framework" placeholder="Search frameworks..." />
        <ComboboxContent>
          <ComboboxEmpty>No matching frameworks</ComboboxEmpty>
          <ComboboxList>
            {(framework: string) => (
              <ComboboxItem key={framework} value={framework} disabled={framework === "Dioxus"}>
                {framework}
              </ComboboxItem>
            )}
          </ComboboxList>
        </ComboboxContent>
      </Combobox>
    </div>
  )
}
