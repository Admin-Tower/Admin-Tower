"""Run real maintenance helpers without privileges through local Ansible."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

if os.geteuid() == 0:
    raise SystemExit('Run the refusal fixtures as an unprivileged user')
src = Path(__file__).resolve().parents[1] / 'src-tauri' / 'src'
with tempfile.TemporaryDirectory() as work:
    env = dict(os.environ, ANSIBLE_HOME=work, ANSIBLE_CONFIG=work + '/ansible.cfg',
               ANSIBLE_NOCOLOR='1', ANSIBLE_LOCAL_TEMP=work + '/local')
    (Path(work) / 'ansible.cfg').write_text('[defaults]\n')
    for helper, action, state in [
        ('ubuntu_packages', 'preview', 'failed'),
        ('ubuntu_packages', 'status', 'unknown'),
        ('ubuntu_reboot', 'preview', 'failed'),
        ('ubuntu_reboot', 'status', 'failed'),
    ]:
        program = src / (helper + '.py')
        args = [sys.executable, str(program), action, '10000000-0000-4000-8000-000000000001']
        result = subprocess.run(args, text=True, capture_output=True, timeout=15)
        expected = {'state': state, 'message': 'Root or passwordless sudo is required.'}
        if result.returncode != 1 or json.loads(result.stdout) != expected:
            raise RuntimeError(f'{helper} {action} direct response changed')
        play = [{'hosts': 'localhost', 'connection': 'local', 'gather_facts': False,
                 'become': False, 'vars': {'ansible_remote_tmp': work + '/remote', 'ansible_python_interpreter': sys.executable},
                 'tasks': [{'ansible.builtin.command': {'argv': args}, 'register': 'result',
                            'failed_when': False, 'changed_when': False},
                           {'ansible.builtin.assert': {'that': [
                               'result.rc == 1', '(result.stdout | from_json) == expected']},
                            'vars': {'expected': expected}}]}]
        fixture = Path(work) / 'fixture.json'
        fixture.write_text(json.dumps(play))
        subprocess.run(['ansible-playbook', '-i', 'localhost,', str(fixture)],
                       cwd=work, env=env, check=True, timeout=45)
