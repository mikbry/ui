//! Real compositor diagnostic for the text-input-v3 ownership boundary.

#[cfg(target_os = "linux")]
mod fence;
#[cfg(target_os = "linux")]
mod fixture;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    fixture::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("wayland-ime-probe requires Linux and a private Wayland compositor");
    std::process::exit(1);
}
