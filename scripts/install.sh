#!/usr/bin/env sh
# Install or update make-agy from prebuilt GitHub Releases.
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/ChiefC0de/antigravity-updater/main/scripts/install.sh | sh
#
# Environment overrides:
#   MAKE_AGY_INSTALL_BIN   Target bin directory (default: $HOME/.local/bin)
set -eu

REPO="ChiefC0de/antigravity-updater"
INSTALL_BIN="${MAKE_AGY_INSTALL_BIN:-$HOME/.local/bin}"

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64)
    ASSET="make-agy-linux-x64.tar.gz"
    ;;
  aarch64)
    echo "error: prebuilt make-agy binaries are currently only available for x86_64 (detected: $ARCH)." >&2
    echo "Build from source instead: https://github.com/${REPO}#building-from-source" >&2
    exit 1
    ;;
  *)
    echo "error: unsupported architecture: $ARCH" >&2
    exit 1
    ;;
esac

BASE_URL="https://github.com/${REPO}/releases/latest/download"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading ${ASSET} from ${REPO}..."
curl -fsSL "${BASE_URL}/${ASSET}" -o "${TMP_DIR}/${ASSET}"

if curl -fsSL "${BASE_URL}/SHA256SUMS" -o "${TMP_DIR}/SHA256SUMS" 2>/dev/null; then
  EXPECTED="$(awk -v name="$ASSET" '$2 == name || $2 == "*"name { print $1; exit }' "${TMP_DIR}/SHA256SUMS")"
  if [ -n "$EXPECTED" ]; then
    ACTUAL="$(sha256sum "${TMP_DIR}/${ASSET}" | awk '{ print $1 }')"
    if [ "$EXPECTED" != "$ACTUAL" ]; then
      echo "error: SHA-256 mismatch for ${ASSET}: expected ${EXPECTED}, got ${ACTUAL}" >&2
      exit 1
    fi
    echo "Verified SHA-256 checksum."
  fi
fi

tar -xzf "${TMP_DIR}/${ASSET}" -C "${TMP_DIR}"
mkdir -p "$INSTALL_BIN"
install -m 0755 "${TMP_DIR}/make-agy" "${INSTALL_BIN}/make-agy"
echo "Installed make-agy to ${INSTALL_BIN}/make-agy"

case ":${PATH}:" in
  *":${INSTALL_BIN}:"*) ;;
  *)
    echo ""
    echo "Add ${INSTALL_BIN} to your PATH in ~/.bashrc:"
    echo "  export PATH=\"${INSTALL_BIN}:\$PATH\""
    echo "Then reload your shell:"
    echo "  source ~/.bashrc"
    ;;
esac
