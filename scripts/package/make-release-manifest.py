#!/usr/bin/env python3
"""Build the update manifest for a set of packaged Linux release artifacts.

    scripts/package/make-release-manifest.py --dir dist --version 0.3.0 \
        --base-url https://updates.example/stable [--out dist/update.json]

Every `devicelab-<version>-linux-<arch>.tar.gz` in the directory becomes one
release entry. The size and SHA-256 are read from the file that will be
published, never copied from a build log. The manifest is written as compact,
stable JSON so its bytes can be signed afterwards with `devicelab update sign`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from datetime import date, datetime, timezone
from pathlib import Path

SEMVER = re.compile(r"^\d+\.\d+\.\d+(?:[-.][0-9A-Za-z.-]+)?$")
ARCHIVE = re.compile(r"^devicelab-(?P<version>.+)-linux-(?P<arch>x86_64|aarch64)\.tar\.gz$")


def fail(message: str) -> None:
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(2)


def digest(path: Path) -> tuple[int, str]:
    hasher = hashlib.sha256()
    length = 0
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            hasher.update(chunk)
            length += len(chunk)
    return length, hasher.hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dir", type=Path, required=True, help="directory with tarballs")
    parser.add_argument("--version", required=True, help="release version, for example 0.3.0")
    parser.add_argument(
        "--base-url",
        required=True,
        help="HTTPS prefix the archives will be served from",
    )
    parser.add_argument("--channel", default="stable", choices=["stable", "beta", "nightly"])
    parser.add_argument("--out", type=Path, help="manifest path (default: DIR/update.json)")
    parser.add_argument(
        "--updated",
        default=None,
        help="YYYY-MM-DD; defaults to the current UTC date",
    )
    args = parser.parse_args()

    if not SEMVER.match(args.version):
        fail(f"not a semantic version: {args.version!r}")
    if not args.base_url.startswith("https://"):
        fail("--base-url must be HTTPS; the updater refuses plain HTTP")
    if not args.base_url.endswith("/"):
        args.base_url += "/"

    directory = args.dir.resolve()
    if not directory.is_dir():
        fail(f"not a directory: {directory}")

    releases = []
    seen: set[str] = set()
    for path in sorted(directory.iterdir()):
        match = ARCHIVE.match(path.name)
        if not match or not path.is_file():
            continue
        if match.group("version") != args.version:
            fail(f"{path.name} belongs to version {match.group('version')}, not {args.version}")
        platform = f"linux-{match.group('arch')}"
        if platform in seen:
            fail(f"two archives for {platform}")
        seen.add(platform)
        length, sha256 = digest(path)
        if length == 0:
            fail(f"{path.name} is empty")
        releases.append(
            {
                "version": args.version,
                "channel": args.channel,
                "platform": platform,
                "url": args.base_url + path.name,
                "bytes": length,
                "sha256": sha256,
            }
        )

    if not releases:
        fail(f"no devicelab-{args.version}-linux-*.tar.gz in {directory}")

    updated = args.updated or date.today().isoformat()
    try:
        datetime.strptime(updated, "%Y-%m-%d")
    except ValueError:
        fail(f"--updated is not YYYY-MM-DD: {updated!r}")

    manifest = {
        "schema": 1,
        "updated": updated,
        "releases": sorted(releases, key=lambda entry: entry["platform"]),
    }
    destination = args.out or directory / "update.json"
    # Compact separators and a trailing newline: deterministic bytes for a
    # detached signature, while staying readable when pretty-printed later.
    text = json.dumps(manifest, separators=(",", ":"), sort_keys=False)
    destination.write_text(text + "\n", encoding="utf-8")
    print(f"wrote {destination} ({len(releases)} release(s))")
    for release in manifest["releases"]:
        print(
            f"  {release['platform']:<16} {release['bytes']:>12} B  {release['sha256']}"
        )
    print(f"generated {datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
