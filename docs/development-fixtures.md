# Linux development fixtures

Start at the repository root on Ubuntu 24.04 with Node 26, npm and rustup.
The workspace pins pnpm and the Rust toolchain. The preflight works before
installing node_modules, prints missing dependencies and exits nonzero.

```bash
npm install --global "$(node -p "require('./package.json').packageManager")"
sudo apt-get update
sudo apt-get install build-essential pkg-config libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev
rustup show active-toolchain
bash apps/desktop/tower-desktop/tests/check-prerequisites.sh native
pnpm install --frozen-lockfile
pnpm nx run-many -t test check -p tower-desktop --parallel=1
pnpm nx run-many -t lint test build -p tower-ui
pnpm exec playwright install --with-deps chromium
pnpm nx run tower-ui-e2e:e2e --excludeTaskDependencies --args=--project=chromium
```

Chromium uses mocked desktop IPC. Native tests need writable temporary
storage and local IPC. Run Nx as your normal user. If a stale daemon holds
the project graph, set NX_DAEMON=false for the command.

## Loopback SSH and Ansible

Use a controller with the [tested Ansible version](supported-toolchain.md),
system Python, Paramiko, OpenSSH client, htop with read-only support and
permission to open loopback and Unix sockets. These tests use disposable
identities. The optional test-terminal target also needs a graphical session.

```bash
sudo apt-get install ansible-core python3-paramiko openssh-client htop
bash apps/desktop/tower-desktop/tests/check-prerequisites.sh transport
pnpm nx run-many -p tower-desktop -t test-ssh test-ansible test-packages-transport test-reboot-transport --parallel=1
```

## Disposable guests

For amd64 install qemu-system-x86, qemu-utils and genisoimage. Allow the
current user access to /dev/kvm. Reserve 4 GiB RAM and space for a 22 GiB
sparse overlay. Run the preflight with vm instead of transport. Follow the
[Linux matrix](linux-matrix.md) for verified images, SSH users, firmware,
and separate ARM emulation requirements. Guest targets need the VM wrapper
and its generated credentials. Never supply an inventory host.

## Python helper compatibility

Run `python3 apps/desktop/tower-desktop/tests/helper-compatibility.py` as
a normal user with ansible-playbook on PATH. The CI matrix uses Python 3.12
with ansible-core 2.19 and Python 3.14 with 2.20. Both exercise the same
non-root preview and status refusals directly and through local Ansible.
This checks the JSON response boundary without invoking privileged actions.
