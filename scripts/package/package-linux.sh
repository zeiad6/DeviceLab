#!/usr/bin/env bash
# Build the Linux release artifacts from an already compiled binary.
#
#   scripts/package/package-linux.sh [--version V] [--out DIR]
#
# Produces, under DIR (default: dist/):
#   devicelab-<V>-linux-<arch>.tar.gz   portable tree
#   devicelab_<V>-1_<debarch>.deb       Debian package
#   devicelab-<V>-1.<rpmarch>.rpm       RPM package
#   devicelab-<V>.cdx.json              CycloneDX SBOM
#   SHA256SUMS                          checksums of the files above
#
# The binary must exist at target/release/devicelab. This script never signs
# anything: a release signature is produced outside the build, with a key that
# is not on this machine.
set -euo pipefail

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
version=""
out="$repo_root/dist"

usage() {
    sed -n '2,17p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while (($#)); do
    case "$1" in
        --version) version=${2:?--version needs a value}; shift 2 ;;
        --out) out=${2:?--out needs a value}; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

if [[ -z $version ]]; then
    version=$(awk '/^\[workspace.package\]/{w=1} w && /^version *=/{gsub(/"/,"",$3); print $3; exit}' "$repo_root/Cargo.toml")
fi
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]]; then
    echo "not a semantic version: '$version'" >&2
    exit 2
fi

binary="$repo_root/target/release/devicelab"
if [[ ! -x $binary ]]; then
    echo "missing $binary; run: cargo build --release --locked -p devicelab-cli" >&2
    exit 2
fi

for tool in dpkg-deb rpmbuild syft sha256sum install; do
    command -v "$tool" >/dev/null || { echo "required tool not found: $tool" >&2; exit 2; }
done

machine=$(uname -m)
debarch=$(dpkg --print-architecture)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

epoch=${SOURCE_DATE_EPOCH:-$(git -C "$repo_root" log -1 --format=%ct)}
stage_name="devicelab-$version-linux-$machine"
stage="$work/$stage_name"
mkdir -p "$stage/share"

install -m 755 "$binary" "$stage/devicelab"
install -m 644 "$repo_root/LICENSE" "$stage/LICENSE"
install -m 644 "$repo_root/NOTICE" "$stage/NOTICE"
install -m 644 "$repo_root/README.md" "$stage/README.md"
install -m 644 "$repo_root/packaging/linux/devicelab.desktop" "$stage/share/devicelab.desktop"
install -m 644 "$repo_root/assets/branding/icon-256.png" "$stage/share/devicelab.png"

mkdir -p "$out"
portable="$out/$stage_name.tar.gz"
tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner \
    -C "$work" -czf "$portable" "$stage_name"

# --- Debian ---------------------------------------------------------------
debroot="$work/deb"
install -Dm755 "$binary" "$debroot/usr/bin/devicelab"
install -Dm644 "$repo_root/LICENSE" "$debroot/usr/share/doc/devicelab/LICENSE"
install -Dm644 "$repo_root/NOTICE" "$debroot/usr/share/doc/devicelab/NOTICE"
install -Dm644 "$repo_root/packaging/linux/devicelab.desktop" \
    "$debroot/usr/share/applications/devicelab.desktop"
for size in 48 128 256 512; do
    install -Dm644 "$repo_root/assets/branding/icon-$size.png" \
        "$debroot/usr/share/icons/hicolor/${size}x${size}/apps/devicelab.png"
done

installed_kb=$(du -sk "$debroot" | cut -f1)
mkdir -p "$debroot/DEBIAN"
cat > "$debroot/DEBIAN/control" <<EOF
Package: devicelab
Version: $version-1
Architecture: $debarch
Maintainer: ZeidexSoft <https://zeidexsoft.com>
Installed-Size: $installed_kb
Section: utils
Priority: optional
Homepage: https://zeidexsoft.com
Description: hardware inspection and evidence-backed diagnostics
 DeviceLab inspects processors, memory, storage, GPUs, batteries and displays,
 runs bounded diagnostic tests, and writes reports whose evidence is hashed
 and can be verified later. The console is local and read-only.
EOF
deb="$out/devicelab_${version}-1_${debarch}.deb"
dpkg-deb --root-owner-group --build "$debroot" "$deb" >/dev/null

# --- RPM ------------------------------------------------------------------
mkdir -p "$work/rpm/BUILD" "$work/rpm/BUILDROOT" "$work/rpm/RPMS" "$work/rpm/SOURCES" "$work/rpm/SPECS" "$work/rpm/SRPMS"
cp "$portable" "$work/rpm/SOURCES/"
sed "s/@VERSION@/$version/" "$repo_root/packaging/linux/devicelab.spec" > "$work/devicelab.spec"
rpmbuild -bb --quiet \
    --define "_topdir $work/rpm" \
    --define "_sourcedir $work/rpm/SOURCES" \
    --define "_arch $machine" \
    --define "debug_package %{nil}" \
    "$work/devicelab.spec" >/dev/null
rpm=$(find "$work/rpm/RPMS" -name '*.rpm' -print -quit)
if [[ -z $rpm ]]; then
    echo "rpmbuild produced no package" >&2
    exit 1
fi
cp "$rpm" "$out/"

# --- SBOM -----------------------------------------------------------------
sbom_dir="$work/sbom"
mkdir -p "$sbom_dir"
cp "$repo_root/Cargo.lock" "$sbom_dir/"
syft "dir:$sbom_dir" --quiet \
    --source-name devicelab --source-version "$version" \
    -o "cyclonedx-json=$out/devicelab-$version.cdx.json" >/dev/null

# --- AppImage -------------------------------------------------------------
if command -v appimagetool >/dev/null; then
    "$repo_root/scripts/package/build-appimage.sh" --version "$version" --out "$out"
else
    echo "AppImage skipped: appimagetool is not installed (CI builds it; see docs/PACKAGING.md)" >&2
fi

# --- Checksums ------------------------------------------------------------
(
    cd "$out"
    # shellcheck disable=SC2012
    ls -1 devicelab*.tar.gz devicelab*.deb devicelab*.rpm devicelab*.AppImage devicelab*.cdx.json 2>/dev/null \
        | sort | xargs -r sha256sum > SHA256SUMS
)
echo "artifacts in $out:"
ls -lh "$out" | sed '1d'
