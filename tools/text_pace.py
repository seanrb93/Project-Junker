"""Text-typing pace in the reference emulator: frames in which the text area (lines 140..200) changes, as runs.
usage: text_pace.py <cue> <frames> <first_start> <start_period>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import libretro_ref as L

cue, frames, first, period = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
c = L.Core(os.path.abspath(cue))
prev = None
runs = []
cur = None
for f in range(frames):
    p = 0
    if 300 <= f < 310 or (f >= first and (f - first) % period < 6):
        p = 1 << L.START
    c.pad = p
    c.run(1)
    w, h, _pitch, data = c.frame
    pitch = _pitch
    # data is bytes of this frame
    region = bytes(data[140 * pitch : 200 * pitch])
    if prev is not None and region != prev:
        if cur and f - cur[1] <= 12:
            cur[1] = f
            cur[2] += 1
        else:
            cur = [f, f, 1]
            runs.append(cur)
    prev = region
for r in runs:
    if r[2] >= 8:
        print(f"from {r[0]} to {r[1]}: {r[2]} changes over {r[1] - r[0] + 1} frames")
