# Ubuntu kernel maintenance and recovery

Use **Package updates → Preview standalone kernel update** with one Ubuntu host selected. Review the exact kernel and dependency packages, available `/boot` space, and the expected running release after reboot. A reviewed install leaves the current boot running. Open **Review reboot** to authorize the restart separately. After reboot, verify the expected kernel, SSH access, and service health in the reboot result.

## Recover a failed boot

1. Open the host's provider console. Record the last working kernel and the reviewed target. Keep the existing kernel packages and pre-change checkpoint.
2. At the GRUB menu, open **Advanced options for Ubuntu** and choose the previous working kernel. If the machine is reachable and the boot menu is available, `grub-reboot` can select that entry for one boot. [GNU GRUB manual](https://www.gnu.org/software/grub/manual/grub/html_node/Simple-configuration.html)
3. After recovery, check `uname -r`, `systemctl is-system-running`, the SSH startup unit, and required services. Refresh the original reboot status in Admin-Tower. A fallback boot is recorded as a kernel mismatch against the original target.
4. If the previous kernel also fails, restore the reviewed checkpoint using the provider console. Verify SSH and health against the pre-change baseline before approving further maintenance.

## Disposable VM rehearsal

Use the verified Ubuntu image and the isolated QEMU wrapper. The rehearsal records the original release, creates a checkpoint, applies a reviewed kernel, checks the separate reboot, selects the earlier kernel through GRUB, and restores the checkpoint through QMP. [QEMU QMP reference](https://www.qemu.org/docs/master/interop/qemu-qmp-ref.html)

```bash
ADMIN_TOWER_VM_SNAPSHOT=1 ADMIN_TOWER_VM_UEFI=1 ADMIN_TOWER_EXPECT_DISTRO=ubuntu NX_DAEMON=false \
  bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh /path/to/verified-noble.qcow2 -- \
  bash apps/desktop/tower-desktop/tests/rehearse-kernel-fallback.sh
```

On the Ubuntu 24.04 LTS amd64 UEFI fixture, Admin-Tower installed and booted `6.8.0-155-generic`. The one-time GRUB fallback booted `6.8.0-147-generic`, and restoring the checkpoint returned the same earlier kernel with working SSH and systemd reporting `running`.
