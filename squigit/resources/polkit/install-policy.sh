#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
  printf '%s\n' "Run this installer with sudo to register Squigit's authentication policies." >&2
  exit 1
fi

policy_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
install -o root -g root -m 0644 "$policy_dir/org.squigit.policy" /usr/share/polkit-1/actions/org.squigit.policy
install -o root -g root -m 0644 "$policy_dir/org.squigit.shortcuts.policy" /usr/share/polkit-1/actions/org.squigit.shortcuts.policy
install -d -m 0755 /usr/local/libexec
install -o root -g root -m 0755 "$policy_dir/squigit-shortcut-setup" /usr/local/libexec/.squigit-shortcut-setup.new
mv -f /usr/local/libexec/.squigit-shortcut-setup.new /usr/local/libexec/squigit-shortcut-setup
if command -v restorecon >/dev/null 2>&1; then
  restorecon /usr/local/libexec/squigit-shortcut-setup \
    /usr/share/polkit-1/actions/org.squigit.policy /usr/share/polkit-1/actions/org.squigit.shortcuts.policy
fi
