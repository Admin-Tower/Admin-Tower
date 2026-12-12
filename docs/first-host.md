# Set up your first host

Start Admin-Tower from your normal Linux desktop session. On an Ubuntu or
Debian workstation install OpenSSH and Ansible with
`sudo apt install openssh-client ansible-core`. Install Python 3 on the server
through its usual administration process. Choose **Check Ansible** in the empty
Hosts view to confirm the desktop can run its local Ansible binary.

Use a server you administer. From its trusted console, ask the administrator
for the server's SSH host-key fingerprint or read the fingerprint with
`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` when the server uses an
Ed25519 host key. In your workstation terminal, use
`ssh -o StrictHostKeyChecking=ask -p 22 operator@server.example.com` with the
actual port and account. Compare the key type and fingerprint at the prompt with
the trusted console or administrator. Approve only a match. If the server is
already known and the key has changed, investigate through the trusted channel
before modifying `known_hosts`.

In **Hosts**, choose **Add host** and enter its display name, exact SSH address,
port and user. Select a key in `~/.ssh` or load a key into your desktop SSH agent
and select the resulting fingerprint. Keep the saved address and port identical
to the ones you verified. See the [security and permissions guide](../README.md#server-trust)
for key storage requirements.

Save the entry and choose **Quick Ping** on its row. A passed status confirms
that Ansible can authenticate over SSH and run its Ping module with Python.
If it fails, check server reachability, SSH trust, the selected identity and
server-side Python. The **Automation → Ping** view can run a selected host
again and show detailed diagnostics. Ping does not update packages or reboot
the host.

## Disposable fixture rehearsal

From the repository root, run the installed desktop against a disposable
Ubuntu cloud image and the locally verified amd64 Debian installer. The
rehearsal needs KVM, Docker and the VM wrapper's dependencies.

```bash
bash apps/desktop/tower-desktop/tests/rehearse-installed-upgrade.sh \
  VERIFIED_UBUNTU_CLOUD_IMAGE VERIFIED_PACKAGE.deb first-host
```

The wrapper uses the fixture VM's generated host key as its trusted reference.
The desktop starts with no saved hosts, checks Ansible, saves the fixture and
runs the same Quick Ping control described above.
It then selects that host for an APT preview and opens its direct reboot
review link. Both reviews must display a plan. The wrapper compares the
guest's boot ID and dpkg status checksum before and after the reviews.
APT refreshes its indexes. The rehearsal never confirms installation or reboot.
The separate installer smoke test opens an unresolved release journal twice
and checks its identity before removing the desktop package.
