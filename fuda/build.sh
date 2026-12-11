#!/bin/bash
# fuda build: ./build.sh test | (default: build) | install | signing
set -euo pipefail
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$SELF")"

NAME=fuda
ID=local.yzkr.fuda
CERT="fuda signing"
BUILD=build
APP="$BUILD/$NAME.app"
FLAGS=(-swift-version 5 -O)

core=(Sources/Core/*.swift)
app=(Sources/App/*.swift)

cmd="${1:-build}"

sign() {
  if security find-identity -p codesigning -v 2>/dev/null | grep -q "\"$CERT\""; then
    codesign --force --deep --sign "$CERT" \
      --requirements "=designated => identifier \"$ID\" and certificate leaf[subject.CN] = \"$CERT\"" "$1"
  else
    if security find-identity -p codesigning 2>/dev/null | grep -q "\"$CERT\""; then
      echo "warning: \"$CERT\" exists in Keychain but is not trusted for Code Signing; falling back to ad-hoc." >&2
      echo "         open Keychain Access, find \"$CERT\", and set Code Signing to Always Trust." >&2
    else
      echo "warning: no \"$CERT\" certificate; signing ad-hoc. Accessibility permission will reset on every rebuild." >&2
      echo "         create it once with: ./fuda/build.sh signing" >&2
    fi
    codesign --force --deep --sign - "$1"
  fi
}

build_icon() {
  mkdir -p "$APP/Contents/Resources"
  "$APP/Contents/MacOS/$NAME" --render-icns "$APP/Contents/Resources/AppIcon.icns"
}

quit_running() {
  if pgrep -x "$NAME" >/dev/null 2>&1; then
    osascript -e "tell application id \"$ID\" to quit" >/dev/null 2>&1 || true
    for _ in 1 2 3 4 5; do
      pgrep -x "$NAME" >/dev/null 2>&1 || return 0
      sleep 0.2
    done
    pkill -x "$NAME" 2>/dev/null || true
  fi
}

case "$cmd" in
  test)
    mkdir -p "$BUILD"
    swiftc "${FLAGS[@]}" "${core[@]}" Tests/main.swift -o "$BUILD/fuda-tests"
    "$BUILD/fuda-tests"
    ;;
  build)
    mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
    swiftc "${FLAGS[@]}" "${core[@]}" "${app[@]}" -o "$APP/Contents/MacOS/$NAME"
    cp Info.plist "$APP/Contents/Info.plist"
    build_icon
    sign "$APP"
    echo "built $APP"
    ;;
  install)
    "$SELF" build
    mkdir -p "$HOME/Applications"
    dest="$HOME/Applications/$NAME.app"
    quit_running
    rm -rf "$dest"
    cp -R "$APP" "$dest"
    echo "installed $dest"
    open "$dest"
    ;;
  signing)
    # One-time: self-signed code-signing certificate in the login keychain, trusted for Code Signing.
    keychain="$HOME/Library/Keychains/login.keychain-db"
    if security find-identity -p codesigning -v 2>/dev/null | grep -q "\"$CERT\""; then
      echo "\"$CERT\" already exists and is trusted for Code Signing"; exit 0
    fi
    tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
    if security find-identity -p codesigning 2>/dev/null | grep -q "\"$CERT\""; then
      echo "\"$CERT\" exists in Keychain; setting Code Signing trust (macOS will ask for approval once)..."
      security find-certificate -c "$CERT" -p "$keychain" > "$tmp/cert.pem"
      security add-trusted-cert -r trustRoot -p codeSign -k "$keychain" "$tmp/cert.pem"
      echo "trusted \"$CERT\" for Code Signing."
      exit 0
    fi
    cat > "$tmp/cert.conf" <<CONF
[req]
distinguished_name=dn
x509_extensions=ext
prompt=no
[dn]
CN=$CERT
[ext]
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
CONF
    openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config "$tmp/cert.conf" \
      -keyout "$tmp/key.pem" -out "$tmp/cert.pem" 2>/dev/null
    pass="$(openssl rand -hex 12)"
    openssl pkcs12 -export -inkey "$tmp/key.pem" -in "$tmp/cert.pem" -out "$tmp/id.p12" -passout "pass:$pass" -legacy 2>/dev/null \
      || openssl pkcs12 -export -inkey "$tmp/key.pem" -in "$tmp/cert.pem" -out "$tmp/id.p12" -passout "pass:$pass"
    security import "$tmp/id.p12" -k "$keychain" -P "$pass" -T /usr/bin/codesign
    security add-trusted-cert -r trustRoot -p codeSign -k "$keychain" "$tmp/cert.pem"
    echo "created and trusted \"$CERT\" for Code Signing."
    ;;
  *) echo "usage: build.sh [test|build|install|signing]" >&2; exit 2 ;;
esac
