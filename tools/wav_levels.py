"""Level and rough spectrum per stretch of a 16-bit stereo wav. usage: wav_levels.py <wav> [seconds_per_row]"""
import array
import math
import sys
import wave

w = wave.open(sys.argv[1])
step = float(sys.argv[2]) if len(sys.argv) > 2 else 5
rate = w.getframerate()
a = array.array("h")
a.frombytes(w.readframes(w.getnframes()))
n = len(a) // 2
row = int(step * rate)
for s in range(0, n, row):
    ch = a[s * 2 : (s + row) * 2]
    if not ch:
        break
    rms = math.sqrt(sum(x * x for x in ch) / len(ch))
    peak = max(abs(x) for x in ch)
    # high-frequency share: energy of first differences of the left channel
    left = ch[0::2]
    diff = math.sqrt(sum((left[i] - left[i - 1]) ** 2 for i in range(1, len(left))) / max(1, len(left) - 1))
    print(f"{s / rate:6.1f}s rms {rms:7.0f} peak {peak:6d} hf {diff:7.0f}")
