# Protecting a Linux desktop profile

## Ownership and access

Run Admin-Tower as a normal user in a separate Linux account for each operator.
The default profile is `~/.local/share/io.github.admintower.desktop/` under
the user's application data directory. Keep it owned by the operator with
mode `0700` and keep `hosts.json` private with mode `0600`. Use a private
`~/.ssh` directory with mode `0700`. Keep private key files at `0600`.
The operator must own `known_hosts` and prevent other users from writing it.

If a permission check fails, inspect the owner, mode and path components.
Check for symbolic links and hard links before making changes. Avoid recursive
permission changes. Preserve any unresolved maintenance journals during repair.

## Credentials and shared workstations

The inventory stores key filenames or agent fingerprints, jump host settings,
account names, notes and recovery links. Keep passwords, tokens and recovery
codes out of all these fields. The desktop uses the selected SSH identity and
requires independent server trust. Verify server fingerprints through the
provider console. Use **Recheck SSH agent** after loading a missing identity.

A process running as the same user may read the profile or use a forwarded or
unlocked agent. Lock the session when stepping away. Close independent terminal
and browser sessions, remove sensitive clipboard entries and lock or unload
agent identities before leaving a shared workstation. Closing the desktop
can leave external terminals and the system browser running.

## Backups and sharing

Keep [inventory backups](inventory-transfer.md) in encrypted storage with
access limited to the intended operator. Check the permissions on downloaded
files separately. The browser download directory can have different permissions
from the profile. A backup contains identity references and operational notes.
Protect the actual private keys separately. Checksum verification detects
corruption. Confirm the source and review the restore preview before writing.

For support, start with [redacted recovery evidence](maintenance-records.md).
Review reports for identifying names, timestamps and infrastructure details.
Avoid sharing raw logs, profile archives, clipboard contents and screenshots of
terminal sessions. Keep private backups out of support tickets.

## Retention and recovery

| Record | Lifetime |
| --- | --- |
| Desktop live log tails | Current application session. Remote logs can be fetched again. |
| Reviewed operation files in `operations/` | Recognized files older than 24 hours are cleaned on subsequent operation access. |
| Maintenance history | The latest 20 closed entries per host and action. Unresolved and unfamiliar states are retained separately from this limit. |
| Current journals and migration backups | Separate from timeline cleanup. Preserve them for recovery. |
| Remote package logs | Retained on the server under `/var/lib/admin-tower/package-updates/<run-id>/`. Desktop cleanup does not remove them. |

Before retiring a workstation, reconcile unresolved operations with the original
hosts. Preserve required journals and evidence under your retention policy.
Inventory backups alone cannot recover maintenance history. Account for exported
files, external terminals, browser data and remote logs separately.
