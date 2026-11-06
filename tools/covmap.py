"""Map an oracle coverage file (hex PCs, one per line) onto Ghidra function lists.
usage: covmap.py <cov.txt> <functions.idx.txt> [--missing]
"""
import sys, re, bisect

cov = sorted(int(l, 16) for l in open(sys.argv[1]) if l.strip())
funcs = []
for l in open(sys.argv[2]):
    m = re.match(r'([0-9a-f]+) (\S+) size=(\d+)', l)
    if m:
        funcs.append((int(m.group(1), 16), m.group(2), int(m.group(3))))
funcs.sort()
starts = [f[0] for f in funcs]
hit = {}
orphan = 0
for pc in cov:
    i = bisect.bisect_right(starts, pc) - 1
    if i >= 0 and pc < funcs[i][0] + funcs[i][2] + 0x400:
        hit.setdefault(funcs[i][0], 0)
        hit[funcs[i][0]] += 1
    else:
        orphan += 1
print('functions touched:', len(hit), 'of', len(funcs), ' orphan pcs:', orphan)
if '--missing' in sys.argv:
    for a, n, s in funcs:
        if a not in hit:
            print('not run: %06x %s size=%d' % (a, n, s))
else:
    for a, n, s in funcs:
        if a in hit:
            print('%06x %s size=%d hits=%d' % (a, n, s, hit[a]))
