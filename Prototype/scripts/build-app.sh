#!/bin/zsh
# Собирает «RDP Typer Proto.app» в Prototype/build.
#
# Подпись: по умолчанию ad-hoc (`-`) — тогда macOS сбрасывает разрешения после
# каждой пересборки. Чтобы они сохранялись, создайте в Связке ключей
# самоподписанный сертификат подписи кода и передайте его имя:
#   SIGN_IDENTITY="RDP Typer Dev" scripts/build-app.sh
set -euo pipefail
cd "${0:A:h}/.."

if [[ -d /Applications/Xcode.app ]]; then
    export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi

swift build -c release --product RDPTyperProto
BIN="$(swift build -c release --show-bin-path)/RDPTyperProto"

APP="build/RDP Typer Proto.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp "$BIN" "$APP/Contents/MacOS/RDPTyperProto"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>local.rdptyper.proto</string>
    <key>CFBundleName</key><string>RDP Typer Proto</string>
    <key>CFBundleExecutable</key><string>RDPTyperProto</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.1</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSMinimumSystemVersion</key><string>26.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

codesign --force --sign "${SIGN_IDENTITY:--}" "$APP"
echo "Готово: $PWD/$APP"
