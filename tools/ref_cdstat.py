"""Log the BIOS CDBSTAT source fields while the original game runs in the reference emulator.
usage: ref_cdstat.py <cue> <frames> <start_first> <start_period> <every>
PRG RAM sits at offset 0x380EE in the Genesis Plus GX savestate, byte-swapped per word.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import libretro_ref as L

cue, frames, first, period, every = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])
c = L.Core(os.path.abspath(cue))
BASE = 0x380EE
for f in range(frames):
    c.pad = (1 << L.START) if 300 <= f < 310 or (f >= first and (f - first) % period < 6) else 0
    c.run(1)
    if f % every == 0:
        st = c.state()
        def rd(a, n):
            o = BASE + (a & ~1)
            raw = st[o:o + n + 2]
            sw = bytes(raw[i ^ 1] for i in range(len(raw) // 2 * 2))
            return sw[a & 1:(a & 1) + n]
        print('f%d stat=%s blk=%s cmd=%s t787a=%s 7842=%s' % (f, rd(0x5AD2, 2).hex(), rd(0x5E80, 16).hex(' '), rd(0x5AC8, 10).hex(' '), rd(0x787A, 4).hex(), rd(0x7842, 2).hex()), flush=True)
