# Verified Linux toolchain

The pilot installer is an amd64 Debian package. The desktop controller and
the managed server have separate prerequisites.

| Environment | Verified toolchain | Evidence |
| --- | --- | --- |
| Desktop installer and restart | Ubuntu 26.04 amd64, WebKitGTK 4.1 ABI (2.52.6), GTK 3 | [Hosted installer smoke test](https://github.com/Admin-Tower/Admin-Tower/actions/runs/48867729657) and the Ubuntu 26.04 run of `smoke-debian-installer.sh` |
| Desktop Ansible controller | Ubuntu 26.04 amd64, ansible-core 2.20.1, Python 3.14, OpenSSH client 10.2p1 | Installed desktop reached the Ubuntu 24.04 guest, submitted the release upgrade and reopened the same job in the [installed-app rehearsal](releasing.md#run-a-disposable-server-rehearsal) |
| Managed Ubuntu server | Ubuntu 24.04 LTS amd64, system Python 3, OpenSSH server with a persistent service or socket | The [disposable VM rehearsal](releasing.md#run-a-disposable-server-rehearsal) uses strict host-key checking and ephemeral keys |
| Development and CI | Ubuntu 24.04 amd64, Node 26, the pnpm version pinned in `package.json`, Rust pinned in `rust-toolchain.toml`, and the workspace Playwright Chromium build | [Workspace validation](https://github.com/Admin-Tower/Admin-Tower/actions/runs/48865355039) |

The desktop requires a normal user account and a graphical session. Install
`ansible-core` and `openssh-client` to use SSH automation. The package manager
installs the desktop's GTK and WebKit dependencies. Establish trusted host
keys for the selected SSH identity before using inventory actions.

On the guest, verify the release, Python, the SSH listener, and the intended
privilege boundary before dispatching maintenance. Release upgrades also
require an Ubuntu-offered target and a verified recovery option.

```bash
# Ubuntu desktop controller
. /etc/os-release && printf '%s\n' "$PRETTY_NAME"
/usr/bin/ansible --version
/usr/bin/python3 --version
/usr/bin/ssh -V
dpkg-query -W libwebkit2gtk-4.1-0 libgtk-3-0

# Ubuntu managed host
. /etc/os-release && printf '%s\n' "$PRETTY_NAME"
/usr/bin/python3 --version
dpkg-query -W openssh-server
systemctl is-enabled ssh.service ssh.socket
```

Either supported SSH startup unit may be disabled when the other is
persistently enabled and active. Run the existing
[workspace verification targets](../README.md#verification) for development
changes. Treat other desktop distributions, architectures, and tool versions
as candidates for validation until a corresponding rehearsal is recorded.

## Maintenance cadence

The release maintainer reviews dependency advisories weekly and schedules a coordinated toolchain review monthly. Address fixable security advisories promptly. Use separate changes for Angular and Nx migrations, Rust and Tauri updates, and Ansible compatibility changes so each group can be validated and reverted independently.

Record the old and new versions in the change. Verify the frozen pnpm install, Rust toolchain, native and Angular Nx gates, Chromium, and the Debian installer smoke. Changes to remote contracts also need the relevant loopback Ansible target and disposable guest rehearsal. Use the supported matrix above and record which exact runner, package and guest were exercised.

Hold promotion when tests, installer compatibility, or required guest checks fail. If rollback is needed, revert the affected dependency change and rebuild the previous verified combination. Follow the [release runbook](releasing.md) for installer and profile recovery.
