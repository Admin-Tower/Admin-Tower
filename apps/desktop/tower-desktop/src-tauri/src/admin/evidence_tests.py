
from unittest.mock import patch

def disk_probe(label, args):
    if args[0].endswith("lsblk"):
        return dict(available=True, text="sda disk\nsdb disk\nsdc disk\nsda1 part")
    assert args[1:4] == ["-j", "-H", "-A"]
    return dict(available=False, text={
        "/dev/sda": '{"smart_status":{"passed":false},"temperature":{"current":39},"serial_number":"private"}',
        "/dev/sdb": "Permission denied",
        "/dev/sdc": "{}",
    }[label])

with patch("os.access", return_value=True), patch("__main__.probe", disk_probe):
    rows = evidence("disk-health", "")
    assert len(rows) == 3 and "Failed" in rows[0]["text"] and "39" in rows[0]["text"]
    assert "private" not in str(rows) and "permission" in rows[1]["text"]
    assert not rows[2]["available"]
with patch("os.access", return_value=False):
    assert "smartctl" in disk_health()[0]["text"]


from types import SimpleNamespace
fake_apt = SimpleNamespace(init=lambda: None, SourceList=lambda: SimpleNamespace(
    read_main_list=lambda: True, list=[SimpleNamespace(uri="https://user:private@repo.example/secret?token=hidden", dist="noble")]))
with patch.dict(sys.modules, {"apt_pkg": fake_apt}), patch.object(Path, "stat", return_value=SimpleNamespace(st_mtime=1700000000)), \
        patch("__main__.probe", return_value=dict(available=True, text="GPG error: NO_PUBKEY secret")):
    rows = evidence("repositories", "")
    assert "repo.example · noble" in rows[0]["text"] and "2023-" in rows[1]["text"]
    assert "signature failure" in rows[2]["text"]
    assert all(value not in str(rows) for value in ("private", "secret", "hidden"))
with patch.dict(sys.modules, {"apt_pkg": fake_apt}), patch.object(Path, "stat", side_effect=FileNotFoundError), \
        patch("__main__.probe", return_value=dict(available=False, text="private")):
    assert not any(row["available"] for row in repositories()[1:])


with patch("__main__.probe", return_value=dict(available=True, text="NTPSynchronized=no\nNTP=yes")), patch("time.time", return_value=1234):
    row = evidence("clock", "")[0]
    assert "Synchronized · No" in row["text"] and row["remoteMillis"] == 1234000
with patch("__main__.probe", return_value=dict(available=False, text="private")):
    assert not clock()[0]["available"]



import ssl
with patch("socket.create_connection") as connect, patch("ssl.create_default_context") as context:
    tls = context.return_value.wrap_socket.return_value.__enter__.return_value
    tls.getpeercert.return_value = {"notAfter":"Jan  1 00:00:00 2030 GMT"}
    row = evidence("certificate", "https://service.example:8443/status")[0]
    assert row["available"] and "2030-01-01" in row["text"]
    connect.assert_called_once_with(("service.example", 8443), timeout=5)
    assert context.return_value.wrap_socket.call_args.kwargs["server_hostname"] == "service.example"
    error = ssl.SSLCertVerificationError()
    error.verify_code = 10
    context.return_value.wrap_socket.side_effect = error
    assert "Expired" in certificate("https://service.example")[0]["text"]


def workload_probe(label, args):
    assert "Env" not in str(args) and "logs" not in args
    if "ps" in args:
        return dict(available=True, text="a"*64 + "\nbbbbbbbbbbbb")
    assert "--format" in args
    return dict(available=True, text="a"*64 + " running 2 unhealthy\nbbbbbbbbbbbb private 3 token=hidden")
with patch("os.access", return_value=True), patch("__main__.probe", workload_probe):
    rows = evidence("workloads", "")
    assert len(rows) == 4 and "restarts 2" in rows[0]["text"] and "unhealthy" in rows[0]["text"]
    assert "hidden" not in str(rows) and "private" not in str(rows)
with patch("os.access", return_value=False):
    assert not workloads()[0]["available"]

