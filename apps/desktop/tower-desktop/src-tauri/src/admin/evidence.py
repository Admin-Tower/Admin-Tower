"""Bounded read-only evidence for reviewed administration."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def probe(label, argv):
    with tempfile.TemporaryFile() as output:
        try:
            status = subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=output,
                                    stderr=subprocess.STDOUT, timeout=5).returncode
        except (OSError, subprocess.TimeoutExpired):
            return {"label": label, "available": False, "text": "Command unavailable or timed out."}
        output.seek(0)
        content = output.read(16001)
    text = content[:16000].decode(errors="replace").strip()
    if len(content) > 16000:
        text += "\nOutput truncated."
    return {"label": label, "available": status == 0, "text": text}


def disk_health():
    import re
    from time import monotonic
    deadline = monotonic() + 16
    command = next((p for p in ("/usr/sbin/smartctl", "/usr/bin/smartctl") if os.access(p, os.X_OK)), None)
    if not command:
        return [dict(label="Disk health", available=False, text="smartctl is unavailable. Check smartmontools on this host.")]
    listing = probe("Block devices", ["/usr/bin/lsblk", "--nodeps", "--noheadings", "--raw", "--output", "NAME,TYPE"])
    devices = [line.split()[0] for line in listing["text"].splitlines()
               if re.fullmatch(r"[a-zA-Z0-9._-]+ +disk", line)]
    if not listing["available"] or not devices:
        return [dict(label="Disk health", available=False, text="No readable disk devices reported by lsblk.")]
    rows = []
    for device in devices[:16]:
        if monotonic() > deadline:
            break
        label = "/dev/" + device
        result = probe(label, [command, "-j", "-H", "-A", label])
        try:
            data = json.loads(result["text"])
            values = []
            passed = (data.get("smart_status") or {}).get("passed")
            if isinstance(passed, bool):
                values.append("SMART health · " + ("Passed" if passed else "Failed"))
            for group, field, title in [
                ("temperature", "current", "Temperature °C"),
                ("power_on_time", "hours", "Power-on hours"),
                ("nvme_smart_health_information_log", "percentage_used", "Endurance used %"),
                ("nvme_smart_health_information_log", "media_errors", "Media errors"),
            ]:
                value = (data.get(group) or {}).get(field)
                if type(value) is int:
                    values.append(f"{title} · {value}")
        except (ValueError, AttributeError):
            values = []
        reason = "Device unavailable or SMART unsupported. Check device access and smartctl support."
        if "permission denied" in result["text"].lower() or "operation not permitted" in result["text"].lower():
            reason = "The SSH account lacks permission to read this device."
        rows.append(dict(label=label, available=bool(values), text="\n".join(values) or reason))
    if len(rows) < len(devices):
        rows.append(dict(label="Partial results", available=False, text="Reached the device or time limit."))
    return rows


def repositories():
    from datetime import datetime, timezone
    from urllib.parse import urlsplit
    import re
    try:
        import apt_pkg
        apt_pkg.init()
        sources = apt_pkg.SourceList()
        sources.read_main_list()
    except (ImportError, OSError, SystemError, ValueError):
        return [dict(label="APT sources", available=False,
                     text="Cannot load APT configuration. Check python3-apt, source syntax and file access.")]
    names = set()
    for entry in sources.list:
        try:
            url = urlsplit(entry.uri)
            host = url.hostname or ""
            if url.scheme == "file":
                host = "Local repository"
            elif not re.fullmatch(r"[a-zA-Z0-9.:-]+", host):
                host = "Other repository"
            suite = entry.dist if re.fullmatch(r"[a-zA-Z0-9._+-]{1,80}", entry.dist) else "custom suite"
            names.add(f"{host} · {suite}")
        except ValueError:
            names.add("Invalid source address")
    rows = [dict(label="Enabled APT sources", available=bool(names),
                 text="\n".join(sorted(names)[:100]) or "No enabled sources reported.")]
    try:
        stamp = Path("/var/lib/apt/periodic/update-success-stamp").stat().st_mtime
        when = datetime.fromtimestamp(stamp, timezone.utc).isoformat()
    except (OSError, ValueError, OverflowError):
        when = None
    rows.append(dict(label="Last successful refresh · APT success stamp", available=bool(when),
                     text=when or "No readable success stamp. Last successful refresh is unknown."))
    journal = probe("APT journal", ["/usr/bin/journalctl", "--no-pager", "--unit=apt-daily.service",
                     "--unit=apt-daily-upgrade.service", "--since=7 days ago", "--lines=100", "--output=cat"])
    log = journal["text"].lower()
    categories = [title for title, patterns in [
        ("Signing key or signature failure", ("no_pubkey", "signature", "not signed", "gpg error")),
        ("Name resolution failure", ("could not resolve", "temporary failure resolving")),
        ("TLS verification failure", ("certificate verification failed", "tls handshake")),
        ("Metadata expired or inconsistent", ("hash sum mismatch", "release file expired")),
        ("Repository fetch failure", ("failed to fetch", "failed to download", "failed to update")),
    ] if any(pattern in log for pattern in patterns)]
    readable = journal["available"] and not any(word in log for word in
        ("permission denied", "not seeing messages", "no journal files"))
    rows.append(dict(label="APT service failures · up to 100 recent lines over seven days", available=readable,
                     text=("\n".join(categories) or "No recognized failures in the available entries.")
                     if readable else "APT journal unavailable or access restricted."))
    return rows


def clock():
    import time
    sync = probe("Synchronization", ["/usr/bin/timedatectl", "show",
                 "--property=NTPSynchronized", "--property=NTP", "--no-pager"])
    fields = dict(line.split("=", 1) for line in sync["text"].splitlines() if "=" in line)
    state = {"yes": "Yes", "no": "No"}
    synced = state.get(fields.get("NTPSynchronized")) if sync["available"] else None
    enabled = state.get(fields.get("NTP")) if sync["available"] else None
    return [dict(label="Clock synchronization", available=bool(synced),
                 text=f"Synchronized · {synced or 'Unknown'}\nNetwork time enabled · {enabled or 'Unknown'}",
                 remoteMillis=int(time.time() * 1000))]


def certificate(target):
    import socket
    import ssl
    from datetime import datetime, timezone
    from urllib.parse import urlsplit
    label = "TLS certificate · host trust store"
    try:
        url = urlsplit(target)
        if url.scheme != "https" or not url.hostname or url.username or url.password:
            raise ValueError()
        context = ssl.create_default_context()
        with socket.create_connection((url.hostname, url.port or 443), timeout=5) as conn:
            with context.wrap_socket(conn, server_hostname=url.hostname) as tls:
                expiry = ssl.cert_time_to_seconds(tls.getpeercert()["notAfter"])
        expires = datetime.fromtimestamp(expiry, timezone.utc).isoformat()
        return [dict(label=label, available=True, text=f"Verified · expires {expires}")]
    except ssl.SSLCertVerificationError as error:
        reason = "Expired" if error.verify_code == 10 else "Hostname or chain verification failed"
        return [dict(label=label, available=False, text=reason + " · no verified expiry available.")]
    except (OSError, ValueError, KeyError, OverflowError):
        return [dict(label=label, available=False, text="Could not verify the configured HTTPS service.")]


def workloads():
    import re
    rows = []
    for runtime in ("docker", "podman"):
        binary = "/usr/bin/" + runtime
        if not os.access(binary, os.X_OK):
            continue
        command = [binary]
        if runtime == "docker":
            command += ["--host=unix:///var/run/docker.sock"]
        else:
            command += ["--remote=false"]
        result = probe(runtime, command + ["ps", "--all", "--quiet", "--no-trunc"])
        if not result["available"]:
            rows.append(dict(label=runtime, available=False,
                             text="Cannot list local containers. Check runtime availability and account access."))
            continue
        ids = result["text"].splitlines()
        if not ids:
            rows.append(dict(label=runtime, available=True, text="No containers reported."))
            continue
        truncated = ids[-1] == "Output truncated."
        if truncated:
            ids = ids[:40]
        if not all(re.fullmatch(r"[a-f0-9]{12,64}", item) for item in ids):
            rows.append(dict(label=runtime, available=False, text="Unexpected or truncated container list."))
            continue
        # Select only state fields in the runtime. Never request environment, labels or logs.
        # Assemble Go delimiters on the host so the Ansible argument contains no Jinja expressions.
        def field(name):
            return "{" * 2 + name + "}" * 2
        template = " ".join([field(".Id" if runtime == "docker" else ".ID"),
                             field(".State.Status"), field(".RestartCount"),
                             field("if .State.Health") + field(".State.Health.Status") +
                             field("else") + "none" + field("end")])
        result = probe(runtime, command + ["inspect", "--type=container", "--format", template] + ids[:40])
        observed = set()
        for line in result["text"].splitlines():
            fields = line.split()
            if len(fields) != 4:
                continue
            identifier, state, restarts, health = fields
            if (identifier not in ids[:40] or identifier in observed or
                    state not in {"created", "initialized", "running", "paused", "restarting", "removing", "exited", "dead", "stopped", "configured"} or
                    not re.fullmatch(r"[0-9]{1,10}", restarts) or
                    health not in {"none", "starting", "healthy", "unhealthy"}):
                continue
            observed.add(identifier)
            rows.append(dict(label=f"{runtime} · {identifier[:12]}", available=True,
                             text=f"{state} · restarts {restarts} · health {health}"))
        if truncated or len(observed) != len(ids):
            rows.append(dict(label=runtime + " · partial results", available=False,
                             text=f"{len(observed)} containers reported. Check runtime support or access. Limit 40."))
    return rows or [dict(label="Workloads", available=False, text="Docker and Podman clients unavailable.")]


def evidence(kind, unit):
    if kind == 'workloads':
        return workloads()
    if kind == 'certificate':
        return certificate(unit)
    if kind == 'clock':
        return clock()
    if kind == 'repositories':
        return repositories()
    if kind == 'disk-health':
        return disk_health()
    if kind == "sudo":
        return [probe("Effective sudo policy", ["/usr/bin/sudo", "-n", "-l"])]
    if kind == "failure":
        status = probe("Failure status", ["/usr/bin/systemctl", "show", "--no-pager",
                       "--property=LoadState,Result,ExecMainCode,ExecMainStatus,NRestarts,StateChangeTimestamp",
                       "--", unit])
        values = dict(line.split("=", 1) for line in status["text"].splitlines() if "=" in line)
        if status["available"] and values.get("LoadState") == "loaded":
            fields = [("Result", "Result"), ("Main process code", "ExecMainCode"),
                      ("Exit status or signal", "ExecMainStatus"), ("Restarts", "NRestarts"),
                      ("Last transition", "StateChangeTimestamp")]
            status["text"] = "\n".join(f"{label}: {values.get(key) or 'Unavailable'}" for label, key in fields)
        else:
            status.update(available=False, text="Unit state unavailable. Check the unit name and access.")
        journal = probe("Warnings and errors · last 24 hours · up to 40 entries",
                        ["/usr/bin/journalctl", "--no-pager", "--unit=" + unit,
                         "--since=24 hours ago", "--priority=warning", "--lines=40",
                         "--output=short-iso"])
        if any(marker in journal["text"].lower() for marker in
               ("permission denied", "not seeing messages", "no journal files")):
            journal.update(available=False, text="Journal access is limited for the SSH account.")
        return [status, journal]
    if kind == "service":
        settings = probe("Effective settings and sources", ["/usr/bin/systemctl", "show", "--no-pager",
                     "--property=LoadState,ActiveState,SubState,UnitFileState,FragmentPath,DropInPaths,Type,Restart,TimeoutStartUSec,User,Group", "--", unit])
        if not settings["available"] or "LoadState=loaded" not in settings["text"].splitlines():
            return [dict(settings, available=False)]
        return [settings,
                probe("Direct dependencies", ["/usr/bin/systemctl", "show", "--no-pager",
                     "--property=Requires,Wants,BindsTo,PartOf,After,Before", "--", unit]),
                probe("Direct dependents", ["/usr/bin/systemctl", "show", "--no-pager",
                     "--property=RequiredBy,WantedBy,BoundBy,ConsistsOf", "--", unit])]
    if kind == "storage":
        return [probe("Runtime mounts", ["/usr/bin/findmnt", "--kernel", "--list", "--output", "TARGET,SOURCE,FSTYPE"]),
                probe("Persistent mount definitions", ["/usr/bin/findmnt", "--fstab", "--output", "TARGET,SOURCE,FSTYPE"]),
                probe("Failed mount units", ["/usr/bin/systemctl", "--failed", "--type=mount", "--no-pager", "--plain"]),
                probe("Filesystem checks and mount warnings", ["/usr/bin/journalctl", "--boot", "--priority=warning", "--lines=60", "--no-pager", "--unit=*.mount", "--unit=systemd-fsck*"])]
    if kind == "kernel-preview":
        if not any(line.strip().replace('"', '') == 'ID=ubuntu' for line in Path('/etc/os-release').read_text().splitlines()):
            return [{"label": "Kernel review", "available": False, "text": "Standalone kernel review requires Ubuntu."}]
        return [
            {"label": "Boot space and reboot status", "available": True,
             "text": f"Running {os.uname().release}\n/boot free: {shutil.disk_usage('/boot').free // (1024 * 1024)} MiB\n"
             + ("A reboot is already pending." if Path("/run/reboot-required").exists() else "The host has no reboot marker.")
             + "\nA newly installed kernel requires a separate reboot to activate."},
            probe("Ubuntu kernel candidates in the local APT index",
                  ["/usr/bin/apt", "list", "--upgradable", "linux-image-*", "linux-headers-*", "linux-modules-*"]),
        ]
    raise ValueError("Invalid inspection request")


if __name__ == "__main__":
    print(json.dumps(evidence(*sys.argv[1:])))
