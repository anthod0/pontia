#!/bin/bash
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
if [[ $# -gt 1 || ($# -eq 1 && $1 != --purge) ]]; then
    echo 'Usage: /Library/Pontia/uninstall.sh [--purge]' >&2
    exit 2
fi
if [[ $(id -u) == 0 ]]; then
    echo 'Run this script as the installed desktop user. It requests administrator access for package files.' >&2
    exit 1
fi
sudo -v
job="gui/$(id -u)/dev.pontia.pkg.activate"
if launchctl print "$job" >/dev/null 2>&1; then
    launchctl bootout "$job"
fi
"$HOME/.local/bin/pontia" uninstall --yes
"$HOME/.local/bin/pontia" auto-update disable
rm -f "$HOME/.local/bin/pontia" "$HOME/.local/bin/pontiad" "$HOME/Library/Logs/Pontia/install.log"
if [[ ${1:-} == --purge ]]; then
    rm -rf "${HOME:?}/.pontia"
fi
sudo rm -f /etc/paths.d/pontia /Library/Pontia/{bin/pontia,bin/pontiad,activate,activate.plist,uninstall.sh}
sudo rm -rf /Applications/Pontia.app
sudo pkgutil --forget dev.pontia.cli
