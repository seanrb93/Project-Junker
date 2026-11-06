"""Lines up a stretch of two wavs by cross-correlation, then compares their spectra.
usage: wav_compare.py <a.wav> <a_start_s> <b.wav> <b_start_s> <seconds> [search_s]
Prints the best offset, correlation, and level in dB per band for each (left, right).
"""
import sys
import wave

import numpy as np


def load(p, start, dur):
    w = wave.open(p)
    w.setpos(int(start * 44100))
    a = np.frombuffer(w.readframes(int(dur * 44100)), dtype=np.int16).astype(float)
    return a[0::2], a[1::2]


ap, at, bp, bt, dur = sys.argv[1], float(sys.argv[2]), sys.argv[3], float(sys.argv[4]), float(sys.argv[5])
search = float(sys.argv[6]) if len(sys.argv) > 6 else 15
al, ar = load(ap, at, dur)
bl, br = load(bp, bt, dur + search)
n = len(bl) + len(al)
c = np.fft.irfft(np.fft.rfft(bl, n) * np.conj(np.fft.rfft(al, n)))
off = int(np.argmax(c[: len(bl)]))
bl2, br2 = bl[off : off + len(al)], br[off : off + len(al)]
m = min(len(al), len(bl2))
al, ar, bl2, br2 = al[:m], ar[:m], bl2[:m], br2[:m]
print(f"offset {off / 44100:.3f}s, correlation L {np.corrcoef(al, bl2)[0, 1]:.3f} R {np.corrcoef(ar, br2)[0, 1]:.3f}")
print(f"rms a L {al.std():.0f} R {ar.std():.0f}  b L {bl2.std():.0f} R {br2.std():.0f}")
edges = [0, 100, 200, 400, 800, 1600, 3200, 6400, 12800, 22050]
win = np.hanning(m)
fr = np.fft.rfftfreq(m, 1 / 44100)
for name, x, y in [("L", al, bl2), ("R", ar, br2)]:
    X, Y = np.abs(np.fft.rfft(x * win)) ** 2, np.abs(np.fft.rfft(y * win)) ** 2
    row = []
    for lo, hi in zip(edges, edges[1:]):
        s = (fr >= lo) & (fr < hi)
        row.append(f"{10 * np.log10((X[s].sum() + 1) / (Y[s].sum() + 1)):+5.1f}")
    print(name, "a-b dB per band", " ".join(row))
print("bands Hz:", edges)
# strongest spectral lines that one has and the other doesn't
X, Y = np.abs(np.fft.rfft(al * win)), np.abs(np.fft.rfft(bl2 * win))
bin_hz = fr[1]
w = max(1, int(5 / bin_hz))
kx = np.convolve(X, np.ones(w) / w, "same")
ky = np.convolve(Y, np.ones(w) / w, "same")
d = 20 * np.log10((kx + 1) / (ky + 1))
big = (kx + ky) > (kx + ky).max() * 0.05
idx = np.where(big)[0]
order = idx[np.argsort(-np.abs(d[idx]))][:400]
seen = []
for i in order:
    f = fr[i]
    if all(abs(f - g) > 15 for g, _ in seen):
        seen.append((f, d[i]))
    if len(seen) >= 12:
        break
print("largest differences at strong lines:", " ".join(f"{f:.0f}Hz:{v:+.1f}dB" for f, v in sorted(seen)))
