#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p src-tauri/binaries
out=src-tauri/binaries/rota-keychain
identity=${APPLE_SIGNING_IDENTITY:-Rota Local Signing}
export ROTA_KEYCHAIN_CERT
ROTA_KEYCHAIN_CERT=$(security find-certificate -c "$identity" -Z | awk '/SHA-1 hash:/{print $NF;exit}')
[[ ${#ROTA_KEYCHAIN_CERT} == 40 ]] || { echo "Missing $identity certificate" >&2; exit 1; }

# Change the source tag only for an intentional helper update.
source_tag=v0.6.3
identifier=com.jccoder.rota.keychain
requirement="identifier \"$identifier\" and certificate leaf = H\"$ROTA_KEYCHAIN_CERT\""
if [[ "$identity" == "Rota Release Signing" ]]; then
  if [[ "$GITHUB_REF_NAME" == "$source_tag" ]]; then
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
      cargo build --locked --release -p rota-core --bin rota-keychain --target "$target"
    done
    lipo -create target/{aarch64,x86_64}-apple-darwin/release/rota-keychain -output "$out"
    codesign --force --options runtime --timestamp=none -s "$ROTA_KEYCHAIN_CERT" -i "$identifier" "$out"
  else
    gh release download "$source_tag" --pattern '*.app.tar.gz' --output - |
      tar -xzOf - Rota.app/Contents/Helpers/rota-keychain > "$out"
    chmod 755 "$out"
  fi
  lipo "$out" -verify_arch arm64 x86_64
else
  # Keep local builds stable when only Rota changes.
  if [[ ! -x "$out" || crates/rota-core/src/mac_vault.rs -nt "$out" ||
        crates/rota-core/src/bin/rota-keychain.rs -nt "$out" ||
        crates/rota-core/src/vault.rs -nt "$out" ]] ||
      ! codesign --verify --strict -R="$requirement" "$out" 2>/dev/null; then
    cargo build --locked --release -p rota-core --bin rota-keychain
    cp target/release/rota-keychain "$out"
    codesign --force --options runtime --timestamp=none -s "$ROTA_KEYCHAIN_CERT" -i "$identifier" "$out"
  fi
fi
codesign --verify --strict --all-architectures -R="$requirement" "$out"
printf '%s' "$ROTA_KEYCHAIN_CERT" > "$out.cert"
