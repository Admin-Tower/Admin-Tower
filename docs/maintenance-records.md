# Durable maintenance records

The private application directory holds the last run of each maintenance
family. The journal and the kernel flag identify the action.

| Journal | Action | Approval | Outcome |
|---|---|---|---|
| `package-updates.json` | Package update or standalone kernel when `kernel` is true | First accepted apply, retained across canary and pause | Each result's state and plan |
| `reboots.json` | Reboot | Accepted dispatch, including Quick Reboot | Each result's state, boot and health evidence |
| `release-upgrade.json` | Release upgrade | Accepted launch | State, last confirmed step and health evidence |

Each record has a stable run `id` and captures the host settings at selection.
Package and reboot runs keep those snapshots under `results[].host`. A release
upgrade has one `host`. Read the snapshots independently of the current inventory.

`approvedAt` uses Unix seconds. A missing value means approval was never
recorded, including older journals and previews. Do not infer consent from
that absence. Approval records an operator decision and does not prove that
a remote command ran. Recovery must inspect an uncertain outcome before a
new action can begin. Live output stays out of the durable record.

## Migrating earlier journals

Version 1 uses `recordVersion`. Before replacing a journal without that
field, the desktop saves the original bytes once in
`maintenance-runs/imported-v1/<action>-<run-id>.json`. Package and reboot
migration happens during initialization. A release journal is imported on
its first update or replacement so a read-only inspection leaves it untouched.
The working journal remains authoritative. Never replay a snapshot.

A retry reuses an identical private copy. If the destination is inaccessible
or contains different bytes, preserve both copies, check available space and
profile ownership, then retry after resolving the conflict. A newer record
version requires a compatible desktop.

## Multiple desktop instances

A second desktop can follow the saved package, kernel or reboot run while
the owning instance holds the journal lock. The second view reads the latest
atomic snapshot without claiming ownership, migrating the file or scheduling
recovery. Only the owner can apply, pause, stop or refresh remote work.
After the owner closes, normal recovery applies on the next poll.
