#!/bin/zsh
# Собирает «RDP Typer.app» в App/build.
#
# Подпись — самоподписанным сертификатом «RDP Typer Dev» (scripts/make-cert.sh
# в корне репозитория): разрешения macOS привязаны к сертификату и переживают
# обновление. Без сертификата — ad-hoc: запись в настройках останется
# включённой, но работать не будет. Другое имя — SIGN_IDENTITY.
set -euo pipefail
cd "${0:A:h}/.."

VERSION="$(cat VERSION)"
if [[ -d /Applications/Xcode.app ]]; then
    export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi

swift build -c release --product RDPTyper
BIN="$(swift build -c release --show-bin-path)/RDPTyper"

APP="build/RDP Typer.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp "$BIN" "$APP/Contents/MacOS/RDPTyper"
mkdir -p "$APP/Contents/Resources"
cp Resources/AppIcon.icns "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>local.rdptyper</string>
    <key>CFBundleName</key><string>RDP Typer</string>
    <key>CFBundleDisplayName</key><string>RDP Typer</string>
    <key>CFBundleExecutable</key><string>RDPTyper</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleDevelopmentRegion</key><string>ru</string>
    <key>LSMinimumSystemVersion</key><string>26.0</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

IDENTITY="${SIGN_IDENTITY:-RDP Typer Dev}"
if ! security find-identity -p codesigning | grep -q "\"$IDENTITY\""; then
    echo "Нет сертификата «$IDENTITY» — подпись ad-hoc, разрешения не сохранятся." >&2
    IDENTITY=-
fi
codesign --force --sign "$IDENTITY" "$APP"
echo "Готово: $PWD/$APP"
