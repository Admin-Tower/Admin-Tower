# Ubuntu maintenance privileges

Configure a dedicated SSH identity for the maintenance account. Admin-Tower uses the saved key file or agent fingerprint and verifies the server against the controller’s `known_hosts`. Maintenance runs without an interactive password or passphrase prompt. An encrypted SSH key can be loaded into your agent before launching the app.

| Action | Remote access needed | Read-only check from a remote shell |
| --- | --- | --- |
| Ping | Selected SSH account and remote Python | `id -un` and `python3 --version` |
| Release-upgrade readiness | Selected SSH account, Python, and readable system status | `cat /etc/os-release` and `systemctl is-system-running` |
| Package preview and apply | Root or non-interactive sudo for Ansible's Python helper, APT and dpkg, and its systemd worker | `sudo -n -- /usr/bin/id -u` and `sudo -n -- /usr/bin/dpkg --audit` |
| Reboot review and apply | Root or non-interactive sudo for Ansible's helper, package locks, SSH startup checks, and reboot | `sudo -n -- /usr/bin/id -u` and `sudo -n -- /usr/sbin/sshd -t` |
| Release-upgrade apply and status | Root or non-interactive sudo for the Ansible helper, Ubuntu upgrader, and the systemd worker | `sudo -n -- /usr/bin/id -u` and `sudo -n -- /usr/bin/systemctl is-system-running` |

For a root SSH session, run the checks without `sudo -n --`. An exit from `sudo -n` that requests a password or reports a denied command means the non-interactive maintenance action will fail. A command shown in the table verifies only that command. Preview and the startup checks verify additional requirements on the actual workflow.

Ansible’s general-purpose helper executes Python. Granting it unrestricted root execution is root-equivalent. Reserve this privilege for dedicated accounts approved to perform system maintenance and scope access using SSH identity and host policy. Use a separate unprivileged identity when you only need inspection. A systemd or HTTP application health check runs as the saved SSH account.

The native `live_package_ansible_protocol_refuses_unprivileged_updates` fixture exercises the denied-elevation behavior without changing a host's package database. Use the disposable VM procedures in [the release runbook](releasing.md#run-a-disposable-server-rehearsal) for end-to-end privilege validation.
