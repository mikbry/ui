//! The program behind `scripts/record-real-window.sh`: it shows the live table
//! or the large-data view in a real window and records how long the interface
//! thread was busy with each event. Only the script runs it; see
//! `docs/reports/state-real-window-1333/README.md`.

#[cfg(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
))]
mod large_data;
#[cfg(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
))]
mod run;

#[cfg(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
))]
fn main() -> std::process::ExitCode {
    run::main()
}

#[cfg(not(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
)))]
fn main() {
    println!("recorded_runs: no winit window in this build; nothing was recorded");
}
