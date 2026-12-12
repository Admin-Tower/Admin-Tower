//! Optional display cache. Never used for approval or host identity verification.
use crate::inventory::{self, Host, HostInput, Store};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    endpoint: String,
    updated_at: u64,
    name: String,
    hostname: String,
    kernel: String,
    uptime_seconds: Option<u64>,
}

#[derive(Serialize)]
pub struct Row {
    #[serde(flatten)]
    host: Host,
    #[serde(skip_serializing_if = "Option::is_none")]
    facts: Option<Facts>,
}

pub fn endpoint(settings: &HostInput) -> String {
    let identity = (
        &settings.address,
        settings.port,
        &settings.username,
        &settings.authentication,
        &settings.jump_host,
    );
    use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine};
    STANDARD_NO_PAD.encode(Sha256::digest(
        serde_json::to_vec(&identity).expect("serializable host identity"),
    ))
}

fn load(store: &Store, host: &Host) -> Option<Facts> {
    inventory::validate_id(&host.id).ok()?;
    let path = store.directory.join("facts").join(&host.id);
    let mut bytes = Vec::new();
    inventory::protected_file(&path, true)
        .ok()?
        .take(4097)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    let facts: Facts = serde_json::from_slice(&bytes).ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    (facts.endpoint == endpoint(&host.settings)
        && !facts.name.is_empty()
        && facts.updated_at > 0
        && facts.updated_at <= now * 1000)
        .then_some(facts)
}

pub fn rows(store: &Store, hosts: Vec<Host>, with_facts: bool) -> Vec<Row> {
    hosts
        .into_iter()
        .map(|host| {
            let facts = if with_facts { load(store, &host) } else { None };
            Row { host, facts }
        })
        .collect()
}

pub fn forget(store: &Store, id: &str) {
    let directory = store.directory.join("facts");
    if inventory::validate_id(id).is_ok()
        && directory.exists()
        && inventory::private_dir(&directory).is_ok()
    {
        let _ = std::fs::remove_file(directory.join(id));
    }
}

pub fn remember(store: &Store, host: &Host, system: &str, collected_at: u64) -> Option<()> {
    inventory::validate_id(&host.id).ok()?;
    if load(store, host)
        .is_some_and(|existing| existing.updated_at > collected_at.saturating_mul(1000))
    {
        return None;
    }
    let field = |key: &str| {
        system
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .unwrap_or_default()
            .trim()
            .trim_matches(['\'', '"'])
            .to_owned()
    };
    let mut name = field("PRETTY_NAME=");
    if name.is_empty() {
        name = format!("{} {}", field("NAME="), field("VERSION_ID="))
            .trim()
            .to_owned();
    }
    if name.is_empty() || collected_at == 0 {
        return None;
    }
    let facts = Facts {
        endpoint: endpoint(&host.settings),
        updated_at: collected_at.checked_mul(1000)?,
        name,
        hostname: field("Hostname:"),
        kernel: field("Kernel:"),
        uptime_seconds: field("UptimeSeconds:").split('.').next()?.parse().ok(),
    };
    let directory = store.directory.join("facts");
    inventory::private_dir(&directory).ok()?;
    let mut file = tempfile::NamedTempFile::new_in(&directory).ok()?;
    serde_json::to_writer(&mut file, &facts).ok()?;
    if file.as_file().metadata().ok()?.len() > 4096 {
        return None;
    }
    file.persist(directory.join(&host.id)).ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_observations_survive_reload() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store { directory: temp.path().join("app") };
        let hosts: Vec<_> = (0..4).map(|id| {
            let settings = serde_json::from_value(serde_json::json!({
                "name":format!("Test {id}"),"address":format!("host-{id}.invalid"),"username":"admin","port":22,
                "authentication":{"kind":"keyFile","filename":"fixture"}
            })).unwrap();
            store.save(None, settings).unwrap()
        }).collect();
        std::thread::scope(|scope| {
            for host in &hosts {
                scope.spawn(|| store.remember_facts(host, "NAME=Ubuntu", 42));
            }
        });
        assert!(hosts.iter().all(|host| load(&store, host).is_some()));
    }

    #[test]
    fn restart_preserves_verified_facts_only_for_the_original_endpoint() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store {
            directory: temp.path().join("app"),
        };
        let settings = serde_json::from_value(serde_json::json!({
            "name":"Test","address":"example.invalid","username":"admin","port":22,
            "authentication":{"kind":"keyFile","filename":"private-key"}
        }))
        .unwrap();
        let mut host = store.save(None, settings).unwrap();
        remember(&store, &host, "PRETTY_NAME=\"Ubuntu\"\nHostname: host.local\nKernel: Linux\nUptimeSeconds: 54.3\nOTHER=secret", 42).unwrap();
        let restarted = Store {
            directory: store.directory.clone(),
        };
        let facts = load(&restarted, &host).unwrap();
        assert_eq!(facts.updated_at, 42000);
        assert_eq!(facts.uptime_seconds, Some(54));
        let text = serde_json::to_string(&facts).unwrap();
        assert!(!text.contains("secret") && !text.contains("private-key"));
        host.settings.name = "Renamed".into();
        assert!(load(&restarted, &host).is_some());
        host.settings.port = 2222;
        assert!(load(&restarted, &host).is_none());
        restarted
            .save(Some(host.id.clone()), host.settings.clone())
            .unwrap();
        host.settings.port = 22;
        restarted.remember_facts(&host, "NAME=Late", 45);
        assert!(load(&restarted, &host).is_none());
        remember(&store, &host, "NAME=Ubuntu", 43).unwrap();
        store.delete(&host.id).unwrap();
        assert!(load(&restarted, &host).is_none());
    }
}
