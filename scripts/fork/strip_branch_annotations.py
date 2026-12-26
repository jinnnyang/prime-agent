#!/usr/bin/env python3
"""Remove `// @fork-change` marker lines from the merged tree.

Run this on the integration branch after merging the feature branches and before
the fmt/clippy/test gates. A DELETE marker's adjacent duplicate blank line is
collapsed so the stripped tree stays rustfmt-clean.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

MARKER_RE = re.compile(r"^\s*//\s*@fork-change:\s*(?P<body>.*?)\s*$")


def git(root: Path, args: list[str]) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        ["git", *args],
        cwd=root,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if result.returncode != 0:
        raise SystemExit(f"git {' '.join(args)} failed:\n{result.stderr.strip()}")
    return result


def repo_root() -> Path:
    result = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if result.returncode != 0:
        raise SystemExit("not inside a git worktree")
    return Path(result.stdout.strip())


def marker_op(line: str) -> str | None:
    match = MARKER_RE.match(line)
    if match is None:
        return None
    fields = [field.strip() for field in match.group("body").split("|")]
    return fields[1] if len(fields) > 1 else ""


def strip_file(path: Path) -> int:
    with path.open("r", encoding="utf-8", newline="") as handle:
        lines = handle.readlines()
    skip: set[int] = set()
    removed = 0
    for index, line in enumerate(lines):
        op = marker_op(line)
        if op is None:
            continue
        removed += 1
        skip.add(index)
        if op == "DELETE" and index > 0 and index + 1 < len(lines):
            previous_blank = lines[index - 1].strip() == ""
            next_blank = lines[index + 1].strip() == ""
            if previous_blank and next_blank and (index - 1) not in skip:
                skip.add(index + 1)
    if removed:
        kept = [line for index, line in enumerate(lines) if index not in skip]
        with path.open("w", encoding="utf-8", newline="") as handle:
            handle.writelines(kept)
    return removed


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true", help="report without editing files")
    args = parser.parse_args()

    root = repo_root()
    files = git(root, ["ls-files", "--", "*.rs"]).stdout.splitlines()
    total = 0
    touched = 0
    for rel in files:
        path = root / rel
        if not path.is_file():
            continue
        if args.dry_run:
            text = path.read_text(encoding="utf-8", errors="replace")
            count = sum(1 for line in text.splitlines() if MARKER_RE.match(line))
        else:
            count = strip_file(path)
        if count:
            touched += 1
            total += count
    mode = "would remove" if args.dry_run else "removed"
    print(f"branch annotations: {mode} {total} marker(s) from {touched} file(s)")
    if not args.dry_run and total:
        print("run `cargo fmt --all --check` after stripping")
    return 0


if __name__ == "__main__":
    sys.exit(main())
