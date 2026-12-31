//! The program behind `scripts/record-real-window.sh`: it shows the live table
//! or the large-data view in a real window and records how long the interface
//! thread was busy with each event. Only the script runs it; see
//! `docs/reports/state-real-window-1333/README.md`.

#[cfg(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
))]
mod large_data;
#[cfg(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
))]
mod run;

#[cfg(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
))]
fn main() -> std::process::ExitCode {
    run::main()
}

#[cfg(not(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
)))]
fn main() {
    println!("recorded_runs: no window in this build; nothing was recorded");
}
