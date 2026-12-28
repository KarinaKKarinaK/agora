#!/bin/sh
# Installs the vespol binary for this machine from the latest release.
#   curl -fsSL https://raw.githubusercontent.com/KarinaKKarinaK/vespol/main/install.sh | sh
# Set VESPOL_INSTALL_DIR to choose where it goes. The default is ~/.local/bin.
set -eu

repo="KarinaKKarinaK/vespol"

case "$(uname -s)" in
  Darwin) os="apple-darwin" ;;
  Linux) os="unknown-linux-musl" ;;
  *) echo "vespol: no binary for $(uname -s) yet. Install with: cargo install --git https://github.com/$repo" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  arm64 | aarch64) arch="aarch64" ;;
  x86_64 | amd64) arch="x86_64" ;;
  *) echo "vespol: no binary for $(uname -m) yet. Install with: cargo install --git https://github.com/$repo" >&2; exit 1 ;;
esac

dir="${VESPOL_INSTALL_DIR:-$HOME/.local/bin}"
url="https://github.com/$repo/releases/latest/download/vespol-$arch-$os.tar.gz"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading vespol for $arch-$os"
curl -fsSL "$url" | tar xz -C "$tmp"
mkdir -p "$dir"
mv "$tmp/vespol" "$dir/vespol"
chmod +x "$dir/vespol"

echo "Installed $("$dir/vespol" --version) to $dir/vespol"
case ":$PATH:" in
  *":$dir:"*) echo "Now run: vespol" ;;
  *)
    echo "$dir is not on your PATH. Add this line to your shell profile:"
    echo "  export PATH=\"$dir:\$PATH\""
    echo "Then run: vespol"
    ;;
esac
