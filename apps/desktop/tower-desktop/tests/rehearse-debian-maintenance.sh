#!/usr/bin/env bash
set -euo pipefail
# Run through with-ubuntu-vm.sh using a disposable Debian guest.
ssh_args=(-F /dev/null -p "$ADMIN_TOWER_VM_SSH_PORT" -i "$ADMIN_TOWER_VM_KEY" -o BatchMode=yes -o StrictHostKeyChecking=yes -o "UserKnownHostsFile=$ADMIN_TOWER_VM_KNOWN_HOSTS" "$ADMIN_TOWER_VM_SSH_USER@127.0.0.1")
ssh "${ssh_args[@]}" 'sudo -n /usr/bin/python3 -' <<'PY'
import json, os, pathlib, shutil, subprocess, tempfile
root=pathlib.Path('/var/tmp/admin-tower-debian-fixture')
root.mkdir(mode=0o755)
for version in ('1.0','2.0'):
    build=root/('build-'+version)
    (build/'DEBIAN').mkdir(parents=True)
    (build/'DEBIAN/control').write_text('Package: admin-tower-rehearsal\nVersion: '+version+'\nArchitecture: all\nMaintainer: Admin-Tower Test <fixture@example.invalid>\nDescription: Disposable local verification package\n')
    subprocess.run(['/usr/bin/dpkg-deb','--build',str(build),str(root/('admin-tower-rehearsal_'+version+'_all.deb'))],check=True)
subprocess.run(['/usr/bin/dpkg','-i',str(root/'admin-tower-rehearsal_1.0_all.deb')],check=True)
package=root/'admin-tower-rehearsal_2.0_all.deb'
fields=subprocess.check_output(['/usr/bin/dpkg-deb','-f',str(package)],text=True)
checksum=subprocess.check_output(['/usr/bin/sha256sum',str(package)],text=True).split()[0]
(root/'Packages').write_text(fields.rstrip()+'\nFilename: ./'+package.name+'\nSize: '+str(package.stat().st_size)+'\nSHA256: '+checksum+'\n\n')
pathlib.Path('/etc/apt/sources.list.d/admin-tower-rehearsal.list').write_text('deb [trusted=yes] file:'+str(root)+' ./\n')
print('Prepared an isolated local package with installed 1.0 and available 2.0.')
PY
export ADMIN_TOWER_VM_APPLY=1
exec pnpm nx run tower-desktop:test-debian-maintenance --excludeTaskDependencies --output-style=static
