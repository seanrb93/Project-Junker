"""Splits a linear 68k listing into routines and data runs, and prints a map.

usage: listing_map.py <listing> [coverage.txt]

A routine starts at a call target. Long runs of undecodable lines or junk are reported as data.
"""
import re
import sys

lines = []
for l in open(sys.argv[1], encoding="utf8"):
    m = re.match(r"([0-9a-f]{6}) (\S+)\s*(.*)", l.rstrip())
    if m:
        lines.append((int(m[1], 16), m[2], m[3]))
cov = set()
if len(sys.argv) > 2:
    cov = {int(x, 16) for x in open(sys.argv[2]).read().split()}

pcs = {a for a, _, _ in lines}
targets = {}
for a, op, args in lines:
    if op in ("jsr", "bsr.w", "bsr.b"):
        m = re.match(r"\$([0-9a-f]+)(\(pc\))?(\.[wl])?$", args)
        if m:
            t = int(m[1], 16)
            if t in pcs:
                targets.setdefault(t, []).append(a)

JUNK = re.compile(r"^(\.byte|dc\.w|ori\.b|ori\.w)")


def is_junk(op):
    return bool(JUNK.match(op))


start = None
out = []
run = []
for i, (a, op, args) in enumerate(lines):
    if a in targets:
        out.append((a, "R", len(targets[a])))
    if op in (".byte", "dc.w"):
        run.append(a)

idx = {a: i for i, (a, _, _) in enumerate(lines)}
rt = sorted(targets)
rt.append(lines[-1][0] + 2)
total_cov = 0
for s, e in zip(rt, rt[1:]):
    i, j = idx[s], idx.get(e, len(lines))
    body = lines[i:j]
    c = sum(1 for a, _, _ in body if a in cov)
    total_cov += c
    junk = sum(1 for _, op, _ in body if is_junk(op))
    print(f"{s:06x} {e - s:6x} bytes {len(body):5d} ins  callers {len(targets[s]):3d}  cov {c:5d}  junk {junk:5d}")
print("routines", len(rt) - 1, "lines", len(lines), "covered", len(cov & pcs))
