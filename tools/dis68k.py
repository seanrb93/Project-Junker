"""Quick linear 68000 disassembly of a memory image.
usage: dis.py <image> <image_base_hex> <start_hex> <len_hex>
"""
import sys
import capstone

img = open(sys.argv[1], 'rb').read()
base = int(sys.argv[2], 16)
start = int(sys.argv[3], 16)
length = int(sys.argv[4], 16)
md = capstone.Cs(capstone.CS_ARCH_M68K, capstone.CS_MODE_M68K_000)
md.skipdata = True
o = start - base
for i in md.disasm(img[o:o + length], start):
    print('%06x  %-9s %-8s %s' % (i.address, i.bytes.hex(), i.mnemonic, i.op_str))
