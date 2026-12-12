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
