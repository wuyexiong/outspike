#!/usr/bin/env python3
"""
Deterministic Zero-Dependency App Icon Asset Generator for Outspike.

Default invocation (no arguments):
  Reads the 4 locked 1024x1024 master PNGs under `assets/icons/masters/`:
    - `amber_ice-1024.png` (default primary app icon)
    - `obsidian-1024.png`  (alternate macOS icon)
    - `quartz-1024.png`    (alternate macOS icon)
    - `prism-1024.png`     (alternate macOS icon)
  And generates:
    - `assets/icon.png` (512x512 RGBA PNG from `amber_ice`)
    - `assets/icon.icns` (10-size Apple ICNS bundle on macOS from `amber_ice`)
    - `assets/icon.ico` (6-frame 16/32/48/64/128/256 RGBA PNG-in-ICO for Windows from `amber_ice`)
    - `assets/icons/{obsidian,quartz,prism}.icns` (macOS alternate ICNS bundles)
    - `assets/icons/previews/{amber_ice,obsidian,quartz,prism}.png` (128x128 UI previews)

Single-source override (`python3 scripts/generate-icons.py <source.png>`):
  Generates the primary default icon assets (`assets/icon.{png,icns,ico}` and
  `assets/icons/previews/amber_ice.png`) from `<source.png>`.
"""

from __future__ import annotations

import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile

ICO_SIZES: tuple[int, ...] = (16, 32, 48, 64, 128, 256)
PREVIEW_DIM: int = 128
DEFAULT_VARIANT: str = "amber_ice"
ICON_VARIANTS: tuple[str, ...] = ("amber_ice", "obsidian", "quartz", "prism")
ICONSET_SIZES: tuple[tuple[str, int], ...] = (
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
)


def write_ico_from_pngs(dest_ico: pathlib.Path, frames: list[tuple[int, bytes]]) -> None:
    """Writes a multi-resolution PNG-in-ICO container with zero external dependencies."""
    if not frames:
        raise ValueError("ICO requires at least one PNG frame")
    header = struct.pack("<HHH", 0, 1, len(frames))
    entries = bytearray()
    offset = 6 + 16 * len(frames)
    payloads = bytearray()

    for dim, png_bytes in frames:
        if not png_bytes.startswith(b"\x89PNG\r\n\x1a\n"):
            raise ValueError(f"Frame {dim}x{dim} is not a valid PNG payload")
        w_byte = 0 if dim >= 256 else dim
        h_byte = 0 if dim >= 256 else dim
        entries.extend(
            struct.pack(
                "<BBBBHHII",
                w_byte,
                h_byte,
                0,
                0,
                1,
                32,
                len(png_bytes),
                offset,
            )
        )
        payloads.extend(png_bytes)
        offset += len(png_bytes)

    dest_ico.parent.mkdir(parents=True, exist_ok=True)
    dest_ico.write_bytes(header + bytes(entries) + bytes(payloads))


def try_import_pillow():
    try:
        from PIL import Image  # type: ignore[import-not-found]

        return Image
    except ImportError:
        return None


def resize_png(src_png: pathlib.Path, dim: int, dest_png: pathlib.Path, use_sips: bool) -> bytes:
    dest_png.parent.mkdir(parents=True, exist_ok=True)
    if use_sips:
        subprocess.run(
            ["sips", "-z", str(dim), str(dim), str(src_png), "--out", str(dest_png)],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        return dest_png.read_bytes()

    image_mod = try_import_pillow()
    if image_mod is None:
        raise RuntimeError(
            "Cannot resample PNG icons without macOS `sips` or Python `Pillow`. "
            "Install Pillow (`python3 -m pip install pillow`) and retry."
        )
    with image_mod.open(src_png) as img:
        rgba = img.convert("RGBA")
        resampling = getattr(image_mod, "Resampling", image_mod)
        resized = rgba.resize((dim, dim), resampling.LANCZOS)
        resized.save(dest_png, format="PNG")
    return dest_png.read_bytes()


def optimize_png_file(png_path: pathlib.Path) -> None:
    """Lossily optimizes a PNG in-place with full 8-bit alpha via `pngquant` when installed."""
    if shutil.which("pngquant") is None or not png_path.is_file():
        return
    orig_size = png_path.stat().st_size
    if orig_size <= 4096:
        return
    tmp_out = png_path.with_suffix(".pq.png")
    try:
        res = subprocess.run(
            [
                "pngquant",
                "--quality=80-98",
                "--speed",
                "1",
                "--strip",
                "--force",
                "-o",
                str(tmp_out),
                str(png_path),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        if res.returncode == 0 and tmp_out.is_file() and tmp_out.stat().st_size < orig_size:
            tmp_out.replace(png_path)
    finally:
        if tmp_out.exists():
            tmp_out.unlink()


def optimize_icns_png_chunks(icns_path: pathlib.Path, tmp_path: pathlib.Path) -> None:
    """Compresses embedded PNG frames inside an Apple `.icns` container when `pngquant` is present."""
    if shutil.which("pngquant") is None or not icns_path.is_file():
        return
    data = icns_path.read_bytes()
    if len(data) < 8 or data[:4] != b"icns":
        return

    pos = 8
    chunks = bytearray()
    chunk_ix = 0
    while pos + 8 <= len(data):
        tag = data[pos : pos + 4]
        sz = struct.unpack(">I", data[pos + 4 : pos + 8])[0]
        if sz < 8 or pos + sz > len(data):
            return
        payload = data[pos + 8 : pos + sz]
        pos += sz

        if payload.startswith(b"\x89PNG\r\n\x1a\n") and len(payload) > 4096:
            src_png = tmp_path / f"icns_chunk_{chunk_ix}.png"
            src_png.write_bytes(payload)
            optimize_png_file(src_png)
            payload = src_png.read_bytes()
            chunk_ix += 1

        chunks.extend(tag)
        chunks.extend(struct.pack(">I", 8 + len(payload)))
        chunks.extend(payload)

    rebuilt = b"icns" + struct.pack(">I", 8 + len(chunks)) + bytes(chunks)
    if len(rebuilt) < len(data):
        icns_path.write_bytes(rebuilt)


def build_icns(
    master_1024: pathlib.Path,
    dest_icns: pathlib.Path,
    tmp_path: pathlib.Path,
    stem: str,
    use_sips: bool,
    has_iconutil: bool,
) -> bool:
    if not (use_sips and has_iconutil):
        return False

    iconset_dir = tmp_path / f"{stem}.iconset"
    iconset_dir.mkdir(parents=True, exist_ok=True)
    for filename, px_dim in ICONSET_SIZES:
        target_file = iconset_dir / filename
        if px_dim == 1024:
            shutil.copy2(master_1024, target_file)
        else:
            resize_png(master_1024, px_dim, target_file, use_sips=True)

    dest_icns.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["iconutil", "-c", "icns", str(iconset_dir), "-o", str(dest_icns)],
        check=True,
    )
    optimize_icns_png_chunks(dest_icns, tmp_path)
    return True


def build_primary_icon_assets(
    repo_root: pathlib.Path,
    source_png: pathlib.Path,
    tmp_path: pathlib.Path,
    use_sips: bool,
    has_iconutil: bool,
) -> None:
    if not source_png.is_file():
        raise FileNotFoundError(f"Primary source icon PNG not found: {source_png}")

    assets_dir = repo_root / "assets"
    previews_dir = assets_dir / "icons" / "previews"
    icon_png = assets_dir / "icon.png"
    icon_icns = assets_dir / "icon.icns"
    icon_ico = assets_dir / "icon.ico"

    resize_png(source_png, 512, icon_png, use_sips=use_sips)
    optimize_png_file(icon_png)
    preview_path = previews_dir / f"{DEFAULT_VARIANT}.png"
    resize_png(source_png, PREVIEW_DIM, preview_path, use_sips=use_sips)
    optimize_png_file(preview_path)

    ico_frames: list[tuple[int, bytes]] = []
    for dim in ICO_SIZES:
        ico_frame_path = tmp_path / f"primary_ico_{dim}.png"
        ico_frames.append((dim, resize_png(source_png, dim, ico_frame_path, use_sips=use_sips)))
    write_ico_from_pngs(icon_ico, ico_frames)

    build_icns(
        source_png,
        icon_icns,
        tmp_path,
        stem="OutspikePrimary",
        use_sips=use_sips,
        has_iconutil=has_iconutil,
    )


def build_assets(repo_root: pathlib.Path, source_png: pathlib.Path | None = None) -> None:
    has_sips = shutil.which("sips") is not None
    has_iconutil = shutil.which("iconutil") is not None
    has_pillow = try_import_pillow() is not None

    if not has_sips and not has_pillow:
        raise RuntimeError(
            "Cannot resample icon assets without macOS `sips` or Python `Pillow`. "
            "Install Pillow (`python3 -m pip install pillow`) and retry."
        )

    assets_dir = repo_root / "assets"
    masters_dir = assets_dir / "icons" / "masters"
    icons_dir = assets_dir / "icons"
    previews_dir = icons_dir / "previews"
    icons_dir.mkdir(parents=True, exist_ok=True)
    previews_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        if source_png is not None:
            build_primary_icon_assets(
                repo_root,
                source_png=source_png,
                tmp_path=tmp_path,
                use_sips=has_sips,
                has_iconutil=has_iconutil,
            )
            return

        # Default mode: build all 4 locked master variants from assets/icons/masters/
        for variant in ICON_VARIANTS:
            master_path = masters_dir / f"{variant}-1024.png"
            if not master_path.is_file():
                raise FileNotFoundError(
                    f"Missing master icon PNG for `{variant}`: {master_path}"
                )

            if variant == DEFAULT_VARIANT:
                build_primary_icon_assets(
                    repo_root,
                    source_png=master_path,
                    tmp_path=tmp_path,
                    use_sips=has_sips,
                    has_iconutil=has_iconutil,
                )
            else:
                preview_path = previews_dir / f"{variant}.png"
                resize_png(
                    master_path,
                    PREVIEW_DIM,
                    preview_path,
                    use_sips=has_sips,
                )
                optimize_png_file(preview_path)
                build_icns(
                    master_path,
                    icons_dir / f"{variant}.icns",
                    tmp_path,
                    stem=f"Outspike_{variant}",
                    use_sips=has_sips,
                    has_iconutil=has_iconutil,
                )


if __name__ == "__main__":
    root = pathlib.Path(__file__).resolve().parent.parent
    src = pathlib.Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else None
    build_assets(root, source_png=src)
    print(
        "Generated primary icon assets, 128x128 icon previews, and platform icon bundles successfully."
    )
    sys.exit(0)
