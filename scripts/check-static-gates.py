#!/usr/bin/env python3
"""Repository-wide static verification gates shared by local pre-commit checks and CI.

Enforces:
1. Zero-Emoji policy across tracked and untracked (non-ignored) text files:
   U+1F000..U+1FAFF, U+2600..U+27BF, and U+FE0F (1:1 with outspike_core::niche_presets::contains_forbidden_emoji).
2. Windows assets/icon.ico integrity and >= 6-frame PNG-in-ICO header/dimension parity (WIN-BC-02).
"""

from __future__ import annotations

import argparse
import pathlib
import re
import struct
import subprocess
import sys

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent

# Keep in 1:1 sync with crates/outspike-core/src/niche_presets.rs::contains_forbidden_emoji
FORBIDDEN_EMOJI_RE = re.compile(
    "["
    "\U0001F000-\U0001FAFF"
    "\U00002600-\U000027BF"
    "\U0000FE0F"
    "]"
)

BINARY_SUFFIXES = {
    ".bmp",
    ".deb",
    ".dll",
    ".dmg",
    ".dylib",
    ".exe",
    ".gif",
    ".gz",
    ".icns",
    ".ico",
    ".jpeg",
    ".jpg",
    ".otf",
    ".pdf",
    ".png",
    ".rpm",
    ".so",
    ".ttf",
    ".webp",
    ".woff",
    ".woff2",
    ".xz",
    ".zip",
}


def list_candidate_files(repo_root: pathlib.Path, tracked_only: bool) -> list[str]:
    cmd = ["git", "ls-files", "-z", "--cached"]
    if not tracked_only:
        cmd.extend(["--others", "--exclude-standard"])
    raw = subprocess.check_output(cmd, cwd=repo_root)
    seen: set[str] = set()
    ordered: list[str] = []
    for entry in raw.decode("utf-8", errors="surrogateescape").split("\x00"):
        if entry and entry not in seen:
            seen.add(entry)
            ordered.append(entry)
    return ordered


def check_zero_emoji(repo_root: pathlib.Path, tracked_only: bool) -> tuple[int, list[str]]:
    candidates = list_candidate_files(repo_root, tracked_only=tracked_only)
    scanned = 0
    violations: list[str] = []

    for rel in candidates:
        path = repo_root / rel
        if path.suffix.lower() in BINARY_SUFFIXES or not path.is_file() or path.is_symlink():
            continue
        data = path.read_bytes()
        if b"\x00" in data[:8192]:
            continue
        scanned += 1
        text = data.decode("utf-8", errors="ignore")
        for line_no, line in enumerate(text.splitlines(), 1):
            match = FORBIDDEN_EMOJI_RE.search(line)
            if match is not None:
                cp = ord(match.group(0))
                violations.append(f"{rel}:{line_no}: forbidden symbol U+{cp:04X}")

    return scanned, violations


def check_windows_ico(repo_root: pathlib.Path) -> tuple[int, int]:
    ico = repo_root / "assets" / "icon.ico"
    if not ico.is_file() or ico.stat().st_size < 22:
        raise ValueError("assets/icon.ico is missing or empty")

    data = ico.read_bytes()
    if data[:4] != b"\x00\x00\x01\x00":
        raise ValueError(f"assets/icon.ico has invalid magic header: {data[:4]!r}")

    count = struct.unpack_from("<H", data, 4)[0]
    if count < 6:
        raise ValueError(f"assets/icon.ico expected >= 6 frames, found {count}")

    for idx in range(count):
        w, h, _, _, _, _, size, off = struct.unpack_from("<BBBBHHII", data, 6 + idx * 16)
        frame = data[off : off + size]
        if not frame.startswith(b"\x89PNG\r\n\x1a\n"):
            raise ValueError(f"assets/icon.ico frame {idx} is not PNG")
        pw, ph = struct.unpack(">II", frame[16:24])
        ew, eh = (256 if w == 0 else w), (256 if h == 0 else h)
        if (pw, ph) != (ew, eh):
            raise ValueError(
                f"assets/icon.ico frame {idx} dimension mismatch: {(pw, ph)} != {(ew, eh)}"
            )

    return len(data), count


def main() -> int:
    parser = argparse.ArgumentParser(description="Run Outspike Zero-Emoji and Windows ICO static gates.")
    parser.add_argument(
        "--tracked-only",
        action="store_true",
        help="Scan only git-tracked files (default scans tracked + untracked non-ignored files).",
    )
    args = parser.parse_args()

    failed = False

    scanned, violations = check_zero_emoji(REPO_ROOT, tracked_only=args.tracked_only)
    if violations:
        for item in violations[:50]:
            print(item, file=sys.stderr)
        if len(violations) > 50:
            print(f"... and {len(violations) - 50} more violations.", file=sys.stderr)
        failed = True
    else:
        scope = "tracked" if args.tracked_only else "tracked + untracked"
        print(f"Verified Zero-Emoji policy across {scanned} {scope} text files.")

    try:
        byte_len, frame_count = check_windows_ico(REPO_ROOT)
        print(f"Verified assets/icon.ico ({byte_len} bytes, {frame_count} valid PNG frames).")
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        failed = True

    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
