//! Inspect only the controller's existing trust file. Never initiate a connection.
use super::{inventory, Command, Environment, Host, Result, Serialize, Stdio};

#[derive(Serialize)]
pub struct Review {
    address: String,
    port: u16,
    keys: Vec<Key>,
}

#[derive(Serialize)]
pub struct Key {
    algorithm: String,
    fingerprint: String,
    kind: &'static str,
}

pub fn review(env: &Environment, host: &Host) -> Result<Review> {
    let path = env.ssh_dir()?.join("known_hosts");
    let file = inventory::protected_file(&path, false)
        .map_err(|_| "A safe, readable ~/.ssh/known_hosts is required. Establish trust outside Admin-Tower first.")?;
    if file
        .metadata()
        .map_err(|_| "Cannot inspect trust file.")?
        .len()
        > 4 * 1024 * 1024
    {
        return Err("Trust file exceeds the 4 MiB review limit.".into());
    }
    let address = host.settings.address.to_ascii_lowercase();
    let port = host.settings.port;
    let lookup = if port == 22 {
        address.clone()
    } else {
        format!("[{address}]:{port}")
    };
    let output = Command::new("/usr/bin/ssh-keygen")
        .env_clear()
        .env("LC_ALL", "C")
        .args(["-F", &lookup, "-l", "-E", "sha256", "-f", "/dev/stdin"])
        .stdin(Stdio::from(file))
        .output()
        .map_err(|_| "Cannot run local OpenSSH fingerprint review.")?;
    if !output.stderr.is_empty()
        || !(output.status.success()
            || (output.status.code() == Some(1) && output.stdout.is_empty()))
    {
        return Err("OpenSSH could not verify the local trust file. Check its entries.".into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let mut keys = Vec::new();
    while let Some(header) = lines.next() {
        let invalid = "Unrecognized OpenSSH fingerprint result.";
        let marker = header
            .strip_prefix(&format!("# Host {lookup} found: line "))
            .ok_or(invalid)?;
        let mut fields = marker.split_whitespace();
        fields
            .next()
            .ok_or(invalid)?
            .parse::<usize>()
            .map_err(|_| invalid)?;
        let kind = match fields.next() {
            None => "host",
            Some("REVOKED") => "revoked",
            Some("CA") => "authority",
            _ => return Err(invalid.into()),
        };
        let mut parts = lines.next().ok_or(invalid)?.split_whitespace();
        let _endpoint = parts.next().ok_or(invalid)?;
        let algorithm = parts.next().ok_or(invalid)?.to_string();
        let fingerprint = parts.next().ok_or(invalid)?.to_string();
        if !fingerprint.starts_with("SHA256:") || fingerprint.len() != 50 || keys.len() >= 128 {
            return Err("Invalid or excessive local host key results.".into());
        }
        keys.push(Key {
            algorithm,
            fingerprint,
            kind,
        });
    }
    Ok(Review {
        address,
        port,
        keys,
    })
}
