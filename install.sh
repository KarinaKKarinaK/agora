#!/bin/sh
# Installs the agora binary for this machine from the latest release.
#   curl -fsSL https://raw.githubusercontent.com/KarinaKKarinaK/agora/main/install.sh | sh
# Set AGORA_INSTALL_DIR to choose where it goes. The default is ~/.local/bin.
set -eu

repo="KarinaKKarinaK/agora"

case "$(uname -s)" in
  Darwin) os="apple-darwin" ;;
  Linux) os="unknown-linux-musl" ;;
  *) echo "agora: no binary for $(uname -s) yet. Install with: cargo install --git https://github.com/$repo" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  arm64 | aarch64) arch="aarch64" ;;
  x86_64 | amd64) arch="x86_64" ;;
  *) echo "agora: no binary for $(uname -m) yet. Install with: cargo install --git https://github.com/$repo" >&2; exit 1 ;;
esac

dir="${AGORA_INSTALL_DIR:-$HOME/.local/bin}"
url="https://github.com/$repo/releases/latest/download/agora-$arch-$os.tar.gz"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading agora for $arch-$os"
curl -fsSL "$url" | tar xz -C "$tmp"
mkdir -p "$dir"
mv "$tmp/agora" "$dir/agora"
chmod +x "$dir/agora"

echo "Installed $("$dir/agora" --version) to $dir/agora"
case ":$PATH:" in
  *":$dir:"*) echo "Now run: agora" ;;
  *)
    echo "$dir is not on your PATH. Add this line to your shell profile:"
    echo "  export PATH=\"$dir:\$PATH\""
    echo "Then run: agora"
    ;;
esac
