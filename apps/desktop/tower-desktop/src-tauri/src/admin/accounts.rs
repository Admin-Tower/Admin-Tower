//! Typed account plans: validate fresh state, mutate through Ansible, verify postconditions.
use super::{name, now, Action, Host, Overview, Result, Section};
use serde::Deserialize;
use serde_json::{json, Value};

const SNAPSHOT: &str = include_str!("account_snapshot.py");
#[derive(Clone, Deserialize)]
struct User {
    name: String,
    uid: u32,
    gid: u32,
    description: String,
    home: String,
    shell: String,
    local: bool,
    #[serde(default)]
    home_exists: bool,
    #[serde(default)]
    password_locked: Option<bool>,
    #[serde(default)]
    password_unlockable: Option<bool>,
}
#[derive(Clone, Deserialize)]
struct Group {
    name: String,
    gid: u32,
    members: Vec<String>,
    local: bool,
}
#[derive(Clone, Deserialize)]
struct State {
    users: Vec<User>,
    groups: Vec<Group>,
    shells: Vec<String>,
}

pub(super) fn handles(action: &Action) -> bool {
    matches!(
        action,
        Action::CreateUser { .. }
            | Action::CreateGroup { .. }
            | Action::UpdateUser { .. }
            | Action::DeleteUser { .. }
            | Action::SetPasswordLock { .. }
            | Action::AuthorizedKey { .. }
            | Action::DeleteGroup { .. }
            | Action::Membership { .. }
    )
}

pub(super) fn details(action: &Action) -> Result<(String, String, String)> {
    let (summary, module, args, warning) = match action {
        Action::CreateUser { username } => {
            name(username)?;
            (format!("Create user {username}"), "ansible.builtin.user", json!({"name": username, "create_home": true, "shell": "/bin/bash", "password": "!", "group": username}),
             "Creates a home directory and private primary group. The password is locked; SSH access and sudo privileges are not granted.")
        }
        Action::CreateGroup { group } => {
            name(group)?;
            (
                format!("Create group {group}"),
                "ansible.builtin.group",
                json!({"name": group, "state": "present"}),
                "Creates a local group without changing existing memberships.",
            )
        }
        Action::UpdateUser {
            username,
            description,
            shell,
            group,
            ..
        } => {
            name(username)?;
            name(group)?;
            if description.len() > 256 || description.chars().any(|c| c.is_control() || c == ':') {
                return Err(
                    "Description must be at most 256 bytes with no colons or control characters."
                        .into(),
                );
            }
            if !shell.starts_with('/')
                || shell.len() > 256
                || shell.chars().any(|c| c.is_control() || c == ':')
            {
                return Err("Select an absolute path to an installed login shell.".into());
            }
            (format!("Update user {username}"), "ansible.builtin.user", json!({"name": username, "comment": description, "shell": shell, "group": group, "create_home": false}),
             "Changes description, login shell and primary group. UID, home directory, password and supplementary memberships are retained. Existing sessions may retain old groups.")
        }
        Action::DeleteUser { username, .. } => {
            name(username)?;
            (format!("Delete user {username}"), "ansible.builtin.user", json!({"name": username, "state": "absent", "remove": false, "force": false}),
             "Deletes the local account and its supplementary memberships. Home directory and files are retained with their numeric owner ID. The OS may remove an unused private group. Running processes can prevent deletion. This cannot be undone automatically.")
        }
        Action::SetPasswordLock {
            username, locked, ..
        } => {
            name(username)?;
            (format!("{} password for {username}", if *locked { "Lock" } else { "Unlock" }),
             "ansible.builtin.user", json!({"name": username, "password_lock": locked, "create_home": false}),
             "Changes password authentication. Existing sessions and SSH key authentication may continue.")
        }
        Action::AuthorizedKey {
            username, key, add, ..
        } => {
            name(username)?;
            let (_, fingerprint) = crate::ssh::reviewed_public_key(key)?;
            (format!("{} SSH key {fingerprint} for {username}", if *add { "Add" } else { "Remove" }),
             "ansible.builtin.command", json!({"fingerprint": fingerprint}),
             "Changes the account’s standard .ssh/authorized_keys file. Existing sessions and additional SSH key sources are unaffected.")
        }
        Action::DeleteGroup { group, .. } => {
            name(group)?;
            (format!("Delete group {group}"), "ansible.builtin.group", json!({"name": group, "state": "absent"}),
             "Deletes the local group and its supplementary member list. Files retain their numeric group ID. A group used as a primary group cannot be deleted. Access may change; this cannot be undone automatically.")
        }
        Action::Membership {
            username,
            group,
            add,
        } => {
            name(username)?;
            name(group)?;
            (format!("{} {username} {} {group}", if *add { "Add" } else { "Remove" }, if *add { "to" } else { "from" }), "ansible.builtin.user",
             json!({"name": username, "membership": group, "add": add}),
             "Changes supplementary membership only; other memberships are retained. Groups such as sudo, docker, disk or lxd can grant administrator access. Existing sessions may retain old groups.")
        }
        _ => return Err("Not an account action.".into()),
    };
    let command = match action {
        Action::Membership { group, add, .. } => format!("{module}: {} supplementary group {group}; read fresh memberships and retain the other groups", if *add { "add" } else { "remove" }),
        Action::CreateUser { username } => format!("ansible.builtin.group {}\n{module} {args}", json!({"name": username, "state": "present"})),
        _ => format!("{module} {args}"),
    };
    Ok((
        summary,
        command,
        format!("{warning} Runs through Ansible using root or passwordless sudo."),
    ))
}

impl State {
    fn user(&self, name: &str) -> Result<&User> {
        self.users
            .iter()
            .find(|u| u.name == name)
            .ok_or_else(|| "User no longer exists. Refresh the host.".into())
    }
    fn group(&self, name: &str) -> Result<&Group> {
        self.groups
            .iter()
            .find(|g| g.name == name)
            .ok_or_else(|| "Group no longer exists. Refresh the host.".into())
    }
    fn local_user(&self, name: &str) -> Result<&User> {
        let user = self.user(name)?;
        if !user.local {
            return Err("Only local users can be changed here.".into());
        }
        Ok(user)
    }
    fn local_group(&self, name: &str) -> Result<&Group> {
        let group = self.group(name)?;
        if !group.local {
            return Err("Only local groups can be changed here.".into());
        }
        Ok(group)
    }
    fn supplementary(&self, name: &str) -> Vec<String> {
        self.groups
            .iter()
            .filter(|g| g.members.iter().any(|m| m == name))
            .map(|g| g.name.clone())
            .collect()
    }
    fn editable(&self, username: &str, uid: u32, host: &Host) -> Result<&User> {
        let user = self.local_user(username)?;
        if user.uid != uid {
            return Err("User ID changed since inspection. Refresh the host.".into());
        }
        if user.uid == 0
            || self
                .user(&host.settings.username)
                .is_ok_and(|login| login.uid == user.uid)
            || username == host.settings.username
        {
            return Err("The root account and the current SSH account are protected.".into());
        }
        Ok(user)
    }
    fn changes(&self, action: &Action) -> Result<Vec<Change>> {
        let mut changes = Vec::new();
        let mut field = |name: &str, before: Option<String>, after: Option<String>| {
            changes.push(Change {
                field: name.into(),
                before,
                after,
            });
        };
        let membership = |names: Vec<String>| {
            let mut names = names;
            names.sort();
            names.dedup();
            if names.is_empty() {
                "None".into()
            } else {
                names.join(", ")
            }
        };
        match action {
            Action::CreateUser { username } => {
                field("Account", None, Some(username.clone()));
                field("Primary group", None, Some(username.clone()));
                field("Login shell", None, Some("/bin/bash".into()));
            }
            Action::CreateGroup { group } => field("Group", None, Some(group.clone())),
            Action::UpdateUser {
                username,
                description,
                shell,
                group,
                ..
            } => {
                let old = self.user(username)?;
                let old_group = self
                    .groups
                    .iter()
                    .find(|group| group.gid == old.gid)
                    .map(|group| group.name.clone())
                    .unwrap_or_else(|| old.gid.to_string());
                field(
                    "Description",
                    Some(old.description.clone()),
                    Some(description.clone()),
                );
                field("Login shell", Some(old.shell.clone()), Some(shell.clone()));
                field("Primary group", Some(old_group), Some(group.clone()));
            }
            Action::DeleteUser { username, .. } => {
                field("Account", Some(username.clone()), None);
                field(
                    "Supplementary groups",
                    Some(membership(self.supplementary(username))),
                    None,
                );
            }
            Action::SetPasswordLock {
                username, locked, ..
            } => {
                let before = self
                    .user(username)?
                    .password_locked
                    .ok_or("Cannot read the account password lock flag.")?;
                let label = |value| {
                    if value {
                        "Locked".into()
                    } else {
                        "Unlocked".into()
                    }
                };
                field(
                    "Password authentication",
                    Some(label(before)),
                    Some(label(*locked)),
                );
            }
            Action::DeleteGroup { group, .. } => {
                field("Group", Some(group.clone()), None);
                field(
                    "Group members",
                    Some(membership(self.group(group)?.members.clone())),
                    None,
                );
            }
            Action::Membership {
                username,
                group,
                add,
            } => {
                let before = self.supplementary(username);
                let mut after = before.clone();
                after.retain(|name| name != group);
                if *add {
                    after.push(group.clone());
                }
                field(
                    "Supplementary groups",
                    Some(membership(before)),
                    Some(membership(after)),
                );
            }
            _ => return Err("Not an account action.".into()),
        }
        Ok(changes)
    }
    fn plan(&self, host: &Host, action: &Action) -> Result<Vec<(&'static str, Value)>> {
        details(action)?;
        let plan = match action {
            Action::CreateUser { username } => {
                if self.users.iter().any(|u| &u.name == username)
                    || self.groups.iter().any(|g| &g.name == username)
                {
                    return Err("User or private group already exists. Refresh the host.".into());
                }
                vec![
                    (
                        "ansible.builtin.group",
                        json!({"name": username, "state": "present"}),
                    ),
                    (
                        "ansible.builtin.user",
                        json!({"name": username, "state": "present", "create_home": true, "group": username, "shell": "/bin/bash", "password": "!", "update_password": "on_create"}),
                    ),
                ]
            }
            Action::CreateGroup { group } => {
                if self.groups.iter().any(|g| &g.name == group) {
                    return Err("Group already exists. Refresh the host.".into());
                }
                vec![(
                    "ansible.builtin.group",
                    json!({"name": group, "state": "present"}),
                )]
            }
            Action::UpdateUser {
                username,
                uid,
                description,
                shell,
                group,
            } => {
                self.editable(username, *uid, host)?;
                self.local_group(group)?;
                if !self.shells.contains(shell) {
                    return Err("Shell is not installed or not listed in /etc/shells.".into());
                }
                vec![(
                    "ansible.builtin.user",
                    json!({"name": username, "state": "present", "comment": description, "shell": shell, "group": group, "create_home": false}),
                )]
            }
            Action::DeleteUser { username, uid } => {
                self.editable(username, *uid, host)?;
                vec![(
                    "ansible.builtin.user",
                    json!({"name": username, "state": "absent", "remove": false, "force": false}),
                )]
            }
            Action::SetPasswordLock {
                username,
                uid,
                locked,
            } => {
                let user = self.editable(username, *uid, host)?;
                if user.password_locked.is_none() {
                    return Err("Cannot read the account password lock flag.".into());
                }
                if !locked && user.password_unlockable != Some(true) {
                    return Err("This account has no existing password hash to unlock.".into());
                }
                vec![(
                    "ansible.builtin.user",
                    json!({"name": username, "password_lock": locked, "create_home": false}),
                )]
            }
            Action::DeleteGroup { group, gid } => {
                let target = self.local_group(group)?;
                if target.gid != *gid {
                    return Err("Group ID changed since inspection. Refresh the host.".into());
                }
                if *gid == 0 || self.users.iter().any(|u| u.gid == *gid) {
                    return Err("Cannot delete root or a group used as a primary group.".into());
                }
                vec![(
                    "ansible.builtin.group",
                    json!({"name": group, "state": "absent"}),
                )]
            }
            Action::Membership {
                username,
                group,
                add,
            } => {
                let user = self.local_user(username)?;
                let target = self.local_group(group)?;
                if user.gid == target.gid {
                    return Err(
                        "Primary membership is separate; edit the user's primary group instead."
                            .into(),
                    );
                }
                if !add {
                    self.editable(username, user.uid, host)?;
                }
                if *add {
                    return Ok(vec![(
                        "ansible.builtin.user",
                        json!({"name": username, "groups": [group], "append": true, "create_home": false}),
                    )]);
                }
                let mut groups = self.supplementary(username);
                groups.retain(|g| g != group);
                groups.sort();
                groups.dedup();
                // Ansible requires an empty string to remove the last supplementary membership.
                vec![(
                    "ansible.builtin.user",
                    json!({"name": username, "groups": groups.join(","), "append": false, "create_home": false}),
                )]
            }
            _ => return Err("Not an account action.".into()),
        };
        Ok(plan)
    }
    fn verifies(&self, before: &State, action: &Action) -> bool {
        match action {
            Action::CreateUser { username } => self.user(username).is_ok_and(|u| {
                u.local
                    && u.shell == "/bin/bash"
                    && !u.home.is_empty()
                    && u.home_exists
                    && u.password_locked == Some(true)
                    && self
                        .group(username)
                        .is_ok_and(|g| g.local && g.gid == u.gid)
            }),
            Action::CreateGroup { group } => self.group(group).is_ok_and(|g| g.local),
            Action::DeleteUser { username, .. } => {
                !self.users.iter().any(|u| &u.name == username)
                    && self.supplementary(username).is_empty()
            }
            Action::DeleteGroup { group, .. } => !self.groups.iter().any(|g| &g.name == group),
            Action::SetPasswordLock {
                username,
                uid,
                locked,
            } => self.user(username).is_ok_and(|user| {
                user.local
                    && user.uid == *uid
                    && user.password_locked == Some(*locked)
                    && before.user(username).is_ok_and(|old| {
                        user.gid == old.gid && user.home == old.home && user.shell == old.shell
                    })
                    && self.supplementary(username) == before.supplementary(username)
            }),
            Action::UpdateUser {
                username,
                uid,
                description,
                shell,
                group,
            } => self.user(username).is_ok_and(|u| {
                u.local
                    && u.uid == *uid
                    && &u.description == description
                    && &u.shell == shell
                    && self.group(group).is_ok_and(|g| g.gid == u.gid)
                    && before.user(username).is_ok_and(|old| {
                        old.home == u.home && old.password_locked == u.password_locked
                    })
                    && {
                        let mut current = self.supplementary(username);
                        let mut old = before.supplementary(username);
                        current.sort();
                        old.sort();
                        current == old
                    }
            }),
            Action::Membership {
                username,
                group,
                add,
            } => {
                let mut expected = before.supplementary(username);
                expected.retain(|g| g != group);
                if *add {
                    expected.push(group.clone());
                }
                expected.sort();
                let mut actual = self.supplementary(username);
                actual.sort();
                actual == expected
                    && self.user(username).is_ok_and(|u| {
                        before.user(username).is_ok_and(|old| {
                            u.uid == old.uid
                                && u.gid == old.gid
                                && u.local == old.local
                                && u.shell == old.shell
                                && u.home == old.home
                                && u.description == old.description
                                && u.password_locked == old.password_locked
                        })
                    })
            }
            _ => false,
        }
    }
    fn overview(&self, host: &Host) -> Overview {
        Overview {
            target: Some(host.clone()),
            collected_at: now(),
            elevated: true,
            supported: true,
            capabilities: None,
            sections: vec![
                Section {
                    id: "users".into(),
                    status: "ok".into(),
                    truncated: false,
                    output: self
                        .users
                        .iter()
                        .map(|u| {
                            format!(
                                "{}:{}:{}:{}:{}:{}",
                                u.name, u.uid, u.gid, u.description, u.home, u.shell
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                },
                Section {
                    id: "groups".into(),
                    status: "ok".into(),
                    truncated: false,
                    output: self
                        .groups
                        .iter()
                        .map(|g| format!("{}:{}:{}", g.name, g.gid, g.members.join(",")))
                        .collect::<Vec<_>>()
                        .join("\n"),
                },
            ],
        }
    }
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq)]
pub struct Change {
    field: String,
    before: Option<String>,
    after: Option<String>,
}

fn read_state(
    host: &Host,
    action: &Action,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value>,
    check_platform: bool,
) -> Result<State> {
    if check_platform {
        let facts = invoke(
            "ansible.builtin.setup",
            json!({"gather_subset": ["!all", "!min", "distribution"], "filter": "ansible_distribution"}),
        )?;
        if !matches!(
            facts["ansible_facts"]["ansible_distribution"].as_str(),
            Some("Ubuntu" | "Debian")
        ) {
            return Err("Account management currently supports Ubuntu and Debian.".into());
        }
    }
    let mut names = vec![host.settings.username.clone()];
    match action {
        Action::CreateUser { username }
        | Action::DeleteUser { username, .. }
        | Action::SetPasswordLock { username, .. }
        | Action::AuthorizedKey { username, .. } => names.push(username.clone()),
        Action::CreateGroup { group } | Action::DeleteGroup { group, .. } => {
            names.push(group.clone())
        }
        Action::UpdateUser {
            username, group, ..
        }
        | Action::Membership {
            username, group, ..
        } => {
            names.push(username.clone());
            names.push(group.clone());
        }
        _ => {}
    }
    let mut argv = vec![
        "/usr/bin/python3".to_owned(),
        "-c".to_owned(),
        SNAPSHOT.to_owned(),
    ];
    argv.extend(names);
    let value = invoke("ansible.builtin.command", json!({"argv": argv}))?;
    serde_json::from_str(
        value["stdout"]
            .as_str()
            .ok_or("Missing account snapshot.")?,
    )
    .map_err(|_| "Invalid account snapshot.".into())
}

pub(super) fn preview(
    host: &Host,
    action: &Action,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value>,
) -> Result<Vec<Change>> {
    let state = read_state(host, action, invoke, true)?;
    if matches!(action, Action::AuthorizedKey { .. }) {
        return key_changes(host, action, &state, invoke);
    }
    state.plan(host, action)?;
    state.changes(action)
}

pub(super) fn execute_reviewed(
    host: &Host,
    action: &Action,
    reviewed: &[Change],
    dispatched: &mut bool,
    invoke: &mut impl FnMut(&str, Value) -> Result<Value>,
) -> Result<Overview> {
    execute(host, action, Some(reviewed), dispatched, invoke)
}

fn execute(
    host: &Host,
    action: &Action,
    reviewed: Option<&[Change]>,
    dispatched: &mut bool,
    invoke: &mut impl FnMut(&str, Value) -> Result<Value>,
) -> Result<Overview> {
    details(action)?;
    let before = read_state(host, action, invoke, true)?;
    if let Action::AuthorizedKey {
        username,
        uid,
        key,
        add,
    } = action
    {
        let changes = key_changes(host, action, &before, invoke)?;
        if reviewed.is_some_and(|reviewed| reviewed != changes) {
            return Err("SSH key state changed after review. Review the action again.".into());
        }
        *dispatched = true;
        if key_present(
            username,
            *uid,
            key,
            if *add { "add" } else { "remove" },
            invoke,
        )? != *add
        {
            return Err("Could not verify the authorized-key change.".into());
        }
        return Ok(before.overview(host));
    }
    let plan = before.plan(host, action)?;
    if let Some(reviewed) = reviewed {
        if before.changes(action)? != reviewed {
            return Err("Account state changed after review. Review the action again.".into());
        }
    }
    for (module, args) in plan {
        *dispatched = true;
        invoke(module, args)?;
    }
    let after = read_state(host, action, invoke, false)?;
    if !after.verifies(&before, action) {
        return Err("Account change may be partial. Observed account or membership settings differ from the reviewed outcome.".into());
    }
    Ok(after.overview(host))
}

fn key_changes(
    host: &Host,
    action: &Action,
    state: &State,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value>,
) -> Result<Vec<Change>> {
    let Action::AuthorizedKey {
        username,
        uid,
        key,
        add,
    } = action
    else {
        return Err("Invalid SSH key review.".into());
    };
    state.editable(username, *uid, host)?;
    let (_, fingerprint) = crate::ssh::reviewed_public_key(key)?;
    let before = key_present(username, *uid, key, "inspect", invoke)?;
    let label = |present| {
        Some(if present {
            "Present".into()
        } else {
            "Absent".into()
        })
    };
    Ok(vec![Change {
        field: fingerprint,
        before: label(before),
        after: label(*add),
    }])
}

fn key_present(
    username: &str,
    uid: u32,
    key: &str,
    mode: &str,
    invoke: &mut dyn FnMut(&str, Value) -> Result<Value>,
) -> Result<bool> {
    let (key, _) = crate::ssh::reviewed_public_key(key)?;
    let result = invoke(
        "ansible.builtin.command",
        json!({"argv": ["/usr/bin/python3", "-c", include_str!("authorized_keys.py"), mode, username, &uid.to_string(), &key], "expand_argument_vars": false}),
    )?;
    let result: Value =
        serde_json::from_str(result["stdout"].as_str().ok_or("Missing SSH key result.")?)
            .map_err(|_| "Invalid SSH key result.")?;
    result["present"]
        .as_bool()
        .ok_or_else(|| "Missing SSH key verification.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        serde_json::from_value(json!({
            "users": [
                {"name":"root","uid":0,"gid":0,"description":"Root","home":"/root","shell":"/bin/bash","local":true},
                {"name":"admin","uid":1000,"gid":1000,"description":"Admin","home":"/home/admin","shell":"/bin/bash","local":true},
                {"name":"alice","uid":1001,"gid":1001,"description":"Alice","home":"/home/alice","shell":"/bin/bash","local":true}],
            "groups": [{"name":"root","gid":0,"members":[],"local":true},
                {"name":"admin","gid":1000,"members":[],"local":true},
                {"name":"alice","gid":1001,"members":[],"local":true},
                {"name":"ops","gid":2000,"members":["alice"],"local":true},
                {"name":"audit","gid":2001,"members":["alice"],"local":true}],
            "shells": ["/bin/bash", "/bin/sh", "/usr/sbin/nologin"]
        })).unwrap()
    }
    #[test]
    fn plans_preserve_memberships_and_files_and_reject_stale_or_protected_accounts() {
        let (_, _, host) = super::super::tests::fixture();
        let state = state();
        let remove = Action::Membership {
            username: "alice".into(),
            group: "ops".into(),
            add: false,
        };
        let plan = state.plan(&host, &remove).unwrap();
        assert_eq!(plan[0].0, "ansible.builtin.user");
        assert_eq!(plan[0].1["groups"], "audit");
        assert_eq!(plan[0].1["append"], false);
        let delete = Action::DeleteUser {
            username: "alice".into(),
            uid: 1001,
        };
        let plan = state.plan(&host, &delete).unwrap();
        assert_eq!(plan[0].1["remove"], false);
        assert_eq!(plan[0].1["force"], false);
        for action in [
            Action::DeleteUser {
                username: "alice".into(),
                uid: 99,
            },
            Action::DeleteUser {
                username: "root".into(),
                uid: 0,
            },
            Action::DeleteUser {
                username: "admin".into(),
                uid: 1000,
            },
            Action::DeleteGroup {
                group: "alice".into(),
                gid: 1001,
            },
            Action::DeleteGroup {
                group: "ops".into(),
                gid: 99,
            },
            Action::CreateUser {
                username: "alice".into(),
            },
            Action::CreateGroup {
                group: "ops".into(),
            },
            Action::Membership {
                username: "alice".into(),
                group: "alice".into(),
                add: false,
            },
        ] {
            assert!(state.plan(&host, &action).is_err());
        }
        let mut directory_user = state.clone();
        directory_user.users[2].local = false;
        assert!(directory_user.plan(&host, &delete).is_err());
        assert!(!state.verifies(&state, &remove));
        let mut removed = state.clone();
        removed.groups[3].members.clear();
        assert!(removed.verifies(&state, &remove));
        removed.groups[4].members.clear();
        assert!(!removed.verifies(&state, &remove));
    }
    #[test]
    fn edits_validate_metadata_and_verify_requested_fields() {
        let (_, _, host) = super::super::tests::fixture();
        let before = state();
        let action = Action::UpdateUser {
            username: "alice".into(),
            uid: 1001,
            description: "Ops".into(),
            shell: "/bin/sh".into(),
            group: "ops".into(),
        };
        let plan = before.plan(&host, &action).unwrap();
        let changes = before.changes(&action).unwrap();
        assert_eq!(changes[0].before.as_deref(), Some("Alice"));
        assert_eq!(changes[0].after.as_deref(), Some("Ops"));
        assert_eq!(changes[1].before.as_deref(), Some("/bin/bash"));
        assert_eq!(changes[1].after.as_deref(), Some("/bin/sh"));
        assert_eq!(plan[0].1["create_home"], false);
        assert!(plan[0].1.get("password").is_none());
        assert!(plan[0].1.get("groups").is_none());
        assert!(!before.verifies(&before, &action));
        let mut after = before.clone();
        after.users[2].description = "Ops".into();
        after.users[2].shell = "/bin/sh".into();
        after.users[2].gid = 2000;
        assert!(after.verifies(&before, &action));
        after.users[2].uid = 2000;
        assert!(!after.verifies(&before, &action));
        for shell in ["/missing", "/bin/sh\nwhoami"] {
            let action = Action::UpdateUser {
                username: "alice".into(),
                uid: 1001,
                description: "Ops".into(),
                shell: shell.into(),
                group: "ops".into(),
            };
            assert!(before.plan(&host, &action).is_err());
        }
    }
    #[test]
    fn password_lock_checks_protected_accounts_and_the_observed_authentication_state() {
        let (_, _, host) = super::super::tests::fixture();
        let mut before = state();
        before.users[2].password_locked = Some(false);
        before.users[2].password_unlockable = Some(true);
        let lock = Action::SetPasswordLock {
            username: "alice".into(),
            uid: 1001,
            locked: true,
        };
        assert_eq!(
            before.plan(&host, &lock).unwrap()[0].1["password_lock"],
            true
        );
        assert_eq!(
            before.changes(&lock).unwrap()[0].before.as_deref(),
            Some("Unlocked")
        );
        assert!(!before.verifies(&before, &lock));
        let mut after = before.clone();
        after.users[2].password_locked = Some(true);
        assert!(after.verifies(&before, &lock));
        assert!(after
            .plan(
                &host,
                &Action::SetPasswordLock {
                    username: "root".into(),
                    uid: 0,
                    locked: true
                }
            )
            .is_err());
        after.users[2].password_unlockable = Some(false);
        assert!(after
            .plan(
                &host,
                &Action::SetPasswordLock {
                    username: "alice".into(),
                    uid: 1001,
                    locked: false
                }
            )
            .is_err());
    }

    #[test]
    fn complete_dispatch_checks_os_and_verifies_state_without_retrying() {
        let (_, _, host) = super::super::tests::fixture();
        let action = Action::DeleteGroup {
            group: "ops".into(),
            gid: 2000,
        };
        let before = json!({"users": [], "groups": [{"name":"ops","gid":2000,"members":[],"local":true}], "shells": []});
        let after = json!({"users": [], "groups": [], "shells": []});
        let mut calls = Vec::new();
        let mut dispatched = false;
        let result = execute(
            &host,
            &action,
            None,
            &mut dispatched,
            &mut |module, args| {
                calls.push((module.to_owned(), args));
                Ok(match calls.len() {
                    1 => json!({"ansible_facts":{"ansible_distribution":"Ubuntu"}}),
                    2 => json!({"stdout":before.to_string()}),
                    3 => json!({"changed":true}),
                    4 => json!({"stdout":after.to_string()}),
                    _ => panic!("unexpected call"),
                })
            },
        )
        .unwrap();
        assert!(dispatched);
        assert_eq!(result.sections.len(), 2);
        assert_eq!(calls[2].0, "ansible.builtin.group");
        assert_eq!(calls[2].1, json!({"name":"ops","state":"absent"}));
        let mut dispatched = false;
        assert!(
            execute(&host, &action, None, &mut dispatched, &mut |_, _| Ok(
                json!({"ansible_facts":{"ansible_distribution":"Other"}})
            ))
            .is_err()
        );
        assert!(!dispatched);
        let mut count = 0;
        assert!(execute(&host, &action, None, &mut dispatched, &mut |_, _| {
            count += 1;
            match count {
                1 => Ok(json!({"ansible_facts":{"ansible_distribution":"Ubuntu"}})),
                2 => Ok(json!({"stdout":before.to_string()})),
                3 => Err("Connection lost".into()),
                _ => panic!("must not retry mutation"),
            }
        })
        .is_err());
        assert!(dispatched);
        assert_eq!(count, 3);
    }
    #[test]
    fn creation_requires_verified_home_and_locked_password_and_append_does_not_replace_groups() {
        let (_, _, host) = super::super::tests::fixture();
        let before = state();
        let action = Action::CreateUser {
            username: "newuser".into(),
        };
        let plan = before.plan(&host, &action).unwrap();
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].0, "ansible.builtin.group");
        assert_eq!(plan[1].1["password"], "!");
        assert_eq!(plan[1].1["update_password"], "on_create");
        let mut after = before.clone();
        after.users.push(User {
            name: "newuser".into(),
            uid: 1002,
            gid: 1002,
            description: String::new(),
            home: "/home/newuser".into(),
            shell: "/bin/bash".into(),
            local: true,
            home_exists: false,
            password_locked: Some(true),
            password_unlockable: Some(false),
        });
        after.groups.push(Group {
            name: "newuser".into(),
            gid: 1002,
            local: true,
            members: vec![],
        });
        assert!(!after.verifies(&before, &action));
        after.users.last_mut().unwrap().home_exists = true;
        assert!(after.verifies(&before, &action));
        after.users.last_mut().unwrap().password_locked = Some(false);
        assert!(!after.verifies(&before, &action));
        let plan = before
            .plan(
                &host,
                &Action::Membership {
                    username: "alice".into(),
                    group: "root".into(),
                    add: true,
                },
            )
            .unwrap();
        assert_eq!(plan[0].1["append"], true);
        assert_eq!(plan[0].1["groups"], json!(["root"]));
    }

    #[test]
    #[ignore = "requires local Ansible; module changes are simulated with --check, never applied"]
    fn live_ansible_account_snapshot_and_module_contracts() {
        use std::{
            fs,
            process::Stdio,
            time::{Duration, Instant},
        };
        // Keep this fixture separate from the Ping test's process-wide cleanup assertion.
        let root = tempfile::Builder::new()
            .prefix("admin-tower-account-contract-")
            .tempdir()
            .unwrap();
        let variables = json!({"ansible_connection": "local", "ansible_python_interpreter": "/usr/bin/python3", "ansible_become": false});
        let captured = crate::ansible::invoke(
            root.path(),
            variables,
            "ansible.builtin.command",
            json!({"argv": ["/usr/bin/python3", "-c", SNAPSHOT, "root"]}),
            Duration::from_secs(30),
            &mut |_| {},
        )
        .unwrap();
        let captured: State = serde_json::from_str(captured["stdout"].as_str().unwrap()).unwrap();
        assert_eq!(captured.user("root").unwrap().uid, 0);
        let username = format!("at_{}", &uuid::Uuid::new_v4().simple().to_string()[..16]);
        assert!(captured.user(&username).is_err());
        let (_, _, host) = super::super::tests::fixture();
        let plan = captured
            .plan(
                &host,
                &Action::CreateUser {
                    username: username.clone(),
                },
            )
            .unwrap();
        let plans = plan.into_iter().chain([
            ("ansible.builtin.user", json!({"name": username, "comment": "Fixture", "shell": "/bin/sh", "create_home": false})),
            ("ansible.builtin.user", json!({"name": username, "state": "absent", "remove": false, "force": false})),
            ("ansible.builtin.group", json!({"name": username, "state": "absent"})),
        ]);
        for (module, args) in plans {
            let tree = root.path().join(uuid::Uuid::new_v4().to_string());
            fs::create_dir(&tree).unwrap();
            let mut command = crate::automation::context(root.path()).unwrap();
            let mut process = crate::automation::Process(
                command
                    .args([
                        "target",
                        "-i",
                        "inventory.json",
                        "-m",
                        module,
                        "-a",
                        &args.to_string(),
                        "--check",
                        "--tree",
                    ])
                    .arg(&tree)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
            let deadline = Instant::now() + Duration::from_secs(30);
            let status = loop {
                if let Some(status) = process.0.try_wait().unwrap() {
                    break status;
                }
                assert!(Instant::now() < deadline, "check-mode module timed out");
                std::thread::sleep(Duration::from_millis(100));
            };
            let value: Value =
                serde_json::from_slice(&fs::read(tree.join("target")).unwrap()).unwrap();
            assert!(status.success(), "{module}: {value}");
            assert_ne!(value["failed"], true);
        }
        // Check mode must not have created a real account or group.
        assert!(!fs::read_to_string("/etc/passwd")
            .unwrap()
            .lines()
            .any(|line| line.starts_with(&format!("{username}:"))));
        assert!(!fs::read_to_string("/etc/group")
            .unwrap()
            .lines()
            .any(|line| line.starts_with(&format!("{username}:"))));
    }
}
