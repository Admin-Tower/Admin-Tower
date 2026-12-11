# Admin-Tower roadmap

Ranked against `dev` at `362187c`. The first milestone establishes repeatable Linux delivery, followed by safer Ubuntu maintenance, daily fleet usability, and broader Linux support. The milestones are outcome-based and have no due dates. Pilot acceptance uses disposable VMs.

## Baseline

- [Maintenance and recovery workflows](README.md#ubuntu-release-upgrade-readiness) document the existing Ubuntu pilot and recovery flow.
- [Inventory and host administration](README.md#ssh-host-inventory-linux-desktop) describe the existing SSH, inventory, and automation capabilities.
- [Local verification](README.md#verification) lists the available development checks. At the baseline, `dev` was eight commits ahead of `main` and GitHub had no Actions workflows.

## [M1 · Repeatable Linux delivery](https://github.com/Admin-Tower/Admin-Tower/milestone/1)

### 1. [AT-001](https://github.com/Admin-Tower/Admin-Tower/issues/1) · Add GitHub Actions for workspace validation

The repository has no Actions workflow, so changes to maintenance can reach dev without a shared check.

**Acceptance** PRs and pushes to dev and main run Angular lint, unit tests and build, Rust tests and Clippy, and Chromium E2E.

### 2. [AT-002](https://github.com/Admin-Tower/Admin-Tower/issues/2) · Test Debian installation and app restart

The previous package smoke test ran an executable extracted from the package; the installer lifecycle still needs coverage.

**Acceptance** A disposable Ubuntu desktop installs the .deb with its package manager, opens Admin-Tower, and recovers the same seeded journal after closing and reopening.

**Prerequisites** [AT-003](https://github.com/Admin-Tower/Admin-Tower/issues/3).

### 3. [AT-003](https://github.com/Admin-Tower/Admin-Tower/issues/3) · Build a verified amd64 Debian artifact in CI

The tested package was built locally, which makes the pilot harder to reproduce.

**Acceptance** CI uploads the .deb and SHA-256 manifest with the source commit; a download and checksum verification pass.

**Prerequisites** [AT-001](https://github.com/Admin-Tower/Admin-Tower/issues/1).

### 4. [AT-004](https://github.com/Admin-Tower/Admin-Tower/issues/4) · Define the dev-to-main promotion gate

The tested maintenance stack is on dev and the default branch still points to an earlier version.

**Acceptance** Document required checks, artifact selection, release ownership and a rollback decision before promoting dev.

**Prerequisites** [AT-001](https://github.com/Admin-Tower/Admin-Tower/issues/1), [AT-003](https://github.com/Admin-Tower/Admin-Tower/issues/3).

### 5. [AT-005](https://github.com/Admin-Tower/Admin-Tower/issues/5) · Automate disposable Ubuntu VM rehearsals

Manual VM setup makes safety regressions costly to reproduce.

**Acceptance** One command boots an isolated guest with dedicated keys, captures evidence, and cleans up on success, failure and cancellation.

### 6. [AT-006](https://github.com/Admin-Tower/Admin-Tower/issues/6) · Verify a full release upgrade from the installed app

The real desktop upgrade used the release executable and covered one Ubuntu path.

**Acceptance** From a .deb installation, upgrade a disposable 24.04 LTS guest to 26.04 LTS, reconnect after reboot, verify the release and configured service, and retain evidence.

**Prerequisites** [AT-002](https://github.com/Admin-Tower/Admin-Tower/issues/2), [AT-005](https://github.com/Admin-Tower/Admin-Tower/issues/5).

### 7. [AT-007](https://github.com/Admin-Tower/Admin-Tower/issues/7) · Rehearse snapshot restoration after interruption

The recovery tests seeded failure states; a real interruption and snapshot restore should exercise the same workflow.

**Acceptance** Interrupt an actual installer on a disposable overlay, restore its snapshot, and verify recovery closes the same run in the installed app.

**Prerequisites** [AT-002](https://github.com/Admin-Tower/Admin-Tower/issues/2), [AT-005](https://github.com/Admin-Tower/Admin-Tower/issues/5).

### 8. [AT-008](https://github.com/Admin-Tower/Admin-Tower/issues/8) · Test desktop upgrades with persisted data

Operators need inventories and unresolved maintenance to survive an app upgrade.

**Acceptance** Upgrade from the previous testable app version and verify saved hosts, groups and journals still load with their original identities and state.

**Prerequisites** [AT-002](https://github.com/Admin-Tower/Admin-Tower/issues/2), [AT-003](https://github.com/Admin-Tower/Admin-Tower/issues/3).

### 9. [AT-009](https://github.com/Admin-Tower/Admin-Tower/issues/9) · Publish a supported toolchain matrix

Linux desktop and remote Ansible behavior depend on several local and guest tools.

**Acceptance** Document verified desktop distributions and versions of Ansible, Python, OpenSSH and WebKitGTK with the commands used to test them.

**Prerequisites** [AT-002](https://github.com/Admin-Tower/Admin-Tower/issues/2), [AT-005](https://github.com/Admin-Tower/Admin-Tower/issues/5).

### 10. [AT-010](https://github.com/Admin-Tower/Admin-Tower/issues/10) · Publish the first disposable-VM pilot build

Pilot operators need a traceable installer and repeatable acceptance steps.

**Acceptance** Publish the verified .deb, checksum, release notes and a disposable-VM checklist with evidence links.

**Prerequisites** [AT-003](https://github.com/Admin-Tower/Admin-Tower/issues/3), [AT-004](https://github.com/Admin-Tower/Admin-Tower/issues/4), [AT-006](https://github.com/Admin-Tower/Admin-Tower/issues/6), [AT-007](https://github.com/Admin-Tower/Admin-Tower/issues/7).

## [M2 · Ubuntu maintenance safety](https://github.com/Admin-Tower/Admin-Tower/milestone/2)

### 11. [AT-011](https://github.com/Admin-Tower/Admin-Tower/issues/11) · Scope durable maintenance exclusion to each host

An unresolved release-upgrade journal currently blocks unrelated maintenance through a shared local guard.

**Acceptance** A restart preserves exclusion for the affected endpoint; two unrelated hosts can proceed and overlapping actions on one host are blocked.

### 12. [AT-012](https://github.com/Admin-Tower/Admin-Tower/issues/12) · Explain competing package transactions before dispatch

A package manager lock gives operators little context about whether to wait or intervene.

**Acceptance** When a package lock is held, identify the affected host and operation or lock and show the retry condition without dispatching a conflicting action.

**Prerequisites** [AT-011](https://github.com/Admin-Tower/Admin-Tower/issues/11).

### 13. [AT-013](https://github.com/Admin-Tower/Admin-Tower/issues/13) · Distinguish transport, authentication and missing upgrade records

The current recovery journal distinguishes missing records from an unavailable response, but connection and authentication errors share broad feedback.

**Acceptance** Tests verify distinct messages and actions for transport timeout, rejected SSH authentication and a reachable host with no job record.

### 14. [AT-014](https://github.com/Admin-Tower/Admin-Tower/issues/14) · Keep bounded, redacted maintenance logs across restarts

The release journal omits live logs, which can disappear from the app during recovery.

**Acceptance** Reopening shows the retained log tail within a documented bound; redaction fixtures cover secrets before persistence.

**Prerequisites** [AT-059](https://github.com/Admin-Tower/Admin-Tower/issues/59).

### 15. [AT-015](https://github.com/Admin-Tower/Admin-Tower/issues/15) · Keep per-host maintenance history

Single latest-run journals make comparisons and older evidence difficult.

**Acceptance** Store bounded history by host and job ID; migrate the current journal and preserve unresolved records.

**Prerequisites** [AT-011](https://github.com/Admin-Tower/Admin-Tower/issues/11).

### 16. [AT-016](https://github.com/Admin-Tower/Admin-Tower/issues/16) · Bind the installer to the approved host and release

Reviews currently compare host settings and release data; the installer dispatch boundary needs explicit identity and target regression coverage.

**Acceptance** Changing the remote identity or offered release between review and dispatch blocks the installer and identifies which check failed.

### 17. [AT-017](https://github.com/Admin-Tower/Admin-Tower/issues/17) · Show available release installer impact before approval

Release approval currently describes possible package and configuration changes generically.

**Acceptance** Show additions, removals and configuration policy when the upgrader supplies them; display an unavailable state when it does not.

**Prerequisites** [AT-016](https://github.com/Admin-Tower/Admin-Tower/issues/16).

### 18. [AT-018](https://github.com/Admin-Tower/Admin-Tower/issues/18) · Explain APT repository signature failures

Operators need to identify the failing repository and its supported remediation from the preview.

**Acceptance** A fixture with a missing repository key identifies the repository, retains signature verification and links documented vendor guidance.

### 19. [AT-019](https://github.com/Admin-Tower/Admin-Tower/issues/19) · Explain why each package was deferred

A list of package names alone leaves the operator unsure what action is available.

**Acceptance** Deferred rows distinguish holds, phasing, protected packages and dependency changes, with a matching next action and fixture coverage.

### 20. [AT-020](https://github.com/Admin-Tower/Admin-Tower/issues/20) · Show SSH startup and service baselines in maintenance review

The reboot preflight and optional application check already collect parts of this information, but operators need the observed baseline during review.

**Acceptance** Review identifies the verified SSH startup mode and recorded service state before dispatch, and a failed baseline blocks approval.

## [M3 · Fast, reliable inventory](https://github.com/Admin-Tower/Admin-Tower/milestone/3)

### 21. [AT-021](https://github.com/Admin-Tower/Admin-Tower/issues/21) · Retain verified OS and hostname during refresh

Existing cached information should remain usable when a later probe fails or is pending.

**Acceptance** A successful value remains visible through pending and failed polls and is replaced by the next verified response.

### 22. [AT-022](https://github.com/Admin-Tower/Admin-Tower/issues/22) · Show per-host observation freshness

Operators need to distinguish current facts from an older observation without opening logs.

**Acceptance** Host rows show last verified time and distinguish stale, pending and first-time unavailable results.

**Prerequisites** [AT-021](https://github.com/Admin-Tower/Admin-Tower/issues/21).

### 23. [AT-023](https://github.com/Admin-Tower/Admin-Tower/issues/23) · Measure inventory latency at realistic sizes

Prioritize performance work using measurements of the inventory path and quick actions.

**Acceptance** A fixture and repeatable report cover cold start, refresh and action latency at 10, 50 and 200 hosts.

### 24. [AT-024](https://github.com/Admin-Tower/Admin-Tower/issues/24) · Prioritize visible hosts in background refresh

Off-screen hosts can compete with the operator’s current selection for SSH capacity.

**Acceptance** Tests show visible and selected hosts get the next available slots within a fixed, documented concurrency cap.

**Prerequisites** [AT-023](https://github.com/Admin-Tower/Admin-Tower/issues/23).

### 25. [AT-025](https://github.com/Admin-Tower/Admin-Tower/issues/25) · Coalesce and cancel obsolete inventory probes

Identical reads and outdated requests waste capacity during navigation or host edits.

**Acceptance** Two views share an equivalent in-flight probe, and queued obsolete work is cancelled when its host revision changes.

**Prerequisites** [AT-024](https://github.com/Admin-Tower/Admin-Tower/issues/24).

### 26. [AT-026](https://github.com/Admin-Tower/Admin-Tower/issues/26) · Reject late responses for changed inventory entries

A delayed result can describe an endpoint that no longer matches the row.

**Acceptance** Edit and delete race tests prove late data cannot reappear on a changed or removed entry.

**Prerequisites** [AT-025](https://github.com/Admin-Tower/Admin-Tower/issues/25).

### 27. [AT-027](https://github.com/Admin-Tower/Admin-Tower/issues/27) · Add a per-host refresh and retry action

Operators need to refresh one stale host without disturbing the rest of the inventory.

**Acceptance** Use one row action to retry the host and show compact progress while other hosts remain usable.

**Prerequisites** [AT-022](https://github.com/Admin-Tower/Admin-Tower/issues/22), [AT-025](https://github.com/Admin-Tower/Admin-Tower/issues/25).

### 28. [AT-028](https://github.com/Admin-Tower/Admin-Tower/issues/28) · Keep quick action feedback consistent across views

Ping and reboot outcomes should follow the host as the operator navigates.

**Acceptance** Results and progress agree between inventory and host details, and quick actions keep the current page open.

### 29. [AT-029](https://github.com/Admin-Tower/Admin-Tower/issues/29) · Virtualize large inventory lists

Rendering an entire large inventory can slow scrolling and navigation.

**Acceptance** The 200-host fixture limits mounted rows while keyboard selection and scrolling reach every host.

**Prerequisites** [AT-023](https://github.com/Admin-Tower/Admin-Tower/issues/23).

### 30. [AT-030](https://github.com/Admin-Tower/Admin-Tower/issues/30) · Persist inventory view preferences

Frequently used inventory settings should survive reopening the app.

**Acceptance** Restore filters, sort and display preferences with safe handling of obsolete options.

## [M4 · Daily sysadmin workflows](https://github.com/Admin-Tower/Admin-Tower/milestone/4)

### 31. [AT-031](https://github.com/Admin-Tower/Admin-Tower/issues/31) · Add a maintenance inbox

Fleet triage exists on inventory rows; a focused queue would make action items easier to work through.

**Acceptance** An inbox shows reboot, failed service, stale host and unresolved job findings with source timestamps.

**Prerequisites** [AT-022](https://github.com/Admin-Tower/Admin-Tower/issues/22).

### 32. [AT-032](https://github.com/Admin-Tower/Admin-Tower/issues/32) · Link findings to reviewed actions

Operators should be able to move from a finding to its evidence or review in one step.

**Acceptance** Each inbox finding opens the appropriate host or review view and requires an explicit action to make changes.

**Prerequisites** [AT-031](https://github.com/Admin-Tower/Admin-Tower/issues/31).

### 33. [AT-033](https://github.com/Admin-Tower/Admin-Tower/issues/33) · Add a host operations timeline

Operators need to correlate maintenance, connectivity and configuration changes over time.

**Acceptance** A host timeline lists persisted ping, hostname, maintenance and recovery events with timestamps and links.

**Prerequisites** [AT-015](https://github.com/Admin-Tower/Admin-Tower/issues/15).

### 34. [AT-034](https://github.com/Admin-Tower/Admin-Tower/issues/34) · Show diagnostics next to failed services

The service table and journal currently occupy separate inspection contexts.

**Acceptance** A failed service opens bounded recent diagnostics for the same unit and distinguishes unavailable data.

### 35. [AT-035](https://github.com/Admin-Tower/Admin-Tower/issues/35) · Add structured journal filters

Operators need targeted diagnostics without scrolling through unrelated output.

**Acceptance** Time, unit, severity and text filters work together and expose truncation limits.

### 36. [AT-036](https://github.com/Admin-Tower/Admin-Tower/issues/36) · Add bounded disk usage drill-down

Capacity readings identify a full mount but do not help locate large directories.

**Acceptance** A read-only drill-down stays on the selected filesystem, has a deadline, and supports cancellation.

### 37. [AT-037](https://github.com/Admin-Tower/Admin-Tower/issues/37) · Identify security update and restart impact

An operator needs to evaluate urgency and schedule service restarts before applying packages.

**Acceptance** Preview shows available security origin and restart evidence with an explicit unknown state for missing data.

### 38. [AT-038](https://github.com/Admin-Tower/Admin-Tower/issues/38) · Compare reboot observations

Operators need evidence of what changed after a reboot.

**Acceptance** A completed reboot compares recorded boot identity, uptime, kernel and service observations.

**Prerequisites** [AT-015](https://github.com/Admin-Tower/Admin-Tower/issues/15), [AT-020](https://github.com/Admin-Tower/Admin-Tower/issues/20).

### 39. [AT-039](https://github.com/Admin-Tower/Admin-Tower/issues/39) · Add saved triage views

Repeatedly recreating filters slows routine fleet checks.

**Acceptance** Operators can name, restore and delete saved views, with a default view that preserves current behavior.

**Prerequisites** [AT-030](https://github.com/Admin-Tower/Admin-Tower/issues/30), [AT-031](https://github.com/Admin-Tower/Admin-Tower/issues/31).

### 40. [AT-040](https://github.com/Admin-Tower/Admin-Tower/issues/40) · Audit keyboard and screen-reader access

Review and recovery controls need to be reliable without a mouse.

**Acceptance** Keyboard and accessibility checks cover inventory selection, approvals, progress and recovery, including focus restoration.

## [M5 · Safe fleet maintenance](https://github.com/Admin-Tower/Admin-Tower/milestone/5)

### 41. [AT-041](https://github.com/Admin-Tower/Admin-Tower/issues/41) · Make application health check results explicit per host

The app already supports an optional check; baseline and post-maintenance results should be visible separately.

**Acceptance** Host results show the configured check and separate baseline and postflight outcomes, including missing permissions or timeout.

**Prerequisites** [AT-020](https://github.com/Admin-Tower/Admin-Tower/issues/20).

### 42. [AT-042](https://github.com/Admin-Tower/Admin-Tower/issues/42) · Add timezone-aware maintenance windows

Operators need a reliable definition of when new maintenance may start.

**Acceptance** Show the effective local window and test spring-forward, fall-back and a run still observing after the window closes.

### 43. [AT-043](https://github.com/Admin-Tower/Admin-Tower/issues/43) · Add a package-update canary approval gate

A canary reduces the scope of a bad package change before broader dispatch.

**Acceptance** Run one selected canary, retain its result, and require explicit approval before starting another host.

**Prerequisites** [AT-041](https://github.com/Admin-Tower/Admin-Tower/issues/41).

### 44. [AT-044](https://github.com/Admin-Tower/Admin-Tower/issues/44) · Add bounded rolling package batches

Some fleets need parallelism within controlled limits.

**Acceptance** Preview batch membership and concurrency; stop new dispatch when a batch hits its configured failure condition.

**Prerequisites** [AT-011](https://github.com/Admin-Tower/Admin-Tower/issues/11), [AT-043](https://github.com/Admin-Tower/Admin-Tower/issues/43).

### 45. [AT-045](https://github.com/Admin-Tower/Admin-Tower/issues/45) · Add rolling reboot health limits

Rebooting too many hosts together can reduce service availability.

**Acceptance** Enforce the minimum healthy-host count before each dispatch and stop when post-reboot checks fail.

**Prerequisites** [AT-041](https://github.com/Admin-Tower/Admin-Tower/issues/41), [AT-044](https://github.com/Admin-Tower/Admin-Tower/issues/44).

### 46. [AT-046](https://github.com/Admin-Tower/Admin-Tower/issues/46) · Pause a rollout between hosts

Operators need to intervene without interrupting an active transaction.

**Acceptance** Pause prevents further dispatch, preserves outcomes and exposes a separate reviewed resume action.

**Prerequisites** [AT-044](https://github.com/Admin-Tower/Admin-Tower/issues/44).

### 47. [AT-047](https://github.com/Admin-Tower/Admin-Tower/issues/47) · Restore rollout monitoring after app restart

Restarting the UI must preserve completed and in-flight host outcomes.

**Acceptance** A fixture restarts the controller mid-rollout and verifies the same host jobs are observed without replay.

**Prerequisites** [AT-015](https://github.com/Admin-Tower/Admin-Tower/issues/15), [AT-044](https://github.com/Admin-Tower/Admin-Tower/issues/44).

### 48. [AT-048](https://github.com/Admin-Tower/Admin-Tower/issues/48) · Retry confirmed pre-dispatch transport failures

Transient SSH failures can be retried only when no operation was started.

**Acceptance** A bounded retry requires verified pre-dispatch evidence; unknown outcomes go to status reconciliation.

**Prerequisites** [AT-013](https://github.com/Admin-Tower/Admin-Tower/issues/13), [AT-047](https://github.com/Admin-Tower/Admin-Tower/issues/47).

### 49. [AT-049](https://github.com/Admin-Tower/Admin-Tower/issues/49) · Export a rollout summary

Operators need shareable results for a maintenance record.

**Acceptance** Export per-host status, timestamps and verification results with stable IDs and safe redaction.

**Prerequisites** [AT-047](https://github.com/Admin-Tower/Admin-Tower/issues/47), [AT-059](https://github.com/Admin-Tower/Admin-Tower/issues/59).

### 50. [AT-050](https://github.com/Admin-Tower/Admin-Tower/issues/50) · Design a release-upgrade canary pilot

A safe single-host upgrade does not establish fleet rollout safety.

**Acceptance** Document canary nomination, stop conditions, recovery evidence and approval gates before any wider rollout.

**Prerequisites** [AT-006](https://github.com/Admin-Tower/Admin-Tower/issues/6), [AT-007](https://github.com/Admin-Tower/Admin-Tower/issues/7), [AT-041](https://github.com/Admin-Tower/Admin-Tower/issues/41).

## [M6 · Trust and configuration](https://github.com/Admin-Tower/Admin-Tower/milestone/6)

### 51. [AT-051](https://github.com/Admin-Tower/Admin-Tower/issues/51) · Explain unknown and changed SSH host keys

A host-key error needs different remediation for a new host and a potentially unexpected change.

**Acceptance** Tests show distinct guidance while strict host-key verification remains enforced.

### 52. [AT-052](https://github.com/Admin-Tower/Admin-Tower/issues/52) · Show effective SSH connection settings

Operators need to see which saved identity and endpoint are used.

**Acceptance** An inspection panel lists the destination, user, port, authentication mode and identity reference without exposing private key data.

### 53. [AT-053](https://github.com/Admin-Tower/Admin-Tower/issues/53) · Preflight saved SSH credentials

Missing or inaccessible identity files should be diagnosed before maintenance.

**Acceptance** Fixtures distinguish unloaded agent identity, missing key and inaccessible file without attempting another credential.

### 54. [AT-054](https://github.com/Admin-Tower/Admin-Tower/issues/54) · Preview validated inventory imports

Bulk inventory setup needs a way to catch malformed rows and duplicates before writing.

**Acceptance** Preview shows accepted rows, duplicates and per-row errors; confirmation imports only validated rows.

### 55. [AT-055](https://github.com/Admin-Tower/Admin-Tower/issues/55) · Export versioned inventory metadata

Operators need portable inventory data with safe defaults.

**Acceptance** Export a documented schema version and host/group references without credentials or log content.

### 56. [AT-056](https://github.com/Admin-Tower/Admin-Tower/issues/56) · Back up and restore local inventory

Operators need a way to recover from profile loss without overwriting existing entries unexpectedly.

**Acceptance** Restore a backup via preview, validate schema and show how conflicts will be handled.

**Prerequisites** [AT-054](https://github.com/Admin-Tower/Admin-Tower/issues/54), [AT-055](https://github.com/Admin-Tower/Admin-Tower/issues/55).

### 57. [AT-057](https://github.com/Admin-Tower/Admin-Tower/issues/57) · Support verified SSH jump hosts

Some managed servers are reachable only through a bastion.

**Acceptance** Verify trust for bastion and target with saved identities and test reachability and failure cases.

**Prerequisites** [AT-051](https://github.com/Admin-Tower/Admin-Tower/issues/51), [AT-052](https://github.com/Admin-Tower/Admin-Tower/issues/52).

### 58. [AT-058](https://github.com/Admin-Tower/Admin-Tower/issues/58) · Document least privileges for maintenance

Package, reboot and release workflows have different remote privilege requirements.

**Acceptance** List requirements and verification commands per action and test a denied-elevation fixture.

### 59. [AT-059](https://github.com/Admin-Tower/Admin-Tower/issues/59) · Redact sensitive diagnostic data

Maintenance and support data may contain credential-like strings or private endpoints.

**Acceptance** Fixtures verify secrets never appear in persisted or exported diagnostics and preserve useful error context.

### 60. [AT-060](https://github.com/Admin-Tower/Admin-Tower/issues/60) · Scan dependency advisories and document private reporting

Public issue tracking needs a private route for security reports and repeatable advisory review.

**Acceptance** CI records advisory results and documentation links a tested private reporting channel.

**Prerequisites** [AT-001](https://github.com/Admin-Tower/Admin-Tower/issues/1).

## [M7 · Host administration depth](https://github.com/Admin-Tower/Admin-Tower/milestone/7)

### 61. [AT-061](https://github.com/Admin-Tower/Admin-Tower/issues/61) · Show exact account and membership diffs

Existing account actions have reviews; field-level diffs would make changes easier to audit.

**Acceptance** Review shows old and new values and membership changes with sensitive fields omitted.

### 62. [AT-062](https://github.com/Admin-Tower/Admin-Tower/issues/62) · Verify account and group postconditions consistently

Successful command completion should match the requested remote account state.

**Acceptance** Account-change fixtures assert the observed fields and memberships, and partial outcomes are explicit.

**Prerequisites** [AT-061](https://github.com/Admin-Tower/Admin-Tower/issues/61).

### 63. [AT-063](https://github.com/Admin-Tower/Admin-Tower/issues/63) · Manage public SSH keys on existing accounts

Operators need an audited way to add or remove a login key.

**Acceptance** Review displays the account and public key fingerprint; execution preserves unrelated keys, checks permissions and verifies the change.

**Prerequisites** [AT-061](https://github.com/Admin-Tower/Admin-Tower/issues/61), [AT-062](https://github.com/Admin-Tower/Admin-Tower/issues/62).

### 64. [AT-064](https://github.com/Admin-Tower/Admin-Tower/issues/64) · Add reviewed account lock and unlock

Account suspension should be possible without deleting an account.

**Acceptance** Show authentication impact, block protected targets and verify the resulting lock state.

**Prerequisites** [AT-061](https://github.com/Admin-Tower/Admin-Tower/issues/61), [AT-065](https://github.com/Admin-Tower/Admin-Tower/issues/65).

### 65. [AT-065](https://github.com/Admin-Tower/Admin-Tower/issues/65) · Make protected-account rules visible

Existing safeguards should explain why a proposed operation is blocked.

**Acceptance** Protected fixture accounts display a clear reason and cannot be changed through the prohibited action.

### 66. [AT-066](https://github.com/Admin-Tower/Admin-Tower/issues/66) · Inspect effective sudo privileges read-only

Operators need to diagnose privilege failures before a maintenance window.

**Acceptance** Show available privilege evidence and clearly report access restrictions without changing policy.

**Prerequisites** [AT-058](https://github.com/Admin-Tower/Admin-Tower/issues/58).

### 67. [AT-067](https://github.com/Admin-Tower/Admin-Tower/issues/67) · Inspect systemd unit configuration and drop-ins

Service state alone cannot explain overrides or unexpected behavior.

**Acceptance** Display bounded effective settings and installed drop-ins with source paths and access errors.

### 68. [AT-068](https://github.com/Admin-Tower/Admin-Tower/issues/68) · Show service dependency and restart impact in review

Service actions need context about dependent units and possible interruption.

**Acceptance** A reviewed action lists available dependencies and distinguishes missing evidence from empty dependencies.

**Prerequisites** [AT-067](https://github.com/Admin-Tower/Admin-Tower/issues/67).

### 69. [AT-069](https://github.com/Admin-Tower/Admin-Tower/issues/69) · Correlate firewall rules and listening sockets

Host firewall and listener observations are currently presented in separate views.

**Acceptance** Show matching evidence for a listener with source and timestamps; distinguish uncertain matches.

### 70. [AT-070](https://github.com/Admin-Tower/Admin-Tower/issues/70) · Inspect persistent mounts and boot-related filesystem errors

Operators need context for disks that are mounted incorrectly or fail at boot.

**Acceptance** Show runtime mounts, persistent entries and bounded boot evidence without changing mount configuration.

## [M8 · Kernel maintenance and Linux support](https://github.com/Admin-Tower/Admin-Tower/milestone/8)

### 71. [AT-071](https://github.com/Admin-Tower/Admin-Tower/issues/71) · Model distro capabilities explicitly

Ubuntu and Debian share inspection paths but support different maintenance actions.

**Acceptance** Expose a capability map that enables only supported read and write operations for a known distro.

### 72. [AT-072](https://github.com/Admin-Tower/Admin-Tower/issues/72) · Verify Debian host administration

Documented Debian inspection needs versions and repeatable acceptance evidence.

**Acceptance** Run read-only administration fixtures on selected supported Debian versions and publish the verified matrix.

**Prerequisites** [AT-009](https://github.com/Admin-Tower/Admin-Tower/issues/9), [AT-071](https://github.com/Admin-Tower/Admin-Tower/issues/71).

### 73. [AT-073](https://github.com/Admin-Tower/Admin-Tower/issues/73) · Add Debian package-update preview

Debian package planning needs release-specific verification before execution is available.

**Acceptance** On supported Debian versions, show proposed packages, deferrals and repository errors without installing packages.

**Prerequisites** [AT-071](https://github.com/Admin-Tower/Admin-Tower/issues/71), [AT-072](https://github.com/Admin-Tower/Admin-Tower/issues/72).

### 74. [AT-074](https://github.com/Admin-Tower/Admin-Tower/issues/74) · Add reviewed Debian package maintenance and reboot

Apply and reboot should follow verified Debian preview support.

**Acceptance** A disposable Debian VM previews, applies reviewed changes, reboots when approved and verifies the result.

**Prerequisites** [AT-073](https://github.com/Admin-Tower/Admin-Tower/issues/73), [AT-041](https://github.com/Admin-Tower/Admin-Tower/issues/41).

### 75. [AT-075](https://github.com/Admin-Tower/Admin-Tower/issues/75) · Compare installed, running and available Ubuntu kernels

Operators need to distinguish a kernel awaiting reboot from an available update.

**Acceptance** Inventory and detail show the running release and installed/available candidates with timestamps.

### 76. [AT-076](https://github.com/Admin-Tower/Admin-Tower/issues/76) · Preview a standalone Ubuntu kernel update

Kernel changes need a specific plan and boot partition evidence.

**Acceptance** Preview identifies package candidates, available boot space and reboot requirement without changing packages.

**Prerequisites** [AT-075](https://github.com/Admin-Tower/Admin-Tower/issues/75).

### 77. [AT-077](https://github.com/Admin-Tower/Admin-Tower/issues/77) · Apply a standalone kernel update to one Ubuntu host

Kernel changes should have their own approval and reboot boundaries.

**Acceptance** Only reviewed candidates install on a disposable VM, and reboot requires a separate explicit approval.

**Prerequisites** [AT-076](https://github.com/Admin-Tower/Admin-Tower/issues/76).

### 78. [AT-078](https://github.com/Admin-Tower/Admin-Tower/issues/78) · Verify kernel and services after reboot

A successful reboot alone does not establish the intended kernel is active.

**Acceptance** Check the booted kernel against the approved target and show post-reboot service health.

**Prerequisites** [AT-041](https://github.com/Admin-Tower/Admin-Tower/issues/41), [AT-077](https://github.com/Admin-Tower/Admin-Tower/issues/77).

### 79. [AT-079](https://github.com/Admin-Tower/Admin-Tower/issues/79) · Rehearse bootloader recovery

A failed kernel boot needs a tested way back to an earlier working kernel.

**Acceptance** Rehearse fallback and restoration on a disposable VM and document the operator steps.

**Prerequisites** [AT-005](https://github.com/Admin-Tower/Admin-Tower/issues/5), [AT-078](https://github.com/Admin-Tower/Admin-Tower/issues/78).

### 80. [AT-080](https://github.com/Admin-Tower/Admin-Tower/issues/80) · Evaluate Fedora and RHEL inspection

Broader Linux support should begin with a verified read-only capability boundary.

**Acceptance** Document fixture versions, observed results and blockers for a read-only prototype.

**Prerequisites** [AT-071](https://github.com/Admin-Tower/Admin-Tower/issues/71).

## [M9 · Operator productivity and reporting](https://github.com/Admin-Tower/Admin-Tower/milestone/9)

### 81. [AT-081](https://github.com/Admin-Tower/Admin-Tower/issues/81) · Add tags and dynamic host groups

Fleet members should track meaningful attributes without repeated manual selection.

**Acceptance** Show and explain resolved membership for test tags and dynamic group rules.

### 82. [AT-082](https://github.com/Admin-Tower/Admin-Tower/issues/82) · Save reviewed maintenance target selections

Operators frequently repeat group selections and need to see exactly what they resolve to.

**Acceptance** Saved selections resolve to a reviewable host list with missing-host feedback before dispatch.

**Prerequisites** [AT-081](https://github.com/Admin-Tower/Admin-Tower/issues/81).

### 83. [AT-083](https://github.com/Admin-Tower/Admin-Tower/issues/83) · Add host maintenance notes and console references

Recovery details should be easy to find from each host.

**Acceptance** Persist operator notes and validated console links separately from credentials.

### 84. [AT-084](https://github.com/Admin-Tower/Admin-Tower/issues/84) · Search across hosts, groups, tasks and runs

Operators currently need to know where a result is located before searching.

**Acceptance** Search returns typed matches and links to the correct record with keyboard navigation.

**Prerequisites** [AT-015](https://github.com/Admin-Tower/Admin-Tower/issues/15).

### 85. [AT-085](https://github.com/Admin-Tower/Admin-Tower/issues/85) · Compare selected hosts read-only

Side-by-side observations simplify resource and configuration triage.

**Acceptance** Compare OS, kernel, uptime and health with timestamps and an explicit missing-data state.

**Prerequisites** [AT-022](https://github.com/Admin-Tower/Admin-Tower/issues/22).

### 86. [AT-086](https://github.com/Admin-Tower/Admin-Tower/issues/86) · Export inventory and health summaries

Operators need report files for handovers and maintenance planning.

**Acceptance** Export the filtered inventory and health data as JSON and CSV with documented columns and safe defaults.

**Prerequisites** [AT-059](https://github.com/Admin-Tower/Admin-Tower/issues/59).

### 87. [AT-087](https://github.com/Admin-Tower/Admin-Tower/issues/87) · Notify operators of maintenance outcomes

Tasks can finish while the desktop window is hidden.

**Acceptance** With opt-in enabled, notify on completion, blocked status or unresolved outcomes and link to the run.

**Prerequisites** [AT-015](https://github.com/Admin-Tower/Admin-Tower/issues/15).

### 88. [AT-088](https://github.com/Admin-Tower/Admin-Tower/issues/88) · Add an accessible command palette

Common navigation and inspection actions should be reachable from the keyboard.

**Acceptance** The palette supports keyboard search, focus return and read-only actions with no automatic maintenance dispatch.

**Prerequisites** [AT-040](https://github.com/Admin-Tower/Admin-Tower/issues/40), [AT-084](https://github.com/Admin-Tower/Admin-Tower/issues/84).

### 89. [AT-089](https://github.com/Admin-Tower/Admin-Tower/issues/89) · Test narrow windows and high DPI

Critical details and controls must remain reachable across supported desktop sizes.

**Acceptance** Responsive checks cover inventory, reviews and recovery at narrow widths and representative scaling factors.

**Prerequisites** [AT-040](https://github.com/Admin-Tower/Admin-Tower/issues/40).

### 90. [AT-090](https://github.com/Admin-Tower/Admin-Tower/issues/90) · Guide first-run SSH and Ansible setup

New users need a clear path from prerequisites to a first verified host.

**Acceptance** A fresh profile can discover prerequisites, establish trust through the documented flow and verify one saved fixture host.

**Prerequisites** [AT-009](https://github.com/Admin-Tower/Admin-Tower/issues/9), [AT-051](https://github.com/Admin-Tower/Admin-Tower/issues/51), [AT-053](https://github.com/Admin-Tower/Admin-Tower/issues/53).

## [M10 · Maintainability and distribution](https://github.com/Admin-Tower/Admin-Tower/milestone/10)

### 91. [AT-091](https://github.com/Admin-Tower/Admin-Tower/issues/91) · Share maintenance state transitions

Package, reboot and release workflows have separate state handling that can diverge.

**Acceptance** Shared transition contracts preserve existing per-action behavior and cover interrupted and terminal states.

**Prerequisites** [AT-011](https://github.com/Admin-Tower/Admin-Tower/issues/11), [AT-015](https://github.com/Admin-Tower/Admin-Tower/issues/15).

### 92. [AT-092](https://github.com/Admin-Tower/Admin-Tower/issues/92) · Test persisted schema and native IPC compatibility

Stored profiles and the native interface need protection from breaking changes.

**Acceptance** Fixtures load previous supported inventory/journal data and verify expected serialized native responses.

**Prerequisites** [AT-008](https://github.com/Admin-Tower/Admin-Tower/issues/8).

### 93. [AT-093](https://github.com/Admin-Tower/Admin-Tower/issues/93) · Unify common Ansible transport diagnostics

Different operations should give consistent explanations for similar transport failures.

**Acceptance** Apply shared error classification and timeout reporting across the supported maintenance paths.

**Prerequisites** [AT-013](https://github.com/Admin-Tower/Admin-Tower/issues/13).

### 94. [AT-094](https://github.com/Admin-Tower/Admin-Tower/issues/94) · Document the desktop-native boundary and job lifecycle

Future contributors need to find where authorization, dispatch, polling and persistence occur.

**Acceptance** Document these stages and link each to its source and relevant tests.

### 95. [AT-095](https://github.com/Admin-Tower/Admin-Tower/issues/95) · Gate inventory performance regressions

Performance baselines are valuable only if regressions can be detected.

**Acceptance** Automate repeatable thresholds with a documented environment and report failures in CI.

**Prerequisites** [AT-001](https://github.com/Admin-Tower/Admin-Tower/issues/1), [AT-023](https://github.com/Admin-Tower/Admin-Tower/issues/23).

### 96. [AT-096](https://github.com/Admin-Tower/Admin-Tower/issues/96) · Measure background refresh resource use

Automatic refresh should stay affordable on a sysadmin workstation.

**Acceptance** Report CPU, memory and network usage at representative fleet sizes and refresh settings.

**Prerequisites** [AT-023](https://github.com/Admin-Tower/Admin-Tower/issues/23).

### 97. [AT-097](https://github.com/Admin-Tower/Admin-Tower/issues/97) · Schedule toolchain and dependency updates

Coordinated upgrades are needed across Angular, Rust, Tauri and Ansible.

**Acceptance** Document cadence, ownership, compatibility checks and rollback criteria for updates.

**Prerequisites** [AT-001](https://github.com/Admin-Tower/Admin-Tower/issues/1), [AT-009](https://github.com/Admin-Tower/Admin-Tower/issues/9).

### 98. [AT-098](https://github.com/Admin-Tower/Admin-Tower/issues/98) · Verify arm64 Linux packaging

An installer on a matching runner is needed to establish arm64 support.

**Acceptance** Build and smoke-test arm64 packaging and document supported or blocked components.

**Prerequisites** [AT-002](https://github.com/Admin-Tower/Admin-Tower/issues/2), [AT-003](https://github.com/Admin-Tower/Admin-Tower/issues/3).

### 99. [AT-099](https://github.com/Admin-Tower/Admin-Tower/issues/99) · Sign and verify Linux release artifacts

Checksums identify content but do not authenticate the publisher.

**Acceptance** Sign the selected release artifacts, publish verification instructions and reject a tampered fixture.

**Prerequisites** [AT-003](https://github.com/Admin-Tower/Admin-Tower/issues/3), [AT-004](https://github.com/Admin-Tower/Admin-Tower/issues/4).

### 100. [AT-100](https://github.com/Admin-Tower/Admin-Tower/issues/100) · Publish operator documentation

A pilot needs a reliable reference for installation, maintenance, troubleshooting and recovery.

**Acceptance** Document the workflows with fixture examples and verify the instructions against the packaged app.

**Prerequisites** [AT-002](https://github.com/Admin-Tower/Admin-Tower/issues/2), [AT-007](https://github.com/Admin-Tower/Admin-Tower/issues/7), [AT-009](https://github.com/Admin-Tower/Admin-Tower/issues/9).
