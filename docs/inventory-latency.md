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
