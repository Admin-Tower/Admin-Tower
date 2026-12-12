"""Bounded Ubuntu and Debian release assessment. No package or release changes."""
import json
import os
import platform
from pathlib import Path
import re
import shutil
import subprocess
from urllib.parse import urlsplit


def command(*args, limit=5):
    return subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True,
                          text=True, timeout=limit, check=False)


def assess():
    issues = []
    release = platform.freedesktop_os_release()
    current = release.get("PRETTY_NAME", release.get("VERSION_ID", "Unknown"))
    report = {"current": current, "ubuntu": release.get("ID") == "ubuntu", "target": None,
              "machineId": None, "issues": issues}

    def issue(severity, message, next_step):
        issues.append({"severity": severity, "message": message, "nextStep": next_step})

    debian = release.get("ID") == "debian" and release.get("VERSION_ID") == "12"
    report["debian12"] = debian
    if not report["ubuntu"] and not debian:
        issue("blocked", "This release has no readiness profile.", "Choose Ubuntu Server or Debian 12.")
        return report

    report["checks"] = {}

    def probe(label, next_step, check):
        before = len(issues)
        try:
            check()
        except (OSError, ValueError, SystemError, ImportError, subprocess.SubprocessError):
            issue("unknown", f"Could not verify {label}.", next_step)

        findings = issues[before:]
        report["checks"][label] = ("blocked" if any(item["severity"] == "blocked" for item in findings)
                                   else "unknown" if findings else "passed")

    def privilege():
        if os.geteuid() != 0 and command("/usr/bin/sudo", "-n", "--", "/usr/bin/true").returncode:
            issue("blocked", "Non-interactive privilege escalation failed.",
                  "Verify the maintenance identity and its approved sudo policy.")

    def disk():
        seen = set()
        for path, minimum_mib in (("/", 8192), ("/var", 4096), ("/boot", 512)):
            device = Path(path).stat().st_dev
            if device in seen:
                continue
            seen.add(device)
            free = shutil.disk_usage(path).free // (1024 * 1024)
            if free < minimum_mib:
                issue("blocked", f"{path} has {free} MiB free. This assessment requires {minimum_mib} MiB.",
                      "Free disk space and check readiness again.")

    def packages():
        audit = command("/usr/bin/dpkg", "--audit")
        if audit.returncode:
            raise OSError("dpkg audit failed")
        if audit.stdout.strip():
            issue("blocked", "dpkg reports incomplete package configuration.",
                  "Review dpkg --audit and repair the package database.")
        holds = command("/usr/bin/apt-mark", "showhold", limit=20)
        if holds.returncode:
            raise OSError("apt-mark failed")
        held = holds.stdout.split()
        if held:
            issue("blocked", f"{len(held)} held packages: " + ", ".join(held[:8]),
                  "Review the package holds before planning an upgrade.")
        simulation = command("/usr/bin/apt-get", "-s", "dist-upgrade", limit=20)
        if simulation.returncode:
            issue("blocked", "APT could not simulate an upgrade on the current release.",
                  "Inspect the APT resolver and repair any broken dependencies.")
        elif any(line.startswith(("Inst ", "Remv ")) for line in simulation.stdout.splitlines()):
            issue("blocked", "Cached APT indexes show pending package changes.",
                  "Refresh APT indexes and finish current-release maintenance first.")

    def repositories():
        import apt_pkg
        apt_pkg.init()
        sources = apt_pkg.SourceList()
        if not sources.read_main_list() or not sources.list:
            raise OSError("APT source list unavailable")
        review = set()
        for source in sources.list:
            uri = urlsplit(source.uri)
            host = (uri.hostname or "").lower()
            official = uri.scheme in ("http", "https") and (
                host in {"archive.ubuntu.com", "security.ubuntu.com", "ports.ubuntu.com", "old-releases.ubuntu.com"}
                or host.endswith(".archive.ubuntu.com"))
            if debian:
                official = (uri.scheme == "https" and host in {"deb.debian.org", "security.debian.org"}
                            and source.dist in {"bookworm", "bookworm-updates", "bookworm-security"}
                            and uri.path.rstrip("/") in {"/debian", "/debian-security"})
            if not official:
                label = host or (uri.scheme + " repository")
                if debian and re.fullmatch(r"[a-z0-9.-]{1,60}", source.dist):
                    label += " (" + source.dist + ")"
                review.add(label)
        if review:
            issue("blocked", "APT sources need review: " + ", ".join(sorted(review)[:8]),
                  "Confirm compatibility of third-party sources and custom mirrors for the target release.")

    def reboot():
        if not os.access("/run", os.X_OK):
            raise OSError("Cannot check runtime markers")
        if Path("/run/reboot-required").exists():
            issue("blocked", "The host reports a pending reboot.", "Complete a reviewed reboot first.")

    def target():
        result = command("/usr/bin/do-release-upgrade", "-c", limit=35)
        match = re.search(r"^New release '([0-9][0-9. ]*(?:LTS)?)' available\.$", result.stdout, re.M)
        if result.returncode == 0 and match:
            report["target"] = match.group(1).strip()
        elif "Prompt " in result.stdout and "never" in result.stdout:
            issue("blocked", "Release upgrades are disabled by the host upgrade policy.",
                  "Review the Prompt setting in /etc/update-manager/release-upgrades.")
        elif "Release upgrade not possible right now" in result.stdout:
            issue("blocked", "Ubuntu has temporarily blocked this upgrade path.",
                  "Review Ubuntu's upgrade guidance and check again later.")
        else:
            issue("unknown", "Ubuntu did not confirm an upgrade target.",
                  "Check release policy and access to Ubuntu release metadata, then run do-release-upgrade -c.")

    def identity():
        value = Path("/etc/machine-id").read_text().strip()
        if not re.fullmatch(r"[a-fA-F0-9]{32}", value):
            raise ValueError("Invalid system identity")
        report["machineId"] = value

    def ssh_startup():
        for unit in ("ssh.socket", "ssh.service"):
            result = command("/usr/bin/systemctl", "show", unit,
                             "--property=UnitFileState,ActiveState,NeedDaemonReload")
            fields = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
            if not result.returncode and fields == {
                "UnitFileState": "enabled", "ActiveState": "active", "NeedDaemonReload": "no",
            }:
                report["sshStartup"] = unit
                return
        issue("blocked", "SSH startup at boot could not be confirmed.",
              "Verify that ssh.socket or ssh.service is enabled and active, then check readiness again.")

    probe("system identity", "Verify this installation and check readiness again.", identity)
    probe("privilege", "Verify root or non-interactive sudo availability.", privilege)
    probe("SSH startup", "Check the SSH service and socket on this host.", ssh_startup)
    probe("free space", "Check the root, /var and /boot filesystems.", disk)
    probe("package state", "Check dpkg and APT access on the host.", packages)
    probe("APT repositories", "Inspect enabled APT sources and confirm python3-apt is available.", repositories)
    probe("pending reboot", "Check the reboot marker on the host.", reboot)
    if debian:
        report["target"] = "Debian 13 (trixie)"
        report["checks"]["upgrade target"] = "review-only"
        issue("blocked", "Debian 12 to 13 is assessment only.",
              "Resolve any reported blockers. Release execution is unavailable in Admin-Tower.")
    else:
        probe("upgrade target", "Check the Ubuntu release upgrader and metadata connectivity.", target)
    return report


if __name__ == "__main__":
    os.environ.update(LC_ALL="C", LANG="C", LANGUAGE="C")
    print(json.dumps(assess()))
