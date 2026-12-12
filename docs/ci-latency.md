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

## Debug cache comparison

[Cold cache run 49008405322](https://github.com/Admin-Tower/Admin-Tower/actions/runs/49008405322)
at 97b5fdf passed the matrix, both installer smoke checks and provenance.
GitHub stored 770,971,619 bytes for amd64 and 735,647,896 for arm64.
The cold run used cache v4. The next run uses v5 to address the runner's
Node 20 deprecation warning with identical keys and paths.

| Architecture | Cache | Job | Restore | Rust tests and Clippy | Save | Installer build |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| amd64 | cold | 487 | 0 | 121 | 9 | 138 |
| arm64 | cold | 402 | 0 | 139 | 8 | 142 |
