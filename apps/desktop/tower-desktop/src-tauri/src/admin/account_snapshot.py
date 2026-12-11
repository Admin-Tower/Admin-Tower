"""Read account metadata for Ansible preflight and verification. No password data."""
import grp
import json
import os
from pathlib import Path
import pwd
import sys


def snapshot(names=()):
    local_users = {p[0]: (int(p[2]), int(p[3])) for line in Path("/etc/passwd").read_text().splitlines() if len(p := line.split(":")) == 7}
    local_groups = {p[0]: int(p[2]) for line in Path("/etc/group").read_text().splitlines() if len(p := line.split(":")) == 4}
    # Only a lock flag leaves the remote process; hashes are never returned or logged.
    locked = {}
    unlockable = {}
    try:
        with Path("/etc/shadow").open() as source:
            for line in source:
                parts = line.split(":", 2)
                if len(parts) >= 2:
                    locked[parts[0]] = parts[1].startswith(("!", "*"))
                    unlockable[parts[0]] = parts[1].lstrip("!").startswith("$")
    except PermissionError:
        pass
    shells = {line.strip() for line in Path("/etc/shells").read_text().splitlines() if line.startswith("/")}
    shells.update(["/usr/sbin/nologin", "/sbin/nologin", "/bin/false", "/usr/bin/false"])
    users = {u.pw_name: u for u in pwd.getpwall()}
    groups = {g.gr_name: g for g in grp.getgrall()}
    # Some directory services disable enumeration while allowing named lookups.
    for name in names:
        try:
            user = pwd.getpwnam(name)
            users[user.pw_name] = user
        except KeyError:
            pass
        try:
            group = grp.getgrnam(name)
            groups[group.gr_name] = group
        except KeyError:
            pass
    return {
        "users": [{"name": u.pw_name, "uid": u.pw_uid, "gid": u.pw_gid, "description": u.pw_gecos,
                   "home": u.pw_dir, "shell": u.pw_shell, "local": local_users.get(u.pw_name) == (u.pw_uid, u.pw_gid),
                   "home_exists": os.path.isdir(u.pw_dir), "password_locked": locked.get(u.pw_name),
                   "password_unlockable": unlockable.get(u.pw_name)}
                  for u in users.values()],
        "groups": [{"name": g.gr_name, "gid": g.gr_gid, "members": g.gr_mem, "local": local_groups.get(g.gr_name) == g.gr_gid}
                   for g in groups.values()],
        "shells": sorted(s for s in shells if os.path.isfile(s) and os.access(s, os.X_OK)),
    }


if __name__ == "__main__":
    print(json.dumps(snapshot(sys.argv[1:])))
