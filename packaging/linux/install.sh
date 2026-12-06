#!/bin/sh
# Installs rlabels from an unpacked release tarball: the binary and the udev rule for
# USB access to the printer. Run from the tarball's folder:
#
#   sudo ./install.sh              # binary to /usr/local/bin
#   sudo PREFIX=/opt/rlabels ./install.sh
#   sudo ./install.sh --uninstall
set -eu

PREFIX="${PREFIX:-/usr/local}"
RULES_DIR="${RULES_DIR:-/etc/udev/rules.d}"
RULE="60-rlabels-ptouch.rules"
HERE="$(cd "$(dirname "$0")" && pwd)"

if [ "$(id -u)" -ne 0 ]; then
    echo "run as root (sudo $0 $*)" >&2
    exit 1
fi

reload_udev() {
    if command -v udevadm >/dev/null 2>&1; then
        udevadm control --reload-rules
        udevadm trigger --subsystem-match=usb --attr-match=idVendor=04f9 || true
    fi
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$PREFIX/bin/rlabels" "$RULES_DIR/$RULE"
    reload_udev
    echo "rlabels removed"
    exit 0
fi

install -D -m 0755 "$HERE/rlabels" "$PREFIX/bin/rlabels"
install -D -m 0644 "$HERE/$RULE" "$RULES_DIR/$RULE"
reload_udev
echo "rlabels installed to $PREFIX/bin; reconnect the printer if it was plugged in"
