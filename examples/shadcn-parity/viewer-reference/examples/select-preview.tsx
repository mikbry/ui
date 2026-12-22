import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../ui/select"

const themes = ["Light", "Dark", "System"]

export function SelectPreview() {
  return (
    <div className="flex flex-wrap gap-4" data-example="preview">
      <Select items={themes} defaultValue="Light">
        <SelectTrigger aria-label="Theme">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectGroup>
            {themes.map(theme => (
              <SelectItem key={theme} value={theme}>{theme}</SelectItem>
            ))}
          </SelectGroup>
        </SelectContent>
      </Select>
      <Select items={themes} defaultValue="Dark" disabled>
        <SelectTrigger aria-label="Disabled theme">
          <SelectValue />
        </SelectTrigger>
      </Select>
    </div>
  )
}
