"""Maintain one explicitly reviewed key in a local account's authorized_keys."""
import fcntl
import json
import os
import pwd
import secrets
import shlex
import stat
import sys

MAX_BYTES = 256 * 1024
OPEN_DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW


def verify(info, uid, directory=False):
    expected_type = stat.S_ISDIR if directory else stat.S_ISREG
    if (not expected_type(info.st_mode) or info.st_uid != uid or info.st_mode & (0o022 if directory else 0o077)
            or (not directory and info.st_nlink != 1)):
        raise ValueError("An SSH path has unsafe ownership or permissions.")


def update(mode, username, uid, key):
    user = pwd.getpwnam(username)
    if user.pw_uid != uid or uid == 0:
        raise ValueError("Account identity changed or is protected.")
    if os.geteuid() == 0:
        os.initgroups(username, user.pw_gid)
        os.setgid(user.pw_gid)
        os.setuid(uid)
    if os.geteuid() != uid:
        raise ValueError("Cannot use the reviewed account's permissions.")
    home = os.open(user.pw_dir, OPEN_DIRECTORY)
    verify(os.fstat(home), uid, True)
    try:
        ssh = os.open(".ssh", OPEN_DIRECTORY, dir_fd=home)
    except FileNotFoundError:
        if mode != "add":
            return False
        os.mkdir(".ssh", 0o700, dir_fd=home)
        ssh = os.open(".ssh", OPEN_DIRECTORY, dir_fd=home)
    verify(os.fstat(ssh), uid, True)
    if mode == "inspect":
        return present(read(ssh), key)
    with os.fdopen(os.open(".admin-tower-keys.lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600, dir_fd=ssh), "rb") as lock:
        verify(os.fstat(lock.fileno()), uid)
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        lines = read(ssh)
        found = present(lines, key)
        if mode == "add" and not found:
            if lines and not lines[-1].endswith(b"\n"):
                lines[-1] += b"\n"
            lines.append(key + b"\n")
        elif mode == "remove" and found:
            lines = [line for line in lines if not matches(line, key)]
        else:
            return found
        if sum(map(len, lines)) > MAX_BYTES:
            raise ValueError("Authorized keys would exceed the size limit.")
        temporary = ".admin-tower-" + secrets.token_hex(12)
        try:
            with os.fdopen(os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=ssh), "wb") as output:
                output.writelines(lines)
                output.flush()
                os.fsync(output.fileno())
            os.replace(temporary, "authorized_keys", src_dir_fd=ssh, dst_dir_fd=ssh)
            os.fsync(ssh)
        finally:
            try:
                os.unlink(temporary, dir_fd=ssh)
            except FileNotFoundError:
                pass
        return present(read(ssh), key)


def read(ssh):
    try:
        descriptor = os.open("authorized_keys", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=ssh)
    except FileNotFoundError:
        return []
    with os.fdopen(descriptor, "rb") as content:
        verify(os.fstat(content.fileno()), os.geteuid())
        data = content.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError("Authorized keys exceed the size limit.")
    return data.splitlines(keepends=True)


def matches(line, key):
    algorithm, encoded = key.decode("ascii").split()
    try:
        fields = shlex.split(line.decode("utf-8", errors="replace"), comments=True)
    except ValueError:
        return False
    if fields[:2] == [algorithm, encoded]:
        return True
    return bool(fields and not fields[0].startswith(("ssh-", "ecdsa-", "sk-")) and
                fields[1:3] == [algorithm, encoded])


def present(lines, key):
    return any(matches(line, key) for line in lines)


if __name__ == "__main__":
    mode, username, uid, key = sys.argv[1:]
    if mode not in {"inspect", "add", "remove"}:
        raise ValueError("Invalid key operation.")
    print(json.dumps({"present": update(mode, username, int(uid), key.encode("ascii"))}))
