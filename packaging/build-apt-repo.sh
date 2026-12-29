#!/usr/bin/env bash
# Build a GPG-signed APT repository (dists/stable + pool) from a directory of .deb files.
#
# Usage:
#   packaging/build-apt-repo.sh --input <deb-dir> --output <repo-dir> --key <key-id-or-fpr> \
#                               [--base-url https://uqwer.github.io/clocktui]
#
# Environment (optional):
#   GNUPGHOME             GPG home directory containing the secret signing key (used by gpg).
#   GPG_PASSPHRASE_FILE   File containing GPG key passphrase for non-interactive loopback signing.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

INPUT_DIR=""
OUTPUT_DIR=""
KEY_ID=""
BASE_URL="https://uqwer.github.io/clocktui"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --input) INPUT_DIR="$2"; shift 2 ;;
        --output) OUTPUT_DIR="$2"; shift 2 ;;
        --key) KEY_ID="$2"; shift 2 ;;
        --base-url) BASE_URL="$2"; shift 2 ;;
        -h|--help)
            grep '^#' "$0" | head -12
            exit 0
            ;;
        *) echo "error: unknown argument '$1'" >&2; exit 2 ;;
    esac
done

for cmd in gpg dpkg-deb dpkg-scanpackages gzip sha256sum md5sum stat sort; do
    command -v "$cmd" >/dev/null 2>&1 || { echo "error: missing tool '$cmd'" >&2; exit 1; }
done

if [[ -z "$INPUT_DIR" || -z "$OUTPUT_DIR" || -z "$KEY_ID" ]]; then
    echo "error: --input, --output, and --key are required" >&2
    exit 2
fi

mapfile -t DEB_FILES < <(find "$INPUT_DIR" -maxdepth 1 -type f -name '*.deb' | sort)
if [[ ${#DEB_FILES[@]} -eq 0 ]]; then
    echo "error: no .deb files found in $INPUT_DIR" >&2
    exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

POOL_REL="pool/main/c/clocktui"
mkdir -p "$OUTPUT_DIR/$POOL_REL" "$OUTPUT_DIR/dists/stable/main"

declare -A ARCHES=()
for deb in "${DEB_FILES[@]}"; do
    arch="$(dpkg-deb -f "$deb" Architecture)"
    base="$(basename "$deb")"
    cp "$deb" "$OUTPUT_DIR/$POOL_REL/$base"
    ARCHES["$arch"]=1
done

echo "==> Building package indices per architecture..."
for arch in "${!ARCHES[@]}"; do
    # Stage symlinks per-arch so dpkg-scanpackages only indexes that arch while
    # keeping canonical relative Filename: pool/main/c/clocktui/... paths.
    stage_arch="$WORK_DIR/arch-$arch"
    mkdir -p "$stage_arch/$POOL_REL" "$OUTPUT_DIR/dists/stable/main/binary-$arch"
    for deb in "$OUTPUT_DIR/$POOL_REL"/*.deb; do
        if [[ "$(dpkg-deb -f "$deb" Architecture)" == "$arch" ]]; then
            ln -s "$(cd "$OUTPUT_DIR" && pwd)/$POOL_REL/$(basename "$deb")" \
                  "$stage_arch/$POOL_REL/$(basename "$deb")"
        fi
    done
    pkgs_rel="dists/stable/main/binary-$arch/Packages"
    (cd "$stage_arch" && dpkg-scanpackages -m pool /dev/null > "$WORK_DIR/Packages-$arch") 2>/dev/null
    cp "$WORK_DIR/Packages-$arch" "$OUTPUT_DIR/$pkgs_rel"
    gzip -9 -n -c "$WORK_DIR/Packages-$arch" > "$OUTPUT_DIR/$pkgs_rel.gz"
done

SORTED_ARCHES="$(printf '%s\n' "${!ARCHES[@]}" | sort)"
ARCH_LIST="$(echo "$SORTED_ARCHES" | tr '\n' ' ' | sed 's/ $//')"

echo "==> Writing Release metadata with MD5/SHA256 checksums..."
{
    echo "Origin: clocktui"
    echo "Label: clocktui"
    echo "Suite: stable"
    echo "Codename: stable"
    echo "Date: $(date -R)"
    echo "Architectures: $ARCH_LIST"
    echo "Components: main"
    echo "Description: clocktui APT repository (clock, alarms, stopwatch, timer TUI)"
    echo "MD5Sum:"
    while IFS= read -r arch; do
        [[ -z "$arch" ]] && continue
        for rel in "main/binary-$arch/Packages" "main/binary-$arch/Packages.gz"; do
            size="$(stat -c %s "$OUTPUT_DIR/dists/stable/$rel")"
            hash="$(md5sum "$OUTPUT_DIR/dists/stable/$rel" | awk '{print $1}')"
            printf ' %s %s %s\n' "$hash" "$size" "$rel"
        done
    done <<< "$SORTED_ARCHES"
    echo "SHA256:"
    while IFS= read -r arch; do
        [[ -z "$arch" ]] && continue
        for rel in "main/binary-$arch/Packages" "main/binary-$arch/Packages.gz"; do
            size="$(stat -c %s "$OUTPUT_DIR/dists/stable/$rel")"
            hash="$(sha256sum "$OUTPUT_DIR/dists/stable/$rel" | awk '{print $1}')"
            printf ' %s %s %s\n' "$hash" "$size" "$rel"
        done
    done <<< "$SORTED_ARCHES"
} > "$WORK_DIR/Release"
mv "$WORK_DIR/Release" "$OUTPUT_DIR/dists/stable/Release"

echo "==> Signing InRelease and Release.gpg (SHA-256)..."
GPG_ARGS=(--batch --yes --pinentry-mode loopback --digest-algo SHA256 --local-user "$KEY_ID")
if [[ -n "${GPG_PASSPHRASE_FILE:-}" ]]; then
    GPG_ARGS+=(--passphrase-file "$GPG_PASSPHRASE_FILE")
fi

gpg "${GPG_ARGS[@]}" --clearsign --output "$OUTPUT_DIR/dists/stable/InRelease" "$OUTPUT_DIR/dists/stable/Release"
gpg "${GPG_ARGS[@]}" --armor --detach-sign --output "$OUTPUT_DIR/dists/stable/Release.gpg" "$OUTPUT_DIR/dists/stable/Release"

# Publish public key for APT signed-by verification.
if [[ -f "$ROOT_DIR/packaging/clocktui-archive-keyring.gpg" ]]; then
    cp "$ROOT_DIR/packaging/clocktui-archive-keyring.gpg" "$OUTPUT_DIR/key.gpg"
fi
if [[ -f "$ROOT_DIR/packaging/clocktui-archive-keyring.asc" ]]; then
    cp "$ROOT_DIR/packaging/clocktui-archive-keyring.asc" "$OUTPUT_DIR/key.asc"
fi

FINGERPRINT="$(gpg --batch --with-colons --fingerprint "$KEY_ID" | awk -F: '$1=="fpr"{print $10; exit}')"
DEB_NAME="$(basename "${DEB_FILES[0]}")"

echo "==> Writing landing page..."
cat > "$OUTPUT_DIR/index.html" <<EOF
<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>clocktui APT Repository</title>
<style>
body{font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;padding:0 1rem;line-height:1.55;color:#1f2328}
pre{background:#f6f8fa;padding:1rem;border-radius:6px;overflow-x:auto;border:1px solid #d0d7de}
code{font-family:ui-monospace,monospace}
h1,h2{color:#0969da}
.card{border:1px solid #d0d7de;border-radius:8px;padding:1rem 1.25rem;margin:1rem 0}
</style>
</head>
<body>
<h1>clocktui — Signed APT Repository</h1>
<p>Keyboard-first terminal clock, alarms, stopwatch, and timer TUI (Rust + ratatui).</p>

<div class="card">
<h2>Install via APT (Debian 13+ / glibc ≥ 2.39)</h2>
<pre><code># 1. Add the signing public key
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL $BASE_URL/key.gpg | sudo tee /etc/apt/keyrings/clocktui.gpg &gt; /dev/null

# 2. Add the signed APT repository
echo "deb [signed-by=/etc/apt/keyrings/clocktui.gpg] $BASE_URL stable main" | sudo tee /etc/apt/sources.list.d/clocktui.list

# 3. Install
sudo apt update
sudo apt install clocktui</code></pre>
<p>Verify the key fingerprint yourself (see below) with:
<code>gpg --show-keys /etc/apt/keyrings/clocktui.gpg</code></p>
</div>

<h2>Signing key</h2>
<p>Fingerprint: <code>$FINGERPRINT</code></p>
<p>Public key files: <a href="key.gpg">key.gpg</a> · <a href="key.asc">key.asc</a></p>

<h2>Direct .deb download</h2>
<p><a href="pool/main/c/clocktui/$DEB_NAME">$DEB_NAME</a> (install with <code>sudo apt install ./$DEB_NAME</code>).</p>

<p>Source, screenshots &amp; How to Use guide: <a href="https://github.com/Uqwer/clocktui">github.com/Uqwer/clocktui</a></p>
</body>
</html>
EOF

echo "==> APT repository built at $OUTPUT_DIR (fingerprint: $FINGERPRINT)"
