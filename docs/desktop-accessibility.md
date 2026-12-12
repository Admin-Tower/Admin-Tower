# Installed desktop accessibility

## Orca session

The Ubuntu 26.04 amd64 session used Orca 50.3, AT-SPI, Xvfb and WebKitGTK
2.52.6 with Admin-Tower 0.1.0 installed by dpkg. The local installer SHA256
was `abe8620d1f509c1ba3a18970081d055ce65b3403c2e6f609dddc6fc18154a810`.
This identifies the tested build only.

| Screen | Focus and observed Orca speech |
| --- | --- |
| Empty inventory | Add host |
| Inventory with one saved fixture | Select Orca fixture |
| Reboot approval | The checkbox announced that hosts temporarily go offline |
| Unconfirmed release | Verify restored host |
| Recovery confirmation | Verify and close upgrade |
| Recovery dismissal | Cancel recovery review |

All six checks passed. The driver focused each control in installed WebKit
and matched new Orca speech output after focus, with keyboard navigation
as a fallback. The check used synthetic local journals, an isolated profile
and disabled networking. No reboot, recovery or upgrade was submitted.
This measures generated speech. It does not evaluate speaker playback,
human comprehension or a complete keyboard-only workflow.

## Reproduce

Build the installer as in the validation workflow. From the repository root,
prepare the disposable controller and run the test with no network. Use a
fresh container each time. Orca debug files can contain spoken content.
Use fixture data exclusively and discard the container after each session.

```bash
docker build -t admin-tower-orca:local - <<'DOCKER'
FROM ubuntu:26.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    orca speech-dispatcher speech-dispatcher-espeak-ng at-spi2-core dbus-x11 \
    xvfb xauth webkitgtk-webdriver python3 xdotool ansible-core openssh-client \
    libwebkit2gtk-4.1-0 libayatana-appindicator3-1 libglib2.0-bin \
    gsettings-desktop-schemas dconf-gsettings-backend && useradd --create-home pilot
DOCKER
desktop="$PWD/apps/desktop/tower-desktop"
package="$desktop/src-tauri/target/release/bundle/deb/Admin-Tower_0.1.0_amd64.deb"
sha256sum "$package"
docker run --rm --network none --shm-size=256m \
  -v "$package:/tmp/admin-tower.deb:ro" \
  -v "$desktop/tests/installed-accessibility.py:/tmp/installed-accessibility.py:ro" \
  -v "$desktop/tests/installed-accessibility.sh:/tmp/run.sh:ro" \
  admin-tower-orca:local bash /tmp/run.sh
```
