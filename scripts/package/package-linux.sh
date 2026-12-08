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

for tool in dpkg-deb rpmbuild syft sha256sum install python3; do
    command -v "$tool" >/dev/null || { echo "required tool not found: $tool" >&2; exit 2; }
done

machine=$(uname -m)
debarch=$(dpkg --print-architecture)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

epoch=${SOURCE_DATE_EPOCH:-$(git -C "$repo_root" log -1 --format=%ct)}
# dpkg-deb and rpmbuild read SOURCE_DATE_EPOCH themselves; exporting it is what
# makes the .deb byte-identical between two runs of this script.
export SOURCE_DATE_EPOCH="$epoch"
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
    --define "use_source_date_epoch_as_buildtime 1" \
    --define "_buildhost reproducible" \
    --define "devicelab_epoch $epoch" \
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

# syft stamps a random serialNumber and the wall-clock time, which makes the
# SBOM differ between two runs of the same commit. Pin both: the serial is a
# UUIDv5 of the version and the lockfile digest, and the timestamp is the
# commit epoch. Field lengths do not change, so the rest of the document stays
# byte-for-byte as syft wrote it.
python3 - "$out/devicelab-$version.cdx.json" "$version" "$epoch" "$repo_root/Cargo.lock" <<'PY'
import datetime, hashlib, json, re, sys, uuid

path, version, epoch, lock_path = sys.argv[1:5]
text = open(path, encoding="utf-8").read()
lock = hashlib.sha256(open(lock_path, "rb").read()).hexdigest()
serial = uuid.uuid5(uuid.NAMESPACE_URL, f"https://zeidexsoft.com/sbom/devicelab/{version}/{lock}")
stamp = datetime.datetime.fromtimestamp(int(epoch), datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

root_ref = hashlib.sha256(f"devicelab/{version}/root".encode()).hexdigest()[:16]
old_ref = json.loads(text)["metadata"]["component"]["bom-ref"]

text, serial_hits = re.subn(r'"serialNumber": *"[^"]*"', f'"serialNumber": "urn:uuid:{serial}"', text, count=1)
text, stamp_hits = re.subn(r'("timestamp": *")[^"]*(")', rf"\g<1>{stamp}\g<2>", text, count=1)
text, ref_hits = re.subn(r'"bom-ref": *"' + re.escape(old_ref) + r'"', f'"bom-ref": "{root_ref}"', text, count=1)
if (serial_hits, stamp_hits, ref_hits) != (1, 1, 1):
    raise SystemExit(f"SBOM fields not found: serial={serial_hits} timestamp={stamp_hits} root_ref={ref_hits}")
open(path, "w", encoding="utf-8").write(text)
PY

# --- AppImage -------------------------------------------------------------
if command -v appimagetool >/dev/null; then
    "$repo_root/scripts/package/build-appimage.sh" --version "$version" --out "$out"
else
    echo "AppImage skipped: appimagetool is not installed (CI builds it; see docs/PACKAGING.md)" >&2
fi

# --- Checksums ------------------------------------------------------------
(
    cd "$out"
    # `find` rather than globs: a missing AppImage must not make `ls` exit 2,
    # because `set -o pipefail` would then fail the whole build after every
    # artifact was written correctly.
    find . -maxdepth 1 -type f \
        \( -name 'devicelab*.tar.gz' -o -name 'devicelab*.deb' -o -name 'devicelab*.rpm' \
           -o -name 'devicelab*.AppImage' -o -name 'devicelab*.cdx.json' \) \
        -printf '%f\n' | sort | xargs -r sha256sum > SHA256SUMS
)
echo "artifacts in $out:"
ls -lh "$out" | sed '1d'
