#!/usr/bin/env bash
# Install the Swift toolchain pinned in bindings/swift/toolchain.toml.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
PIN="$HERE/../toolchain.toml"

pin() {
  grep -E "^$1 = " "$PIN" | head -1 | sed -E 's/^[^=]*= *"([^"]*)".*/\1/'
}

version=$(pin swift)
root_name=$(pin swift_root)
url=$(pin swift_url)
sha=$(pin swift_sha256)
dest="${SWIFT_ROOT:-$HOME/.local/opt/$root_name}"

if command -v sudo >/dev/null 2>&1 && [[ "$(id -u)" -ne 0 ]]; then
  sudo apt-get update -qq
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq \
    binutils \
    curl \
    libc6-dev \
    libcurl4 \
    libcurl4-openssl-dev \
    libedit2 \
    libgcc-13-dev \
    libncurses6 \
    libncurses-dev \
    libpython3-dev \
    libsqlite3-0 \
    libstdc++-13-dev \
    libxml2 \
    libxml2-dev \
    libz3-dev \
    pkg-config \
    tzdata \
    zlib1g-dev
fi

if [[ ! -x "$dest/usr/bin/swift" ]] || ! "$dest/usr/bin/swift" --version | grep -q "Swift version $version"; then
  archive=$(mktemp)
  curl -fL --retry 3 -o "$archive" "$url"
  echo "$sha  $archive" | sha256sum -c -
  mkdir -p "$(dirname "$dest")"
  tar -xzf "$archive" -C "$(dirname "$dest")"
  rm -f "$archive"
fi

"$dest/usr/bin/swift" --version
if [[ -n "${GITHUB_PATH:-}" ]]; then
  echo "$dest/usr/bin" >> "$GITHUB_PATH"
fi
