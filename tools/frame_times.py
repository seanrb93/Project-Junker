"""Summarises the frame times in a SNATCHER_STATS log, and optionally the display's refresh rate.
usage: frame_times.py <stats.txt> [skip_seconds]
"""
import ctypes
import statistics
import sys
import time

skip = float(sys.argv[2]) if len(sys.argv) > 2 else 2.0
t = []
for line in open(sys.argv[1]):
    p = line.split()
    if p and p[0] == "t":
        t.append(float(p[2]))
t = [x for x in t if x >= skip]
d = [(b - a) * 1000 for a, b in zip(t, t[1:])]
if d:
    d2 = sorted(d)
    n = len(d2)
    ideal = 1000 / 59.9227
    print(f"{n} frames, average {sum(d) / n:.3f} ms = {1000 * n / sum(d):.2f} fps")
    print(f"interval min {d2[0]:.2f}  p5 {d2[n // 20]:.2f}  median {d2[n // 2]:.2f}  p95 {d2[n * 19 // 20]:.2f}  max {d2[-1]:.2f}  stdev {statistics.pstdev(d):.2f} ms")
    print(f"more than 2 ms off the ideal {ideal:.2f} ms: {100 * sum(abs(x - ideal) > 2 for x in d) / n:.1f}%; over 4 ms off: {100 * sum(abs(x - ideal) > 4 for x in d) / n:.1f}%")
    buckets = {}
    for x in d:
        buckets[round(x)] = buckets.get(round(x), 0) + 1
    print("ms histogram", {k: buckets[k] for k in sorted(buckets)})

dwm = ctypes.WinDLL("dwmapi")
v = []
for _ in range(121):
    dwm.DwmFlush()
    v.append(time.perf_counter())
iv = sorted((b - a) * 1000 for a, b in zip(v, v[1:]))
print(f"display: median {iv[60]:.3f} ms = {1000 / iv[60]:.2f} Hz (range {iv[0]:.2f}..{iv[-1]:.2f})")
