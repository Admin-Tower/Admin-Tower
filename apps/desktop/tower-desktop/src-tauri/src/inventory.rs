//! Local metadata only. Private key bytes never pass through this module.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::IpAddr,
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, String>;
const MAX_INVENTORY_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Authentication {
    Agent { fingerprint: String },
    KeyFile { filename: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostInput {
    pub name: String,
    pub address: String,
    pub username: String,
    pub port: u16,
    pub authentication: Authentication,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_exclusion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump_host: Option<JumpHost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_check: Option<crate::maintenance_health::Check>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JumpHost {
    pub address: String,
    pub username: String,
    pub port: u16,
    pub authentication: Authentication,
}

impl JumpHost {
    pub(crate) fn settings(&self) -> HostInput {
        HostInput {
            name: "SSH jump host".into(),
            address: self.address.clone(),
            username: self.username.clone(),
            port: self.port,
            authentication: self.authentication.clone(),
            tags: vec![],
            maintenance_note: None,
            maintenance_exclusion: None,
            console_url: None,
            jump_host: None,
            maintenance_check: None,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Host {
    pub id: String,
    pub settings: HostInput,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Exclusion {
    pub id: String,
    pub name: String,
    pub reason: String,
}

pub fn maintenance_targets(hosts: Vec<Host>) -> Result<(Vec<Host>, Vec<Exclusion>)> {
    let mut eligible = Vec::new();
    let mut excluded = Vec::new();
    for host in hosts {
        if let Some(reason) = host.settings.maintenance_exclusion {
            excluded.push(Exclusion { id: host.id, name: host.settings.name, reason });
        } else {
            eligible.push(host);
        }
    }
    if eligible.is_empty() && !excluded.is_empty() {
        return Err(format!("All targets excluded from maintenance. {}", excluded.iter()
            .map(|entry| format!("{} · {}", entry.name, entry.reason)).collect::<Vec<_>>().join(", ")));
    }
    Ok((eligible, excluded))
}

impl Host {
    pub(crate) fn shares_endpoint_with(&self, targets: &[Host]) -> bool {
        targets.iter().any(|target| {
            if self.settings.port != target.settings.port {
                return false;
            }
            same_address(&self.settings.address, &target.settings.address)
        })
    }
}

fn same_address(left: &str, right: &str) -> bool {
    match (left.parse::<IpAddr>(), right.parse::<IpAddr>()) {
        (Ok(left), Ok(right)) => left.to_canonical() == right.to_canonical(),
        _ => left.eq_ignore_ascii_case(right),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub member_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matching_tag: Option<String>,
}

impl Group {
    fn resolved(&self, hosts: &[Host]) -> Self {
        let mut group = self.clone();
        if let Some(tag) = &self.matching_tag {
            group.member_ids = hosts
                .iter()
                .filter(|host| host.settings.tags.contains(tag))
                .map(|host| host.id.clone())
                .collect();
        }
        group
    }
}

fn validate_tag(tag: &str) -> Result<()> {
    if tag.is_empty()
        || tag.len() > 32
        || !tag
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
    {
        return Err("Tags use 1–32 lowercase letters, digits, hyphens or underscores.".into());
    }
    Ok(())
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationTargets {
    pub host_ids: Vec<String>,
    pub group_ids: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    version: u32,
    hosts: Vec<Host>,
    #[serde(default)]
    groups: Vec<Group>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RestorePreview {
    added_hosts: Vec<String>,
    added_groups: Vec<String>,
    conflicts: Vec<String>,
    revision: String,
}

impl Inventory {
    fn validate(&mut self) -> Result<()> {
        if ![1, 2].contains(&self.version) {
            return Err("Unsupported inventory version; existing file preserved.".into());
        }
        let mut ids = HashSet::new();
        for host in &self.hosts {
            validate_id(&host.id)?;
            validate_host(&host.settings)?;
            if !ids.insert(&host.id) {
                return Err("Duplicate host IDs in inventory; existing file preserved.".into());
            }
        }
        if self.version == 1 && !self.groups.is_empty() {
            return Err("Version 1 inventory cannot contain groups.".into());
        }
        let mut group_ids = HashSet::new();
        for group in &self.groups {
            validate_id(&group.id)?;
            validate_group(&group.name, &group.member_ids, &self.hosts)?;
            if let Some(tag) = &group.matching_tag {
                validate_tag(tag)?;
            }
            if !group_ids.insert(&group.id) {
                return Err("Duplicate group IDs in self.".into());
            }
        }
        self.version = 2;
        Ok(())
    }
}

pub fn uid() -> u32 {
    // SAFETY: geteuid has no preconditions or pointers.
    unsafe { libc::geteuid() }
}

pub fn validate_filename(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 255
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_- .".contains(&b))
        || name.trim() != name
        || name == "config"
        || name.starts_with("known_hosts")
        || name.starts_with("authorized_keys")
        || name.ends_with(".pub")
        || Path::new(name).components().count() != 1
    {
        return Err(
            "Choose a key file directly inside ~/.ssh (no symlinks or special path characters)."
                .into(),
        );
    }
    Ok(())
}

pub fn validate_host(host: &HostInput) -> Result<()> {
    if host.maintenance_exclusion.as_ref().is_some_and(|reason| {
        reason.trim().is_empty() || reason.len() > 500 || reason.chars().any(char::is_control)
    }) {
        return Err("Enter a maintenance exclusion reason of up to 500 bytes on one line.".into());
    }
    if host.maintenance_note.as_ref().is_some_and(|note| {
        note.len() > 2000
            || note
                .chars()
                .any(|character| character.is_control() && character != '\n')
    }) {
        return Err("Maintenance notes allow up to 2,000 bytes of plain text.".into());
    }
    if let Some(value) = &host.console_url {
        parse_console_link(value)?;
    }
    if host.tags.len() > 20 || host.tags.iter().collect::<HashSet<_>>().len() != host.tags.len() {
        return Err("Choose up to 20 unique host tags.".into());
    }
    for tag in &host.tags {
        validate_tag(tag)?;
    }
    let dns = host.address.len() <= 253
        && host.address.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    if !(dns || host.address.parse::<IpAddr>().is_ok()) {
        return Err("Enter a hostname, IPv4 address, or unbracketed IPv6 address.".into());
    }
    if host.name.trim().is_empty()
        || host.name.len() > 120
        || host.name.chars().any(char::is_control)
    {
        return Err("Name must contain 1–120 bytes and no control characters.".into());
    }
    if host.username.is_empty()
        || host.username.len() > 64
        || host.username.starts_with('-')
        || !host
            .username
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        return Err(
            "Enter an explicit SSH username using letters, numbers, dots, underscores or hyphens."
                .into(),
        );
    }
    if host.port == 0 {
        return Err("Port must be between 1 and 65535.".into());
    }
    if let Some(check) = &host.maintenance_check {
        check.validate()?;
    }
    match &host.authentication {
        Authentication::KeyFile { filename } => validate_filename(filename)?,
        Authentication::Agent { fingerprint } => {
            let Some(hash) = fingerprint.strip_prefix("SHA256:") else {
                return Err("Select an SSH agent identity.".into());
            };
            if hash.len() != 43
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/".contains(&b))
            {
                return Err("Invalid agent fingerprint.".into());
            }
        }
    }
    if let Some(jump) = &host.jump_host {
        validate_host(&jump.settings()).map_err(|error| format!("Jump host: {error}"))?;
        if host.port == jump.port && same_address(&host.address, &jump.address) {
            return Err("The jump host and target must use different SSH endpoints.".into());
        }
    }
    Ok(())
}

pub(crate) fn console_link(value: &str) -> Result<tauri::Url> {
    let url = parse_console_link(value)?;
    if !value.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        || value.contains('\\')
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
        || value[8..].starts_with('/')
        || value[8..].split('/').next().is_some_and(|authority| authority.contains('@'))
    {
        return Err("Update the saved link to a complete HTTPS URL without whitespace.".into());
    }
    Ok(url)
}

// Preserve readability of older profiles while enforcing canonical syntax at launch.
fn parse_console_link(value: &str) -> Result<tauri::Url> {
    let url = tauri::Url::parse(value).map_err(|_| "Enter a valid HTTPS console link.")?;
    if value.len() > 512
        || url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Use an HTTPS console link without credentials, query parameters, or a fragment."
                .into(),
        );
    }
    Ok(url)
}

pub fn validate_id(id: &str) -> Result<()> {
    uuid::Uuid::parse_str(id)
        .map(|_| ())
        .map_err(|_| "Invalid host ID.".into())
}

/// Reject links in every existing component, including parents of protected files.
pub fn no_symlinks(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err("An absolute local path is required.".into());
    }
    let mut current = PathBuf::new();
    for part in path.components() {
        if matches!(part, Component::ParentDir | Component::CurDir) {
            return Err("Relative path components are not allowed.".into());
        }
        current.push(part);
        let meta = fs::symlink_metadata(&current)
            .map_err(|_| "A required local path is missing or inaccessible.")?;
        if meta.file_type().is_symlink() {
            return Err("Symlinks are not allowed for protected SSH or inventory paths.".into());
        }
    }
    Ok(())
}

pub fn protected_file(path: &Path, private: bool) -> Result<File> {
    no_symlinks(path)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| "Cannot open protected local file.")?;
    let meta = file
        .metadata()
        .map_err(|_| "Cannot inspect protected local file.")?;
    if !meta.is_file()
        || meta.uid() != uid()
        || meta.nlink() != 1
        || meta.mode() & if private { 0o077 } else { 0o022 } != 0
    {
        return Err("Local file has unsafe ownership, permissions, type, or hard links.".into());
    }
    Ok(file)
}

pub fn private_dir(path: &Path) -> Result<()> {
    if !path.exists() {
        let parent = path.parent().ok_or("Invalid inventory directory.")?;
        if !parent.exists() {
            private_dir(parent)?;
        }
        no_symlinks(parent)?;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(path)
            .map_err(|_| "Cannot create private application directory.")?;
    }
    no_symlinks(path)?;
    let meta = fs::metadata(path).map_err(|_| "Cannot inspect application directory.")?;
    if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o077 != 0 {
        return Err("Application directory must be owned by you with mode 0700.".into());
    }
    Ok(())
}

pub struct Store {
    pub directory: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportRow {
    row: usize,
    name: Option<String>,
    status: &'static str,
    detail: String,
}

struct StoreLock(File);

impl Drop for StoreLock {
    fn drop(&mut self) {
        // Explicit unlock also releases locks briefly inherited by a concurrent fork.
        // SAFETY: this descriptor remains owned and open until after Drop returns.
        unsafe {
            libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format: String,
    sha256: String,
    inventory: serde_json::Value,
}

fn backup_checksum(payload: &serde_json::Value) -> Result<String> {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(payload).map_err(|_| "Cannot serialize inventory backup.")?;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    Ok(URL_SAFE_NO_PAD.encode(Sha256::digest(bytes)))
}

impl Store {
    pub(crate) fn backup(&self) -> Result<serde_json::Value> {
        let _lock = self.lock()?;
        let payload = serde_json::to_value(self.read()?)
            .map_err(|_| "Cannot serialize inventory backup.")?;
        Ok(serde_json::json!({
            "format": "admin-tower-inventory-v1",
            "sha256": backup_checksum(&payload)?,
            "inventory": payload
        }))
    }

    pub(crate) fn restore(
        &self,
        source: &str,
        approve_revision: Option<&str>,
    ) -> Result<RestorePreview> {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        use sha2::{Digest, Sha256};
        if source.len() as u64 > MAX_INVENTORY_BYTES + 1024 {
            return Err("Backup exceeds the inventory size limit.".into());
        }
        let file: Backup = serde_json::from_str(source)
            .map_err(|_| "Incomplete or legacy backup. Create a fresh checksummed backup from the original profile.")?;
        if file.format != "admin-tower-inventory-v1"
            || file.sha256 != backup_checksum(&file.inventory)?
            || !file.inventory["groups"].is_array()
        {
            return Err("Backup integrity check failed. Choose an intact backup.".into());
        }
        let mut backup: Inventory = serde_json::from_value(file.inventory)
            .map_err(|_| "Invalid inventory backup.")?;
        backup.validate()?;
        let _lock = self.lock()?;
        let mut inventory = self.read()?;
        let mut digest = Sha256::new();
        digest.update(
            serde_json::to_vec(&inventory).map_err(|_| "Cannot review inventory revision.")?,
        );
        digest.update(source.as_bytes());
        let revision = URL_SAFE_NO_PAD.encode(digest.finalize());
        if approve_revision.is_some_and(|approved| approved != revision) {
            return Err("Inventory or backup changed. Review the restore again.".into());
        }
        let mut preview = RestorePreview {
            added_hosts: vec![],
            added_groups: vec![],
            conflicts: vec![],
            revision,
        };
        let mut members = std::collections::HashMap::new();
        for host in backup.hosts {
            if let Some(existing) = inventory.hosts.iter().find(|existing| {
                existing.id == host.id || host.shares_endpoint_with(std::slice::from_ref(existing))
            }) {
                if host.shares_endpoint_with(std::slice::from_ref(existing)) {
                    members.insert(host.id, existing.id.clone());
                }
                preview.conflicts.push(format!(
                    "Host {} already exists. The existing entry is kept.",
                    host.settings.name
                ));
            } else {
                members.insert(host.id.clone(), host.id.clone());
                preview.added_hosts.push(host.settings.name.clone());
                inventory.hosts.push(host);
            }
        }
        for mut group in backup.groups {
            if inventory.groups.iter().any(|existing| {
                existing.id == group.id || existing.name.eq_ignore_ascii_case(&group.name)
            }) {
                preview.conflicts.push(format!(
                    "Group {} already exists. The existing entry is kept.",
                    group.name
                ));
                continue;
            }
            let Some(mut restored_members) = group
                .member_ids
                .iter()
                .map(|id| members.get(id).cloned())
                .collect::<Option<Vec<_>>>()
            else {
                preview.conflicts.push(format!(
                    "Group {} references a conflicting host and was skipped.",
                    group.name
                ));
                continue;
            };
            restored_members.sort();
            restored_members.dedup();
            group.member_ids = restored_members;
            validate_group(&group.name, &group.member_ids, &inventory.hosts)?;
            preview.added_groups.push(group.name.clone());
            inventory.groups.push(group);
        }
        if approve_revision.is_some()
            && (!preview.added_hosts.is_empty() || !preview.added_groups.is_empty())
        {
            self.write(&inventory)?;
        }
        Ok(preview)
    }

    pub(crate) fn export_metadata(&self) -> Result<serde_json::Value> {
        let _lock = self.lock()?;
        let inventory = self.read()?;
        let hosts: Vec<_> = inventory
            .hosts
            .iter()
            .map(|host| {
                serde_json::json!({
                    "id": host.id, "name": host.settings.name, "address": host.settings.address,
                    "username": host.settings.username, "port": host.settings.port,
                })
            })
            .collect();
        let groups: Vec<_> = inventory.groups.iter().map(|group| {
            let resolved = group.resolved(&inventory.hosts);
            serde_json::json!({"id": resolved.id, "name": resolved.name, "memberIds": resolved.member_ids})
        }).collect();
        Ok(serde_json::json!({ "schemaVersion": 1, "hosts": hosts, "groups": groups }))
    }

    pub(crate) fn import_hosts(
        &self,
        source: &str,
        reviewed_rows: Option<&[usize]>,
    ) -> Result<Vec<ImportRow>> {
        if source.len() as u64 > MAX_INVENTORY_BYTES {
            return Err("Import exceeds the inventory size limit.".into());
        }
        let rows: Vec<serde_json::Value> = serde_json::from_str(source)
            .map_err(|_| "Import must be a JSON array of host settings.")?;
        let _lock = self.lock()?;
        let mut inventory = self.read()?;
        let mut accepted = Vec::new();
        let mut results = Vec::with_capacity(rows.len());
        for (index, row) in rows.into_iter().enumerate() {
            let name = row["name"]
                .as_str()
                .filter(|name| name.len() <= 120 && !name.chars().any(char::is_control))
                .map(str::to_owned);
            let settings = serde_json::from_value::<HostInput>(row)
                .map_err(|_| {
                    "Use a host name, address, username, port and saved SSH identity reference."
                        .to_owned()
                })
                .and_then(|settings| {
                    validate_host(&settings)?;
                    if let Some(link) = &settings.console_url {
                        console_link(link)?;
                    }
                    Ok(settings)
                });
            let (status, detail) = match settings {
                Err(error) => ("invalid", error),
                Ok(settings) => {
                    let host = Host {
                        id: uuid::Uuid::new_v4().to_string(),
                        settings,
                    };
                    if host.shares_endpoint_with(&inventory.hosts)
                        || host.shares_endpoint_with(&accepted)
                    {
                        (
                            "duplicate",
                            "An earlier row or an existing host uses this SSH address and port."
                                .into(),
                        )
                    } else if reviewed_rows.is_some_and(|rows| !rows.contains(&(index + 1))) {
                        (
                            "invalid",
                            "This row was not included in the approved preview.".into(),
                        )
                    } else {
                        accepted.push(host);
                        ("accepted", String::new())
                    }
                }
            };
            results.push(ImportRow {
                row: index + 1,
                name,
                status,
                detail,
            });
        }
        if reviewed_rows.is_some() && !accepted.is_empty() {
            inventory.hosts.extend(accepted);
            self.write(&inventory)?;
        }
        Ok(results)
    }

    fn lock(&self) -> Result<StoreLock> {
        private_dir(&self.directory)?;
        let path = self.directory.join("inventory.lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
            .map_err(|_| "Cannot open inventory lock.")?;
        protected_file(&path, true)?;
        // A burst of completed observations must not cause sibling writes to be lost.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(150);
        loop {
            // SAFETY: flock operates on this live owned descriptor, released by StoreLock.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                break;
            }
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock
                || std::time::Instant::now() >= deadline {
                return Err("Inventory is busy in another window. Please retry.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        Ok(StoreLock(file))
    }

    fn read(&self) -> Result<Inventory> {
        let path = self.directory.join("hosts.json");
        if matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok(Inventory {
                version: 2,
                hosts: vec![],
                groups: vec![],
            });
        }
        let mut bytes = Vec::new();
        protected_file(&path, true)?
            .take(MAX_INVENTORY_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Cannot read inventory; existing file was preserved.")?;
        if bytes.len() as u64 > MAX_INVENTORY_BYTES {
            return Err("Inventory exceeds the size limit; file preserved.".into());
        }
        let mut inventory: Inventory = serde_json::from_slice(&bytes)
            .map_err(|_| "Inventory is malformed; existing file was preserved. Restore a valid backup of hosts.json.")?;
        inventory.validate()?;
        Ok(inventory)
    }

    fn write(&self, inventory: &Inventory) -> Result<()> {
        let bytes =
            serde_json::to_vec_pretty(inventory).map_err(|_| "Cannot serialize inventory.")?;
        if bytes.len() as u64 > MAX_INVENTORY_BYTES {
            return Err("Inventory size limit reached.".into());
        }
        let mut temporary = tempfile::NamedTempFile::new_in(&self.directory)
            .map_err(|_| "Cannot create inventory update.")?;
        temporary
            .write_all(&bytes)
            .and_then(|_| temporary.as_file().sync_all())
            .map_err(|_| "Cannot write inventory update.")?;
        temporary
            .persist(self.directory.join("hosts.json"))
            .map_err(|_| "Cannot replace inventory atomically.")?;
        File::open(&self.directory)
            .and_then(|file| file.sync_all())
            .map_err(|_| "Cannot sync inventory directory.")?;
        Ok(())
    }

    pub fn verify_exclusions(&self, excluded: &[Exclusion]) -> Result<()> {
        if excluded.is_empty() { return Ok(()); }
        let current = self.list()?;
        for entry in excluded {
            if !current.iter().any(|host| host.id == entry.id
                && host.settings.maintenance_exclusion.as_ref() == Some(&entry.reason)) {
                return Err("Maintenance exclusions changed. Preview again.".into());
            }
        }
        Ok(())
    }

    pub fn remember_facts(&self, host: &Host, system: &str, collected_at: u64) {
        let Ok(_lock) = self.lock() else { return };
        let Ok(inventory) = self.read() else { return };
        if inventory.hosts.iter().any(|current| current.id == host.id &&
            crate::facts::endpoint(&current.settings) == crate::facts::endpoint(&host.settings)) {
            crate::facts::remember(self, host, system, collected_at);
        }
    }

    pub fn list(&self) -> Result<Vec<Host>> {
        let _lock = self.lock()?;
        Ok(self.read()?.hosts)
    }

    pub(crate) fn edit_tag(
        &self,
        expected: Vec<Host>,
        tag: String,
        add: bool,
        mut rules: Vec<(String, String)>,
    ) -> Result<Vec<Host>> {
        validate_tag(&tag)?;
        let _lock = self.lock()?;
        let mut inventory = self.read()?;
        let mut actual = inventory
            .groups
            .iter()
            .filter(|group| group.matching_tag.as_ref() == Some(&tag))
            .map(|group| (group.id.clone(), group.name.clone()))
            .collect::<Vec<_>>();
        actual.sort();
        rules.sort();
        if rules != actual {
            return Err("Tag groups changed. Refresh and review membership again.".into());
        }
        let reviewed = expected
            .iter()
            .map(|host| (host.id.as_str(), host))
            .collect::<std::collections::HashMap<_, _>>();
        let mut applied = Vec::new();
        for host in &mut inventory.hosts {
            if reviewed.get(host.id.as_str()).copied() != Some(&*host)
                || host.settings.tags.contains(&tag) == add
            {
                continue;
            }
            if add {
                if host.settings.tags.len() >= 20 {
                    continue;
                }
                host.settings.tags.push(tag.clone());
            } else {
                host.settings.tags.retain(|value| value != &tag);
            }
            applied.push(host.clone());
        }
        if !applied.is_empty() {
            self.write(&inventory)?;
        }
        Ok(applied)
    }

    pub fn save(&self, id: Option<String>, settings: HostInput) -> Result<Host> {
        validate_host(&settings)?;
        if let Some(link) = &settings.console_url {
            console_link(link)?;
        }
        let _lock = self.lock()?;
        let mut inventory = self.read()?;
        let host = if let Some(id) = id {
            validate_id(&id)?;
            let existing = inventory
                .hosts
                .iter_mut()
                .find(|h| h.id == id)
                .ok_or("Host no longer exists. Refresh the inventory.")?;
            if crate::facts::endpoint(&existing.settings) != crate::facts::endpoint(&settings) {
                crate::facts::forget(self, &id);
            }
            existing.settings = settings;
            existing.clone()
        } else {
            let host = Host {
                id: uuid::Uuid::new_v4().to_string(),
                settings,
            };
            inventory.hosts.push(host.clone());
            host
        };
        self.write(&inventory)?;
        Ok(host)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        validate_id(id)?;
        let _lock = self.lock()?;
        let mut inventory = self.read()?;
        let before = inventory.hosts.len();
        inventory.hosts.retain(|h| h.id != id);
        if before == inventory.hosts.len() {
            return Err("Host no longer exists.".into());
        }
        for group in &mut inventory.groups {
            group.member_ids.retain(|member| member != id);
        }
        self.write(&inventory)?;
        crate::facts::forget(self, id);
        Ok(())
    }

    pub fn groups(&self) -> Result<Vec<Group>> {
        let _lock = self.lock()?;
        let inventory = self.read()?;
        Ok(inventory
            .groups
            .iter()
            .map(|group| group.resolved(&inventory.hosts))
            .collect())
    }

    pub fn save_group(
        &self,
        id: Option<String>,
        name: String,
        member_ids: Vec<String>,
    ) -> Result<Group> {
        self.save_group_rule(id, name, member_ids, None)
    }

    pub(crate) fn save_group_rule(
        &self,
        id: Option<String>,
        name: String,
        member_ids: Vec<String>,
        matching_tag: Option<String>,
    ) -> Result<Group> {
        let _lock = self.lock()?;
        let mut inventory = self.read()?;
        let name = name.trim().to_owned();
        let member_ids = if let Some(tag) = &matching_tag {
            validate_tag(tag)?;
            Vec::new()
        } else {
            member_ids
        };
        validate_group(&name, &member_ids, &inventory.hosts)?;
        let group = Group {
            id: id
                .clone()
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            name,
            member_ids,
            matching_tag,
        };
        if let Some(id) = id {
            validate_id(&id)?;
            *inventory
                .groups
                .iter_mut()
                .find(|g| g.id == id)
                .ok_or("Group no longer exists.")? = group.clone();
        } else {
            inventory.groups.push(group.clone());
        }
        self.write(&inventory)?;
        Ok(group.resolved(&inventory.hosts))
    }

    pub fn delete_group(&self, id: &str) -> Result<()> {
        validate_id(id)?;
        let _lock = self.lock()?;
        let mut inventory = self.read()?;
        let before = inventory.groups.len();
        inventory.groups.retain(|g| g.id != id);
        if before == inventory.groups.len() {
            return Err("Group no longer exists.".into());
        }
        self.write(&inventory)
    }

    /// Resolve all IDs from one locked inventory read; shared hosts execute only once.
    pub fn automation_snapshot(&self, targets: &AutomationTargets) -> Result<(String, Vec<Host>)> {
        for id in targets.host_ids.iter().chain(&targets.group_ids) {
            validate_id(id)?;
        }
        let _lock = self.lock()?;
        let inventory = self.read()?;
        let mut host_ids = HashSet::new();
        let mut group_ids = HashSet::new();
        let mut direct_ids = HashSet::new();
        let mut names = Vec::new();
        for id in &targets.group_ids {
            let group = inventory
                .groups
                .iter()
                .find(|group| &group.id == id)
                .ok_or("A selected group no longer exists. Refresh targets.")?;
            if group_ids.insert(id) {
                names.push(group.name.clone());
                host_ids.extend(group.resolved(&inventory.hosts).member_ids);
            }
        }
        for id in &targets.host_ids {
            let host = inventory
                .hosts
                .iter()
                .find(|host| &host.id == id)
                .ok_or("A selected host no longer exists. Refresh targets.")?;
            if direct_ids.insert(id) {
                names.push(host.settings.name.clone());
                host_ids.insert(id.clone());
            }
        }
        let hosts: Vec<Host> = inventory
            .hosts
            .into_iter()
            .filter(|host| host_ids.contains(&host.id))
            .collect();
        if hosts.is_empty() {
            return Err("Select at least one saved host or a nonempty group.".into());
        }
        Ok((names.join(", "), hosts))
    }

    pub fn get(&self, id: &str) -> Result<Host> {
        validate_id(id)?;
        self.list()?
            .into_iter()
            .find(|h| h.id == id)
            .ok_or("Host no longer exists.".into())
    }
}

fn validate_group(name: &str, members: &[String], hosts: &[Host]) -> Result<()> {
    if name.trim().is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
        return Err("Group name must contain 1–120 bytes and no control characters.".into());
    }
    let mut seen = HashSet::new();
    for id in members {
        if !seen.insert(id) || !hosts.iter().any(|h| &h.id == id) {
            return Err("Group members must be unique saved hosts. Refresh the inventory.".into());
        }
    }
    Ok(())
}
