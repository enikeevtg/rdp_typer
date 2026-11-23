#!/bin/zsh
# Создаёт в связке ключей входа самоподписанный сертификат подписи кода
# «RDP Typer Dev». Им подписываются сборки, чтобы разрешения macOS
# («Универсальный доступ», «Мониторинг ввода») не сбрасывались после
# пересборки: они привязаны к сертификату, а не к отпечатку сборки.
#
# Доверять сертификату не нужно: codesign подписывает и недоверенным
# (find-identity показывает его с CSSMERR_TP_NOT_TRUSTED — это нормально).
set -euo pipefail
NAME="${1:-RDP Typer Dev}"

if security find-identity -p codesigning | grep -q "\"$NAME\""; then
    echo "Сертификат «$NAME» уже есть."
    exit 0
fi

DIR="$(mktemp -d)"
trap 'rm -rf "$DIR"' EXIT
cat > "$DIR/ext.cnf" <<EOF
[req]
distinguished_name=dn
x509_extensions=ext
prompt=no
[dn]
CN=$NAME
[ext]
basicConstraints=critical,CA:false
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
EOF
openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
    -keyout "$DIR/key.pem" -out "$DIR/cert.pem" -config "$DIR/ext.cnf"
openssl pkcs12 -export -inkey "$DIR/key.pem" -in "$DIR/cert.pem" \
    -out "$DIR/id.p12" -passout pass:tmp -name "$NAME"
security import "$DIR/id.p12" -k ~/Library/Keychains/login.keychain-db \
    -P tmp -T /usr/bin/codesign
echo "Готово: сертификат «$NAME»."
