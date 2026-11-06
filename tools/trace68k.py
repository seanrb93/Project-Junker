"""Recursive-descent 68000 disassembly of a memory image, following control flow only.

usage: trace68k.py <image> <base_hex> <entry_hex>[,<entry_hex>...] > listing

Jump tables of the form `move.w tbl(pc,dN.w),dN` + `jmp tbl(pc,dN.w)` and `jmp tbl(pc,dN.w)` to a `bra` list are followed:
word offsets relative to the table, read until they'd run into code already known. A line "; unresolved" marks indirect
jumps and calls it can't follow.
"""
import re
import struct
import sys

import capstone

img = open(sys.argv[1], "rb").read()
base = int(sys.argv[2], 16)
todo = [int(x, 16) for x in sys.argv[3].split(",")]
md = capstone.Cs(capstone.CS_ARCH_M68K, capstone.CS_MODE_M68K_000)
md.detail = False

seen = {}
tables = {}
unresolved = []


def word(a):
    o = a - base
    if 0 <= o < len(img) - 1:
        return struct.unpack(">H", img[o : o + 2])[0]
    return None


def inside(a):
    return 0 <= a - base < len(img)


def decode(a):
    o = a - base
    for i in md.disasm(img[o : o + 12], a, 1):
        return i
    return None


def target(op):
    m = re.fullmatch(r"\$([0-9a-f]+)(\.[wl])?", op.strip())
    return int(m[1], 16) if m else None


table_re = re.compile(r"\$([0-9a-f]+)\(pc, d(\d)\.w\)")
prev_table = None
while todo:
    a = todo.pop()
    while inside(a) and a not in seen and a & 1 == 0:
        i = decode(a)
        if i is None:
            seen[a] = (2, ".bad", f"{word(a):04x}")
            break
        seen[a] = (i.size, i.mnemonic, i.op_str)
        next_a = a + i.size
        mn = i.mnemonic
        if mn in ("rts", "rte", "illegal", "rtr"):
            break
        if mn in ("jmp", "jsr") or mn.startswith("bsr") or mn.startswith("bra") or (mn[0] == "b" and mn[1:3] in ("cc", "cs", "eq", "ne", "ge", "gt", "le", "lt", "hi", "ls", "mi", "pl", "vc", "vs")) or mn.startswith("db"):
            op = i.op_str.split(",")[-1]
            t = target(op)
            if t is not None:
                if inside(t):
                    todo.append(t)
                elif mn in ("jmp", "jsr"):
                    unresolved.append((a, mn, i.op_str, "external"))
            else:
                m = table_re.search(i.op_str)
                if m and mn == "jmp":
                    tb = int(m[1], 16)
                    entries = []
                    p = tb
                    limit = 512
                    known_low = None
                    while limit > 0 and inside(p):
                        w = word(p)
                        if w is None:
                            break
                        off = w - 0x10000 if w >= 0x8000 else w
                        t = tb + off
                        if t & 1 or not inside(t) or p in seen:
                            break
                        # the table can't run past the lowest target found so far
                        if known_low is not None and p >= known_low:
                            break
                        known_low = t if known_low is None else min(known_low, t)
                        entries.append(t)
                        p += 2
                        limit -= 1
                    tables[tb] = entries
                    todo.extend(entries)
                else:
                    unresolved.append((a, mn, i.op_str, "indirect"))
            if mn == "jmp" or mn.startswith("bra"):
                break
        a = next_a

last = None
for a in sorted(seen):
    if last is not None and a != last:
        print(f"; --- gap ${last:06x}..${a:06x} ({a - last} bytes)")
    size, mn, ops = seen[a]
    print(f"{a:06x} {mn:<8} {ops}")
    if a in tables:
        pass
    last = a + size
for t, e in sorted(tables.items()):
    print(f"; table ${t:06x}: " + " ".join(f"${x:06x}" for x in e))
for u in unresolved:
    print(f"; unresolved ${u[0]:06x} {u[1]} {u[2]} ({u[3]})")
print(f"; {len(seen)} instructions, {sum(s[0] for s in seen.values())} bytes", file=sys.stderr)
