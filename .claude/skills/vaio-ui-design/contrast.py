#!/usr/bin/env python3
"""WCAG contrast of two colours. Each colour is "oklch(L C H)" (L 0..1, C chroma, H degrees) or "#rrggbb".

Usage:  python3 contrast.py "oklch(0.78 0.16 40)" "oklch(0.2 0.02 40)"
Prints the sRGB hex each colour resolves to (out-of-gamut values are clipped) and the contrast ratio.
Thresholds: body text 4.5, large text and controls/icons/focus 3.0. Run it on every foreground/background
pair of a theme definition, in light and dark. Standard library only.
"""
import math
import re
import sys


def oklch_to_linear(L, C, H):
    a = C * math.cos(math.radians(H))
    b = C * math.sin(math.radians(H))
    l_ = L + 0.3963377774 * a + 0.2158037573 * b
    m_ = L - 0.1055613458 * a - 0.0638541728 * b
    s_ = L - 0.0894841775 * a - 1.2914855480 * b
    l, m, s = l_ ** 3, m_ ** 3, s_ ** 3
    rgb = (
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    )
    return tuple(min(1.0, max(0.0, c)) for c in rgb)


def encode(c):
    return 12.92 * c if c <= 0.0031308 else 1.055 * (c ** (1 / 2.4)) - 0.055


def decode(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def parse(text):
    text = text.strip()
    m = re.fullmatch(r"oklch\(\s*([\d.]+)\s+([\d.]+)\s+([\d.]+)\s*\)", text, re.I)
    if m:
        return oklch_to_linear(*(float(x) for x in m.groups()))
    m = re.fullmatch(r"#([0-9a-fA-F]{6})", text)
    if m:
        h = m.group(1)
        return tuple(decode(int(h[i:i + 2], 16) / 255) for i in (0, 2, 4))
    raise SystemExit(f"cannot parse colour: {text!r}")


def to_hex(linear):
    return "#" + "".join(f"{round(encode(c) * 255):02x}" for c in linear)


def luminance(linear):
    r, g, b = linear
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b):
    hi, lo = sorted((luminance(a), luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    a, b = parse(sys.argv[1]), parse(sys.argv[2])
    value = ratio(a, b)
    verdict = "AAA text" if value >= 7 else "AA text" if value >= 4.5 else "large text / controls only" if value >= 3 else "FAIL"
    print(f"{sys.argv[1]} -> {to_hex(a)}\n{sys.argv[2]} -> {to_hex(b)}\ncontrast {value:.2f}:1  {verdict}")


if __name__ == "__main__":
    main()
