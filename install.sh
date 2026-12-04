#!/usr/bin/env bash
set -euo pipefail

REPO="${KEYDATA_REPO:-zoppinator123/keydata-cli}"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${VERSION:-latest}"

OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"

case "$OS" in
  linux) OS_NAME="linux" ;;
  darwin) OS_NAME="macos" ;;
  *)
    echo "Unsupported OS: $OS" >&2
    exit 1
    ;;
esac

case "$ARCH" in
  x86_64|amd64) ARCH_NAME="x86_64" ;;
  aarch64|arm64) ARCH_NAME="aarch64" ;;
  *)
    echo "Unsupported architecture: $ARCH" >&2
    exit 1
    ;;
esac

ASSET="keydata-${OS_NAME}-${ARCH_NAME}.tar.gz"
TMPDIR="$(mktemp -d)"
trap 'rm -rf "$TMPDIR"' EXIT

echo "Installing keydata ($OS_NAME/$ARCH_NAME) from $REPO ($VERSION)..."

if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  if [ "$VERSION" = "latest" ]; then
    gh release download --repo "$REPO" --pattern "$ASSET" --dir "$TMPDIR"
  else
    gh release download "$VERSION" --repo "$REPO" --pattern "$ASSET" --dir "$TMPDIR"
  fi
elif [ -n "${GITHUB_TOKEN:-${GH_TOKEN:-}}" ]; then
  TOKEN="${GITHUB_TOKEN:-$GH_TOKEN}"
  API_URL="https://api.github.com/repos/$REPO/releases/$([ "$VERSION" = "latest" ] && echo "latest" || echo "tags/$VERSION")"
  ASSET_ID="$(curl -fsSL -H "Authorization: Bearer $TOKEN" -H "Accept: application/vnd.github+json" "$API_URL" \
    | python3 -c "import json,sys; d=json.load(sys.stdin); print(next(a['id'] for a in d.get('assets',[]) if a['name']=='$ASSET'))")"
  curl -fsSL -L \
    -H "Authorization: Bearer $TOKEN" \
    -H "Accept: application/octet-stream" \
    "https://api.github.com/repos/$REPO/releases/assets/$ASSET_ID" \
    -o "$TMPDIR/$ASSET"
else
  if [ "$VERSION" = "latest" ]; then
    DOWNLOAD_URL="https://github.com/$REPO/releases/latest/download/$ASSET"
  else
    DOWNLOAD_URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET"
  fi
  if ! curl -fsSL "$DOWNLOAD_URL" -o "$TMPDIR/$ASSET"; then
    echo "Public download failed. If $REPO is private, authenticate with 'gh auth login' or set GITHUB_TOKEN/GH_TOKEN." >&2
    echo "Or build from source: cargo install --git https://github.com/$REPO.git" >&2
    exit 1
  fi
fi

mkdir -p "$INSTALL_DIR"
tar -xzf "$TMPDIR/$ASSET" -C "$TMPDIR"
install -m 0755 "$TMPDIR/keydata" "$INSTALL_DIR/keydata"

echo "Installed to $INSTALL_DIR/keydata"
"$INSTALL_DIR/keydata" --version

case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) echo "Add $INSTALL_DIR to your PATH: export PATH=\"$INSTALL_DIR:\$PATH\"" ;;
esac
