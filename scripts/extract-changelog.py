#!/usr/bin/env python3
"""Extracts a Keep a Changelog section for a given release tag into GitHub Release notes.

Examples:
    python3 scripts/extract-changelog.py v0.1.0
    python3 scripts/extract-changelog.py v0.1.0 --fallback-unreleased -o release_notes.md
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_CHANGELOG = REPO_ROOT / "CHANGELOG.md"
REPO_URL = "https://github.com/wuyexiong/outspike"

HEADING_RE = re.compile(r"^##\s+\[([^\]]+)\](?:\s*-\s*(\S+))?\s*$")
REF_LINK_RE = re.compile(r"^\[([^\]]+)\]:\s*(\S+)\s*$")

RELEASE_FOOTER = (
    "---\n\n"
    "### Install & Community\n\n"
    "- **Prebuilt Downloads**: Grab the installer or portable archive for macOS (`.dmg`), "
    "Windows (`Setup.exe` / `.zip`), or Linux (`.deb` / `.tar.gz`) in **Assets** below "
    "(with `.sha256` checksums). Every desktop package bundles the companion `outspike-cli` binary.\n"
    f"- **Feedback & Niche Packs**: Share upgrade feedback, custom Niche Packs, or creator workflows "
    f"in [GitHub Discussions]({REPO_URL}/discussions).\n"
    "- **Stay Updated**: If Outspike saves you time or `$29--$79/month` on YouTube research, "
    "give the repo a **Star**, click **Watch -> Releases**, or share this release with fellow creators."
)


def parse_changelog_sections(text: str) -> tuple[dict[str, str], dict[str, str]]:
    """Returns `(sections_by_key, reference_links_by_key)` from a Keep a Changelog document."""
    sections: dict[str, list[str]] = {}
    ref_links: dict[str, str] = {}
    current_key: str | None = None

    for raw_line in text.splitlines():
        ref_match = REF_LINK_RE.match(raw_line)
        if ref_match is not None:
            ref_links[ref_match.group(1).strip()] = ref_match.group(2).strip()
            continue

        heading_match = HEADING_RE.match(raw_line)
        if heading_match is not None:
            current_key = heading_match.group(1).strip()
            sections[current_key] = []
            continue

        if current_key is not None:
            sections[current_key].append(raw_line)

    cleaned = {k: "\n".join(lines).strip() for k, lines in sections.items()}
    return cleaned, ref_links


def extract_release_notes(
    changelog_text: str,
    tag: str,
    *,
    fallback_unreleased: bool = False,
    include_footer: bool = True,
) -> tuple[str, str]:
    """Extracts the Markdown release notes body for `tag`.

    Returns `(matched_section_key, markdown_body)`.
    """
    normalized = tag.strip()
    if normalized.startswith("refs/tags/"):
        normalized = normalized.removeprefix("refs/tags/")
    version = normalized.removeprefix("v")

    sections, ref_links = parse_changelog_sections(changelog_text)

    matched_key: str | None = None
    for candidate in (version, f"v{version}"):
        if candidate in sections and sections[candidate]:
            matched_key = candidate
            break

    if matched_key is None and fallback_unreleased:
        for candidate in ("Unreleased", "unreleased"):
            if candidate in sections and sections[candidate]:
                matched_key = candidate
                break

    if matched_key is None:
        raise ValueError(
            f"No non-empty section for '{version}' found in CHANGELOG.md "
            f"(available: {', '.join(sections.keys()) or 'none'})"
        )

    body = sections[matched_key]
    compare_url = ref_links.get(matched_key)
    if compare_url:
        body = f"{body}\n\n**Full Changelog**: {compare_url}"
    if include_footer:
        body = f"{body}\n\n{RELEASE_FOOTER}"

    return matched_key, f"{body}\n"


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Extract release notes for a version tag from Keep a Changelog CHANGELOG.md."
    )
    parser.add_argument("tag", help="Git tag or version string (e.g. v0.1.0 or 0.1.0).")
    parser.add_argument(
        "--changelog",
        type=pathlib.Path,
        default=DEFAULT_CHANGELOG,
        help="Path to CHANGELOG.md (defaults to repository root).",
    )
    parser.add_argument(
        "-o",
        "--output",
        type=pathlib.Path,
        default=None,
        help="Optional output file path (prints to stdout when omitted).",
    )
    parser.add_argument(
        "--fallback-unreleased",
        action="store_true",
        help="Fall back to the [Unreleased] section when the exact tag section is absent.",
    )
    parser.add_argument(
        "--no-footer",
        action="store_true",
        help="Omit the standard GitHub Release install/community/star footer.",
    )
    args = parser.parse_args()

    if not args.changelog.is_file():
        print(f"Changelog file not found: {args.changelog}", file=sys.stderr)
        return 1

    text = args.changelog.read_text(encoding="utf-8")
    try:
        matched_key, notes = extract_release_notes(
            text,
            args.tag,
            fallback_unreleased=args.fallback_unreleased,
            include_footer=not args.no_footer,
        )
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        return 1

    if matched_key.lower() == "unreleased":
        print(
            f"Warning: exact section for '{args.tag}' not found in {args.changelog.name}; "
            "using [Unreleased] fallback.",
            file=sys.stderr,
        )

    if args.output is not None:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(notes, encoding="utf-8")
        print(f"Wrote release notes from [{matched_key}] to {args.output}")
    else:
        sys.stdout.write(notes)

    return 0


if __name__ == "__main__":
    sys.exit(main())
