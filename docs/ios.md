# An application on iPhone and iPad

On iOS `mikui::run` opens a window of our own on UIKit, without winit
(#1478). It has been run in the iPhone Simulator only, not on a phone.

To run an example of `mikui` in the Simulator, on a Mac with Xcode, an iOS
Simulator runtime and the Rust target `aarch64-apple-ios-sim`:

```sh
scripts/ios-simulator.sh counter "iPhone 16"
```

The second argument is the name or the id of a simulated device. Without it the
script uses the one that is booted, and fails when none is.

## What the application bundle needs

- **A deployment target of iOS 13 or later.** The window uses scenes, which
  older versions do not have, and the compiler's own default can be older. Set
  `IPHONEOS_DEPLOYMENT_TARGET` when you build, and the same version as
  `MinimumOSVersion` in `Info.plist`. The script uses 15.0.
- **`UIApplicationSceneManifest` in `Info.plist`,** with
  `UIApplicationSupportsMultipleScenes` set to false. It names no scene
  delegate: the window brings its own. On iOS 18.4 the window also opened
  without the manifest; other versions were not tried.
- **`UILaunchScreen` in `Info.plist`,** which can be empty. Without it the
  system shows the application in a small, scaled window.

`scripts/ios-simulator.sh` writes an `Info.plist` with all three.

## What to know

- `mikui::run` does not return once the system has the process. It returns only
  for an error that is found before, and with `HEADLESS` set. A later error is
  written to the standard error and ends the process.
- An application has one window.
- Only `mikui::run` and `Application::run` open it. `Mikui::run`, and with it
  `run!(…, wgpu)`, used winit on iOS before. Without the `winit` feature of
  `mikui-graphics` it now returns an error there.
- A finger taps and scrolls. The keyboard, the safe areas, accessibility and
  the system's clipboard are still missing. Content lies under the status bar,
  and a control there cannot be tapped.
