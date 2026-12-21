"""Draw the app icon, crates/poni/res/poni.ico: a lilac island (#D6CCFC) on a
dark rounded tile (#14111D), the same mark `brand::app_icon` draws in the app.
Pure Python (no Pillow): each size is supersampled and stored as a PNG entry."""
import struct, zlib, sys, pathlib

TILE = (0x14, 0x11, 0x1D)
LILAC = (0xD6, 0xCC, 0xFC)
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
SS = 4  # samples per pixel side


def inside_rrect(x, y, l, t, r, b, rad):
    if x < l or x > r or y < t or y > b:
        return False
    cx = min(max(x, l + rad), r - rad)
    cy = min(max(y, t + rad), b - rad)
    return (x - cx) ** 2 + (y - cy) ** 2 <= rad * rad


def render(n):
    tile = (0.0, 0.0, n, n, n * 0.225)
    pw, ph = n * 0.62, max(n * 0.2, 3.0)
    cx, cy = n / 2, n / 2 - n * 0.14
    pill = (cx - pw / 2, cy - ph / 2, cx + pw / 2, cy + ph / 2, ph / 2)
    rows = []
    for py in range(n):
        row = bytearray([0])
        for px in range(n):
            a_t = a_p = 0
            for sy in range(SS):
                for sx in range(SS):
                    x, y = px + (sx + 0.5) / SS, py + (sy + 0.5) / SS
                    if inside_rrect(x, y, *tile):
                        a_t += 1
                        if inside_rrect(x, y, *pill):
                            a_p += 1
            k = SS * SS
            if a_t == 0:
                row += bytes(4)
                continue
            f = a_p / a_t
            col = [round(TILE[i] * (1 - f) + LILAC[i] * f) for i in range(3)]
            row += bytes(col + [round(255 * a_t / k)])
        rows.append(bytes(row))
    raw = b"".join(rows)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def main(out):
    pngs = [render(n) for n in SIZES]
    head = struct.pack("<HHH", 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries, blobs = b"", b""
    for n, png in zip(SIZES, pngs):
        d = 0 if n >= 256 else n
        entries += struct.pack("<BBBBHHII", d, d, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
        blobs += png
    pathlib.Path(out).write_bytes(head + entries + blobs)
    print(f"wrote {out} ({offset} bytes)")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "crates/poni/res/poni.ico")
