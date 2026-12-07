#!/usr/bin/env python3
"""Check relative Markdown links and the screenshot inventory.

Fails when a relative link points at a missing file, or when a screenshot in
docs/assets/screenshots is not mentioned by any Markdown document. External
links are not fetched; CI should not depend on the public network for docs.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKIP_DIRS = {".git", "target"}
LINK = re.compile(r"\[[^\]]*\]\(([^)]+)\)")


def markdown_files() -> list[Path]:
    files: list[Path] = []
    for path in ROOT.rglob("*.md"):
        if any(part in SKIP_DIRS for part in path.relative_to(ROOT).parts):
            continue
        files.append(path)
    return sorted(files)


def main() -> int:
    errors: list[str] = []
    documents = markdown_files()
    if not documents:
        print("no Markdown files found", file=sys.stderr)
        return 1

    text_by_file: dict[Path, str] = {}
    for path in documents:
        text_by_file[path] = path.read_text(encoding="utf-8")

    for path, text in text_by_file.items():
        for raw in LINK.findall(text):
            target = raw.strip().strip("<>")
            if target.startswith(("http://", "https://", "mailto:", "#")):
                continue
            target = target.split("#", 1)[0].strip()
            if not target:
                continue
            resolved = (path.parent / target).resolve()
            if not resolved.exists():
                errors.append(
                    f"{path.relative_to(ROOT)}: link target does not exist: {target}"
                )

    screenshots = ROOT / "docs" / "assets" / "screenshots"
    all_text = "\n".join(text_by_file.values())
    if screenshots.is_dir():
        for image in sorted(screenshots.glob("*.png")):
            if image.name not in all_text:
                errors.append(
                    f"docs/assets/screenshots/{image.name}: not referenced by any document"
                )

    if errors:
        print(f"{len(errors)} documentation problem(s):", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1

    print(
        f"documentation ok: {len(documents)} files, relative links resolve, "
        "screenshots are referenced"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
