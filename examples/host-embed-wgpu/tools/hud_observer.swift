// Foreground, cross-process regression. Only send events to the child HUD.
// Run from an already trusted terminal. Never prompt for Accessibility access.
import ApplicationServices
import AppKit

let child = Process()
func require(_ ok: Bool, _ why: String) {
    if !ok {
        if child.isRunning { child.terminate() }
        fputs("HUD observer: \(why)\n", stderr)
        exit(1)
    }
}

func eventually(_ why: @autoclosure () -> String, _ check: () -> Bool) {
    let deadline = Date().addingTimeInterval(10)
    repeat {
        if check() { return }
        Thread.sleep(forTimeInterval: 0.02)
    } while Date() < deadline
    require(false, why())
}

func read(_ element: AXUIElement, _ key: String) -> AnyObject? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else {
        return nil
    }
    return value
}

func children(_ element: AXUIElement) -> [AXUIElement] {
    read(element, kAXChildrenAttribute) as? [AXUIElement] ?? []
}

func name(_ element: AXUIElement) -> String {
    read(element, kAXDescriptionAttribute) as? String ??
        read(element, kAXTitleAttribute) as? String ??
        read(element, kAXValueAttribute) as? String ?? ""
}

// Read each rectangle and its state in one AX round trip. A pending
// demo request can finish while the client is inspecting the controls.
func sample(_ element: AXUIElement, state: Bool = false) -> (rect: CGRect, role: String?, focused: Bool?, enabled: Bool?) {
    var keys = [kAXPositionAttribute, kAXSizeAttribute]
    if state { keys += [kAXRoleAttribute, kAXFocusedAttribute, kAXEnabledAttribute] }
    var result: CFArray?
    var origin = CGPoint.zero
    var size = CGSize.zero
    guard AXUIElementCopyMultipleAttributeValues(element, keys as CFArray, [], &result) == .success,
          let values = result as? [AnyObject], values.count == keys.count,
          CFGetTypeID(values[0]) == AXValueGetTypeID(), CFGetTypeID(values[1]) == AXValueGetTypeID(),
          AXValueGetValue(values[0] as! AXValue, .cgPoint, &origin),
          AXValueGetValue(values[1] as! AXValue, .cgSize, &size) else { return (.zero, nil, nil, nil) }
    let rect = CGRect(origin: origin, size: size)
    if !state { return (rect, nil, nil, nil) }
    return (rect, values[2] as? String, values[3] as? Bool, values[4] as? Bool)
}

func frame(_ element: AXUIElement) -> CGRect { sample(element).rect }

func settable(_ element: AXUIElement, _ key: String) -> Bool? {
    var result = DarwinBoolean(false)
    let status = AXUIElementIsAttributeSettable(element, key as CFString, &result)
    if status == .attributeUnsupported { return false }
    return status == .success ? result.boolValue : nil
}

func pressable(_ element: AXUIElement) -> Bool? {
    var actions: CFArray?
    let status = AXUIElementCopyActionNames(element, &actions)
    if status == .actionUnsupported { return false }
    guard status == .success else { return nil }
    return (actions as? [String] ?? []).contains(kAXPressAction)
}

func press(_ element: AXUIElement) {
    let status = AXUIElementPerformAction(element, kAXPressAction as CFString)
    require(status == .success, "AXPress failed \(status)")
}

func focus(_ element: AXUIElement) {
    let status = AXUIElementSetAttributeValue(element, kAXFocusedAttribute as CFString, kCFBooleanTrue)
    require(status == .success, "AXFocused failed \(status)")
    eventually("focus did not move") { read(element, kAXFocusedAttribute) as? Bool == true }
}

func retired(_ element: AXUIElement) {
    eventually("stale handle is still actionable") {
        read(element, kAXEnabledAttribute) as? Bool != true &&
            read(element, kAXFocusedAttribute) as? Bool != true
    }
    // Delivery can succeed while the detached NSAccessibilityElement
    // remains retained. Its next query and the live scope must stay inert.
    _ = AXUIElementPerformAction(element, kAXPressAction as CFString)
    require(name(element).isEmpty, "old AX label survived retirement")
}

require(AXIsProcessTrusted(), "Accessibility permission required")
let args = CommandLine.arguments
require(args.count == 4 && ["1", "2"].contains(args[2]) && ["0", "1"].contains(args[3]),
        "expected host-embed-wgpu binary, UI scale (1/2), contrast (0/1)")
let zoom = CGFloat(Double(args[2])!)
child.executableURL = URL(fileURLWithPath: args[1])
child.environment = ["MIKUI_APPKIT": "1", "MIKUI_UI_SCALE": args[2], "MIKUI_HIGH_CONTRAST": args[3]]
child.standardOutput = FileHandle.nullDevice
try child.run()
defer { if child.isRunning { child.terminate() } }
let pid = child.processIdentifier
let app = AXUIElementCreateApplication(pid)
func foreground() -> Bool { read(app, kAXFrontmostAttribute) as? Bool == true }
func windows() -> [AXUIElement] { read(app, kAXWindowsAttribute) as? [AXUIElement] ?? [] }
eventually("expected one foreground window") { foreground() && windows().count == 1 }
let window = windows()[0]
func content() -> AXUIElement? {
    children(window).first { read($0, kAXRoleAttribute) as? String == kAXGroupRole }
}
eventually("no AppKit content view") { content() != nil }
let view = content()!

func key(_ code: CGKeyCode) {
    require(foreground(), "HUD lost foreground before key \(code)")
    for down in [true, false] {
        CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!.postToPid(pid)
    }
}

let pause = ["Resume", "Settings", "Field guide", "Call sign", "Quit"]
let settings = ["Audio (M)", "Volume, 65%", "Quality, Medium", "Back"]
let quit = ["Cancel", "Quit"]

// Check the whole active scope, including the absence of controls behind it.
// Compare AX screen coordinates to the actual content view, independent of
// display backing scale and the title bar's height.
func inspect(_ title: String, _ labels: [String], _ selected: Int) -> [AXUIElement] {
    require(foreground(), "expected foreground HUD for \(title)")
    var rows = [AXUIElement]()
    var mismatch = ""
    func matches<T: Equatable>(_ key: String, _ actual: T?, _ expected: T) -> Bool {
        if actual == expected { return true }
        mismatch = "\(key) expected \(expected), got \(String(describing: actual))"
        return false
    }
    eventually("\(title) missing or out of order: \(mismatch)") {
        let groups = children(view)
        guard matches(kAXChildrenAttribute, groups.count, 1),
              matches("group name", name(groups[0]), title),
              matches(kAXRoleAttribute, read(groups[0], kAXRoleAttribute) as? String, kAXGroupRole)
              else { return false }
        rows = children(groups[0])
        return matches("AXChildren names", rows.map(name), labels) &&
            matches(kAXFocusedAttribute, read(rows[selected], kAXFocusedAttribute) as? Bool, true)
    }
    let modal = title == "Quit to desktop?"
    let guide = title == "Field guide"
    let detail = guide && labels.last == "Back to field guide"
    let callSign = title == "Call sign"
    let pending = callSign && labels.last == "Cancel demo keyboard"
    for (i, row) in rows.enumerated() {
        let audio = labels[i] == "Audio (M)"
        let text = (pending && i == 0) || (guide && (detail ? i < 2 : i == labels.count - 1))
        let expected = text ? kAXStaticTextRole : (audio ? kAXCheckBoxRole : kAXButtonRole)
        let rect: CGRect
        if callSign {
            rect = CGRect(x: 28, y: i == 0 ? 100 : 182, width: 504, height: i == 0 ? 48 : 18)
        } else if detail {
            rect = CGRect(x: 16, y: [48, 96, 192][i], width: 528, height: [28, 80, 36][i])
        } else if guide {
            rect = text ? CGRect(x: 16, y: 336, width: 528, height: 24) :
                CGRect(x: 16, y: 48 + CGFloat(40 * i), width: 512, height: 36)
        } else if title == "Settings" {
            rect = CGRect(x: 188, y: [40, 80, 152, 224][i], width: 368, height: [36, 48, 56, 36][i])
        } else {
            rect = CGRect(x: 16, y: (modal ? 40 : 48) + CGFloat(44 * i),
                          width: modal ? 288 : 160, height: 36)
        }
        // A redraw can change the viewport between AX queries. Sample it
        // again on every retry while checking the same live handle.
        eventually("\(title) \(labels[i]): \(mismatch)") {
            let viewport = frame(view)
            guard !viewport.isEmpty else { mismatch = "empty view AXPosition/AXSize"; return false }
            let scale = min(zoom, viewport.width / 560, viewport.height / 420)
            let x = viewport.midX + (rect.minX - (modal ? 160 : 280)) * scale
            let y = viewport.midY + (rect.minY - (modal ? 110 : 210)) * scale
            let (actual, role, focused, enabled) = sample(row, state: true)
            guard matches(kAXRoleAttribute, role, expected),
                  matches(kAXFocusedAttribute, focused, i == selected),
                  matches(kAXEnabledAttribute, enabled, !labels[i].contains("muted"))
                  else { return false }
            if callSign {
                guard matches("AXPress available", pressable(row), !text),
                      matches("AXFocused settable", settable(row, kAXFocusedAttribute), i == 0),
                      matches("AXValue settable", settable(row, kAXValueAttribute), false)
                      else { return false }
            }
            guard abs(actual.minX - x) < 1, abs(actual.minY - y) < 1 else {
                mismatch = "AXPosition expected (\(x), \(y)), got \(actual.origin), view \(viewport)"
                return false
            }
            let size = CGSize(width: rect.width * scale, height: rect.height * scale)
            guard abs(actual.width - size.width) < 1, abs(actual.height - size.height) < 1 else {
                mismatch = "AXSize expected \(size), got \(actual.size), view \(viewport)"
                return false
            }
            return true
        }
    }
    print("\(title) \(labels) focused=\(selected) view=\(frame(view).size)")
    fflush(stdout)
    return rows
}

func resize(_ width: CGFloat, _ height: CGFloat) {
    var size = CGSize(width: width, height: height)
    require(AXUIElementSetAttributeValue(window, kAXSizeAttribute as CFString,
                                        AXValueCreate(.cgSize, &size)!) == .success, "resize failed")
    eventually("resize ignored") { abs(frame(view).width - width) < 1 }
}

func blurAndRestore(_ handle: AXUIElement) {
    require(AXUIElementSetAttributeValue(app, kAXHiddenAttribute as CFString, kCFBooleanTrue) == .success,
            "hide failed")
    eventually("blur did not retire controls") { !foreground() && children(view).isEmpty }
    retired(handle)
    require(AXUIElementSetAttributeValue(app, kAXHiddenAttribute as CFString, kCFBooleanFalse) == .success,
            "unhide failed")
    eventually("still hidden") { read(app, kAXHiddenAttribute) as? Bool == false }
    // AXHidden can flip before the unhide animation finishes. Recheck
    // activation on the same child before sending any further input.
    for _ in 0..<3 {
        if foreground() { return }
        require(AXUIElementSetAttributeValue(app, kAXFrontmostAttribute as CFString, kCFBooleanTrue) == .success,
                "activation failed")
        for _ in 0..<15 {
            if foreground() { return }
            Thread.sleep(forTimeInterval: 0.02)
        }
    }
    require(foreground(), "HUD did not regain foreground")
}

func callSign(_ value: String, pending: Bool = false) -> [AXUIElement] {
    let action = pending ? "Demo keyboard pending" : "Request demo keyboard"
    return inspect("Call sign", [action + ", " + value, pending ? "Cancel demo keyboard" : "Back"], 0)
}

require(children(view).isEmpty, "unexpected gameplay controls")
if zoom == 2 {
    var top = CGPoint(x: 48, y: 48)
    require(AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString,
                                        AXValueCreate(.cgPoint, &top)!) == .success, "move failed")
    resize(1160, 900)
    eventually("screen too small for 2x, got \(frame(view))") { frame(view).height >= 840 }
}
key(53) // Escape
var menu = inspect("Paused", pause, 0)
// The field owns focus throughout. Back cancels the draft first. A
// successful request must publish both replies without another key event.
press(menu[3])
let initial = callSign("Scout")
retired(menu[3])
// AppKit can acknowledge a focus setter even when the owner rejects it.
_ = AXUIElementSetAttributeValue(initial[1], kAXFocusedAttribute as CFString, kCFBooleanTrue)
require(read(initial[1], kAXFocusedAttribute) as? Bool == false, "Back took field focus")
focus(initial[0])
press(initial[0])
// The demo's preedit lasts 500 ms. Read AXValue on the same live
// handle and cancel promptly, before doing any retired-handle probes.
let waiting = callSign("Scout", pending: true)
eventually("missing Rover preedit, AXValue=\(name(waiting[0]))") {
    read(waiting[0], kAXValueAttribute) as? String == "Demo keyboard pending, Rover"
}
press(waiting[1])
var field = callSign("Scout")
retired(initial[0])
retired(initial[1])
retired(waiting[0])
key(36)
let second = callSign("Scout", pending: true)
retired(waiting[1])
field = callSign("Rover")
retired(second[1])
press(field[0])
let beforeResize = callSign("Rover", pending: true)
resize(710, 500)
// Resize must replace the native handles without losing the request.
var afterResize = [AXUIElement]()
eventually("missing pending Call sign after resize: \(afterResize.map(name))") {
    guard let group = children(view).first else { return false }
    afterResize = children(group)
    return afterResize.count == 2 && !CFEqual(afterResize[1], beforeResize[1]) &&
        name(afterResize[1]) == "Cancel demo keyboard" &&
        read(afterResize[0], kAXFocusedAttribute) as? Bool == true
}
blurAndRestore(afterResize[1])
field = callSign("Rover")
retired(beforeResize[1])
retired(afterResize[1])
press(field[1])
menu = inspect("Paused", pause, 3)
retired(field[0])
retired(field[1])
press(menu[0])
eventually("Resume after Call sign did not dismiss") { children(view).isEmpty }
retired(menu[0])
retired(initial[0])
key(53)
menu = inspect("Paused", pause, 0)
press(menu[3])
field = callSign("Rover")
retired(second[1])
key(53)
menu = inspect("Paused", pause, 3)
retired(field[1])
resize(zoom == 2 ? 1160 : 960, zoom == 2 ? 900 : 748)
menu = inspect("Paused", pause, 3)
// Traverse the clipped list through AX alone, then mix keyboard and AX
// activation. Offscreen rows and controls from other scopes must retire.
let stones = ["Basalt", "Granite", "Obsidian", "Pumice", "Sandstone", "Limestone", "Slate",
              "Marble", "Quartz", "Amethyst", "Jasper", "Agate", "Flint", "Gneiss", "Schist",
              "Serpentine", "Back"]
func browse(_ first: Int, _ selected: Int) -> [AXUIElement] {
    let position = selected == 16 ? "Back to pause menu" : "Entry \(selected + 1) / 16"
    return inspect("Field guide", Array(stones[first..<(first + 7)]) + [position], selected - first)
}

press(menu[2])
var guide = browse(0, 0)
retired(menu[2])
let basalt = guide[0]
for first in 1...10 {
    focus(guide[6])
    guide = browse(first, first + 5)
}
retired(basalt)
let last = guide[5]
key(36)
let detail = inspect("Field guide", ["Serpentine",
    "Green stone with winding patterns.\nIts surface can feel smooth and waxy.", "Back to field guide"], 2)
retired(last)
press(detail[2])
guide = browse(10, 15)
press(guide[4])
let schist = inspect("Field guide", ["Schist",
    "A layered stone with bright flakes.\nTurn it to see the minerals sparkle.", "Back to field guide"], 2)
retired(detail[2])
require(read(schist[2], kAXFocusedAttribute) as? Bool == true, "stale detail Back changed entry")
key(53)
guide = browse(10, 14)
retired(schist[2])
press(guide[6])
menu = inspect("Paused", pause, 2)
retired(guide[6])
press(menu[2])
guide = browse(10, 16)
key(125)
guide = browse(0, 0)
retired(basalt)
key(53)
menu = inspect("Paused", pause, 2)
retired(guide[0])
focus(menu[1])
key(36) // Return must follow AX focus
var controls = inspect("Settings", settings, 0)
retired(menu[1])
require(read(controls[0], kAXValueAttribute) as? Int == 1, "Audio should start on")
press(controls[0])
controls = inspect("Settings", ["Audio (M)", "Volume (muted), 65%", "Quality, Medium", "Back"], 0)
require(read(controls[0], kAXValueAttribute) as? Int == 0, "Audio did not mute")
// AppKit can acknowledge delivery even when the owner refuses an action.
// Check the next observed state and the value after unmuting.
_ = AXUIElementPerformAction(controls[1], kAXPressAction as CFString)
_ = AXUIElementSetAttributeValue(controls[1], kAXFocusedAttribute as CFString, kCFBooleanTrue)
require(read(controls[0], kAXFocusedAttribute) as? Bool == true, "disabled Volume took focus")
key(125) // Down skips Volume
eventually("disabled row did not skip") { read(controls[2], kAXFocusedAttribute) as? Bool == true }
press(controls[0])
controls = inspect("Settings", settings, 0)
require(read(controls[0], kAXValueAttribute) as? Int == 1, "Audio did not unmute")
press(controls[1])
eventually("volume did not advance once") { name(controls[1]) == "Volume, 75%" }
press(controls[2])
let changed = ["Audio (M)", "Volume, 75%", "Quality, High", "Back"]
controls = inspect("Settings", changed, 2)

resize(710, 500)
let resized = inspect("Settings", changed, 2)
retired(controls[2])
require(name(resized[2]) == "Quality, High", "retired press changed quality")
blurAndRestore(resized[3])
controls = inspect("Settings", changed, 2)
retired(resized[3])
require(name(controls[3]) == "Back", "retired Back dismissed Settings")
press(controls[3])
menu = inspect("Paused", pause, 1)
press(menu[4])
let dialog = inspect("Quit to desktop?", quit, 0)
retired(menu[4])
focus(dialog[1])
press(dialog[0])
menu = inspect("Paused", pause, 4)
press(menu[0])
eventually("Resume did not dismiss") { children(view).isEmpty }
retired(menu[0])
key(53)
menu = inspect("Paused", pause, 0)
press(menu[4])
let confirmation = inspect("Quit to desktop?", quit, 0)
retired(dialog[1])
require(read(confirmation[0], kAXFocusedAttribute) as? Bool == true, "stale Quit changed dialog")
require(foreground(), "lost foreground")
press(confirmation[1])
eventually("Quit did not exit") { !child.isRunning }
require(child.terminationStatus == 0 && windows().isEmpty, "unclean shutdown")
retired(confirmation[1])
print("HUD AX passed, UI scale \(zoom), contrast \(args[3])")
