use super::{Host, Result, Section};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub(super) const COLLECTOR: &str = include_str!("inventory-health.sh");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub(super) target: Host,
    pub(super) collected_at: u64,
    pub(super) sections: Vec<Section>,
    health: Health,
    #[serde(skip_serializing_if = "Option::is_none")]
    kernel_inventory: Option<KernelInventory>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KernelInventory {
    running: String,
    installed: Vec<(String, String)>,
    candidates: Vec<(String, String)>,
    collected_at: u64,
}

fn kernel_inventory(text: &str, collected_at: u64) -> Option<KernelInventory> {
    let running = text.lines().next()?.strip_prefix("running ")?.to_owned();
    let rows = |kind: &str| {
        text.lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                if fields.next()? != kind {
                    return None;
                }
                let name = fields.next()?;
                let version = fields.next()?;
                if !name.starts_with("linux-image-") || fields.next().is_some() {
                    return None;
                }
                Some((name.to_owned(), version.to_owned()))
            })
            .take(40)
            .collect()
    };
    Some(KernelInventory {
        running,
        installed: rows("installed"),
        candidates: rows("candidate"),
        collected_at,
    })
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Health {
    collected_at: u64,
    disk: Disk,
    failed_services: Option<usize>,
    reboot_required: Option<bool>,
}

#[derive(Serialize)]
struct Disk {
    complete: bool,
    low: Vec<Filesystem>,
}

#[derive(Serialize)]
struct Filesystem {
    mount: &'static str,
    percent: u32,
}

fn disk(fields: &HashMap<&str, String>) -> Disk {
    let mut disk = Disk {
        complete: true,
        low: Vec::new(),
    };
    let mut devices = HashSet::new();
    for mount in ["/", "/var", "/boot"] {
        let row = fields.get(mount).and_then(|value| {
            let mut lines = value.lines();
            if lines.next()? != "ok" {
                return None;
            }
            lines.next()?; // df column headings
            let (source_and_percent, target) =
                lines.next()?.trim_end().rsplit_once(char::is_whitespace)?;
            let (source, percent) = source_and_percent
                .trim_end()
                .rsplit_once(char::is_whitespace)?;
            Some((
                source.trim_end().to_owned(),
                percent.strip_suffix('%')?.parse::<u32>().ok()?,
                target,
            ))
        });
        let Some((source, percent, target)) = row else {
            disk.complete = false;
            continue;
        };
        if (mount == "/" || mount == target) && devices.insert(source) && percent >= 85 {
            disk.low.push(Filesystem { mount, percent });
        }
    }
    disk
}

pub(super) fn parse(bytes: &[u8], host: Host, collected_at: u64) -> Result<SystemInfo> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid inventory response.")?;
    let fields: HashMap<_, _> = text
        .lines()
        .filter_map(|line| {
            let (key, encoded) = line.strip_prefix("AT-health\t")?.split_once('\t')?;
            let decoded = STANDARD.decode(encoded).ok()?;
            if decoded.len() > 8192 {
                return None;
            }
            Some((key, String::from_utf8(decoded).ok()?))
        })
        .collect();
    let system = fields
        .get("system")
        .filter(|value| {
            value
                .lines()
                .any(|line| line.starts_with("NAME=") || line.starts_with("PRETTY_NAME="))
        })
        .ok_or("The host did not report OS information.")?;
    let failed_services = fields.get("services").and_then(|value| {
        let mut lines = value.lines();
        (lines.next()? == "ok").then(|| lines.filter(|line| !line.trim().is_empty()).count())
    });
    let reboot_required = match fields.get("reboot").map(String::as_str) {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    };
    Ok(SystemInfo {
        target: host,
        collected_at,
        sections: vec![Section {
            id: "system".into(),
            status: "ok".into(),
            output: system.clone(),
            truncated: false,
        }],
        health: Health {
            collected_at,
            disk: disk(&fields),
            failed_services,
            reboot_required,
        },
        kernel_inventory: fields
            .get("kernel")
            .and_then(|text| kernel_inventory(text, collected_at)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn kernel_versions_distinguish_running_installed_and_candidates() {
        let report = kernel_inventory("running 6.8.0-1-generic\ninstalled linux-image-generic 6.8.0.49\ncandidate linux-image-generic 6.8.0.53\n", 42).unwrap();
        assert_eq!(report.running, "6.8.0-1-generic");
        assert_eq!(report.installed[0].1, "6.8.0.49");
        assert_eq!(report.candidates[0].1, "6.8.0.53");
        assert_eq!(report.collected_at, 42);
    }

    #[test]
    fn disk_checks_thresholds_and_shared_filesystems() {
        let fields = HashMap::from([
            (
                "/",
                "ok\nFilesystem Use% Mounted on\n/dev/root  84% /".into(),
            ),
            (
                "/var",
                "ok\nFilesystem Use% Mounted on\n/dev/root  84% /".into(),
            ),
            (
                "/boot",
                "ok\nFilesystem Use% Mounted on\n/dev/boot  85% /boot".into(),
            ),
        ]);
        let disks = disk(&fields);
        assert!(disks.complete);
        assert_eq!(disks.low.len(), 1);
        assert_eq!(disks.low[0].mount, "/boot");
        let shared = HashMap::from([
            ("/", "ok\nheader\n/dev/root 90% /".into()),
            ("/var", "ok\nheader\n/dev/root 90% /var".into()),
        ]);
        let disks = disk(&shared);
        assert!(!disks.complete);
        assert_eq!(disks.low.len(), 1);
        assert_eq!(disks.low[0].mount, "/");
    }

    #[test]
    fn incomplete_checks_leave_operating_system_available() {
        let (_, _, host) = super::super::tests::fixture();
        let data = [
            ("system", "NAME=Ubuntu\nHostname: fixture"),
            ("/", "ok\nheader\n/dev/root 91% /"),
            ("services", ""),
        ]
        .map(|(key, value)| format!("AT-health\t{key}\t{}", STANDARD.encode(value)))
        .join("\n");
        let result = parse(data.as_bytes(), host, 100).unwrap();
        assert!(result.sections[0].output.contains("Hostname: fixture"));
        assert!(!result.health.disk.complete);
        assert_eq!(result.health.disk.low.len(), 1);
        assert_eq!(result.health.failed_services, None);
        assert_eq!(result.health.reboot_required, None);
    }

    #[test]
    fn live_linux_inventory_collector_reports_system_and_root_filesystem() {
        let (_, _, host) = super::super::tests::fixture();
        let output = Command::new("/bin/sh")
            .args(["-c", COLLECTOR])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("AT-health\t/\t"));
        let result = parse(&output.stdout, host, 100).unwrap();
        assert!(result.sections[0].output.contains("Hostname: "));
        assert!(result.health.disk.complete);
    }
}
