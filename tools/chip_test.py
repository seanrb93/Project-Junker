"""Compares the port's YM2612 and PSG with the reference emulator's, note by note.

Builds a small Mega Drive program that plays test notes, runs it on the reference, runs the same register writes through
`examples/chiptest.rs`, and compares the notes. The game's own instruments come from a register log (headless YMLOG=).

usage: chip_test.py <ym.log> <workdir> <path to chiptest.exe>
Writes nothing outside workdir. Dev tool: the ROM contains only this test program, no game data.
"""
import json
import os
import struct
import subprocess
import sys
import wave

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import libretro_ref as L

log, work, exe = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3])
os.makedirs(work, exist_ok=True)
NOTE_MS = 500
GAP_MS = 400
MS_LOOPS = 766  # dbf takes 10 cycles at 7.67 MHz


# ------------------------------------------------------------------ test list
def ym(table, port, reg, val):
    table.append((port, reg, val))


def load_patches():
    """Distinct instruments of the game at key-on, from a register log."""
    regs = {}
    out = {}
    for line in open(log):
        f, b, r, v = line.split()
        b, r, v = int(b), int(r, 16), int(v, 16)
        regs[(b, r)] = v
        if b == 0 and r == 0x28 and v & 0xF0:
            ch = v & 3
            bank = 1 if v & 4 else 0
            p = {}
            for base in (0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90):
                for slot in (0, 4, 8, 12):
                    p[base + slot] = regs.get((bank, base + slot + ch), 0)
            p[0xB0] = regs.get((bank, 0xB0 + ch), 0)
            hi, lo = regs.get((bank, 0xA4 + ch), 0), regs.get((bank, 0xA0 + ch), 0)
            key = tuple(sorted((k, v2) for k, v2 in p.items() if k & 0xF0 not in (0x40,)))
            if key not in out:
                out[key] = (p, hi, lo, v & 0xF0, f)
    return list(out.values())


tests = []
table = []


def wait(ms):
    table.append(("wait", ms))


patches = load_patches()
for i, (p, hi, lo, ops, f) in enumerate(patches):
    for k, v in sorted(p.items()):
        ym(table, 0, k, v)
    ym(table, 0, 0xB4, 0xC0)
    ym(table, 0, 0xA4, hi)
    ym(table, 0, 0xA0, lo)
    ym(table, 0, 0x28, ops)
    wait(NOTE_MS)
    ym(table, 0, 0x28, 0)
    wait(GAP_MS)
    tests.append(f"patch{i:02d} alg{p[0xB0] & 7} fb{(p[0xB0] >> 3) & 7} block{(hi >> 3) & 7} fnum{((hi & 7) << 8) | lo:04x} ops{ops:02x}")

# synthetic: what the patches may not cover. One carrier, algorithm 7.
def synth(name, b0=7, b4=0xC0, mul=1, dt=0, tl=0, ar=31, rs=0, d1=0, sl=0, d2=0, rr=15, hi=0x24, lo=0x3C, ssg=0, lfo=None):
    if lfo is not None:
        ym(table, 0, 0x22, lfo)
    for s in (0, 4, 8):
        ym(table, 0, 0x40 + s, 0x7F)
        ym(table, 0, 0x90 + s, 0)
    ym(table, 0, 0xB0, b0)
    ym(table, 0, 0xB4, b4)
    ym(table, 0, 0x3C, (dt << 4) | mul)
    ym(table, 0, 0x4C, tl)
    ym(table, 0, 0x5C, (rs << 6) | ar)
    ym(table, 0, 0x6C, d1)
    ym(table, 0, 0x7C, d2)
    ym(table, 0, 0x8C, (sl << 4) | rr)
    ym(table, 0, 0x9C, ssg)
    ym(table, 0, 0xA4, hi)
    ym(table, 0, 0xA0, lo)
    ym(table, 0, 0x28, 0xF0)
    wait(NOTE_MS)
    ym(table, 0, 0x28, 0)
    wait(GAP_MS)
    if lfo is not None:
        ym(table, 0, 0x22, 0)
    tests.append(name)


synth("sine A4")
for m in (0, 2, 3, 7, 15):
    synth(f"mul{m}", mul=m)
for d in (1, 2, 3, 5, 6, 7):
    synth(f"detune{d} high", dt=d, hi=0x3C, lo=0x3C)
synth("slow attack", ar=8)
synth("slow attack ks3", ar=8, rs=3, hi=0x3C)
synth("decay", d1=12, sl=4)
synth("decay2", d1=12, sl=4, d2=8)
for s in (8, 9, 10, 11, 12, 13, 14, 15):
    synth(f"ssg{s:x}", d1=20, ssg=s)
for depth in (1, 4, 7):
    synth(f"vibrato pms{depth}", b4=0xC0 | depth, lfo=0x08 | 5)
for depth in (1, 2, 3):
    synth(f"tremolo ams{depth}", b4=0xC0 | (depth << 4), d1=0x80, lfo=0x08 | 5)
for fb in (1, 3, 5, 7):
    # feedback is on operator 1: sound it through algorithm 7 with only operator 1 on
    ym(table, 0, 0xB0, (fb << 3) | 7)
    ym(table, 0, 0xB4, 0xC0)
    for s in (4, 8, 12):
        ym(table, 0, 0x40 + s, 0x7F)
    ym(table, 0, 0x30, 1)
    ym(table, 0, 0x40, 0)
    ym(table, 0, 0x50, 31)
    ym(table, 0, 0x60, 0)
    ym(table, 0, 0x70, 0)
    ym(table, 0, 0x80, 15)
    ym(table, 0, 0x90, 0)
    ym(table, 0, 0xA4, 0x24)
    ym(table, 0, 0xA0, 0x3C)
    ym(table, 0, 0x28, 0x10)
    wait(NOTE_MS)
    ym(table, 0, 0x28, 0)
    wait(GAP_MS)
    ym(table, 0, 0x40, 0x7F)
    tests.append(f"feedback{fb}")


def psg(*vals):
    for v in vals:
        table.append((4, v, 0))


for period in (0x3F0, 0x100, 0x40, 0x10, 0x4):
    psg(0x80 | (period & 15), period >> 4, 0x90)
    wait(NOTE_MS)
    psg(0x9F)
    wait(GAP_MS)
    tests.append(f"psg tone {period:03x}")
for vol in (4, 8, 12):
    psg(0x80, 0x10, 0x90 | vol)
    wait(NOTE_MS)
    psg(0x9F)
    wait(GAP_MS)
    tests.append(f"psg volume {vol}")
for mode in (0, 2, 4, 6):
    psg(0xE0 | mode, 0xF0)
    wait(NOTE_MS)
    psg(0xFF)
    wait(GAP_MS)
    tests.append(f"psg noise mode {mode}")
json.dump(table, open(os.path.join(work, "table.json"), "w"))


# ------------------------------------------------------------------ the program
def rom():
    code = bytearray()
    labels = {}
    fix = []

    def w(*words):
        for x in words:
            code.extend(struct.pack(">H", x))

    def bcc(op, label):
        # 16-bit displacement form: op is $6000/$6700/...
        w(op)
        fix.append((len(code), label))
        w(0)

    def here(name):
        labels[name] = len(code)

    w(0x46FC, 0x2700)  # move #$2700,sr
    w(0x1039, 0x00A1, 0x0001)  # move.b $A10001,d0
    w(0x0200, 0x000F)  # andi.b #$f,d0
    bcc(0x6700, "noTmss")
    w(0x23FC, 0x5345, 0x4741, 0x00A1, 0x4000)  # move.l #'SEGA',$A14000
    here("noTmss")
    w(0x33FC, 0x0100, 0x00A1, 0x1100)  # Z80 bus
    w(0x33FC, 0x0100, 0x00A1, 0x1200)
    w(0x43F9, 0x00A0, 0x4000)  # lea $A04000,a1
    tbl_fix = len(code) + 2
    w(0x41F9, 0, 0)  # lea table,a0
    here("loop")
    w(0x7000)  # moveq #0,d0
    w(0x1018)  # move.b (a0)+,d0
    w(0x1218)  # move.b (a0)+,d1
    w(0x1418)  # move.b (a0)+,d2
    w(0x0C00, 0x00FF)
    bcc(0x6700, "wait")
    w(0x0C00, 0x00FE)
    bcc(0x6700, "end")
    w(0x0C00, 0x0004)
    bcc(0x6700, "psg")
    here("busy1")
    w(0x0811, 0x0007)  # btst #7,(a1)
    bcc(0x6600, "busy1")
    w(0x1381, 0x0000)  # move.b d1,0(a1,d0.w)
    here("busy2")
    w(0x0811, 0x0007)
    bcc(0x6600, "busy2")
    w(0x1382, 0x0001)  # move.b d2,1(a1,d0.w)
    bcc(0x6000, "loop")
    here("psg")
    w(0x13C1, 0x00C0, 0x0011)  # move.b d1,$C00011
    bcc(0x6000, "loop")
    here("wait")
    w(0xE149)  # lsl.w #8,d1
    w(0x1202)  # move.b d2,d1
    here("waitOuter")
    w(0x343C, MS_LOOPS)  # move.w #n,d2
    here("waitInner")
    w(0x51CA, 0xFFFE)  # dbf d2,self
    bcc(0x51C9, "waitOuter")  # dbf d1,outer
    bcc(0x6000, "loop")
    here("end")
    w(0x60FE)
    here("rte")
    w(0x4E73)
    for at, label in fix:
        code[at : at + 2] = struct.pack(">h", labels[label] - at)

    t = bytearray()
    for e in table:
        if e[0] == "wait":
            t += bytes([0xFF, e[1] >> 8, e[1] & 255])
        else:
            port, reg, val = e
            t += bytes([port, reg, val])
    t += bytes([0xFE, 0, 0])

    base = 0x200
    tbl_addr = base + len(code)
    code[tbl_fix : tbl_fix + 4] = struct.pack(">I", tbl_addr)
    img = bytearray(base + len(code) + len(t))
    vec = [0x00FFFE00, base] + [base + labels["rte"]] * 62
    img[: 256] = b"".join(struct.pack(">I", v) for v in vec)
    head = b"SEGA MEGA DRIVE " + b" " * 16 + b"CHIP TEST".ljust(48) + b"CHIP TEST".ljust(48)
    img[0x100 : 0x100 + len(head)] = head
    img[0x1A0:0x1A8] = struct.pack(">II", 0, len(img) - 1)
    img[0x1A8:0x1B0] = struct.pack(">II", 0xFF0000, 0xFFFFFF)
    img[0x1F0:0x1F3] = b"JUE"
    img[base : base + len(code)] = code
    img[tbl_addr:] = t
    if len(img) & 1:
        img.append(0)
    return bytes(img)


rom_path = os.path.abspath(os.path.join(work, "chiptest.bin"))
open(rom_path, "wb").write(rom())
total_ms = sum(e[1] for e in table if e[0] == "wait")
frames = int(total_ms / 1000 * 60) + 300
print(f"{len(tests)} tests, {total_ms / 1000:.0f} s", flush=True)

c = L.Core(rom_path)
c.run(frames)
ref = np.frombuffer(bytes(c.audio), dtype=np.int16).astype(float)[0::2]
print("reference samples", len(ref), "peak", abs(ref).max(), flush=True)

subprocess.run([exe, os.path.join(work, "table.json"), os.path.join(work, "port.raw")], check=True)
port = np.fromfile(os.path.join(work, "port.raw"), dtype=np.int16).astype(float)[0::2]
print("port samples", len(port), "peak", abs(port).max(), flush=True)

# ------------------------------------------------------------------ compare
SR = 44100
# the reference's timing comes from the 68000 loop: find the first note, then step by the true length of a test
gate = np.abs(ref) > 60


def onsets(x):
    """starts of sound after at least 150 ms of silence"""
    env = np.convolve(np.abs(x), np.ones(64) / 64, "same") > 15
    out = []
    quiet = 0
    for i in range(0, len(env), 16):
        if env[i]:
            if quiet * 16 > SR * 0.15:
                out.append(i)
            quiet = 0
        else:
            quiet += 1
    return out


o_ref, o_port = onsets(ref), onsets(port)
print("notes found: reference", len(o_ref), "port", len(o_port), flush=True)
rows = []
n = int(SR * NOTE_MS / 1000 * 0.9)
# every test is one note then one gap, so a test's start is known from its number; the reference's loop runs ~0.1% long
scale = (o_ref[20] - o_ref[0]) / (o_port[20] - o_port[0])
print('reference time scale', scale)
pad = int(SR * 0.06)
for i, name in enumerate(tests):
    tp = int(i * (NOTE_MS + GAP_MS) / 1000 * SR)
    tr = int(o_ref[0] + (tp - o_port[0]) * scale)
    a = port[tp : tp + n]
    if tr < pad:
        print(name, 'too early to place')
        continue
    b = ref[max(tr - pad, 0) : tr + n + pad]
    if len(a) < n or len(b) < n:
        break
    N = len(a) + len(b)
    xc = np.fft.irfft(np.fft.rfft(b, N) * np.conj(np.fft.rfft(a, N)))
    lag = int(np.argmax(xc[: len(b) - len(a) + 1]))
    bb = b[lag : lag + n]
    aa = a[: len(bb)]
    m = len(aa)
    corr = float(np.corrcoef(aa, bb)[0, 1]) if aa.std() > 0 and bb.std() > 0 else 0.0
    ra, rb = aa.std(), bb.std()
    db = 20 * np.log10((ra + 1) / (rb + 1))
    F = np.fft.rfftfreq(m, 1 / SR)
    pa = np.abs(np.fft.rfft(aa * np.hanning(m)))
    pb = np.abs(np.fft.rfft(bb * np.hanning(m)))
    pa[:5] = 0
    pb[:5] = 0
    fa, fb = F[int(np.argmax(pa))], F[int(np.argmax(pb))]
    print(f"{name:42s} corr {corr:6.3f} level {db:+6.1f} dB  peak {fa:7.1f}/{fb:7.1f} Hz  rms {ra:6.0f}/{rb:6.0f}")
    if len(sys.argv) > 4 and any(name.startswith(k) for k in sys.argv[4].split(",")):
        step = int(SR * 0.04)
        ea = [int(aa[j : j + step].std()) for j in range(0, m - step, step)]
        eb = [int(bb[j : j + step].std()) for j in range(0, m - step, step)]
        print("   port", ea)
        print("   ref ", eb)
        if name.startswith("patch"):
            pp = patches[int(name[5:7])][0]
            print("   regs", " ".join(f"{k:02x}={v:02x}" for k, v in sorted(pp.items()) if k >= 0x30))
