#!/bin/sh
# After the package's files are in place (.deb: postinst, .rpm: %post):
# gives the helper the one privilege it needs, to open a Bluetooth adapter
# through the system's driver.
#
# The packages install it as /usr/libexec/bluecaster/bluecaster-hci-open,
# owned by root and not writable by anyone else. The privilege belongs to
# that very file: any copy or update of it is without one, so this must run
# after every update.
#
# BlueCaster's own updater must never replace the helper. It has no right to,
# and a replaced one would have lost the privilege. Only the package or
# install-helper.sh does. A core and a helper that do not fit each other say
# so, and the core then asks for a reinstall.
set -e
helper=${1:-/usr/libexec/bluecaster/bluecaster-hci-open}
if ! command -v setcap >/dev/null 2>&1; then
    # Debian and Ubuntu: libcap2-bin. Fedora and openSUSE: libcap, libcap-progs
    echo "BlueCaster: setcap is missing, so Bluetooth adapters cannot be used through the system's driver." >&2
    exit 1
fi
setcap cap_net_admin+ep "$helper"
