#!/usr/bin/env python3
"""Rebuilds the studio's font files (TrueType) from the @fontsource WOFF files of the
TypeScript studio, with the unicode-range of each face, in CSS declaration order.

    python3 assets/fonts/woff-to-ttf.py <studio-ts>/node_modules/@fontsource assets/fonts
"""
import json, re, struct, sys, zlib
from pathlib import Path

FACES = {'space-grotesk': ('Space Grotesk', [300, 400, 500, 600, 700]), 'jetbrains-mono': ('JetBrains Mono', [400, 600])}


def woff_to_sfnt(data: bytes) -> bytes:
    sig, flavor, _length, num_tables = struct.unpack('>4sIIH', data[:14])
    assert sig == b'wOFF', 'not a WOFF 1 file'
    tables = []
    for i in range(num_tables):
        tag, off, comp, orig, checksum = struct.unpack('>4sIIII', data[44 + 20 * i:64 + 20 * i])
        raw = data[off:off + comp]
        tables.append((tag, checksum, zlib.decompress(raw) if comp < orig else raw))
    tables.sort(key=lambda t: t[0])
    power = 1
    while power * 2 <= num_tables:
        power *= 2
    out = bytearray(struct.pack('>IHHHH', flavor, num_tables, power * 16, power.bit_length() - 1, num_tables * 16 - power * 16))
    offset = 12 + 16 * num_tables
    body = bytearray()
    for tag, checksum, table in tables:
        out += struct.pack('>4sIII', tag, checksum, offset + len(body), len(table))
        body += table + b'\0' * (-len(table) % 4)
    return bytes(out + body)


def main(src: Path, dst: Path) -> None:
    faces = []
    for package, (family, weights) in FACES.items():
        for weight in weights:
            css = (src / package / f'{weight}.css').read_text()
            for block in re.findall(r'/\* ([\w-]+) \*/\s*@font-face \{(.*?)\}', css, re.S):
                name, body = block
                ranges = re.search(r'unicode-range: ([^;]+);', body).group(1)
                woff = src / package / 'files' / f'{name}.woff'
                ttf = dst / f'{name}.ttf'
                ttf.write_bytes(woff_to_sfnt(woff.read_bytes()))
                faces.append({'family': family, 'weight': weight, 'file': ttf.name, 'unicode_range': ranges})
    (dst / 'faces.json').write_text(json.dumps(faces, indent=1) + '\n')
    for package in FACES:
        (dst / f'{package}-OFL.txt').write_text((src / package / 'LICENSE').read_text())


if __name__ == '__main__':
    main(Path(sys.argv[1]), Path(sys.argv[2]))
