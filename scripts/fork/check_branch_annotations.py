#!/usr/bin/env python3
"""Validate `// @fork-change` annotations on a feature branch.

The marker grammar lives in docs/fork/branch-change-annotations.md. The check
compares the working branch against its base ref (default: origin/upstream-main),
requires a marker for every changed Rust hunk, validates every marker's fields
and branch slug, and rejects markers in non-source files.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

MARKER_RE = re.compile(r"^\s*//\s*@fork-change:\s*(?P<body>.*?)\s*$")
OPS = {"ADD", "MODIFY", "DELETE", "MOVE"}
DOC_EXCEPTION = "docs/fork/branch-change-annotations.md"


def git(root: Path, args: list[str], *, check: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        ["git", *args],
        cwd=root,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if check and result.returncode != 0:
        raise SystemExit(f"git {' '.join(args)} failed:\n{result.stderr.strip()}")
    return result


def repo_root() -> Path:
    result = git(Path.cwd(), ["rev-parse", "--show-toplevel"], check=False)
    if result.returncode != 0:
        raise SystemExit("not inside a git worktree")
    return Path(result.stdout.strip())


def current_branch(root: Path, explicit: str | None) -> str:
    if explicit:
        return explicit
    env_branch = os.environ.get("GITHUB_HEAD_REF")
    if env_branch:
        return env_branch
    result = git(root, ["symbolic-ref", "--short", "-q", "HEAD"], check=False)
    if result.returncode != 0:
        raise SystemExit("detached HEAD: pass --branch or set GITHUB_HEAD_REF")
    return result.stdout.strip()


def resolve_base(root: Path, explicit: str | None) -> str:
    base = explicit or os.environ.get("FORK_BASE_REF") or "origin/upstream-main"
    result = git(root, ["rev-parse", "--verify", "--quiet", f"{base}^{{commit}}"], check=False)
    if result.returncode != 0:
        raise SystemExit(f"base ref {base!r} does not exist (use --base or FORK_BASE_REF)")
    return base


def parse_marker(line: str, path: str, line_no: int, branch: str) -> list[str]:
    match = MARKER_RE.match(line)
    if match is None:
        raise ValueError(f"{path}:{line_no}: not a @fork-change marker")
    fields = [field.strip() for field in match.group("body").split("|")]
    if len(fields) not in (5, 6):
        raise ValueError(
            f"{path}:{line_no}: expected 5 fields (or 6 with origin=base:...); why must not contain |"
        )
    marker_branch, op, symbols, why, ref = fields[:5]
    if len(fields) == 6 and not fields[5].startswith("origin=base:"):
        raise ValueError(f"{path}:{line_no}: sixth field must be origin=base:<sha>:<path>:Lx-Ly")
    if marker_branch != branch:
        raise ValueError(
            f"{path}:{line_no}: marker names branch {marker_branch!r}, current branch is {branch!r}"
        )
    if op not in OPS:
        raise ValueError(f"{path}:{line_no}: unknown operation {op!r}")
    if not symbols.startswith("symbols=") or not symbols[len("symbols="):]:
        raise ValueError(f"{path}:{line_no}: missing symbols= value")
    if not why.startswith("why=") or not why[len("why="):]:
        raise ValueError(f"{path}:{line_no}: missing why= value")
    if not ref.startswith("ref=") or not ref[len("ref="):]:
        raise ValueError(f"{path}:{line_no}: missing ref= value")
    return fields


def changed_files(root: Path, merge_base: str) -> list[str]:
    result = git(root, ["diff", "--name-only", "--diff-filter=ACMR", merge_base, "HEAD"])
    return [line for line in result.stdout.splitlines() if line]


def validate_non_source_markers(root: Path, files: list[str]) -> list[str]:
    errors: list[str] = []
    for rel in files:
        if rel.endswith(".rs") or rel == DOC_EXCEPTION:
            continue
        path = root / rel
        if not path.is_file():
            continue
        try:
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        except OSError:
            continue
        for index, line in enumerate(lines, start=1):
            if MARKER_RE.match(line):
                errors.append(f"{rel}:{index}: @fork-change marker is only allowed in .rs files")
    return errors


def validate_all_markers(root: Path, branch: str) -> tuple[list[str], int]:
    errors: list[str] = []
    count = 0
    result = git(root, ["grep", "-n", "-I", "@fork-change:", "--", "*.rs"], check=False)
    if result.returncode not in (0, 1):
        raise SystemExit(f"git grep failed:\n{result.stderr.strip()}")
    for row in result.stdout.splitlines():
        parts = row.split(":", 2)
        if len(parts) != 3:
            continue
        path, line_no, text = parts
        if MARKER_RE.match(text) is None:
            continue
        count += 1
        try:
            parse_marker(text, path, int(line_no), branch)
        except ValueError as error:
            errors.append(str(error))
    return errors, count


def check_rust_hunks(root: Path, merge_base: str, branch: str) -> tuple[list[str], int]:
    errors: list[str] = []
    marker_cache: dict[str, list[int]] = {}

    def marker_lines(path: str) -> list[int]:
        if path not in marker_cache:
            file_path = root / path
            lines = file_path.read_text(encoding="utf-8", errors="replace").splitlines()
            marker_cache[path] = [
                index for index, line in enumerate(lines, start=1) if MARKER_RE.match(line) is not None
            ]
        return marker_cache[path]

    diff = git(
        root,
        [
            "diff",
            "--unified=0",
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            "--diff-filter=ACMR",
            merge_base,
            "HEAD",
            "--",
            "*.rs",
        ],
    )
    current_file: str | None = None
    changed_hunks = 0
    # The hunk header's new_start can point at a blank separator line the
    # branch added ahead of the block (an append after the last item). The
    # marker sits above the block's code, so skip those leading blank lines
    # before requiring the marker.
    pending: tuple[str, int, int, int, bool] | None = None

    def close_pending() -> None:
        nonlocal pending
        if pending is None:
            return
        file, old_start, new_start, leading_blank, _ = pending
        markers = marker_lines(file)
        covered = bool(markers) and (
            old_start == 0 or any(line <= new_start + leading_blank for line in markers)
        )
        if not covered:
            errors.append(
                f"{file}: changed hunk has no @fork-change marker above it "
                f"(@@ -{old_start} +{new_start} @@)"
            )
        pending = None

    for raw in diff.stdout.splitlines():
        if raw.startswith("diff --git ") or raw.startswith("\ No newline"):
            close_pending()
            current_file = None
            continue
        if raw.startswith("+++ "):
            target = raw[4:].strip()
            if target == "/dev/null":
                current_file = None
            elif target.startswith("b/"):
                current_file = target[2:]
            else:
                current_file = target
            continue
        if raw.startswith("@@ "):
            close_pending()
            if current_file is None:
                continue
            match = re.match(r"@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@", raw)
            if match is None:
                continue
            changed_hunks += 1
            pending = (current_file, int(match.group(1)), int(match.group(2)), 0, False)
            continue
        if pending is None:
            continue
        _file, _old, _new, leading_blank, seen_code = pending
        if not seen_code and raw.startswith("+") and not raw[1:].strip():
            pending = (_file, _old, _new, leading_blank + 1, False)
        elif raw.startswith("+") and raw[1:].strip():
            pending = (_file, _old, _new, leading_blank, True)
    close_pending()
    return errors, changed_hunks

def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", help="base ref to diff against (default: origin/upstream-main)")
    parser.add_argument("--branch", help="branch slug to require in markers")
    args = parser.parse_args()

    root = repo_root()
    branch = current_branch(root, args.branch)
    base = resolve_base(root, args.base)
    merge_base = git(root, ["merge-base", base, "HEAD"]).stdout.strip()
    if not merge_base:
        raise SystemExit(f"no merge base between {base} and HEAD")

    files = changed_files(root, merge_base)
    errors = validate_non_source_markers(root, files)
    marker_errors, marker_count = validate_all_markers(root, branch)
    errors.extend(marker_errors)
    hunk_errors, changed_hunks = check_rust_hunks(root, merge_base, branch)
    errors.extend(hunk_errors)

    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        print(f"branch annotations: {len(errors)} error(s)", file=sys.stderr)
        return 1
    print(
        f"branch annotations: ok ({marker_count} marker(s) in tree, "
        f"{changed_hunks} changed Rust hunks covered)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
