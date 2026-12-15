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

func eventually(_ why: String, _ check: () -> Bool) {
    let deadline = Date().addingTimeInterval(10)
    repeat {
        if check() { return }
        Thread.sleep(forTimeInterval: 0.02)
    } while Date() < deadline
    require(false, why)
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
        read(element, kAXTitleAttribute) as? String ?? ""
}

func frame(_ element: AXUIElement) -> CGRect {
    var origin = CGPoint.zero
    var size = CGSize.zero
    guard let p = read(element, kAXPositionAttribute), let s = read(element, kAXSizeAttribute),
          AXValueGetValue(p as! AXValue, .cgPoint, &origin),
          AXValueGetValue(s as! AXValue, .cgSize, &size) else { return .zero }
    return CGRect(origin: origin, size: size)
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
    eventually("missing \(title) or wrong order/focus, found \(children(view).map(name))") {
        let groups = children(view)
        guard groups.count == 1, name(groups[0]) == title,
              read(groups[0], kAXRoleAttribute) as? String == kAXGroupRole else { return false }
        rows = children(groups[0])
        return rows.map(name) == labels && read(rows[selected], kAXFocusedAttribute) as? Bool == true
    }
    let viewport = frame(view)
    let scale = min(zoom, viewport.width / 560, viewport.height / 420)
    let modal = title == "Quit to desktop?"
    let panel = CGSize(width: (modal ? 320 : 560) * scale, height: (modal ? 220 : 420) * scale)
    let origin = CGPoint(x: viewport.midX - panel.width / 2, y: viewport.midY - panel.height / 2)
    for (i, row) in rows.enumerated() {
        let audio = labels[i] == "Audio (M)"
        let expected = audio ? kAXCheckBoxRole : kAXButtonRole
        require(read(row, kAXRoleAttribute) as? String == expected, "wrong role for \(labels[i])")
        require(read(row, kAXFocusedAttribute) as? Bool == (i == selected), "wrong focus \(labels[i])")
        require(read(row, kAXEnabledAttribute) as? Bool == !labels[i].contains("muted"),
                "wrong enabled state \(labels[i])")
        let rect: CGRect
        if title == "Settings" {
            rect = CGRect(x: 188, y: [40, 80, 152, 224][i], width: 368, height: [36, 48, 56, 36][i])
        } else {
            rect = CGRect(x: 16, y: (modal ? 40 : 48) + CGFloat(44 * i),
                          width: modal ? 288 : 160, height: 36)
        }
        let actual = frame(row)
        require(abs(actual.minX - origin.x - rect.minX * scale) < 1 &&
                abs(actual.minY - origin.y - rect.minY * scale) < 1 &&
                abs(actual.width - rect.width * scale) < 1 &&
                abs(actual.height - rect.height * scale) < 1, "wrong bounds \(labels[i]) \(actual)")
    }
    print("\(title) \(labels) focused=\(selected) view=\(viewport.size) scale=\(scale)")
    return rows
}

func resize(_ width: CGFloat, _ height: CGFloat) {
    var size = CGSize(width: width, height: height)
    require(AXUIElementSetAttributeValue(window, kAXSizeAttribute as CFString,
                                        AXValueCreate(.cgSize, &size)!) == .success, "resize failed")
    eventually("resize ignored") { abs(frame(view).width - width) < 1 }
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
require(AXUIElementSetAttributeValue(app, kAXHiddenAttribute as CFString, kCFBooleanTrue) == .success,
        "hide failed")
eventually("blur did not retire controls") { !foreground() && children(view).isEmpty }
retired(resized[3])
require(AXUIElementSetAttributeValue(app, kAXHiddenAttribute as CFString, kCFBooleanFalse) == .success,
        "unhide failed")
eventually("still hidden") { read(app, kAXHiddenAttribute) as? Bool == false }
require(AXUIElementSetAttributeValue(app, kAXFrontmostAttribute as CFString, kCFBooleanTrue) == .success,
        "activation failed")
eventually("HUD did not regain foreground") { foreground() }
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
