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


def evidence(kind, unit):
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
