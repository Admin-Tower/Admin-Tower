# Admin-Tower next 100 priorities

Ranked against `9583901`. The first [100 issues and ten milestones](ROADMAP.md) are closed. Both installer architectures passed [workspace validation and provenance verification](https://github.com/Admin-Tower/Admin-Tower/actions/runs/48902722021). The published baseline is [pilot 1](https://github.com/Admin-Tower/Admin-Tower/releases/tag/v0.0.0-pilot.1).

P0 covers the supported desktop release. P1 covers maintenance safety, fleet operations, inventory, and SSH trust. P2 covers diagnostics, additional Linux support, accessibility, reporting, and validation. Read milestones and issue IDs in ascending order within each priority. Milestones have no due dates. Live acceptance uses disposable fixtures. Publish and verify the full backlog before product implementation.

## [M11 · Supported Linux desktop release](https://github.com/Admin-Tower/Admin-Tower/milestone/11) — P0

| ID | Activity | Acceptance |
|---|---|---|
| [AT-101](https://github.com/Admin-Tower/Admin-Tower/issues/101) | Define the 0.1.0 support contract | Publish the tested desktop platforms, host capabilities, and release criteria before cutting the candidate. |
| [AT-102](https://github.com/Admin-Tower/Admin-Tower/issues/102) | Synchronize package and app versions | CI rejects a candidate whose tag, About screen, and Debian metadata disagree. |
| [AT-103](https://github.com/Admin-Tower/Admin-Tower/issues/103) | Protect main | Require the actual workspace CI checks and verify that the documented maintainer merge path works. |
| [AT-104](https://github.com/Admin-Tower/Admin-Tower/issues/104) | Stage signed release assets | A maintainer-triggered draft receives both verified packages, checksums, and exact source references. |
| [AT-105](https://github.com/Admin-Tower/Admin-Tower/issues/105) | Verify pilot-to-candidate migration | The installed candidate opens an existing pilot inventory and unresolved journal with their original IDs. |
| [AT-106](https://github.com/Admin-Tower/Admin-Tower/issues/106) | Rehearse desktop rollback | Restore a compatible profile backup and verify that the previous installer opens it. |
| [AT-107](https://github.com/Admin-Tower/Admin-Tower/issues/107) | Verify clean installation and removal | Disposable desktops on each advertised architecture exercise dependency installation, launch, removal, and documented data retention. |
| [AT-108](https://github.com/Admin-Tower/Admin-Tower/issues/108) | Exercise the packaged WebKit workflows | Installed-app automation covers inventory, package review, reboot review, and unresolved-run navigation. |
| [AT-109](https://github.com/Admin-Tower/Admin-Tower/issues/109) | Publish release notes and artifact verification steps | Record evidence, known limits, and rollback instructions for the exact candidate. |
| [AT-110](https://github.com/Admin-Tower/Admin-Tower/issues/110) | Publish the supported 0.1.0 release | Require AT-101–109, maintainer approval, and a fresh verification of both published downloads. |

## [M12 · Durable maintenance and recovery](https://github.com/Admin-Tower/Admin-Tower/milestone/12) — P1

| ID | Activity | Acceptance |
|---|---|---|
| [AT-111](https://github.com/Admin-Tower/Admin-Tower/issues/111) | Define the durable run record | Preserve run ID, host snapshot, action, approval, and outcome through restart. |
| [AT-112](https://github.com/Admin-Tower/Admin-Tower/issues/112) | Migrate existing journals | Import legacy records once, retain recovery data, and preserve the original files if migration is interrupted. |
| [AT-113](https://github.com/Admin-Tower/Admin-Tower/issues/113) | Open working and archived runs by ID | A saved link opens the original run after a newer run starts. |
| [AT-114](https://github.com/Admin-Tower/Admin-Tower/issues/114) | Make journal persistence failure explicit | Disk-full or permission errors before dispatch stop the operation and explain recovery. |
| [AT-115](https://github.com/Admin-Tower/Admin-Tower/issues/115) | Reconcile after forced desktop shutdown | Terminate the controller before and after dispatch and verify that recovery never resubmits the remote action. |
| [AT-116](https://github.com/Admin-Tower/Admin-Tower/issues/116) | Reconcile across desktop instances | A second instance can inspect the existing run and cannot acquire its dispatch reservation. |
| [AT-117](https://github.com/Admin-Tower/Admin-Tower/issues/117) | Detect restored or replaced servers | Changed host identity or missing remote records route the operator into explicit recovery review. |
| [AT-118](https://github.com/Admin-Tower/Admin-Tower/issues/118) | Unify terminal outcome details | Show last confirmed step, verification time, and next operator action across packages, reboot, kernel, and release upgrades. |
| [AT-119](https://github.com/Admin-Tower/Admin-Tower/issues/119) | Add bounded history retention | Apply limits to closed runs while preserving active and unresolved records. |
| [AT-120](https://github.com/Admin-Tower/Admin-Tower/issues/120) | Export redacted recovery evidence by run ID | Include state transitions and checks while excluding credentials and raw untrusted output. |

## [M13 · Package, kernel, and reboot decisions](https://github.com/Admin-Tower/Admin-Tower/milestone/13) — P1

| ID | Activity | Acceptance |
|---|---|---|
| [AT-121](https://github.com/Admin-Tower/Admin-Tower/issues/121) | Identify the repository blocking APT | Show the failing source and error category while retaining signature verification. |
| [AT-122](https://github.com/Admin-Tower/Admin-Tower/issues/122) | Distinguish APT lock owners | Report the owning process or service when observable and keep the preview safe during contention. |
| [AT-123](https://github.com/Admin-Tower/Admin-Tower/issues/123) | Explain package state repair | Provide read-only dpkg evidence and a reviewed recovery path before a new preview. |
| [AT-124](https://github.com/Admin-Tower/Admin-Tower/issues/124) | Explain why each update is deferred | Show held, phased, protected, or dependency-change reasons alongside the affected package. |
| [AT-125](https://github.com/Admin-Tower/Admin-Tower/issues/125) | Compare package reviews after refresh | Highlight added, removed, and version-changed candidates before approval. |
| [AT-126](https://github.com/Admin-Tower/Admin-Tower/issues/126) | Add an explicit dependency-changing APT review | List every proposed install and removal and block changes to protected packages. |
| [AT-127](https://github.com/Admin-Tower/Admin-Tower/issues/127) | Report post-install package state | Compare planned and installed versions and report mismatches by package. |
| [AT-128](https://github.com/Admin-Tower/Admin-Tower/issues/128) | Declare kernel track in review | Show the detected Ubuntu flavor and expected boot entry, and block when either cannot be established. |
| [AT-129](https://github.com/Admin-Tower/Admin-Tower/issues/129) | Protect fallback kernel capacity | Check /boot and the known-good boot entry before permitting kernel installation. |
| [AT-130](https://github.com/Admin-Tower/Admin-Tower/issues/130) | Show workload recovery after reboot | Record SSH startup, selected unit readiness, application health, and timeout separately. |

## [M14 · Repeatable fleet operations](https://github.com/Admin-Tower/Admin-Tower/milestone/14) — P1

| ID | Activity | Acceptance |
|---|---|---|
| [AT-131](https://github.com/Admin-Tower/Admin-Tower/issues/131) | Save reusable maintenance templates | Store action, target selection, and policy with a fresh review required on use. |
| [AT-132](https://github.com/Admin-Tower/Admin-Tower/issues/132) | Show target drift between runs | Identify added and missing hosts in a named selection before approval. |
| [AT-133](https://github.com/Admin-Tower/Admin-Tower/issues/133) | Estimate batch and window fit | Show the current maintenance window, remaining time, and hosts that fit under the configured policy. |
| [AT-134](https://github.com/Admin-Tower/Admin-Tower/issues/134) | Add recurring review reminders | Notify at the selected time and open the applicable template for operator review. |
| [AT-135](https://github.com/Admin-Tower/Admin-Tower/issues/135) | Add timezone and DST schedule previews | Show the next three occurrences and make skipped or repeated local times explicit. |
| [AT-136](https://github.com/Admin-Tower/Admin-Tower/issues/136) | Add host-specific maintenance exclusions | Show excluded hosts and reasons in the target review and invalidate approval when exclusions change. |
| [AT-137](https://github.com/Admin-Tower/Admin-Tower/issues/137) | Add rollout guardrails by failure domain | Verify the configured limit on simultaneous interruptions per tag or group. |
| [AT-138](https://github.com/Admin-Tower/Admin-Tower/issues/138) | Add a reviewed failed-host retry selection | Include confirmed failures and require separate reconciliation for uncertain outcomes. |
| [AT-139](https://github.com/Admin-Tower/Admin-Tower/issues/139) | Add fleet readiness comparison | Show per-host blockers for SSH, privilege, disk, package state, and workload health. |
| [AT-140](https://github.com/Admin-Tower/Admin-Tower/issues/140) | Produce a maintenance handover view | Show completed, skipped, queued, and unresolved hosts with individual evidence links. |

## [M15 · Inventory speed and usability](https://github.com/Admin-Tower/Admin-Tower/milestone/15) — P1

| ID | Activity | Acceptance |
|---|---|---|
| [AT-141](https://github.com/Admin-Tower/Admin-Tower/issues/141) | Persist the last verified host facts across restart | Display the observation time immediately and invalidate facts when the endpoint identity changes. |
| [AT-142](https://github.com/Admin-Tower/Admin-Tower/issues/142) | Batch native inventory observations | Preserve per-host progress and errors while reducing UI-to-native calls under a 200-host fixture. |
| [AT-143](https://github.com/Admin-Tower/Admin-Tower/issues/143) | Back off probes for unreachable hosts | Verify fewer periodic calls during outages and immediate response to manual refresh. |
| [AT-144](https://github.com/Admin-Tower/Admin-Tower/issues/144) | Measure native refresh resources | Report process CPU, RSS, and SSH traffic at 10, 50, and 200 fixture hosts. |
| [AT-145](https://github.com/Admin-Tower/Admin-Tower/issues/145) | Show controller connectivity loss | Preserve previous observations and label the controller-wide outage without marking each host down. |
| [AT-146](https://github.com/Admin-Tower/Admin-Tower/issues/146) | Add user-selectable inventory refresh profiles | Verify quiet, balanced, and active settings against documented request rates. |
| [AT-147](https://github.com/Admin-Tower/Admin-Tower/issues/147) | Improve keyboard inventory selection | Support range selection and expose the count hidden by active filters. |
| [AT-148](https://github.com/Admin-Tower/Admin-Tower/issues/148) | Add tag and status filters to inventory | Verify that search, filters, group scope, and export use the same matching records. |
| [AT-149](https://github.com/Admin-Tower/Admin-Tower/issues/149) | Surface duplicate endpoints during editing | Explain the collision and show the existing host entry before saving. |
| [AT-150](https://github.com/Admin-Tower/Admin-Tower/issues/150) | Make bulk tag edits reviewable | Preview membership changes, then report applied and skipped host edits. |

## [M16 · SSH trust and desktop security](https://github.com/Admin-Tower/Admin-Tower/milestone/16) — P1

| ID | Activity | Acceptance |
|---|---|---|
| [AT-151](https://github.com/Admin-Tower/Admin-Tower/issues/151) | Explain first-use SSH trust with an operator-provided fingerprint | Show the expected key and verified match while retaining strict host checks. |
| [AT-152](https://github.com/Admin-Tower/Admin-Tower/issues/152) | Add a verified host-key rotation review | Keep old and new fingerprints visible and require explicit acceptance of independently verified evidence. |
| [AT-153](https://github.com/Admin-Tower/Admin-Tower/issues/153) | Guide SSH agent recovery | Distinguish an unavailable agent from an unloaded identity and recheck when the operator requests it. |
| [AT-154](https://github.com/Admin-Tower/Admin-Tower/issues/154) | Improve bastion troubleshooting | Separate hop and target failures while keeping credential references out of shareable output. |
| [AT-155](https://github.com/Admin-Tower/Admin-Tower/issues/155) | Audit installed-app IPC scope | Verify that registered commands reject external origins and other windows and require scoped arguments. |
| [AT-156](https://github.com/Admin-Tower/Admin-Tower/issues/156) | Hand external console links to the system browser | Verify URL validation and prevent external pages from receiving privileged desktop IPC. |
| [AT-157](https://github.com/Admin-Tower/Admin-Tower/issues/157) | Catch secrets in support exports | Test representative SSH paths, credentials, URL tokens, and control characters across export formats. |
| [AT-158](https://github.com/Admin-Tower/Admin-Tower/issues/158) | Add backup integrity checks | Reject corrupted or incomplete backups and show the restore preview before writing changes. |
| [AT-159](https://github.com/Admin-Tower/Admin-Tower/issues/159) | Publish an SBOM with signed installers | Verify that each SBOM corresponds to the downloaded artifact and source commit. |
| [AT-160](https://github.com/Admin-Tower/Admin-Tower/issues/160) | Document local profile security | Cover file ownership, backup handling, SSH credentials, log retention, and shared-workstation risks. |

## [M17 · Daily Linux diagnosis](https://github.com/Admin-Tower/Admin-Tower/milestone/17) — P2

| ID | Activity | Acceptance |
|---|---|---|
| [AT-161](https://github.com/Admin-Tower/Admin-Tower/issues/161) | Add bounded service failure evidence | Present exit status, restart count, last transition, and a filtered journal excerpt. |
| [AT-162](https://github.com/Admin-Tower/Admin-Tower/issues/162) | Compare systemd state over time | Highlight newly failed units and resolved failures between saved observations. |
| [AT-163](https://github.com/Admin-Tower/Admin-Tower/issues/163) | Add service recovery runbooks | Link failed units to operator-owned notes and the existing reviewed service actions. |
| [AT-164](https://github.com/Admin-Tower/Admin-Tower/issues/164) | Record filesystem capacity trends | Show timestamped observations for selected mounts and handle device or mount changes. |
| [AT-165](https://github.com/Admin-Tower/Admin-Tower/issues/165) | Add read-only disk health summaries | Report supported device health fields and explain when a device or privilege is unavailable. |
| [AT-166](https://github.com/Admin-Tower/Admin-Tower/issues/166) | Inspect package repository health | Show configured sources, last successful refresh, and sanitized failures. |
| [AT-167](https://github.com/Admin-Tower/Admin-Tower/issues/167) | Add read-only clock diagnostics | Show synchronization state and measured skew with an observation timestamp. |
| [AT-168](https://github.com/Admin-Tower/Admin-Tower/issues/168) | Add read-only certificate expiry checks for configured services | Report expiry and verification status for explicitly selected endpoints. |
| [AT-169](https://github.com/Admin-Tower/Admin-Tower/issues/169) | Add read-only workload summaries for installed container runtimes | Report container state, restart count, and health without exposing environment values. |
| [AT-170](https://github.com/Admin-Tower/Admin-Tower/issues/170) | Export a host health handover | Include only selected findings with timestamps and exclusions visible before download. |

## [M18 · Additional Linux support](https://github.com/Admin-Tower/Admin-Tower/milestone/18) — P2

| ID | Activity | Acceptance |
|---|---|---|
| [AT-171](https://github.com/Admin-Tower/Admin-Tower/issues/171) | Show the live capability profile by distro and version | Keep unverified operations unavailable and explain the prerequisites for supported ones. |
| [AT-172](https://github.com/Admin-Tower/Admin-Tower/issues/172) | Verify Debian 12 package apply and reboot on a disposable VM | Record exact package versions, boot ID change, and restored SSH. |
| [AT-173](https://github.com/Admin-Tower/Admin-Tower/issues/173) | Qualify Debian 12 → 13 readiness | Report repository, disk, and workload blockers without starting the release upgrade. |
| [AT-174](https://github.com/Admin-Tower/Admin-Tower/issues/174) | Rehearse Debian 12 → 13 execution | Require explicit review and verify the upgraded guest, SSH, and workload health. |
| [AT-175](https://github.com/Admin-Tower/Admin-Tower/issues/175) | Rehearse Debian release recovery | Restore a disposable checkpoint and verify the original release against the original run ID. |
| [AT-176](https://github.com/Admin-Tower/Admin-Tower/issues/176) | Qualify Fedora package preview | Show reviewed DNF candidates and transaction impact on a verified Fedora VM. |
| [AT-177](https://github.com/Admin-Tower/Admin-Tower/issues/177) | Qualify Fedora package apply | Apply only the reviewed disposable fixture transaction and verify installed versions. |
| [AT-178](https://github.com/Admin-Tower/Admin-Tower/issues/178) | Qualify Fedora reboot checks | Verify boot ID, SSH, systemd, and configured workload health. |
| [AT-179](https://github.com/Admin-Tower/Admin-Tower/issues/179) | Complete full-VM RHEL inspection | Verify SSH, kernel, systemd, mounted storage, and SELinux observations on an authorized fixture. |
| [AT-180](https://github.com/Admin-Tower/Admin-Tower/issues/180) | Establish an arm64 managed-host fixture | Verify strict SSH, inventory collection, and the supported APT review path on arm64. |

## [M19 · Accessibility and operator reporting](https://github.com/Admin-Tower/Admin-Tower/milestone/19) — P2

| ID | Activity | Acceptance |
|---|---|---|
| [AT-181](https://github.com/Admin-Tower/Admin-Tower/issues/181) | Verify the installed desktop with Orca | Exercise onboarding, inventory, approval, and recovery with a documented screen-reader session. |
| [AT-182](https://github.com/Admin-Tower/Admin-Tower/issues/182) | Improve accessible live status messaging | Announce state changes without repeatedly reading unchanged progress. |
| [AT-183](https://github.com/Admin-Tower/Admin-Tower/issues/183) | Verify usability at 200% zoom | Keep approval, recovery, and dismiss controls reachable in packaged WebKit. |
| [AT-184](https://github.com/Admin-Tower/Admin-Tower/issues/184) | Clarify when an action interrupts a workload | Use consistent labels, focus, and status for quick and reviewed reboots. |
| [AT-185](https://github.com/Admin-Tower/Admin-Tower/issues/185) | Add inventory column selection | Retain each local view and keep compact layouts usable when optional columns are enabled. |
| [AT-186](https://github.com/Admin-Tower/Admin-Tower/issues/186) | Add searchable run filters | Filter durable records by action, host, date, and outcome while preserving deep links. |
| [AT-187](https://github.com/Admin-Tower/Admin-Tower/issues/187) | Add notification preferences by severity | Verify completion, blocked, and unresolved notifications independently. |
| [AT-188](https://github.com/Admin-Tower/Admin-Tower/issues/188) | Add a durable in-app notification history | Open the corresponding run even when the desktop notification was dismissed. |
| [AT-189](https://github.com/Admin-Tower/Admin-Tower/issues/189) | Export fleet maintenance trends | Publish documented date buckets, outcome counts, and stale-data behavior in CSV and JSON. |
| [AT-190](https://github.com/Admin-Tower/Admin-Tower/issues/190) | Review the operator guide against the supported release | Walk through each documented workflow using the exact installed artifact. |

## [M20 · Engineering and validation](https://github.com/Admin-Tower/Admin-Tower/milestone/20) — P2

| ID | Activity | Acceptance |
|---|---|---|
| [AT-191](https://github.com/Admin-Tower/Admin-Tower/issues/191) | Document development fixture prerequisites | A clean checkout can run the relevant Nx targets and discover missing native dependencies. |
| [AT-192](https://github.com/Admin-Tower/Admin-Tower/issues/192) | Build a reusable disposable VM fixture matrix | Run selected supported host checks using verified images with isolated credentials. |
| [AT-193](https://github.com/Admin-Tower/Admin-Tower/issues/193) | Capture redacted failure evidence in CI | Upload guest logs, screenshots, and structured summaries when a fixture fails. |
| [AT-194](https://github.com/Admin-Tower/Admin-Tower/issues/194) | Validate remote helper compatibility | Exercise supported Python and Ansible versions against the same maintenance response fixtures. |
| [AT-195](https://github.com/Admin-Tower/Admin-Tower/issues/195) | Validate typed UI/native contracts | Detect incompatible command argument and response changes during CI. |
| [AT-196](https://github.com/Admin-Tower/Admin-Tower/issues/196) | Test fault injection for maintenance | Exercise network loss, slow replies, and a closed window at representative state transitions. |
| [AT-197](https://github.com/Admin-Tower/Admin-Tower/issues/197) | Add a release candidate workflow dry run | Verify both installers and draft-release inputs without publishing a release. |
| [AT-198](https://github.com/Admin-Tower/Admin-Tower/issues/198) | Add an offline installer verification recipe | Verify the signed package with a pre-fetched attestation bundle and trusted root, including altered-byte rejection. |
| [AT-199](https://github.com/Admin-Tower/Admin-Tower/issues/199) | Measure and improve CI latency | Record hosted job timing and validate cache changes against clean builds. |
| [AT-200](https://github.com/Admin-Tower/Admin-Tower/issues/200) | Add post-release issue intake | Provide a structured operator bug template with version, platform, run ID, and redacted evidence fields. |
