"""A fix to the command reader of the Xbox One emulator's graphics DLLs, VGPUDX11.dll and VGPUDX11TRIDENT.dll.

The reader runs the 360's command buffers. When a packet's length runs past the end of the buffer it is in, it logs
"packet out of buffer" and runs the packet anyway, then counts the bytes left below zero and reads on through
memory, taking whatever it finds there as commands. The 1888 dashboard's D3D gives some indirect buffers a size
that ends inside a packet (Create Profile: green garbage, then the emulator stops). The PC emulator's VGPUDX12 has
the same reader, and kernelx.dll fixes it the same way.

The reader has two loops that check a packet's length: one for the level it is reading, and one for the level it
returns to after a buffer ends. For each, the check's failure path now goes to code in the slack after the end of
.text: inside a called buffer (depth above 0) it takes the loop's own end-of-buffer path, which drops the rest of
the buffer and returns to the buffer that called it. In the ring buffer (depth 0) it runs the two instructions it
replaced and goes on as before, since a packet there can wrap around the end.

The DLL's security directory, its pointer into Catalog000.bin, is cleared: a changed Microsoft DLL with its old
page hashes does not load, one without them does.

  python tools/vgpu.py <package folder> [more folders ...]

make_game.py runs this itself on every Xbox One package it makes."""
import struct
from pathlib import Path

# RVAs. first/second: the failure path of each loop's check (mov eax,[r15+4] / mov eax,[r12+4], then the lea of the
# message); end: that loop's end-of-buffer code; message: the "packet out of buffer" string; cave: where ours goes
DLLS = {
    'VGPUDX11.dll': dict(first=0x34d93, first_end=0x34d2c, second=0x34d48, second_end=0x34d38, message=0xd4410,
                         cave=0xcfa40),
    'VGPUDX11TRIDENT.dll': dict(first=0x52115, first_end=0x520ae, second=0x520ca, second_end=0x520ba,
                                message=0xe0a40, cave=0xdba20),
}
FIRST = bytes.fromhex('418b4704488d15')         # mov eax,[r15+4]; lea rdx,[rip+...]
SECOND = bytes.fromhex('418b442404')            # mov eax,[r12+4]
SECURITY = 24 + 112 + 4 * 8                     # PE header to the security directory


def rel(at, to):
    return struct.pack('<i', to - at)


def code(r):
    """The two pieces of our code and the jumps to them, as {RVA: bytes}."""
    a = r['cave']
    first = bytearray()
    first += bytes.fromhex('41837a1000')        # cmp dword [r10+10h],0: the depth (r10 is the reader)
    first += bytes.fromhex('7409')              # je: the ring buffer
    first += bytes.fromhex('418b7210')          # mov esi,[r10+10h]: what the end-of-buffer code takes
    first += b'\xe9' + rel(a + len(first) + 5, r['first_end'])
    first += FIRST + rel(a + len(first) + 11, r['message'])      # the ring: what the jump took the place of
    first += b'\xe9' + rel(a + len(first) + 5, r['first'] + 11)
    b = a + (len(first) + 15 & ~15)
    second = bytearray()
    second += bytes.fromhex('85f6')             # test esi,esi: the depth of the buffer it went back to
    second += bytes.fromhex('7405')             # je: the ring buffer
    second += b'\xe9' + rel(b + len(second) + 5, r['second_end'])
    second += SECOND
    second += b'\xe9' + rel(b + len(second) + 5, r['second'] + 5)
    return {
        a: bytes(first), b: bytes(second),
        r['first']: b'\xe9' + rel(r['first'] + 5, a) + b'\x90' * 6,
        r['second']: b'\xe9' + rel(r['second'] + 5, b),
    }, b + len(second)


def sections(d):
    pe = struct.unpack_from('<I', d, 0x3c)[0]
    count, optional = struct.unpack_from('<H', d, pe + 6)[0], struct.unpack_from('<H', d, pe + 20)[0]
    return pe, [(pe + 24 + optional + 40 * k, *struct.unpack_from('<IIII', d, pe + 24 + optional + 40 * k + 8))
                for k in range(count)]


def fix(package):
    """Changes the package's copies of the DLLs. Returns the names of those it changed; one already changed stays."""
    changed = []
    for name, r in DLLS.items():
        path = Path(package) / name
        if not path.exists():
            continue
        d = bytearray(path.read_bytes())
        pe, secs = sections(d)
        header, vsize, va, rsize, raw = secs[0]          # .text
        offset = lambda rva: raw + rva - va
        pieces, end = code(r)
        if d[offset(r['first']):offset(r['first']) + 11] == pieces[r['first']]:
            continue                                     # done before
        lea = d[offset(r['first']):offset(r['first']) + 11]
        if (lea[:7] != FIRST or r['first'] + 11 + struct.unpack('<i', lea[7:])[0] != r['message']
                or d[offset(r['second']):offset(r['second']) + 5] != SECOND):
            raise SystemExit(f'{path}: not the build tools/vgpu.py knows (the reader\'s checks are not at '
                             f'RVA {r["first"]:x} and {r["second"]:x})')
        if not (va + vsize <= r['cave'] and end <= va + rsize) or any(d[offset(va + vsize):offset(end)]):
            raise SystemExit(f'{path}: no room after .text for the change')
        for rva, b in pieces.items():
            d[offset(rva):offset(rva) + len(b)] = b
        struct.pack_into('<I', d, header + 8, end - va)  # .text's VirtualSize, so that our code is mapped
        d[pe + SECURITY:pe + SECURITY + 8] = bytes(8)
        path.write_bytes(d)
        changed.append(name)
    return changed


if __name__ == '__main__':
    import sys
    if len(sys.argv) < 2 or {'-h', '--help'} & set(sys.argv[1:]):
        sys.exit(__doc__)
    for folder in sys.argv[1:]:
        print(folder, fix(folder) or 'nothing to change')
