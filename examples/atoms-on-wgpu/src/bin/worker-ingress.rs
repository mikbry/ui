//! Seeded, opt-in native worker demonstration. See `../../README.md`.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    atoms_on_wgpu::worker::run(false)?;
    Ok(())
}
