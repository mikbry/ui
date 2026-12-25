//! The physical footprint of this process, for the recorded runs. Shared by
//! them through `#[path]`.

/// Physical footprint of this process: `(current, peak)` in bytes. `None`
/// where there is no `/usr/bin/footprint`.
pub fn footprint() -> Result<Option<(u64, u64)>, Box<dyn std::error::Error>> {
    if !cfg!(target_os = "macos") {
        return Ok(None);
    }
    let out = std::process::Command::new("/usr/bin/footprint")
        .args(["-f", "bytes", "--noCategories", "-p"])
        .arg(std::process::id().to_string())
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(key))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|number| number.parse::<u64>().ok())
    };
    match (value("phys_footprint:"), value("phys_footprint_peak:")) {
        (Some(current), Some(peak)) if out.status.success() => Ok(Some((current, peak))),
        _ => Err("could not read the footprint from /usr/bin/footprint".into()),
    }
}
