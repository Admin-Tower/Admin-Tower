"""Local, bounded TCP reachability scan. Invoked through Ansible, never over SSH."""
import ipaddress
import json
import socket
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

COMMON = {21, 22, 25, 53, 80, 110, 111, 135, 139, 143, 389, 443, 445, 465,
          587, 636, 993, 995, 1433, 2375, 2376, 3000, 3306, 3389, 5432,
          5900, 6379, 6443, 8000, 8080, 8443, 9000, 9090, 9200, 27017}


def arguments(address, mode, ssh_port):
    ip = ipaddress.ip_address(address)
    if mode not in ("common", "full") or not 1 <= ssh_port <= 65535:
        raise ValueError("Invalid scan scope or SSH port")
    ports = sorted(COMMON | {ssh_port})
    selection = "1-65535" if mode == "full" else ",".join(map(str, ports))
    return (["/usr/bin/nmap", "--unprivileged", "-sT", "-Pn", "-n", "--reason",
             "--max-retries", "1", "--max-parallelism", "64", "--max-rate", "150" if mode == "full" else "1000",
             "--initial-rtt-timeout", "500ms", "--max-rtt-timeout", "1500ms",
             "--host-timeout", "600s" if mode == "full" else "20s", "-oX", "-",
             "-p", selection] + (["-6"] if ip.version == 6 else []) + [str(ip)],
            65535 if mode == "full" else len(ports), selection)


def port_numbers(value):
    ports = set()
    for part in value.split(','):
        if not part:
            continue
        bounds = part.split('-')
        first, last = int(bounds[0]), int(bounds[-1])
        if len(bounds) > 2 or not 1 <= first <= last <= 65535:
            raise ValueError("Invalid port range")
        ports.update(range(first, last + 1))
    return ports


def port_ranges(ports):
    result = []
    for number in sorted(ports):
        if result and number == result[-1][1] + 1:
            result[-1][1] = number
        else:
            result.append([number, number])
    return [str(first) if first == last else f"{first}–{last}" for first, last in result]


def parse_xml(data, address, expected):
    root = ET.fromstring(data)
    finished = root.find("runstats/finished")
    hosts = root.findall("host")
    if finished is None or finished.get("exit") != "success" or len(hosts) != 1:
        raise ValueError("Nmap did not return a complete scan")
    host = hosts[0]
    if host.get("timedout") == "true" or not any(
            a.get("addr") == address for a in host.findall("address")):
        raise ValueError("Scan timed out or returned a different target")
    counts = {}
    opened = []
    filtered = set()
    seen = set()
    for item in host.findall("ports/port"):
        port = int(item.get("portid", "0"))
        state = item.find("state")
        if item.get("protocol") != "tcp" or not 1 <= port <= 65535 or port in seen or state is None:
            raise ValueError("Invalid port scan result")
        seen.add(port)
        status = state.get("state", "unknown")
        counts[status] = counts.get(status, 0) + 1
        if status == "filtered":
            filtered.add(port)
        if status == "open":
            service = item.find("service")
            opened.append({"port": port, "service": service.get("name", "") if service is not None else ""})
    scaninfo = root.find("scaninfo[@protocol='tcp']")
    scanned = port_numbers(scaninfo.get("services", "")) if scaninfo is not None else set()
    remaining = scanned - seen
    for item in host.findall("ports/extraports"):
        status, count = item.get("state", "unknown"), int(item.get("count", "-1"))
        if count < 0:
            raise ValueError("Invalid port counts")
        counts[status] = counts.get(status, 0) + count
        if status == "filtered":
            grouped = set()
            for reason in item.findall("extrareasons"):
                grouped.update(port_numbers(reason.get("ports", "")))
            if len(grouped) != count:
                if len(remaining) == count:
                    grouped = remaining
                else:
                    raise ValueError("Filtered port numbers could not be determined; scan again")
            if grouped & seen or not grouped <= scanned:
                raise ValueError("Invalid filtered port result")
            filtered.update(grouped)
    if sum(counts.values()) != expected:
        raise ValueError("Incomplete scan; previous results retained")
    opened.sort(key=lambda p: p["port"])
    return {"filteredPorts": port_ranges(filtered), "ports": opened[:256], "counts": counts, "total": expected,
            "truncated": len(opened) > 256}


def scan(target, mode, ssh_port):
    # Pin one resolved address: never pass hostnames, ranges or options to Nmap.
    resolved = socket.getaddrinfo(target, None, type=socket.SOCK_STREAM)
    if not resolved:
        raise ValueError("The host address could not be resolved")
    family, _, _, _, endpoint = resolved[0]
    address = str(ipaddress.ip_address(endpoint[0]))
    argv, expected, selection = arguments(address, mode, ssh_port)
    source = "Unavailable"
    with socket.socket(family, socket.SOCK_DGRAM) as route:
        try:
            route.connect((address, 9))
            source = route.getsockname()[0]
        except OSError:
            pass
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        try:
            process = subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=output, stderr=errors,
                                     timeout=620 if mode == "full" else 30, check=False)
        except FileNotFoundError as exc:
            raise ValueError("Install nmap on the Admin-Tower machine (/usr/bin/nmap)") from exc
        if output.tell() > 8 * 1024 * 1024:
            raise ValueError("Nmap output exceeded its limit")
        if process.returncode:
            errors.seek(0)
            raise ValueError("Nmap failed: " + errors.read(2000).decode(errors="replace"))
        output.seek(0)
        result = parse_xml(output.read(), address, expected)
    result.update({"address": address, "origin": socket.gethostname(), "sourceAddress": source,
                   "scope": mode, "selection": selection, "scannedAt": int(time.time() * 1000)})
    return result


if __name__ == "__main__":
    try:
        print(json.dumps(scan(sys.argv[1], sys.argv[2], int(sys.argv[3]))))
    except (OSError, ValueError, ET.ParseError, subprocess.TimeoutExpired) as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
