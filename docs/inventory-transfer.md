# Inventory transfer

## Bulk host import

In **Hosts → Import hosts**, paste a JSON array with one object per host. Each entry uses the same fields as the host editor. Choose an existing private key filename or an existing agent fingerprint as the identity reference.

```json
[
  {
    "name": "Example server",
    "address": "server.example.com",
    "username": "admin",
    "port": 22,
    "authentication": { "kind": "keyFile", "filename": "id_ed25519" }
  }
]
```

Preview identifies invalid rows and repeated SSH endpoints. Confirmation revalidates the accepted rows against the current inventory and adds them in one write.

## Metadata export schema 1

**Export inventory metadata** downloads a JSON document with three fields.

- `schemaVersion` is the integer `1`.
- `hosts` contains `id`, `name`, `address`, `username`, and `port` for each host.
- `groups` contains `id`, `name`, and `memberIds`. Each member ID references a `hosts` entry.

Host names, addresses, and usernames may be private. Share the file with the same care as the inventory. Authentication references, credentials, application check targets, and run logs are omitted.

## Back up and restore

**Inventory backup → Download backup** saves version 2 of the local inventory, including host and group settings and SSH identity references. The backup contains neither private key material nor run logs. Keep it private and retain the referenced keys separately.

Select a backup and use **Preview restore** to review additions and conflicts. The restore keeps existing entries, merges missing entries, and can link a new group to an existing host with the same endpoint. A conflicting host ID with a different endpoint prevents its group from being restored. Restore checks the reviewed revision again before writing. A metadata export is intended for sharing and has a different schema.

## SSH jump hosts

Enable **Connect through an SSH jump host** in the host editor. Choose the bastion’s address, username, port, and its own saved key file or agent identity. Both the bastion and target require verified entries in the controller’s `known_hosts`. The bastion must allow SSH TCP forwarding to the target’s address and port. Use an agent for a passphrase-protected bastion key. The bastion and target use separate identity references, and the connection does not forward the SSH agent.

## Filtered health report

In Hosts, apply the inventory search, group and attention filters, then open
**Export filtered health report** to download JSON or CSV. The report includes
all matching rows across inventory pages. It reads cached observations without
contacting hosts.

| Field | Contents |
| --- | --- |
| `name` | Inventory display name |
| `os`, `kernel` | Values from the system observation |
| `uptimeSeconds` | Uptime at collection, in whole seconds |
| `observedAt` | UTC system observation timestamp |
| `freshness` | Verified, refreshing, detecting, stale or unavailable |
| `health`, `healthObservedAt` | Fleet health status and UTC observation timestamp |

Missing values use JSON null or an empty CSV field. CSV protects formula-like
text for spreadsheet imports. The report omits SSH addresses and users,
identities, notes, console URLs and diagnostic output. Inventory display names
can identify infrastructure, so review them before sharing a report.
