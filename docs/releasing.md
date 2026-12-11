# Promote Admin-Tower from dev to main

The release maintainer owns the promotion decision and records the exact source
commit, CI run, installer checksum, and rollback choice in the pull request.
Use disposable Ubuntu environments for pilot acceptance.

## Review the candidate

1. Select the current commit on `dev` and open a pull request into `main`.
2. Verify that **Linux workspace checks** passed for the exact `dev` commit
   and on the pull request. The workflow runs Angular lint, unit tests and build,
   Rust tests and Clippy, and Chromium end-to-end tests.
3. Use the artifact from that commit's successful `dev` push run. Verify its
   checksum and compare the recorded source commit with the pull request head:

   ```bash
   gh run download RUN_ID --name "admin-tower-linux-amd64-DEV_SHA" --dir candidate
   cd candidate
   sha256sum --check SHA256SUMS
   test "$(cat SOURCE_COMMIT)" = DEV_SHA
   ```

   Replace `RUN_ID` and `DEV_SHA` with the run ID and full commit SHA. A new
   commit on `dev` requires a fresh run and artifact.
4. Confirm the Debian install and restart smoke passed on the candidate and
   attach any feature-specific pilot results. Record the last known-good
   installer and how to recover its app data before approving the merge.

## Promote and verify

Merge the reviewed pull request through GitHub. Verify that **Linux workspace
checks** passes on the resulting `main` commit and that the artifact's
`SOURCE_COMMIT` and manifest match that commit. Distribute the verified
`main` artifact with its checksum and release notes.

If post-merge verification fails, hold distribution. The release maintainer
chooses whether to revert via a pull request or promote a corrected candidate.
For an already distributed installer, verify that the previous installer can
read the user's current data, or restore a compatible app data backup before
reinstalling it. Use the host's own snapshot or backup procedures for any remote
OS recovery.
