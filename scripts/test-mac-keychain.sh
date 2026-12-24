#!/bin/bash
# Exercise the actual helper with a disposable item and two different signed callers.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
export ROTA_KEYCHAIN_CERT
ROTA_KEYCHAIN_CERT=$(security find-certificate -c "Rota Local Signing" -Z | awk '/SHA-1 hash:/{print $NF;exit}')
[[ ${#ROTA_KEYCHAIN_CERT} == 40 ]]
sign() {
  codesign --force --options runtime --timestamp=none --sign "$ROTA_KEYCHAIN_CERT" --identifier "$1" "$2"
}
if [[ $# == 1 ]]; then
  cp "$1" "$dir/rota-keychain"
else
  cargo build --locked -p rota-core --bin rota-keychain
  cp target/debug/rota-keychain "$dir/rota-keychain"
  sign com.jccoder.rota.keychain "$dir/rota-keychain"
fi
for build in first second; do
  ROTA_TEST_BUILD=$build cargo build --locked -p rota-core --example keychain-check
  cp target/debug/examples/keychain-check "$dir/$build"
  sign com.jccoder.rota "$dir/$build"
done
if cmp -s "$dir/first" "$dir/second"; then exit 1; fi
id=test-$(uuidgen)
"$dir/first" "$id"
# Inspect metadata only. A long login must have a main item and no numbered pieces.
security find-generic-password -s Rota -a "account:$id" >/dev/null
if security find-generic-password -s Rota -a "account:$id#0" >/dev/null 2>&1; then
  echo "The helper split a macOS login" >&2
  exit 1
fi
# A different identifier or signer must not be able to read the saved item.
cp "$dir/second" "$dir/other"
sign com.jccoder.unauthorized "$dir/other"
"$dir/other" "$id" reject
codesign --force --sign - --identifier com.jccoder.rota "$dir/other"
"$dir/other" "$id" reject

# Simulate replacing the app bundle with the same signed helper.
mkdir "$dir/update"
cp "$dir/second" "$dir/update/second"
"$dir/update/second" "$id" reject
cp "$dir/rota-keychain" "$dir/update/rota-keychain"
sign com.jccoder.unauthorized "$dir/update/rota-keychain"
"$dir/update/second" "$id" reject
cp "$dir/rota-keychain" "$dir/update/rota-keychain"
cmp "$dir/rota-keychain" "$dir/update/rota-keychain"
"$dir/update/second" "$id"
