#!/usr/bin/env bash
# Run only inside an isolated disposable Ubuntu container with an empty pilot home.
set -euo pipefail
test -e /.dockerenv
dpkg -i /tmp/admin-tower.deb
install -d -m700 -o pilot /home/pilot/runtime
runuser -u pilot -- env CHECK_ZOOM="${CHECK_ZOOM:-0}" HOME=/home/pilot XDG_DATA_HOME=/home/pilot/data \
  XDG_CONFIG_HOME=/home/pilot/config XDG_CACHE_HOME=/home/pilot/cache XDG_RUNTIME_DIR=/home/pilot/runtime \
  GDK_BACKEND=x11 TAURI_WEBVIEW_AUTOMATION=true GTK_MODULES=gail:atk-bridge \
  dbus-run-session -- xvfb-run -a bash -euc '
    cd "$HOME"
    gsettings set org.gnome.desktop.interface toolkit-accessibility true
    export LANG=C.UTF-8
    if [[ $CHECK_ZOOM == 1 ]]; then
      exec python3 /tmp/installed-accessibility.py
    fi
    orca --debug-file=/tmp/orca-debug >/tmp/orca-log 2>&1 &
    pid=$!
    sleep 5
    trap "kill $pid || true" EXIT
    python3 /tmp/installed-accessibility.py || {
      tail -n 8 /tmp/orca-log
      tail -n 10 /tmp/orca-debug | cut -c1-200
      grep "SPEECH OUTPUT:" /tmp/orca-debug | tail -n 15
      exit 1
    }
  '
