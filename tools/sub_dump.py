"""Hex dump of SUBCODE.BIN by load address ($D400).
usage: sub_dump.py <hexaddr> <hexlen> [w]     w = also print 16-bit offset-table decoding against <hexaddr>
"""
import os
import sys

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
img = open(os.path.join(root, "work", "disc", "SUBCODE.BIN"), "rb").read()
base = 0xD400
addr = int(sys.argv[1], 16)
n = int(sys.argv[2], 16)
d = img[addr - base : addr - base + n]
for i in range(0, len(d), 16):
    row = d[i : i + 16]
    print(f"{addr + i:06x}  {row.hex(' '):<47}  {''.join(chr(c) if 32 <= c < 127 else '.' for c in row)}")
if len(sys.argv) > 3:
    for i in range(0, len(d) - 1, 2):
        v = int.from_bytes(d[i : i + 2], "big")
        v -= 0x10000 if v >= 0x8000 else 0
        print(f"[{i // 2:3d}] +{v:#x} -> ${addr + v:06x}")
