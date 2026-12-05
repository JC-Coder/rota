#!/bin/sh
# Creates "Rota Local Signing", a self-signed code-signing certificate in your login
# Keychain. Every Rota build signed with it has the same identity, so macOS remembers
# "Always Allow" across rebuilds. For your own Mac only; others need a Developer ID.
set -eu

NAME="Rota Local Signing"
if security find-certificate -c "$NAME" >/dev/null 2>&1; then
  echo "$NAME already exists."
  exit 0
fi

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

cat >"$dir/cert.cnf" <<EOF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF

# The system LibreSSL writes a .p12 that `security import` accepts.
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config "$dir/cert.cnf" \
  -keyout "$dir/key.pem" -out "$dir/cert.pem" 2>/dev/null
pass=$(/usr/bin/openssl rand -hex 16)
/usr/bin/openssl pkcs12 -export -inkey "$dir/key.pem" -in "$dir/cert.pem" -name "$NAME" \
  -out "$dir/identity.p12" -passout "pass:$pass"
security import "$dir/identity.p12" -k "$HOME/Library/Keychains/login.keychain-db" -P "$pass" -T /usr/bin/codesign
echo "Created $NAME."
