//! Readings about the computer that are not about the processor's or card's load.

use std::{path::Path, time::Duration};

use serde_json::Value;

/// Total and available bytes of the system drive.
fn system_drive() -> Option<(u64, u64)> {
    let root = std::env::var("SystemDrive").map_or_else(|_| "/".into(), |d| format!("{d}\\"));
    let storage = sysinfo::DiskRefreshKind::nothing().with_storage();
    let disks = sysinfo::Disks::new_with_refreshed_list_specifics(storage).ok()?;
    let disk = disks.iter().find(|disk| disk.mount_point() == Path::new(&root))?;
    Some((disk.total_space(), disk.available_space()))
}

/// Percent of the system drive in use.
pub fn disk_used() -> Option<u8> {
    let (total, free) = system_drive()?;
    Some((total.saturating_sub(free) * 100 / total.max(1)) as u8)
}

/// Free bytes on the system drive.
pub fn disk_free() -> Option<u64> {
    Some(system_drive()?.1)
}

/// Used and total bytes of memory.
pub fn memory() -> Option<(u64, u64)> {
    let mut system = sysinfo::System::new().ok()?;
    system.refresh_memory();
    Some((system.used_memory(), system.total_memory()))
}

/// Seconds since the computer started.
pub fn uptime() -> Option<u64> {
    sysinfo::System::uptime().ok().filter(|s| *s > 0)
}

/// Percent of charge; `None` on a computer without a battery.
#[cfg(windows)]
pub fn battery() -> Option<u8> {
    use ::windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: the structure is ours to be written.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // 255 is unknown, and flag 128 means there is no battery.
    (status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100)
        .then_some(status.BatteryLifePercent)
}

// shortcut: no battery reading outside Windows, add it with macOS support.
#[cfg(not(windows))]
pub fn battery() -> Option<u8> {
    None
}

/// Where LibreHardwareMonitor serves its readings when its web server is on.
const HARDWARE_MONITOR: &str = "http://127.0.0.1:8085/data.json";

/// Degrees Celsius of the processor. Windows gives this only to a kernel driver,
/// so it is asked from LibreHardwareMonitor, which the user may run.
pub fn cpu_temperature() -> Option<u8> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_millis(800)))
        .max_redirects(0)
        .build()
        .into();
    let text = agent.get(HARDWARE_MONITOR).call().ok()?.body_mut().read_to_string().ok()?;
    processor_temperature(&serde_json::from_str(&text).ok()?)
}

/// The package temperature in the monitor's tree, or else the hottest core.
fn processor_temperature(tree: &Value) -> Option<u8> {
    fn walk<'a>(node: &'a Value, cpu: bool, group: bool, found: &mut Vec<(&'a str, f32)>) {
        let text = node["Text"].as_str().unwrap_or_default();
        let cpu = cpu || node["ImageURL"].as_str().is_some_and(|u| u.ends_with("cpu.png"));
        if cpu && group {
            // For example `45,5 °C`, with the decimal mark of the system.
            let value = node["Value"].as_str().unwrap_or_default();
            let number = value.split_whitespace().next().unwrap_or_default().replace(',', ".");
            if let Ok(number) = number.parse() {
                found.push((text, number));
            }
        }
        let group = text == "Temperatures";
        for child in node["Children"].as_array().into_iter().flatten() {
            walk(child, cpu, group, found);
        }
    }
    let mut found = Vec::new();
    walk(tree, false, false, &mut found);
    // Distances to the limit are temperatures too, but not the one asked for.
    found.retain(|(name, _)| !name.contains("Distance"));
    let package = found.iter().find(|(name, _)| name.contains("Package") || name.contains("Tctl"));
    let value = match package {
        Some((_, value)) => *value,
        None => found.iter().map(|(_, value)| *value).reduce(f32::max)?,
    };
    Some(value.round().clamp(0.0, 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn finds_the_processor_temperature() {
        let sensor = |name: &str, value: &str| json!({ "Text": name, "Value": value });
        let hardware = |icon: &str, sensors: Vec<Value>| {
            json!({ "Text": "x", "ImageURL": icon, "Children": [
                { "Text": "Temperatures", "Children": sensors }] })
        };
        let tree = json!({ "Text": "Sensor", "Children": [
            hardware("images_icon/nvidia.png", vec![sensor("GPU Core", "80,0 °C")]),
            hardware("images_icon/cpu.png", vec![
                sensor("CCD1", "70,0 °C"), sensor("Core (Tctl/Tdie)", "45,6 °C")]),
        ]});
        assert_eq!(processor_temperature(&tree), Some(46));
        assert_eq!(processor_temperature(&json!({})), None);
    }

    #[test]
    fn reads_the_system_drive_and_memory() {
        assert!(disk_used().is_some_and(|percent| percent <= 100));
        assert!(memory().is_some_and(|(used, total)| used <= total));
    }
}
