#!/bin/zsh
# Собирает приложение и упаковывает в target/macos/RDP-Typer-<версия>.dmg:
# образ с приложением и ссылкой на «Программы» для перетаскивания.
set -euo pipefail
ROOT="${0:A:h}/../.."
cd "$ROOT"
ROOT="$PWD"

"$ROOT/packaging/macos/build-app.sh"

VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)".*/\1/p;}' Cargo.toml | head -n1)"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
[[ "$TARGET_DIR" = /* ]] || TARGET_DIR="$ROOT/$TARGET_DIR"
OUT="$TARGET_DIR/macos"
DMG="$OUT/RDP-Typer-$VERSION.dmg"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

cp -R "$OUT/RDP Typer.app" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "RDP Typer" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
echo "Готово: $DMG"
