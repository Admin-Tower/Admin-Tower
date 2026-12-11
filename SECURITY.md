# Reporting a vulnerability

Use the repository’s [private vulnerability report form](https://github.com/Admin-Tower/Admin-Tower/security/advisories/new) to contact the maintainers. Include the affected version, what you observed, and any relevant logs with credentials and inventory endpoints removed.

## Dependency advisories

The **Dependency advisories** GitHub Actions workflow checks the pnpm and Cargo lockfiles on pull requests, pushes, and weekly. Its results artifact includes both JSON reports and each scanner’s exit status. Check the reports even when the job fails. Use GitHub’s private reporting channel for findings that expose a vulnerability in the application.
