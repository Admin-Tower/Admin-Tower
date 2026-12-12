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

## Recovery review

Package and kernel previews bind the approved plan digest to a per-run
fingerprint derived from the machine ID. Reboot reviews bind the original
boot ID and a per-run fingerprint to dispatch and verification. A new boot
alone cannot confirm that Admin-Tower requested it. Missing records, a
changed identity or older records without enough evidence can leave a run
unconfirmed. Release upgrades also check the original system identity.

Use the recovery console to compare the original server, restore history,
running services and package or boot history. Keep the original journal.
Restore access to the original host and refresh its status. If the evidence
is gone, keep the run unresolved. Never resubmit the operation to clear it.
A cloned machine ID and copied intact run records cannot distinguish a clone
from the original server.

## Timeline retention

Each host and action keeps its 20 most recent closed timeline entries.
Superseded reviews count toward this limit. Active, unresolved and unfamiliar
states remain outside the quota. Current journals and original migration
backups stay separate. If the timeline would exceed 1 MiB, the write fails
and the existing history stays intact. Preserve the profile and investigate
unresolved records before retrying.

## Exporting recovery evidence

Open a specific run in the host operations timeline and choose **Download
redacted recovery evidence**. The JSON describes this host's part of the run.
It includes the run ID, action, recorded timestamps, current state, up to 32
recent transitions and application check outcomes. Older entries may have
no transition or check data. The report excludes host settings, machine IDs,
credentials, raw output, command lines and messages. The run ID and timestamps
can still correlate activity, so share reports only with intended recipients.

## Run history and trend exports

Open **Automation → Run history**. Filter by current or recorded host name,
host ID, run ID, action, UTC day and outcome. Select a result to open its
host timeline. Each matching host in a rollout contributes one record.
Both downloads cover all filtered results, including those beyond Show more.

CSV and JSON count records per UTC day and recorded outcome. The date uses
approval time first, then the saved plan or archive time, then the last
transition. Missing dates use the undated bucket. Unrecognized states count
as unknown. JSON schema 1 stores day, outcome and count in buckets. CSV
uses dayUtc, outcome and count. Both include observedAtUtc, the local history
read time. Neither export includes names, identifiers or raw logs.

History reflects retained records for current inventory hosts. A missing day
does not establish that no work occurred. The snapshot can become stale while
open. Refresh history before exporting. Failed refreshes disable export.
