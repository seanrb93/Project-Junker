"""Records the reference emulator's sound and frames for comparison with the port.
usage: ref_audio.py <cue> <frames> <out.wav> [start_first start_period]
"""
import os
import sys
import wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import libretro_ref as L

cue, frames, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
first = int(sys.argv[4]) if len(sys.argv) > 4 else 900
period = int(sys.argv[5]) if len(sys.argv) > 5 else 300
c = L.Core(os.path.abspath(cue))
for f in range(frames):
    p = 0
    if 300 <= f < 310 or (f >= first and (f - first) % period < 6):
        p = 1 << L.START
    c.pad = p
    c.run(1)
w = wave.open(out, "wb")
w.setnchannels(2)
w.setsampwidth(2)
w.setframerate(44100)
w.writeframes(bytes(c.audio))
w.close()
print("samples", len(c.audio) // 4)
