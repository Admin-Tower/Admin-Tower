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
rendered OS result. Refresh measures the dispatch through the last mock
inspection response. Quick Ping measures the click through the success
indicator. The measurements include Playwright polling, and native Ansible,
SSH, and port-scanning latency require separate live measurements.

| Simulated hosts | First row | All initial facts | Refresh response | Quick Ping feedback |
|---:|---:|---:|---:|---:|
| 10 | 1,282 ms | 1,455 ms | 247 ms | 185 ms |
| 50 | 1,683 ms | 2,820 ms | 740 ms | 392 ms |
| 200 | 3,604 ms | 9,209 ms | 4,423 ms | 859 ms |

This is one local Chromium run on December 11, 2026, with a disposable Ubuntu
upgrade running on the same controller. Repeat under the same conditions
before comparing changes. The test asserts that work completes, and does not
enforce wall-clock performance thresholds.
