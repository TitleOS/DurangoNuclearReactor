"""add_forwarders.py <dll> <def>: adds a section with an export table that forwards every NAME=DLL.NAME line of the
.def file (the linker will not write these forwarders next to imports of the same DLL)."""
import struct, sys
path, deffile = sys.argv[1], sys.argv[2]
pairs = sorted((l.split('=')[0].strip(), l.split('=')[1].strip()) for l in open(deffile) if '=' in l)
d = bytearray(open(path, 'rb').read())
pe = struct.unpack_from('<I', d, 0x3c)[0]; opt = pe + 24
nsec = struct.unpack_from('<H', d, pe + 6)[0]; optsize = struct.unpack_from('<H', d, pe + 20)[0]
sh = opt + optsize
salign, falign = struct.unpack_from('<II', d, opt + 32)
last = [struct.unpack_from('<8sIIII', d, sh + 40 * i) for i in range(nsec)]
rva = max(va + vs for _, vs, va, _, _ in last); rva = (rva + salign - 1) & ~(salign - 1)
assert sh + 40 * (nsec + 1) <= struct.unpack_from('<I', d, opt + 60)[0], 'no room for a section header'
name = b'kernelx.dll'
n = len(pairs)
at, names_at, ords_at = 40, 40 + 4 * n, 40 + 8 * n
strings = bytearray(); str_at = ords_at + 2 * n
def put(s):
    pos = str_at + len(strings); strings.extend(s + b'\0'); return rva + pos
dll_rva = put(name)
nr = [put(a.encode()) for a, b in pairs]; fr = [put(b.encode()) for a, b in pairs]
body = struct.pack('<IIHHIIIIIII', 0, 0, 0, 0, dll_rva, 1, n, n, rva + at, rva + names_at, rva + ords_at)
body += b''.join(struct.pack('<I', r) for r in fr) + b''.join(struct.pack('<I', r) for r in nr)
body += b''.join(struct.pack('<H', i) for i in range(n)) + strings
raw = (len(body) + falign - 1) & ~(falign - 1)
fileat = (len(d) + falign - 1) & ~(falign - 1)
d += bytes(fileat - len(d)) + body + bytes(raw - len(body))
struct.pack_into('<8sIIIIIIHHI', d, sh + 40 * nsec, b'.fwd', len(body), rva, raw, fileat, 0, 0, 0, 0, 0x40000040)
struct.pack_into('<H', d, pe + 6, nsec + 1)
struct.pack_into('<I', d, opt + 56, (rva + len(body) + salign - 1) & ~(salign - 1))
struct.pack_into('<II', d, opt + 112, rva, len(body))
struct.pack_into('<I', d, opt + 64, 0)   # checksum
open(path, 'wb').write(d)
print(f'{path}: {n} forwarded exports')
