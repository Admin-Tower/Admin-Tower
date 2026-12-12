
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

