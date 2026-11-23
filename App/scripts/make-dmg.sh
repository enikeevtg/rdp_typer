#!/bin/zsh
# Собирает приложение и упаковывает в build/RDP-Typer-<версия>.dmg: образ с
# приложением и ссылкой на «Программы» для перетаскивания.
set -euo pipefail
cd "${0:A:h}/.."

scripts/build-app.sh
VERSION="$(cat VERSION)"
DMG="build/RDP-Typer-$VERSION.dmg"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

cp -R "build/RDP Typer.app" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "RDP Typer" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
echo "Готово: $PWD/$DMG"
