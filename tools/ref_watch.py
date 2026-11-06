"""Run the original game in the reference emulator and log changes of main-RAM words per frame.
usage: ref_watch.py <cue> <frames> <start_first> <start_period> <hexaddr,hexaddr,...> [png_dir png_every]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import libretro_ref as L

cue, frames, first, period = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
addrs = [int(a, 16) for a in sys.argv[5].split(',')]
png_dir = sys.argv[6] if len(sys.argv) > 6 else None
png_every = int(sys.argv[7]) if len(sys.argv) > 7 else 0
c = L.Core(os.path.abspath(cue))
last = {}
if png_dir:
    os.makedirs(png_dir, exist_ok=True)
for f in range(frames):
    p = 0
    if 300 <= f < 310 or (f >= first and (f - first) % period < 6):
        p = 1 << L.START
    c.pad = p
    c.run(1)
    ram = c.mem(2)
    # libretro exposes RAM byte-swapped per word
    now = {a: (ram[a & ~1] | (ram[(a & ~1) + 1] << 8)) for a in addrs}
    if now != last:
        print('f%d %s' % (f, ' '.join('%04x=%04x' % (a, v) for a, v in now.items())), flush=True)
        last = now
    if png_dir and png_every and f % png_every == png_every - 1:
        c.png(os.path.join(png_dir, 'f%05d.png' % (f + 1)))
