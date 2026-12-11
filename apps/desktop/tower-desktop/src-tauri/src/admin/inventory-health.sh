# Fixed read-only inventory probe. The collector does not source OS metadata.
export LC_ALL=C PATH=/usr/sbin:/usr/bin:/sbin:/bin SYSTEMD_COLORS=0
emit() {
  key=$1
  shift
  output=$(timeout -k 1s 2s "$@" 2>/dev/null | head -c 8193)
  # Checks emit a success marker only when their command succeeded.
  printf 'AT-health\t%s\t' "$key"
  printf '%s' "$output" | base64 -w0
  printf '\n'
}
emit system sh -c '
  cat /etc/os-release || exit 1
  printf "\nHostname: "; hostname
  printf "Kernel: "; uname -srmo
  awk "{print \$1}" /proc/uptime | sed "s/^/UptimeSeconds: /"
'
for mount in / /var /boot; do
  emit "$mount" sh -c '
    result=$(df --output=source,pcent,target -- "$1") || exit 1
    printf "ok\n%s" "$result"
  ' sh "$mount"
done
emit services sh -c '
  result=$(systemctl --failed --type=service --no-pager --no-legend --plain) || exit 1
  printf "ok\n%s" "$result"
'
if sed -n 's/^ID=//p' /etc/os-release | tr -d '\"' | grep -qx ubuntu; then
  emit kernel sh -c '
    running=$(uname -r) || exit 1
    printf "running %s\n" "$running"
    installed=$(dpkg-query -W -f="\${db:Status-Abbrev} \${binary:Package} \${Version}\n" "linux-image-*" 2>/dev/null |
      awk "\$1 == \"ii\" {print \$2, \$3}")
    if [ -n "$installed" ]; then
      printf "%s\n" "$installed" | sed "s/^/installed /"
      printf "%s\n" "$installed" | awk "{print \$1}" |
        xargs -r apt-cache policy 2>/dev/null |
        awk "/^linux-image-/ {name=\$1; sub(/:$/, \"\", name)} /Candidate:/ && \$2 != \"(none)\" {print \"candidate\", name, \$2}"
    fi
  '
  emit reboot sh -c '
    [ -d /run ] && [ -x /run ] || exit 1
    if [ -e /run/reboot-required ]; then printf "yes"; else printf "no"; fi
  '
fi
