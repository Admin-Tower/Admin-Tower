"""Read directory allocation without crossing the selected mount boundary."""
import heapq
import json
import os
from pathlib import Path
import stat
import sys
import time


def scan(mount):
    root = Path(mount)
    def unescape_mount(value):
        return value.replace(r'\040', ' ').replace(r'\011', '\t').replace(r'\012', '\n').replace(r'\134', '\\')

    mounts = {unescape_mount(line.split()[4]) for line in Path('/proc/self/mountinfo').read_text().splitlines()}
    if not root.is_absolute() or root.resolve() != root or str(root) not in mounts:
        raise ValueError('Select an existing mount point.')
    device = root.stat().st_dev
    deadline = time.monotonic() + 8
    seen = set()
    largest = []
    skipped = 0
    visited = 0
    complete = True
    with os.scandir(root) as children:
        for child in children:
            stack = [child.path]
            allocated = 0
            while stack:
                if time.monotonic() >= deadline or visited >= 250_000:
                    complete = False
                    break
                path = stack.pop()
                visited += 1
                try:
                    info = os.lstat(path)
                    if info.st_dev != device or path in mounts or stat.S_ISLNK(info.st_mode):
                        continue
                    if info.st_nlink > 1 and not stat.S_ISDIR(info.st_mode):
                        if info.st_ino in seen:
                            continue
                        seen.add(info.st_ino)
                    allocated += info.st_blocks * 512
                    if stat.S_ISDIR(info.st_mode):
                        directory = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
                        try:
                            opened = os.fstat(directory)
                            if (opened.st_dev, opened.st_ino) != (device, info.st_ino):
                                continue
                            with os.scandir(directory) as entries:
                                for entry in entries:
                                    if time.monotonic() >= deadline or len(stack) >= 250_000:
                                        complete = False
                                        break
                                    stack.append(os.path.join(path, entry.name))
                        finally:
                            os.close(directory)
                except OSError:
                    skipped += 1
            if allocated:
                heapq.heappush(largest, (allocated, child.name))
                if len(largest) > 40:
                    heapq.heappop(largest)
            if not complete:
                break
    return {'entries': [{'name': name, 'bytes': size} for size, name in sorted(largest, reverse=True)],
            'partial': not complete or skipped > 0, 'skipped': skipped}


if __name__ == '__main__':
    try:
        print(json.dumps(scan(sys.argv[1])))
    except (OSError, ValueError) as error:
        sys.exit(str(error))
