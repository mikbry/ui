// External AX client for the opt-in foreground smoke. Never request trust.
import ApplicationServices
import Foundation

func require(_ condition: Bool, _ message: String) {
    if !condition {
        fputs("AX observer: \(message)\n", stderr)
        exit(1)
    }
}

func read(_ element: AXUIElement, _ key: String) -> AnyObject? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else {
        return nil
    }
    return value
}

func control(_ element: AXUIElement, role: String, name: String) -> AXUIElement? {
    if read(element, kAXRoleAttribute) as? String == role,
       read(element, kAXTitleAttribute) as? String == name ||
       read(element, kAXDescriptionAttribute) as? String == name {
        return element
    }
    for child in read(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
        if let result = control(child, role: role, name: name) { return result }
    }
    return nil
}

final class Observation {
    let target: AXUIElement
    var values = [Int]()
    init(_ target: AXUIElement) { self.target = target }
}

require(AXIsProcessTrusted(), "Accessibility permission required")
require(CommandLine.arguments.count == 2, "expected path to probe .app")
let files = FileManager.default
let directory = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
try files.createDirectory(at: directory, withIntermediateDirectories: false,
                          attributes: [.posixPermissions: 0o700])
defer { try? files.removeItem(at: directory) }
let log = directory.appendingPathComponent("stdout")
let errors = directory.appendingPathComponent("stderr")
let probe = Process()
probe.executableURL = URL(fileURLWithPath: "/usr/bin/open")
probe.arguments = ["-n", "-W", "--stdout", log.path, "--stderr", errors.path,
                   "--env", "MIKUI_AX_OBSERVER_DIR=\(directory.path)",
                   CommandLine.arguments[1], "--args", "--smoke"]
try probe.run()
let ready = directory.appendingPathComponent("ready")
let timeout = Date().addingTimeInterval(15)
var probePID: pid_t?
while probe.isRunning && probePID == nil && Date() < timeout {
    Thread.sleep(forTimeInterval: 0.02)
    if let text = try? String(contentsOf: ready, encoding: .utf8) { probePID = pid_t(text) }
}
guard let pid = probePID else {
    fputs((try? String(contentsOf: errors, encoding: .utf8)) ?? "probe did not start", stderr)
    exit(1)
}
let app = AXUIElementCreateApplication(pid)
let windows = read(app, kAXWindowsAttribute) as? [AXUIElement] ?? []
func find(_ role: String, _ name: String) -> AXUIElement? {
    windows.compactMap { control($0, role: role, name: name) }.first
}
guard let target = find(kAXCheckBoxRole, "Email alerts") else {
    fputs("AX observer: missing Email alerts checkbox\n", stderr)
    exit(1)
}
require(read(target, kAXValueAttribute) as? Int == 0, "expected unchecked")
guard let field = find(kAXTextFieldRole, "Recipient") else {
    fputs("AX observer: missing Recipient text field\n", stderr)
    exit(1)
}
require(read(field, kAXValueAttribute) as? String == "José", "wrong committed text")
require(read(field, kAXFocusedAttribute) as? Bool == false, "unexpected initial text focus")
for (attribute, expected) in [(kAXFocusedAttribute, true), (kAXValueAttribute, false)] {
    var settable = DarwinBoolean(false)
    let status = AXUIElementIsAttributeSettable(field, attribute as CFString, &settable)
    require(status == .success && settable.boolValue == expected,
            "unexpected write access for \(attribute): \(status), \(settable)")
}
let focus = AXUIElementSetAttributeValue(field, kAXFocusedAttribute as CFString, kCFBooleanTrue)
require(focus == .success, "AX focus request failed: \(focus)")
let focusDeadline = Date().addingTimeInterval(5)
while read(field, kAXFocusedAttribute) as? Bool != true && Date() < focusDeadline {
    Thread.sleep(forTimeInterval: 0.02)
}
require(read(field, kAXFocusedAttribute) as? Bool == true, "text field did not gain focus")
require(read(target, kAXFocusedAttribute) as? Bool == false, "checkbox retained focus")
print("AXTextField Recipient: José, AXFocused at 2x")
let observation = Observation(target)
var observer: AXObserver?
let event = kAXValueChangedNotification as CFString
let status = AXObserverCreate(pid, { _, element, notification, context in
    let record = Unmanaged<Observation>.fromOpaque(context!).takeUnretainedValue()
    require(CFEqual(record.target, element) && notification as String == kAXValueChangedNotification,
            "unexpected event")
    record.values.append(read(element, kAXValueAttribute) as? Int ?? -1)
}, &observer)
require(status == .success, "AXObserverCreate failed: \(status)")
let registration = AXObserverAddNotification(
    observer!, target, event, Unmanaged.passUnretained(observation).toOpaque()
)
require(registration == .success, "registration failed: \(registration)")
CFRunLoopAddSource(CFRunLoopGetCurrent(), AXObserverGetRunLoopSource(observer!), .defaultMode)
for expected in [[1], [1, 0]] {
    let press = AXUIElementPerformAction(target, kAXPressAction as CFString)
    require(press == .success, "AXPress failed: \(press)")
    let deadline = Date().addingTimeInterval(5)
    while observation.values.count < expected.count && Date() < deadline {
        CFRunLoopRunInMode(.defaultMode, 0.05, true)
    }
    require(observation.values == expected,
            "expected \(expected), received \(observation.values)")
}
require(read(field, kAXFocusedAttribute) as? Bool == false, "text field retained focus")
require(read(field, kAXValueAttribute) as? String == "José", "checkbox press changed text")
AXObserverRemoveNotification(observer!, target, event)
print("AXObserver received AXValueChanged on Email alerts: \(observation.values)")
try Data().write(to: directory.appendingPathComponent("done"))
probe.waitUntilExit()
let output = try String(contentsOf: log, encoding: .utf8)
print(try String(contentsOf: errors, encoding: .utf8))
print(output)
require(probe.terminationStatus == 0 &&
        output.contains("AppKit accessibility smoke passed on a presented Metal surface"),
        "foreground smoke failed")
