"""Save or restore the private guest disk and VM state through QMP."""
import json
import os
import socket
import sys
import time


def snapshot(action):
    if action not in ('save', 'load'):
        raise ValueError(f'Unsupported snapshot action: {action}')
    job = f'rehearsal-{action}'
    with socket.socket(socket.AF_UNIX) as connection:
        connection.settimeout(120)
        connection.connect(os.environ['ADMIN_TOWER_VM_QMP'])
        with connection.makefile('rwb') as stream:
            if 'QMP' not in json.loads(stream.readline()):
                raise RuntimeError('Missing QEMU monitor greeting')

            def execute(name, **arguments):
                stream.write(json.dumps({'execute': name, 'arguments': arguments}).encode() + b'\n')
                stream.flush()
                while True:
                    reply = json.loads(stream.readline())
                    if 'error' in reply:
                        raise RuntimeError(reply['error'])
                    if 'return' in reply:
                        return reply['return']

            execute('qmp_capabilities')
            execute(f'snapshot-{action}', **{
                'job-id': job, 'tag': 'before-upgrade', 'vmstate': 'guest-disk',
                'devices': ['guest-disk'],
            })
            deadline = time.monotonic() + 120
            while time.monotonic() < deadline:
                status = next(entry for entry in execute('query-jobs') if entry['id'] == job)
                if status['status'] == 'concluded':
                    execute('job-dismiss', id=job)
                    if 'error' in status:
                        raise RuntimeError(status['error'])
                    return
                time.sleep(0.25)
            raise TimeoutError(f'Snapshot {action} did not finish')


if __name__ == '__main__':
    snapshot(sys.argv[1])
