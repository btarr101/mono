#!/usr/bin/env python3
"""Print a coarse or zoomed ASCII view of a BMP window capture.

Usage:
    python bmp_ascii.py shot.bmp                 # 10px block overview
    python bmp_ascii.py shot.bmp x0 y0 x1 y1     # 1px ASCII of region
"""

import struct
import sys
from collections import Counter


def load_bmp(path):
    data = open(path, "rb").read()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bpp = struct.unpack_from("<H", data, 28)[0]
    stride = ((width * bpp + 31) // 32) * 4
    bytes_per_pixel = bpp // 8

    def get(x, y):
        row = (height - 1 - y) if height > 0 else y
        i = offset + row * stride + x * bytes_per_pixel
        return data[i + 2], data[i + 1], data[i]

    return width, abs(height), get


def category(r, g, b):
    lum = (r + g + b) // 3
    if r > 220 and g > 220 and b > 220:
        return "#"
    if lum > 180:
        return "*"
    if lum > 120:
        return "+"
    if lum > 70:
        return "."
    if lum > 40:
        return ","
    return " "


def main():
    path = sys.argv[1]
    width, height, get = load_bmp(path)

    if len(sys.argv) >= 6:
        x0, y0, x1, y1 = map(int, sys.argv[2:6])
        step = 1
    else:
        x0, y0, x1, y1 = 0, 0, width, height
        step = 10

    if len(sys.argv) < 6 or True:
        counts = Counter(get(x, y) for y in range(0, height, 2) for x in range(0, width, 2))
        print("top colors:", counts.most_common(10))

    for y in range(y0, min(y1, height), step):
        line = []
        for x in range(x0, min(x1, width), step):
            r = g = b = n = 0
            for yy in range(y, min(y + step, height)):
                for xx in range(x, min(x + step, width)):
                    rr, gg, bb = get(xx, yy)
                    r += rr
                    g += gg
                    b += bb
                    n += 1
            line.append(category(r // n, g // n, b // n))
        print(f"{y:4d} " + "".join(line))


if __name__ == "__main__":
    main()
