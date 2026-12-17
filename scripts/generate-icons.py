#!/usr/bin/env python3
"""
Deterministic Zero-Dependency Geometric Radar App Icon Generator for Outspike.

Renders a 1024x1024 analytical-SDF anti-aliased PNG master icon (or accepts an
external high-resolution source PNG) and generates:
- `assets/icon.png` (512x512 RGBA PNG)
- `assets/icon.icns` (16pt..512pt @1x/@2x multi-resolution Apple ICNS bundle on macOS)
- `assets/icon.ico` (6-resolution 16/32/48/64/128/256 RGBA PNG-in-ICO for Windows)
"""

from __future__ import annotations

import math
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib


def clamp01(val: float) -> float:
    if val <= 0.0:
        return 0.0
    if val >= 1.0:
        return 1.0
    return val


def smoothstep(edge0: float, edge1: float, x: float) -> float:
    t = clamp01((x - edge0) / (edge1 - edge0))
    return t * t * (3.0 - 2.0 * t)


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def blend_over(
    dst_r: float,
    dst_g: float,
    dst_b: float,
    dst_a: float,
    src_r: float,
    src_g: float,
    src_b: float,
    src_a: float,
) -> tuple[float, float, float, float]:
    if src_a <= 0.0:
        return dst_r, dst_g, dst_b, dst_a
    if src_a >= 1.0:
        return src_r, src_g, src_b, 1.0
    inv = 1.0 - src_a
    out_a = src_a + dst_a * inv
    if out_a <= 1e-6:
        return 0.0, 0.0, 0.0, 0.0
    out_r = (src_r * src_a + dst_r * dst_a * inv) / out_a
    out_g = (src_g * src_a + dst_g * dst_a * inv) / out_a
    out_b = (src_b * src_a + dst_b * dst_a * inv) / out_a
    return out_r, out_g, out_b, out_a


def sd_rounded_box(px: float, py: float, hx: float, hy: float, r: float) -> float:
    qx = abs(px) - hx + r
    qy = abs(py) - hy + r
    out_dist = math.hypot(max(qx, 0.0), max(qy, 0.0))
    in_dist = min(max(qx, qy), 0.0)
    return out_dist + in_dist - r


def sd_segment(
    px: float, py: float, ax: float, ay: float, bx: float, by: float
) -> float:
    pax = px - ax
    pay = py - ay
    bax = bx - ax
    bay = by - ay
    denom = bax * bax + bay * bay
    h = 0.0 if denom <= 1e-9 else clamp01((pax * bax + pay * bay) / denom)
    return math.hypot(pax - bax * h, pay - bay * h)


ICO_SIZES: tuple[int, ...] = (16, 32, 48, 64, 128, 256)


def encode_rgba_png_bytes(width: int, height: int, raw_rows: bytearray) -> bytes:
    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag)
        crc = zlib.crc32(payload, crc) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    compressed = zlib.compress(bytes(raw_rows), level=9)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", compressed)
        + chunk(b"IEND", b"")
    )


def write_rgba_png(path: pathlib.Path, width: int, height: int, raw_rows: bytearray) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(encode_rgba_png_bytes(width, height, raw_rows))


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


def area_box_downsample_rgba(src_rows: bytearray, src_dim: int, dst_dim: int) -> bytearray:
    """Area-box resamples a filter-0 RGBA buffer to any smaller square size (including 48x48)."""
    src_stride = 1 + src_dim * 4
    dst_stride = 1 + dst_dim * 4
    out = bytearray(dst_dim * dst_stride)
    scale = src_dim / float(dst_dim)

    for dy in range(dst_dim):
        y0_f = dy * scale
        y1_f = (dy + 1) * scale
        y0 = int(math.floor(y0_f))
        y1 = min(src_dim, int(math.ceil(y1_f)))
        dst_row_off = dy * dst_stride
        out[dst_row_off] = 0

        for dx in range(dst_dim):
            x0_f = dx * scale
            x1_f = (dx + 1) * scale
            x0 = int(math.floor(x0_f))
            x1 = min(src_dim, int(math.ceil(x1_f)))

            acc_r = 0.0
            acc_g = 0.0
            acc_b = 0.0
            acc_a = 0.0
            total_w = 0.0

            for sy in range(y0, y1):
                wy = min(sy + 1.0, y1_f) - max(float(sy), y0_f)
                if wy <= 0.0:
                    continue
                row_off = sy * src_stride
                for sx in range(x0, x1):
                    wx = min(sx + 1.0, x1_f) - max(float(sx), x0_f)
                    if wx <= 0.0:
                        continue
                    w = wx * wy
                    idx = row_off + 1 + sx * 4
                    sa = src_rows[idx + 3] / 255.0
                    acc_r += src_rows[idx] * sa * w
                    acc_g += src_rows[idx + 1] * sa * w
                    acc_b += src_rows[idx + 2] * sa * w
                    acc_a += sa * w
                    total_w += w

            dst_idx = dst_row_off + 1 + dx * 4
            if total_w > 0.0 and acc_a > 1e-9:
                out[dst_idx] = int(round(clamp01((acc_r / acc_a) / 255.0) * 255.0))
                out[dst_idx + 1] = int(round(clamp01((acc_g / acc_a) / 255.0) * 255.0))
                out[dst_idx + 2] = int(round(clamp01((acc_b / acc_a) / 255.0) * 255.0))
                out[dst_idx + 3] = int(round(clamp01(acc_a / total_w) * 255.0))

    return out


def render_master_1024_buffer() -> bytearray:
    size = 1024
    cx = 512.0
    cy = 512.0

    # Apple HIG icon bounds: 824x824 rounded squircle centered in 1024x1024
    half_body = 412.0
    corner_r = 186.0

    outer_ring_r = 286.0
    mid_ring_r = 192.0
    inner_ring_r = 98.0

    # Sweeping radar beam pointing to top-right outlier beacon (-38 deg in screen coords)
    beam_angle = math.radians(-38.0)
    bx_end = cx + math.cos(beam_angle) * outer_ring_r
    by_end = cy + math.sin(beam_angle) * outer_ring_r

    # Outlier beacon coordinates on mid/outer ring
    beacon_r = 224.0
    beacon_x = cx + math.cos(beam_angle) * beacon_r
    beacon_y = cy + math.sin(beam_angle) * beacon_r

    # 5 comparison upload bars inside lower center: 4 muted median bars + 1 tall blazing outlier bar
    bar_specs = [
        # (center_x, bottom_y, top_y, half_w, is_outlier)
        (356.0, 690.0, 616.0, 19.0, False),
        (422.0, 690.0, 594.0, 19.0, False),
        (488.0, 690.0, 624.0, 19.0, False),
        (554.0, 690.0, 586.0, 19.0, False),
        (634.0, 690.0, 366.0, 24.0, True),
    ]

    stride = 1 + size * 4
    buf = bytearray(size * stride)

    for y in range(size):
        row_offset = y * stride
        buf[row_offset] = 0  # PNG filter type 0 (None)
        py = y + 0.5
        dy = py - cy

        # Vertical gradient factor across body
        v_grad = clamp01((py - 100.0) / 824.0)

        for x in range(size):
            px = x + 0.5
            dx = px - cx

            # 1. Soft ambient drop shadow below squircle
            shadow_d = sd_rounded_box(dx, dy - 16.0, half_body, half_body, corner_r)
            r, g, b, a = 0.0, 0.0, 0.0, 0.0
            if shadow_d < 42.0:
                sh_alpha = 0.42 * (1.0 - smoothstep(-10.0, 42.0, shadow_d))
                r, g, b, a = 0.02, 0.03, 0.06, sh_alpha

            # 2. Squircle body mask
            body_d = sd_rounded_box(dx, dy, half_body, half_body, corner_r)
            body_cov = clamp01(0.5 - body_d)
            if body_cov > 0.0:
                # Deep obsidian-indigo background + subtle radial radar glow
                radial = math.hypot(dx, dy)
                bg_r = lerp(0.063, 0.035, v_grad)
                bg_g = lerp(0.094, 0.051, v_grad)
                bg_b = lerp(0.165, 0.094, v_grad)

                # Ambient cyan core glow + warm outlier beacon glow
                core_glow = math.exp(-(radial * radial) / (2.0 * 290.0 * 290.0))
                bg_r += 0.020 * core_glow
                bg_g += 0.115 * core_glow
                bg_b += 0.165 * core_glow

                b_dist = math.hypot(px - beacon_x, py - beacon_y)
                beacon_glow = math.exp(-(b_dist * b_dist) / (2.0 * 135.0 * 135.0))
                bg_r += 0.24 * beacon_glow
                bg_g += 0.08 * beacon_glow
                bg_b += 0.03 * beacon_glow

                # 3. Conical radar sweep sector (-112 deg .. -38 deg)
                if radial <= outer_ring_r + 1.5 and radial > 6.0:
                    ang = math.atan2(dy, dx)
                    delta = (beam_angle - ang) % (2.0 * math.pi)
                    sweep_span = math.radians(76.0)
                    if delta <= sweep_span:
                        ang_fade = (1.0 - delta / sweep_span) ** 1.75
                        rad_mask = clamp01(0.5 - (radial - outer_ring_r))
                        sweep_a = 0.26 * ang_fade * rad_mask
                        bg_r = lerp(bg_r, 0.06, sweep_a)
                        bg_g = lerp(bg_g, 0.78, sweep_a)
                        bg_b = lerp(bg_b, 0.88, sweep_a)

                # 4. Crosshair axes (subtle technical grid)
                if radial <= outer_ring_r:
                    cross_d = min(abs(dx), abs(dy))
                    cross_cov = clamp01(1.1 - cross_d) * (1.0 - smoothstep(outer_ring_r - 24.0, outer_ring_r, radial))
                    if cross_cov > 0.0:
                        ca = 0.14 * cross_cov
                        bg_r = lerp(bg_r, 0.38, ca)
                        bg_g = lerp(bg_g, 0.56, ca)
                        bg_b = lerp(bg_b, 0.76, ca)

                # 5. Concentric radar rings
                for ring_r, ring_w, ring_op in (
                    (outer_ring_r, 2.2, 0.42),
                    (mid_ring_r, 1.6, 0.26),
                    (inner_ring_r, 1.4, 0.18),
                ):
                    rd = abs(radial - ring_r) - ring_w
                    rcov = clamp01(0.5 - rd)
                    if rcov > 0.0:
                        ra = ring_op * rcov
                        bg_r = lerp(bg_r, 0.22, ra)
                        bg_g = lerp(bg_g, 0.78, ra)
                        bg_b = lerp(bg_b, 0.92, ra)

                # 6. Active radar sweep leading arm
                arm_d = sd_segment(px, py, cx, cy, bx_end, by_end) - 2.6
                arm_cov = clamp01(0.5 - arm_d)
                if arm_cov > 0.0:
                    aa = 0.88 * arm_cov
                    bg_r = lerp(bg_r, 0.18, aa)
                    bg_g = lerp(bg_g, 0.92, aa)
                    bg_b = lerp(bg_b, 0.98, aa)

                # 7. Upload comparison bars (4 quiet baseline medians + 1 blazing outlier spike)
                for bx, bot_y, top_y, hw, is_outlier in bar_specs:
                    bh = (bot_y - top_y) * 0.5
                    bcy = (bot_y + top_y) * 0.5
                    bd = sd_rounded_box(px - bx, py - bcy, hw, bh, min(10.0, hw * 0.48))
                    bcov = clamp01(0.5 - bd)
                    if bcov > 0.0:
                        bt = clamp01((bot_y - py) / max(bot_y - top_y, 1.0))
                        if is_outlier:
                            # Vibrant flame-amber to hot-coral vertical gradient
                            cr = lerp(0.96, 1.00, bt)
                            cg = lerp(0.32, 0.64, bt)
                            cb = lerp(0.22, 0.16, bt)
                            bg_r = lerp(bg_r, cr, bcov)
                            bg_g = lerp(bg_g, cg, bcov)
                            bg_b = lerp(bg_b, cb, bcov)
                        else:
                            cr = lerp(0.18, 0.28, bt)
                            cg = lerp(0.26, 0.40, bt)
                            cb = lerp(0.38, 0.56, bt)
                            ba = 0.88 * bcov
                            bg_r = lerp(bg_r, cr, ba)
                            bg_g = lerp(bg_g, cg, ba)
                            bg_b = lerp(bg_b, cb, ba)

                # 8. Target lock ring & glowing center dot at Outlier Beacon
                lock_ring_d = abs(b_dist - 32.0) - 3.2
                lock_ring_cov = clamp01(0.5 - lock_ring_d)
                if lock_ring_cov > 0.0:
                    la = 0.95 * lock_ring_cov
                    bg_r = lerp(bg_r, 1.00, la)
                    bg_g = lerp(bg_g, 0.52, la)
                    bg_b = lerp(bg_b, 0.20, la)

                dot_cov = clamp01(0.5 - (b_dist - 12.5))
                if dot_cov > 0.0:
                    bg_r = lerp(bg_r, 1.00, dot_cov)
                    bg_g = lerp(bg_g, 0.86, dot_cov)
                    bg_b = lerp(bg_b, 0.42, dot_cov)

                # Radar origin hub dot
                hub_cov = clamp01(0.5 - (radial - 7.5))
                if hub_cov > 0.0:
                    bg_r = lerp(bg_r, 0.35, hub_cov)
                    bg_g = lerp(bg_g, 0.94, hub_cov)
                    bg_b = lerp(bg_b, 0.99, hub_cov)

                # 9. Crisp 1.8px inner metallic rim bevel along squircle border
                rim_d = abs(body_d + 1.8) - 1.2
                rim_cov = clamp01(0.5 - rim_d)
                if rim_cov > 0.0:
                    rim_light = lerp(0.34, 0.14, v_grad)
                    ra = 0.65 * rim_cov
                    bg_r = lerp(bg_r, rim_light * 0.75, ra)
                    bg_g = lerp(bg_g, rim_light * 0.95, ra)
                    bg_b = lerp(bg_b, rim_light * 1.35, ra)

                r, g, b, a = blend_over(
                    r,
                    g,
                    b,
                    a,
                    clamp01(bg_r),
                    clamp01(bg_g),
                    clamp01(bg_b),
                    body_cov,
                )

            idx = row_offset + 1 + x * 4
            buf[idx] = int(round(clamp01(r) * 255.0))
            buf[idx + 1] = int(round(clamp01(g) * 255.0))
            buf[idx + 2] = int(round(clamp01(b) * 255.0))
            buf[idx + 3] = int(round(clamp01(a) * 255.0))

    return buf


def render_master_1024(dest_png: pathlib.Path) -> bytearray:
    buf = render_master_1024_buffer()
    write_rgba_png(dest_png, 1024, 1024, buf)
    return buf


def resize_png_with_sips(src_png: pathlib.Path, dim: int, dest_png: pathlib.Path) -> bytes:
    subprocess.run(
        ["sips", "-z", str(dim), str(dim), str(src_png), "--out", str(dest_png)],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    return dest_png.read_bytes()


def try_import_pillow():
    try:
        from PIL import Image  # type: ignore[import-not-found]

        return Image
    except ImportError:
        return None


def resize_png_with_pillow(src_png: pathlib.Path, dim: int, dest_png: pathlib.Path) -> bytes:
    image_mod = try_import_pillow()
    if image_mod is None:
        raise RuntimeError(
            "Pillow is required to resample external PNG icons on non-macOS systems. "
            "Install it with: python3 -m pip install pillow"
        )
    with image_mod.open(src_png) as img:
        rgba = img.convert("RGBA")
        resampling = getattr(image_mod, "Resampling", image_mod)
        resized = rgba.resize((dim, dim), resampling.LANCZOS)
        resized.save(dest_png, format="PNG")
    return dest_png.read_bytes()


def build_assets(repo_root: pathlib.Path, source_png: pathlib.Path | None = None) -> None:
    assets_dir = repo_root / "assets"
    assets_dir.mkdir(parents=True, exist_ok=True)
    icon_png = assets_dir / "icon.png"
    icon_icns = assets_dir / "icon.icns"
    icon_ico = assets_dir / "icon.ico"

    has_sips = shutil.which("sips") is not None
    has_iconutil = shutil.which("iconutil") is not None
    has_pillow = try_import_pillow() is not None

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        master_1024 = tmp_path / "master_1024.png"
        master_buf: bytearray | None = None
        if source_png is not None:
            if not source_png.is_file():
                raise FileNotFoundError(f"Source icon PNG not found: {source_png}")
            shutil.copy2(source_png, master_1024)
        else:
            master_buf = render_master_1024(master_1024)

        ico_frames: list[tuple[int, bytes]] = []

        if has_sips:
            resize_png_with_sips(master_1024, 512, icon_png)
            for dim in ICO_SIZES:
                ico_frame_path = tmp_path / f"ico_{dim}.png"
                ico_frames.append((dim, resize_png_with_sips(master_1024, dim, ico_frame_path)))

            if has_iconutil:
                iconset_dir = tmp_path / "Outspike.iconset"
                iconset_dir.mkdir(parents=True, exist_ok=True)
                sizes = [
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
                ]
                for filename, px_dim in sizes:
                    target_file = iconset_dir / filename
                    if px_dim == 1024:
                        shutil.copy2(master_1024, target_file)
                    else:
                        resize_png_with_sips(master_1024, px_dim, target_file)

                subprocess.run(
                    ["iconutil", "-c", "icns", str(iconset_dir), "-o", str(icon_icns)],
                    check=True,
                )
        elif has_pillow:
            resize_png_with_pillow(master_1024, 512, icon_png)
            for dim in ICO_SIZES:
                ico_frame_path = tmp_path / f"ico_{dim}.png"
                ico_frames.append((dim, resize_png_with_pillow(master_1024, dim, ico_frame_path)))
        elif master_buf is not None:
            buf_512 = area_box_downsample_rgba(master_buf, 1024, 512)
            write_rgba_png(icon_png, 512, 512, buf_512)
            for dim in ICO_SIZES:
                resized_buf = area_box_downsample_rgba(master_buf, 1024, dim)
                ico_frames.append((dim, encode_rgba_png_bytes(dim, dim, resized_buf)))
        else:
            raise RuntimeError(
                "Cannot resample external PNG icon without macOS `sips` or Python `Pillow`. "
                "Install Pillow (`python3 -m pip install pillow`) and retry."
            )

        write_ico_from_pngs(icon_ico, ico_frames)


if __name__ == "__main__":
    root = pathlib.Path(__file__).resolve().parent.parent
    src = pathlib.Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else None
    build_assets(root, source_png=src)
    print("Generated assets/icon.png, assets/icon.ico, and platform icon bundles successfully.")
    sys.exit(0)
