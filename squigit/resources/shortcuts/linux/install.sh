#!/bin/sh
set -eu
if [ "$#" -eq 1 ] && [ "$1" = remove ]; then
    systemctl disable --now squigit-input.service || true
    rm -f /etc/systemd/system/squigit-input.service /usr/local/libexec/squigit-input
    systemctl daemon-reload
    exit 0
fi
[ "$#" -eq 2 ] || exit 1
[ -f "$1" ] && [ -f "$2" ] || exit 1
install -d -m 0755 /usr/local/libexec
install -m 0755 "$1" /usr/local/libexec/.squigit-input.new
chown root:root /usr/local/libexec/.squigit-input.new
mv -f /usr/local/libexec/.squigit-input.new /usr/local/libexec/squigit-input
install -m 0644 "$2" /etc/systemd/system/squigit-input.service
chown root:root /etc/systemd/system/squigit-input.service
if command -v restorecon >/dev/null 2>&1; then
    restorecon /usr/local/libexec/squigit-input /etc/systemd/system/squigit-input.service
fi
systemctl daemon-reload
systemctl enable squigit-input.service
systemctl restart squigit-input.service
