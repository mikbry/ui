//! Reads the stored files, and only them, and demands that each thing the
//! bridge can publish stands in one of them at least once. The list is written
//! by hand from `crates/native/src/macos/window/accessibility.rs`, not from the
//! stored files. No stored file may hold a password.

use std::collections::BTreeSet;
use std::path::Path;

pub const NAME: &str = "completeness";

/// What a case must reach, and where in `accessibility.rs` it comes from.
const REACHED: &[(&str, &str)] = &[
    (
        "role AXButton",
        "NSAccessibilityButtonRole: Button, Disclosure",
    ),
    ("role AXCheckBox", "NSAccessibilityCheckBoxRole: Checkbox"),
    (
        "role AXComboBox",
        "NSAccessibilityComboBoxRole: a Disclosure with a value",
    ),
    (
        "role AXGroup",
        "NSAccessibilityGroupRole: Group, Navigation",
    ),
    ("role AXHeading", "\"AXHeading\": Heading"),
    ("role AXHelpTag", "NSAccessibilityHelpTagRole: HelpTag"),
    ("role AXLink", "NSAccessibilityLinkRole: Link"),
    ("role AXList", "NSAccessibilityListRole: ListBox"),
    ("role AXMenu", "NSAccessibilityMenuRole: Menu"),
    ("role AXMenuBar", "NSAccessibilityMenuBarRole: MenuBar"),
    (
        "role AXMenuBarItem",
        "NSAccessibilityMenuBarItemRole: MenuItem in a bar",
    ),
    ("role AXMenuItem", "NSAccessibilityMenuItemRole: MenuItem"),
    (
        "role AXPopUpButton",
        "NSAccessibilityPopUpButtonRole: PopUpButton",
    ),
    (
        "role AXProgressIndicator",
        "NSAccessibilityProgressIndicatorRole: Progress",
    ),
    (
        "role AXRadioButton",
        "NSAccessibilityRadioButtonRole: Radio, Tab",
    ),
    ("role AXSlider", "NSAccessibilitySliderRole: Slider, Thumb"),
    (
        "role AXStaticText",
        "NSAccessibilityStaticTextRole: StaticText, ListOption",
    ),
    ("role AXTabGroup", "NSAccessibilityTabGroupRole: TabList"),
    ("role AXTextArea", "NSAccessibilityTextAreaRole: TextArea"),
    (
        "role AXTextField",
        "NSAccessibilityTextFieldRole: TextField, SecureTextField",
    ),
    ("subrole AXApplicationAlertDialog", "AlertDialog"),
    ("subrole AXDialog", "Dialog"),
    (
        "subrole AXLandmarkNavigation",
        "AccessibilityRole::Navigation",
    ),
    (
        "subrole AXSecureTextField",
        "NSAccessibilitySecureTextFieldSubrole",
    ),
    ("subrole AXTabButton", "Tab"),
    ("disabled", "setAccessibilityEnabled: from the node"),
    ("expanded", "setAccessibilityExpanded: from a Disclosure"),
    ("focused", "isAccessibilityFocused: is_focused"),
    (
        "selected",
        "setAccessibilitySelected: from a current Link and a ListOption",
    ),
    ("value text", "setAccessibilityValue: a string"),
    ("value number", "setAccessibilityValue: an NSNumber"),
    ("min", "setAccessibilityMinValue: Progress, Slider, Thumb"),
    ("max", "setAccessibilityMaxValue: Progress, Slider, Thumb"),
    (
        "value description",
        "setAccessibilityValueDescription: a Thumb's text",
    ),
    (
        "orientation 1",
        "setAccessibilityOrientation: a vertical Thumb",
    ),
    (
        "orientation 2",
        "setAccessibilityOrientation: a horizontal Thumb",
    ),
    ("help", "setAccessibilityHelp: from the node"),
    (
        "characters",
        "setAccessibilityNumberOfCharacters: selection.rs",
    ),
    (
        "selection",
        "setAccessibilitySelectedText: selection.rs, text.rs",
    ),
    ("action press", "accessibilityPerformPress: press"),
    (
        "action increment",
        "accessibilityPerformIncrement: increment",
    ),
    (
        "action decrement",
        "accessibilityPerformDecrement: decrement",
    ),
    ("action set-focus", "setAccessibilityFocused: set_focused"),
    ("action set-value", "setAccessibilityValue: text::methods"),
    (
        "action set-selection",
        "setAccessibilitySelectedText: text::methods",
    ),
    (
        "action set-range",
        "setAccessibilitySelectedTextRange: text::methods",
    ),
];

/// What no case reaches, and why. Fails once one does appear.
const NOT_REACHED: &[(&str, &str)] = &[(
    "action menu",
    "the element class adds no accessibilityPerformShowMenu",
)];

/// The words of one element's line: a quoted text stays in its word.
fn words(line: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in line.trim_start().chars() {
        if c == ' ' && !quoted {
            words.push(String::new());
            continue;
        }
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped;
        words.last_mut().expect("never empty").push(c);
    }
    words
}

/// What the tree lines of a stored file show. Notes, the record of the steps
/// and the line that stands for the navigation are not elements.
fn shown(file: &str, into: &mut BTreeSet<String>) {
    let elements = file
        .lines()
        .filter(|line| !matches!(line.trim_start().chars().next(), Some('#' | '>' | '(')));
    for line in elements {
        let words = words(line);
        let (role, subrole) = words[0].split_once('/').unwrap_or((&words[0], ""));
        into.insert(format!("role {role}"));
        if !subrole.is_empty() {
            into.insert(format!("subrole {subrole}"));
        }
        for word in &words[1..] {
            let (key, value) = word.split_once('=').unwrap_or((word, ""));
            match key {
                "disabled" | "expanded" | "focused" | "selected" | "min" | "max" | "help"
                | "characters" => {
                    into.insert(key.to_owned());
                }
                "value" => {
                    let kind = value.split_once(':').map_or(value, |(kind, _)| kind);
                    into.insert(format!("value {kind}"));
                }
                "description" => {
                    into.insert("value description".to_owned());
                }
                "orientation" => {
                    into.insert(format!("orientation {value}"));
                }
                "selection" if value != "\"\"" => {
                    into.insert(key.to_owned());
                }
                "actions" => {
                    into.extend(value.split(',').map(|action| format!("action {action}")));
                }
                _ => {}
            }
        }
    }
}

/// Whether `text` holds any three characters in a row of a password.
pub fn holds_a_password(text: &str, passwords: &[&str]) -> bool {
    passwords.iter().any(|password| {
        let characters: Vec<char> = password.chars().collect();
        characters
            .windows(3)
            .any(|part| text.contains(&part.iter().collect::<String>()))
    })
}

/// Reads every file of `folder` and reports what is missing or unexpected.
pub fn check(folder: &Path, passwords: &[&str]) -> bool {
    let mut seen = BTreeSet::new();
    let mut files = 0;
    let mut failed = 0;
    for entry in std::fs::read_dir(folder).expect("the stored folder") {
        let path = entry.expect("a stored file").path();
        let file = std::fs::read_to_string(&path).expect("a stored tree");
        if holds_a_password(&file, passwords) {
            println!("{}: holds a password or a part of it", path.display());
            failed += 1;
        }
        shown(&file, &mut seen);
        files += 1;
    }
    for (what, from) in REACHED {
        if !seen.contains(*what) {
            println!("{NAME}: no stored tree shows {what} ({from})");
            failed += 1;
        }
    }
    for (what, why) in NOT_REACHED {
        if seen.contains(*what) {
            println!("{NAME}: {what} is shown, listed as not reached: {why}");
            failed += 1;
        }
    }
    println!(
        "{NAME}: {} entries demanded, {} not reached, {files} files read, {failed} failures",
        REACHED.len(),
        NOT_REACHED.len()
    );
    failed == 0
}
