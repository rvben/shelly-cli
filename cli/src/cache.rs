use std::net::IpAddr;
use std::path::PathBuf;

use anyhow::Result;

use crate::errors::AmbiguousDevice;
use shelly_core::model::DeviceInfo;

fn cache_path() -> Result<PathBuf> {
    let dir = dirs::config_dir()
        .ok_or_else(|| anyhow::anyhow!("cannot determine config directory"))?
        .join("shelly-cli");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("devices.json"))
}

pub fn load_devices() -> Result<Vec<DeviceInfo>> {
    let path = cache_path()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let data = std::fs::read_to_string(&path)?;
    let devices: Vec<DeviceInfo> = serde_json::from_str(&data)?;
    Ok(devices)
}

/// Returns true if the device cache file exists on disk.
pub fn cache_exists() -> bool {
    cache_path().ok().is_some_and(|p| p.exists())
}

pub fn save_devices(devices: &[DeviceInfo]) -> Result<()> {
    let path = cache_path()?;
    let data = serde_json::to_string_pretty(devices)?;
    std::fs::write(&path, data)?;
    Ok(())
}

/// Record the name a device now has, so it is found by it without another
/// discovery. A device that is not cached is left out.
pub fn set_device_name(ip: IpAddr, name: Option<&str>) {
    if let Ok(mut devices) = load_devices()
        && let Some(cached) = devices.iter_mut().find(|d| d.ip == ip)
    {
        cached.name = name.filter(|n| !n.is_empty()).map(str::to_string);
        let _ = save_devices(&devices);
    }
}

/// The one device `name` refers to, ignoring case: the device with that exact
/// name or id, and only if there is none, the device whose name contains it.
pub fn find_device_by_name(
    devices: &[DeviceInfo],
    name: &str,
) -> Result<Option<DeviceInfo>, AmbiguousDevice> {
    let name_lower = name.to_lowercase();
    let mut matches: Vec<&DeviceInfo> = devices
        .iter()
        .filter(|d| {
            d.display_name().to_lowercase() == name_lower || d.id.to_lowercase() == name_lower
        })
        .collect();
    if matches.is_empty() {
        matches = devices
            .iter()
            .filter(|d| d.display_name().to_lowercase().contains(&name_lower))
            .collect();
    }

    match matches.as_slice() {
        [] => Ok(None),
        [device] => Ok(Some((*device).clone())),
        _ => Err(AmbiguousDevice {
            name: name.to_string(),
            candidates: matches
                .iter()
                .map(|d| format!("{} (id {}, {})", d.display_name(), d.id, d.ip))
                .collect(),
        }),
    }
}

/// Find a device by name, returning helpful suggestions on failure.
pub fn find_device_by_name_with_suggestions(
    devices: &[DeviceInfo],
    name: &str,
) -> Result<DeviceInfo> {
    if let Some(device) = find_device_by_name(devices, name)? {
        return Ok(device);
    }

    let name_lower = name.to_lowercase();

    let mut candidates: Vec<(&str, f64)> = devices
        .iter()
        .flat_map(|d| {
            let display = d.display_name();
            let mut entries = vec![(
                display,
                strsim::normalized_damerau_levenshtein(&name_lower, &display.to_lowercase()),
            )];
            if d.id != display {
                entries.push((
                    d.id.as_str(),
                    strsim::normalized_damerau_levenshtein(&name_lower, &d.id.to_lowercase()),
                ));
            }
            entries
        })
        .filter(|(_, score)| *score > 0.4)
        .collect();

    candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    candidates.dedup_by(|a, b| a.0 == b.0);
    candidates.truncate(3);

    if candidates.is_empty() {
        anyhow::bail!("device '{name}' not found in cache. Run 'shelly discover' first.");
    }

    let suggestions: Vec<String> = candidates
        .iter()
        .map(|(name, _)| format!("  {name}"))
        .collect();
    anyhow::bail!(
        "device '{name}' not found. Did you mean:\n{}",
        suggestions.join("\n")
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use shelly_core::model::DeviceGeneration;

    fn test_device(name: &str, id: &str, generation: DeviceGeneration) -> DeviceInfo {
        DeviceInfo {
            ip: "192.0.2.1".parse().unwrap(),
            name: Some(name.to_string()),
            id: id.to_string(),
            mac: "AABBCCDDEEFF".to_string(),
            model: "SHSW-PM".to_string(),
            generation,
            firmware_version: "1.0.0".to_string(),
            auth_enabled: false,
            num_outputs: 1,
            num_meters: 1,
            app: None,
            device_type: None,
        }
    }

    fn sample_devices() -> Vec<DeviceInfo> {
        vec![
            test_device("Kitchen Light", "shellypm-001", DeviceGeneration::Gen1),
            test_device("Living Room", "shellyplus1pm-002", DeviceGeneration::Gen2),
            test_device("Bedroom Fan", "shelly1minig3-003", DeviceGeneration::Gen3),
        ]
    }

    #[test]
    fn find_by_exact_name() {
        let devices = sample_devices();
        let found = find_device_by_name(&devices, "Kitchen Light")
            .unwrap()
            .unwrap();
        assert_eq!(found.id, "shellypm-001");
    }

    #[test]
    fn find_by_exact_name_case_insensitive() {
        let devices = sample_devices();
        let found = find_device_by_name(&devices, "kitchen light")
            .unwrap()
            .unwrap();
        assert_eq!(found.id, "shellypm-001");
    }

    #[test]
    fn find_by_id() {
        let devices = sample_devices();
        let found = find_device_by_name(&devices, "shellyplus1pm-002")
            .unwrap()
            .unwrap();
        assert_eq!(found.name.as_deref(), Some("Living Room"));
    }

    #[test]
    fn find_by_substring() {
        let devices = sample_devices();
        let found = find_device_by_name(&devices, "kitchen").unwrap().unwrap();
        assert_eq!(found.id, "shellypm-001");
    }

    #[test]
    fn find_no_match() {
        let devices = sample_devices();
        assert!(
            find_device_by_name(&devices, "Garage Door")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn suggestions_for_typo() {
        let devices = sample_devices();
        let err = find_device_by_name_with_suggestions(&devices, "Kitchn Light").unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("Did you mean"),
            "expected suggestions, got: {msg}"
        );
        assert!(
            msg.contains("Kitchen Light"),
            "expected Kitchen Light in suggestions, got: {msg}"
        );
    }

    #[test]
    fn suggestions_for_completely_unrelated() {
        let devices = sample_devices();
        let err = find_device_by_name_with_suggestions(&devices, "xyzzy12345").unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("not found in cache"),
            "expected no-match message, got: {msg}"
        );
    }

    #[test]
    fn find_empty_device_list() {
        let devices: Vec<DeviceInfo> = Vec::new();
        assert!(find_device_by_name(&devices, "anything").unwrap().is_none());
    }
}
