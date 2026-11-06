"""Reference-oracle harness: runs the ORIGINAL game in Genesis Plus GX (libretro) headlessly.
Used only for development/verification of the Rust port (frames, RAM, savestates). Not shipped.
"""
import ctypes as C, os, sys, struct
from ctypes import c_void_p, c_char_p, c_uint, c_int, c_size_t, c_bool, POINTER

CORE = r"D:\Emulators\Retroarch\cores\genesis_plus_gx_libretro.dll"
SYSDIR = r"D:\Emulators\Retroarch\system"
SAVEDIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "ref_saves")

ENV_CB = C.CFUNCTYPE(c_bool, c_uint, c_void_p)
VID_CB = C.CFUNCTYPE(None, c_void_p, c_uint, c_uint, c_size_t)
AUD_CB = C.CFUNCTYPE(c_size_t, c_void_p, c_size_t)
AUD1_CB = C.CFUNCTYPE(None, C.c_int16, C.c_int16)
POLL_CB = C.CFUNCTYPE(None)
IN_CB = C.CFUNCTYPE(C.c_int16, c_uint, c_uint, c_uint, c_uint)

class GameInfo(C.Structure):
    _fields_ = [("path", c_char_p), ("data", c_void_p), ("size", c_size_t), ("meta", c_char_p)]
class SysInfo(C.Structure):
    _fields_ = [("name", c_char_p), ("version", c_char_p), ("exts", c_char_p), ("need_fullpath", c_bool), ("block_extract", c_bool)]
class Geometry(C.Structure):
    _fields_ = [("bw", c_uint), ("bh", c_uint), ("mw", c_uint), ("mh", c_uint), ("ar", C.c_float)]
class Timing(C.Structure):
    _fields_ = [("fps", C.c_double), ("sr", C.c_double)]
class AV(C.Structure):
    _fields_ = [("geometry", Geometry), ("timing", Timing)]
class Var(C.Structure):
    _fields_ = [("key", c_char_p), ("value", c_char_p)]

# RetroPad ids
B, Y, SELECT, START, UP, DOWN, LEFT, RIGHT, A, X, L, R = range(12)

class Core:
    def __init__(self, cue):
        os.makedirs(SAVEDIR, exist_ok=True)
        self.dll = C.CDLL(CORE)
        self.cue = cue
        self.fmt = 0
        self.frame = None   # (w,h,bytes)
        self.pad = 0        # bitmask of RetroPad ids held
        self.audio = bytearray()
        self.keep = []
        self.sysdir = C.create_string_buffer(SYSDIR.encode())
        self.savedir = C.create_string_buffer(SAVEDIR.encode())
        self.vars = {b"genesis_plus_gx_bram": b"per game"}
        self._setup()
    def _env(self, cmd, data):
        cmd &= 0xFFFF
        if cmd == 9 or cmd == 31 or cmd == 30:  # system/save/content dir
            C.cast(data, POINTER(c_char_p))[0] = C.cast(self.sysdir if cmd != 31 else self.savedir, c_char_p)
            return True
        if cmd == 10:
            self.fmt = C.cast(data, POINTER(c_int))[0]; return True
        if cmd == 3:
            C.cast(data, POINTER(c_bool))[0] = True; return True
        if cmd == 15:
            v = C.cast(data, POINTER(Var))[0]
            val = self.vars.get(v.key)
            if val is None: return False
            self._vbuf = C.create_string_buffer(val); v.value = C.cast(self._vbuf, c_char_p); return True
        if cmd == 17:
            C.cast(data, POINTER(c_bool))[0] = False; return True
        return False
    def _vid(self, data, w, h, pitch):
        if not data: return
        self.frame = (w, h, pitch, C.string_at(data, pitch * h))
    def _aud(self, data, frames):
        self.audio += C.string_at(data, frames * 4); return frames
    def _in(self, port, dev, idx, id_):
        if port == 0 and dev == 1: return 1 if (self.pad >> id_) & 1 else 0
        return 0
    def _setup(self):
        d = self.dll
        self._cbs = (ENV_CB(self._env), VID_CB(self._vid), AUD_CB(self._aud), AUD1_CB(lambda l, r: None), POLL_CB(lambda: None), IN_CB(self._in))
        d.retro_set_environment(self._cbs[0]); d.retro_set_video_refresh(self._cbs[1])
        d.retro_set_audio_sample_batch(self._cbs[2]); d.retro_set_audio_sample(self._cbs[3])
        d.retro_set_input_poll(self._cbs[4]); d.retro_set_input_state(self._cbs[5])
        d.retro_init()
        gi = GameInfo(self.cue.encode(), None, 0, None)
        if not d.retro_load_game(C.byref(gi)): raise RuntimeError("load_game failed")
        av = AV(); d.retro_get_system_av_info(C.byref(av)); self.av = av
        d.retro_get_memory_data.restype = c_void_p; d.retro_get_memory_size.restype = c_size_t
        d.retro_serialize_size.restype = c_size_t
    def run(self, n=1):
        for _ in range(n): self.dll.retro_run()
    def mem(self, id_):
        p = self.dll.retro_get_memory_data(id_); n = self.dll.retro_get_memory_size(id_)
        return C.string_at(p, n) if p else b""
    def state(self):
        n = self.dll.retro_serialize_size(); buf = C.create_string_buffer(n)
        self.dll.retro_serialize.argtypes = [c_void_p, c_size_t]
        assert self.dll.retro_serialize(buf, n); return bytes(buf)
    def png(self, path):
        from PIL import Image
        if not self.frame: return
        w, h, pitch, raw = self.frame
        if self.fmt == 2:   # RGB565
            import numpy as np
            a = np.frombuffer(raw, dtype='<u2').reshape(h, pitch // 2)[:, :w]
            r = ((a >> 11) & 31) * 255 // 31; g = ((a >> 5) & 63) * 255 // 63; b = (a & 31) * 255 // 31
            im = np.dstack([r, g, b]).astype('uint8')
        else:               # XRGB8888
            import numpy as np
            a = np.frombuffer(raw, dtype='u1').reshape(h, pitch)[:, :w * 4].reshape(h, w, 4)
            im = a[:, :, [2, 1, 0]]
        Image.fromarray(im).save(path)

if __name__ == "__main__":
    cue = sys.argv[1]; out = sys.argv[2]; frames = int(sys.argv[3])
    c = Core(cue)
    print("fmt", c.fmt, "geom", c.av.geometry.bw, c.av.geometry.bh, "fps", c.av.timing.fps, "sr", c.av.timing.sr)
    os.makedirs(out, exist_ok=True)
    for f in range(frames):
        c.run(1)
        if f % 60 == 59: c.png(os.path.join(out, f"f{f+1:05d}.png"))
    ram = c.mem(2); print("sysram", len(ram))
    open(os.path.join(out, "sysram.bin"), "wb").write(ram)
    st = c.state(); print("state", len(st)); open(os.path.join(out, "state.bin"), "wb").write(st)
