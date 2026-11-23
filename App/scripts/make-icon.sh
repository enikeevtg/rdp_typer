#!/bin/zsh
# Перерисовывает Resources/AppIcon.icns (значок в Dock и Finder).
set -euo pipefail
cd "${0:A:h}/.."
SET="$(mktemp -d)/AppIcon.iconset"
swift scripts/make-icon.swift "$SET"
iconutil -c icns "$SET" -o Resources/AppIcon.icns
rm -rf "${SET:h}"
echo "Готово: $PWD/Resources/AppIcon.icns"
