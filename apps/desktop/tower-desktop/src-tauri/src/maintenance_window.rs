use crate::inventory::Result;
use serde::{Deserialize, Serialize};
use std::{
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Window {
    pub zone: String,
    pub start_minute: u16,
    pub end_minute: u16,
}

impl Window {
    pub fn check_dispatch(&self, applying: bool) -> Result<()> {
        if applying {
            self.require_open()
        } else {
            Ok(())
        }
    }

    fn validate(&self) -> Result<()> {
        let valid_zone = self.zone.len() <= 100
            && self.zone.split('/').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_+-".contains(&byte))
            });
        if !valid_zone
            || !std::path::Path::new("/usr/share/zoneinfo")
                .join(&self.zone)
                .is_file()
            || self.start_minute >= 1440
            || self.end_minute >= 1440
            || self.start_minute == self.end_minute
        {
            return Err(
                "Choose a valid time zone and two distinct maintenance window times.".into(),
            );
        }
        Ok(())
    }

    fn contains(&self, minute: u16) -> bool {
        if self.start_minute < self.end_minute {
            (self.start_minute..self.end_minute).contains(&minute)
        } else {
            minute >= self.start_minute || minute < self.end_minute
        }
    }

    fn allows_at(&self, epoch: u64) -> Result<bool> {
        self.validate()?;
        let output = Command::new("/usr/bin/date")
            .env("TZ", &self.zone)
            .env("LC_ALL", "C")
            .args(["--date", &format!("@{epoch}"), "+%H:%M"])
            .output()
            .map_err(|_| "Cannot read the maintenance window clock.")?;
        let invalid = "Cannot read the maintenance window clock.";
        if !output.status.success() {
            return Err(invalid.into());
        }
        let value = std::str::from_utf8(&output.stdout)
            .map_err(|_| invalid)?
            .trim();
        let (hour, minute) = value.split_once(':').ok_or(invalid)?;
        let hour = hour.parse::<u16>().map_err(|_| invalid)?;
        let minute = minute.parse::<u16>().map_err(|_| invalid)?;
        Ok(self.contains(hour * 60 + minute))
    }

    pub fn require_open(&self) -> Result<()> {
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "Maintenance window clock unavailable.")?
            .as_secs();
        if self.allows_at(epoch)? {
            Ok(())
        } else {
            Err(format!(
                "The maintenance window in {} is closed. New actions are paused.",
                self.zone
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_forward_skips_nonexistent_local_times() {
        let window = Window {
            zone: "America/New_York".into(),
            start_minute: 120,
            end_minute: 180,
        };
        assert!(!window.allows_at(1772953140).unwrap()); // 01:59 EST
        assert!(!window.allows_at(1772953200).unwrap()); // 03:00 EDT
    }

    #[test]
    fn fall_back_allows_both_occurrences_of_a_local_time() {
        let window = Window {
            zone: "America/New_York".into(),
            start_minute: 60,
            end_minute: 90,
        };
        assert!(window.allows_at(1793510100).unwrap()); // 01:15 EDT
        assert!(window.allows_at(1793513700).unwrap()); // 01:15 EST
        assert!(!window.allows_at(1793514600).unwrap()); // 01:30 EST
    }

    #[test]
    fn observation_does_not_depend_on_an_open_dispatch_window() {
        let closed = Window {
            zone: "UTC".into(),
            start_minute: 0,
            end_minute: 0,
        };
        assert!(closed.check_dispatch(true).is_err());
        assert!(closed.check_dispatch(false).is_ok());
    }
}
