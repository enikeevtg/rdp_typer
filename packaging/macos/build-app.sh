#!/bin/zsh
# Собирает «RDP Typer.app» в target/macos (крейт typer-app, бинарник rdp-typer).
#
# Подпись — самоподписанным сертификатом «RDP Typer Dev» (scripts/make-cert.sh
# в корне репозитория): разрешения macOS и доступ к Keychain привязаны к
# сертификату и bundle id local.rdptyper и переживают обновление. Без
# сертификата — ad-hoc: запись в настройках останется включённой, но
# работать не будет. Другое имя — SIGN_IDENTITY.
#
# Универсальный бинарник (arm64 + x86_64) собирается, если установлена цель
# x86_64-apple-darwin; иначе только для текущей архитектуры.
set -euo pipefail
ROOT="${0:A:h}/../.."
cd "$ROOT"
ROOT="$PWD"

VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)".*/\1/p;}' Cargo.toml | head -n1)"
if [[ -z "$VERSION" ]]; then
    echo "Не удалось прочитать версию из [workspace.package] в Cargo.toml." >&2
    exit 1
fi

export MACOSX_DEPLOYMENT_TARGET=13.0
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
[[ "$TARGET_DIR" = /* ]] || TARGET_DIR="$ROOT/$TARGET_DIR"
OUT="$TARGET_DIR/macos"
APP="$OUT/RDP Typer.app"

ARM=aarch64-apple-darwin
X86=x86_64-apple-darwin
INSTALLED="$(rustup target list --installed 2>/dev/null || true)"
HOST="$(rustc -vV | sed -n 's/^host: //p')"

BIN_NAME=rdp-typer
if [[ "$HOST" == "$ARM" || "$HOST" == "$X86" ]] \
    && grep -qx "$ARM" <<<"$INSTALLED" && grep -qx "$X86" <<<"$INSTALLED"; then
    cargo build -p typer-app --release --target "$ARM"
    cargo build -p typer-app --release --target "$X86"
    mkdir -p "$OUT"
    BIN="$OUT/$BIN_NAME"
    lipo -create -output "$BIN" \
        "$TARGET_DIR/$ARM/release/$BIN_NAME" "$TARGET_DIR/$X86/release/$BIN_NAME"
    echo "Универсальный бинарник: arm64 + x86_64."
else
    cargo build -p typer-app --release
    BIN="$TARGET_DIR/release/$BIN_NAME"
    echo "Примечание: цель $X86 не установлена (rustup target add $X86) —" \
         "собран бинарник только для $HOST, без x86_64." >&2
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$BIN_NAME"
cp "$ROOT/packaging/macos/AppIcon.icns" "$APP/Contents/Resources/"
sed "s/@VERSION@/$VERSION/g" "$ROOT/packaging/macos/Info.plist.in" > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

IDENTITY="${SIGN_IDENTITY:-RDP Typer Dev}"
if ! security find-identity -p codesigning | grep -q "\"$IDENTITY\""; then
    echo "Нет сертификата «$IDENTITY» (создаётся scripts/make-cert.sh) — подпись ad-hoc, разрешения не сохранятся." >&2
    IDENTITY=-
fi
codesign --force --sign "$IDENTITY" "$APP"

codesign --verify --deep --strict "$APP"
echo "Подпись проверена. Designated requirement:"
codesign -d -r- "$APP" 2>&1 | sed -n 's/^designated => /  /p'
echo "Готово: $APP"
