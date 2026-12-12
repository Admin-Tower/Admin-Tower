# Inventory latency baseline

The Chromium fixture simulates native IPC for 10, 50, and 200 saved hosts.
System facts use a 10 ms fixture delay and quick Ping uses 20 ms. Run it from
the repository root with the pinned Playwright Chromium installed.

```bash
pnpm nx e2e tower-ui-e2e --excludeTaskDependencies \
  --args='--project=chromium --workers=1 inventory-latency.spec.ts' --output-style=static
```

The test prints JSON and attaches it to the Playwright result. Cold start
measures navigation through the first visible host row and then the last
mock OS response with every mounted row updated. Refresh measures the dispatch through the last mock
inspection response. Quick Ping measures the click through the success
indicator. The measurements include Playwright polling, and native Ansible,
SSH, and port-scanning latency require separate live measurements.

| Simulated hosts | First row | All initial facts | Refresh response | Quick Ping feedback |
|---:|---:|---:|---:|---:|
| 10 | 1,282 ms | 1,455 ms | 247 ms | 185 ms |
| 50 | 1,683 ms | 2,820 ms | 740 ms | 392 ms |
| 200 | 3,604 ms | 9,209 ms | 4,423 ms | 859 ms |

This is the original unwindowed Chromium baseline from December 11, 2026,
with a disposable Ubuntu upgrade running on the same controller. Repeat under the same conditions
before comparing changes. The test asserts that work completes, and does not
enforce wall-clock performance thresholds.

After limiting mounted inventory rows to 40, a follow-up run under similar
conditions measured 1,720 ms to the first row and 2,764 ms for all simulated
initial probes at 200 hosts. Refresh took 1,172 ms and quick Ping feedback
took 296 ms. The follow-up also verified that keyboard page navigation
can reach and select the 200th host.

## CI regression thresholds

The hosted amd64 Ubuntu 24.04 job runs the Chromium inventory fixture with one
Playwright worker and `AT_INVENTORY_PERF_GATE=1`. Its deterministic mock
uses 10, 50 and 200 hosts, a 10 ms reply delay for inventory probes and 20 ms for
Quick Ping. The limits are 4 seconds for a visible first row, 12 seconds for
all facts or a complete refresh, and 2.5 seconds for visible Quick Ping
completion. The E2E output records measured times per fleet size. Run the same
test with the environment flag enabled to enforce the thresholds locally.

## Background refresh profile

Set `AT_INVENTORY_REFRESH_PROFILE=1` and run the Chromium
`inventory-refresh-profile.spec.ts` fixture. It samples Chromium DevTools
metrics after the initial facts load and after the next background refresh
(60-second staleness threshold, checked every 15 seconds). Measurements below
use Linux x86-64, eight available logical CPUs and Chromium with three workers.

| Hosts | Sample seconds | Renderer task CPU, ms | JS heap at end, MiB | Background IPC requests | Fixture response bytes | Browser network bytes |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 74.1 | 203 | 10.52 | 10 | 1,169 | 0 |
| 50 | 72.9 | 678 | 15.25 | 50 | 5,844 | 0 |
| 200 | 73.8 | 675 | 16.07 | 200 | 23,373 | 0 |

Renderer CPU is the change in Chromium TaskDuration. The heap column measures
JavaScript memory inside the renderer. The fixture emulates native IPC on
loopback and counts payload bytes separately from browser network traffic.
These measurements describe the visible inventory scheduler. To measure
native process RSS or SSH transport bytes, run a separate VM network capture.

## Batched inventory observations

The desktop receives up to four saved IDs per observation request. Each response
streams independently to its row. A single target still uses the individual
command. The Chromium fixture counts calls across the UI boundary, including
single-target calls. It asserts fewer than 100 initial calls for 200 hosts.

| Simulated hosts | Initial observation calls | First row | All initial facts | Refresh response |
|---:|---:|---:|---:|---:|
| 10 | 3 | 524 ms | 659 ms | 151 ms |
| 50 | 13 | 823 ms | 1,241 ms | 513 ms |
| 200 | 50 | 700 ms | 1,638 ms | 937 ms |

This local run used the same 10 ms simulated response delay and one Chromium
worker. The 200-host fixture previously needed one IPC request per host. The
number of per-host SSH observations is unchanged. Timing depends on controller
load and does not measure native SSH execution.

## Native refresh cost on Linux (#144)

One local run against a disposable Ubuntu 24.04.5 VM produced these measurements.
Each row covers one refresh of distinct inventory records pointing at the same
loopback guest, with up to four observations in flight.

| Records | Elapsed (ms) | Process CPU (ms) | Child CPU (ms) | Sampled RSS (KiB) | SSH sent (bytes) | SSH received (bytes) |
|---:|---:|---:|---:|---:|---:|---:|
| 10 | 1,156 | 40 | 290 | 24,008 | 55,180 | 58,126 |
| 50 | 6,336 | 260 | 1,460 | 25,192 | 275,900 | 290,342 |
| 200 | 25,582 | 1,840 | 5,990 | 26,352 | 1,103,600 | 1,158,548 |

The debug test process includes the loopback counting relay. Child CPU includes
OpenSSH. RSS is sampled at batch boundaries and may miss short peaks. Traffic
counts encrypted TCP payload and excludes network headers. The renderer is
outside this measurement. Real fleets will vary with latency and host load.

Reproduce with a verified local Ubuntu cloud image on a KVM controller.

```sh
NX_DAEMON=false bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh VERIFIED_CLOUD_IMAGE -- pnpm nx run tower-desktop:profile-inventory --output-style=static
```

## Inventory refresh profiles (#146)

Choose **Refresh facts** in Hosts. The controller remembers this preference
locally. Each visible inventory starts with one observation per host. For a
healthy host the following rates exclude that initial load.

| Profile | Minimum age for refresh | Scheduled observations per host in five minutes |
|---|---:|---:|
| Quiet | 5 minutes | 1 |
| Balanced (default) | 1 minute | 5 |
| Active | 30 seconds | 10 |

The scheduler checks every 15 seconds, skips pending requests and pauses while
hidden or offline. Slow responses and queueing can reduce these rates. A fact
older than two minutes still shows as stale in Quiet mode. Failed probes use
a separate retry schedule of 15, 30, 60, 120, 240 and then 300 seconds.
Manual refresh and reconnect can request observations sooner. These settings
control system facts only and do not schedule Ansible Ping or maintenance.
