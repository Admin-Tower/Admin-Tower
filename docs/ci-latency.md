# Hosted validation timings

[Clean push 48998624989](https://github.com/Admin-Tower/Admin-Tower/actions/runs/48998624989)
built both Debian packages at 7d08e43. Durations use GitHub job and step
timestamps in seconds, excluding queue time.

| Architecture | Job | Workspace install | Rust tests and Clippy | Chromium | Installer build |
| --- | ---: | ---: | ---: | ---: | ---: |
| amd64 | 579 | 7 | 161 | 79 | 178 |
| arm64 | 412 | 7 | 131 | skipped | 139 |

Signing and verification took another 39 seconds. The critical path runs
through amd64. To avoid skipping validation or reusing installer output, only
the Rust debug test build on dev is eligible for caching. Keys include the
runner architecture, OS image, Rust pin, Cargo manifest and lock. Release
compilation, both installers, provenance and main builds remain clean.

For a comparison, use consecutive successful dev pushes with unchanged
dependency keys. Record the restore and save steps separately and compare
the total job duration, test counts and both installer smoke checks.
Use a fresh key namespace to repeat the cold run. A cache hit alone does
not establish a speedup.
