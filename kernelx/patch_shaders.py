"""patch_shaders.py <VGPUDX12.dll> <out.h>: makes the copy shaders that apply the 360's byte order.

Sixteen compute shaders in VGPUDX12.dll write finished frames to guest memory as 32-bit words, and none of them
swaps the bytes the way the copy asked for. This takes each one out of the DLL, disassembles it with the Windows
SDK's dxc, puts the swap in front of its one store, and assembles it again with its own root signature. kernelx.c
points VGPUDX12.dll's shader tables at the results. The output is made from Microsoft's shaders: do not publish it.

Where a shader finds the byte order (1: 8 in 16, 2: 8 in 32, 3: 16 in 32):
  color  bits 6-7 of cb0[3].y, the guest format word, which it is given already
  depth  bits 1-2 of cb0[4].z, which only says "write to memory" otherwise; kernelx.c adds them

It also makes four EDRAM save shaders (EDRAM_save_D24FS8_D24FS8_1X, 1XBOOST, 2X, 4X) that leave out their stores to
u1. They write the low bits of each depth there, a byte a sample, for the matching load to put back. VGPUDX12 binds
the EDRAM mirror buffer to u1 as well as u0 for every save, so those stores land at tile * 640 in the depth itself
and wipe out the first half of the tiles. The load reads those bits from a buffer of their own, which nothing writes
now, so it puts back zeros: the last 3 mantissa bits, or 8 for the smallest depths.

Those four, twelve more depth saves (D24FS8 ZEHigh and ZELow, a copy of one shader each, and D24S8) also
write 0 for the stencil. They read it from t1, and VGPUDX12 binds the depth view there too, so the integer load
returns the depth's float bits and the save ORs them into the depth word. I saw this in PIX: every depth that went
through the mirror came back as a few fixed values. Iron Man's explosions reload the depth after a half-size light
pass, and the main pass then failed its depth test everywhere and left the scene black. I have seen the D24FS8 saves
bound this way; the D24S8 ones read t1 the same way, but no game I captured uses them yet."""
import ctypes as C
import glob
import os
import re
import struct
import subprocess
import sys
import tempfile
import uuid

STAMP = 0x6b011a9d
POINTERS = [(0x7e0fe8, 'color')] + [(0x65fc90 + 0x20 * i, 'depth') for i in range(15)] + \
    [(rva, 'save') for rva in (0x511e18, 0x511e90, 0x511f08, 0x511f80)] + \
    [(rva, 'stencil2') for rva in (0x511e40, 0x511e68, 0x511eb8, 0x511ee0, 0x511f30, 0x511f58, 0x511fa8, 0x511fd0)] + \
    [(rva, 'stencil1') for rva in (0x511d78, 0x511da0, 0x511dc8, 0x511df0)]                 # RVAs of {address, size}
SDK = os.path.dirname(os.environ.get('DXC') or sorted(glob.glob(r'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\dxc.exe'))[-1])     # DXC: another dxc.exe than the newest SDK's
ROW = {'color': (3, 1, 6), 'depth': (4, 2, 1)}                  # constant row, element, shift


def method(o, i, *types):
    f = C.cast(C.cast(o, C.POINTER(C.c_void_p))[0], C.POINTER(C.c_void_p))[i]
    return lambda *a: C.WINFUNCTYPE(C.c_long, C.c_void_p, *types)(f)(o, *a)


def create(dll, clsid, iid):
    out = C.c_void_p()
    hr = dll.DxcCreateInstance(uuid.UUID(clsid).bytes_le, uuid.UUID(iid).bytes_le, C.byref(out))
    if hr:
        raise SystemExit('DxcCreateInstance: %08x' % (hr & 0xffffffff))
    return out


def blob(o):
    at = C.WINFUNCTYPE(C.c_void_p, C.c_void_p)(C.cast(C.cast(o, C.POINTER(C.c_void_p))[0], C.POINTER(C.c_void_p))[3])(o)
    size = C.WINFUNCTYPE(C.c_size_t, C.c_void_p)(C.cast(C.cast(o, C.POINTER(C.c_void_p))[0], C.POINTER(C.c_void_p))[4])(o)
    return C.string_at(at, size)


def assemble(text):
    dll = C.WinDLL(os.path.join(SDK, 'dxcompiler.dll'))
    library = create(dll, '6245d6af-66e0-48fd-80b4-4d271796748c', 'e5204dc7-d18c-4c3c-bdfb-851673980fe7')
    assembler = create(dll, 'd728db68-f903-4f80-94cd-dccf76ec7151', '091f7a26-1c1f-4948-904b-e6e3a8a771d5')
    b, src, res, status, out = text.encode(), C.c_void_p(), C.c_void_p(), C.c_long(), C.c_void_p()
    if method(library, 6, C.c_char_p, C.c_uint32, C.c_uint32, C.c_void_p)(b, len(b), 65001, C.byref(src)):
        raise SystemExit('no blob')
    if method(assembler, 3, C.c_void_p, C.c_void_p)(src, C.byref(res)):
        raise SystemExit('the assembler failed')
    method(res, 3, C.c_void_p)(C.byref(status))
    if status.value:
        method(res, 5, C.c_void_p)(C.byref(out))
        raise SystemExit(blob(out).decode())
    method(res, 4, C.c_void_p)(C.byref(out))
    return blob(out)


def sign(b):
    """Validates a shader, which also fills in its hash: D3D12 takes it without developer mode then"""
    library = create(C.WinDLL(os.path.join(SDK, 'dxcompiler.dll')), '6245d6af-66e0-48fd-80b4-4d271796748c', 'e5204dc7-d18c-4c3c-bdfb-851673980fe7')
    validator = create(C.WinDLL(os.path.join(SDK, 'dxil.dll')), '8ca3e215-f728-4cf3-8cdd-88af917587a1', 'a6e82bd2-1fd7-4826-9811-2857e797f49a')
    shader, res, status, out = C.c_void_p(), C.c_void_p(), C.c_long(), C.c_void_p()
    if method(library, 7, C.c_char_p, C.c_uint32, C.c_uint32, C.c_void_p)(b, len(b), 0, C.byref(shader)):     # a copy it can write to
        raise SystemExit('no blob')
    if method(validator, 3, C.c_void_p, C.c_uint32, C.c_void_p)(shader, 1, C.byref(res)):
        raise SystemExit('the validator failed')
    method(res, 3, C.c_void_p)(C.byref(status))
    if status.value:
        method(res, 5, C.c_void_p)(C.byref(out))
        raise SystemExit(blob(out).decode())
    return blob(shader)


def dxc(*a):
    r = subprocess.run([os.path.join(SDK, 'dxc.exe'), '/nologo', *a], capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(r.stdout + r.stderr)
    return r.stdout


def swap(text, kind):
    """The shader's text with the bytes swapped before its one buffer store"""
    row, element, shift = ROW[kind]
    stores = re.findall(r'^ *call void @dx\.op\.bufferStore\.i32\(.*$', text, re.M)
    if len(stores) != 1:
        raise SystemExit('%d stores' % len(stores))
    handle = re.search(r'(%\d+) = call %dx\.types\.Handle @dx\.op\.createHandle\(i32 57, i8 2,', text)[1]
    values = [v for v in re.findall(r'i32 (%\d+)', stores[0])][1:]       # after the address
    if len(set(values)) != 1:
        raise SystemExit('stores more than one value: ' + stores[0])
    v = values[0]
    new = ['%%fr_row = call %%dx.types.CBufRet.i32 @dx.op.cbufferLoadLegacy.i32(i32 59, %%dx.types.Handle %s, i32 %d)' % (handle, row),
           '%%fr_word = extractvalue %%dx.types.CBufRet.i32 %%fr_row, %d' % element,
           '%%fr_shift = lshr i32 %%fr_word, %d' % shift,
           '%fr_order = and i32 %fr_shift, 3',
           '%%fr_a = lshr i32 %s, 8' % v, '%fr_b = and i32 %fr_a, 16711935',
           '%%fr_c = shl i32 %s, 8' % v, '%fr_d = and i32 %fr_c, -16711936',
           '%fr_e = or i32 %fr_b, %fr_d',
           '%fr_less = add i32 %fr_order, -1', '%fr_bytes = icmp ult i32 %fr_less, 2',          # 1 or 2
           '%%fr_f = select i1 %%fr_bytes, i32 %%fr_e, i32 %s' % v,
           '%fr_g = lshr i32 %fr_f, 16', '%fr_h = shl i32 %fr_f, 16', '%fr_i = or i32 %fr_g, %fr_h',
           '%fr_halves = icmp ugt i32 %fr_order, 1',                                            # 2 or 3
           '%fr_value = select i1 %fr_halves, i32 %fr_i, i32 %fr_f']
    store = re.sub(re.escape('i32 ' + v) + r'\b', 'i32 %fr_value', stores[0])
    return text.replace(stores[0], '\n'.join('  ' + x for x in new) + '\n' + store)


def no_extra(text):
    """The shader's text without its stores to u1 (UAV range 1)"""
    handle = re.search(r'(%\d+) = call %dx\.types\.Handle @dx\.op\.createHandle\(i32 57, i8 1, i32 1, i32 1,', text)[1]
    stores = re.findall(r'^ *call void @dx\.op\.bufferStore\.i32\(i32 69, %dx\.types\.Handle ' + re.escape(handle) + r',.*\n', text, re.M)
    if len(stores) != 3:
        raise SystemExit('%d stores to u1' % len(stores))
    for x in stores:
        text = text.replace(x, '', 1)
    return text


def no_stencil(text, count=2):
    """The shader's text with 0 for each stencil it reads from t1 (SRV range 1)"""
    handle = re.search(r'(%\d+) = call %dx\.types\.Handle @dx\.op\.createHandle\(i32 57, i8 0, i32 1, i32 1,', text)[1]
    loads = re.findall(r'^ *(%\d+) = call %dx\.types\.ResRet\.i32 @dx\.op\.textureLoad\.i32\(i32 66, %dx\.types\.Handle ' + re.escape(handle) + ',', text, re.M)
    if len(loads) != count:
        raise SystemExit('%d stencil loads' % len(loads))
    for n, x in enumerate(loads):
        line = re.search(r'^ *(%\d+) = extractvalue %dx\.types\.ResRet\.i32 ' + re.escape(x) + r', 0\n', text, re.M)
        if not line:
            raise SystemExit('no stencil value from ' + x)
        text = text.replace(line[0], '  %%fr_stencil%d = extractvalue %%dx.types.ResRet.i32 %s, 0\n  %s = and i32 %%fr_stencil%d, 0\n'
                            % (n, x, line[1], n), 1)
    return text


def main(dll, out):
    d = open(dll, 'rb').read()
    pe = struct.unpack_from('<I', d, 0x3c)[0]
    if struct.unpack_from('<I', d, pe + 8)[0] != STAMP:
        raise SystemExit('not the VGPUDX12.dll this is made for')
    base = struct.unpack_from('<Q', d, pe + 24 + 24)[0]
    sections = [struct.unpack_from('<4I', d, pe + 24 + struct.unpack_from('<H', d, pe + 20)[0] + 40 * i + 8) for i in range(struct.unpack_from('<H', d, pe + 6)[0])]

    def raw(rva):
        return next(rva - v + r for s, v, _, r in sections if v <= rva < v + s)
    code, table = [], []
    with tempfile.TemporaryDirectory() as t:
        old, rs, new, done = (os.path.join(t, n) for n in ('old', 'rs', 'new', 'done'))
        for rva, kind in POINTERS:
            at, size = struct.unpack_from('<QQ', d, raw(rva))
            b = d[raw(at - base):][:size]
            if b[:4] != b'DXBC' or struct.unpack_from('<I', b, 24)[0] != size:
                raise SystemExit('no shader at %x' % (at - base))
            open(old, 'wb').write(b)
            dxc('-dumpbin', old, '-extractrootsignature', '-Fo', rs)
            text = dxc('-dumpbin', old)
            if kind == 'save':
                text = no_stencil(no_extra(text))
            elif kind.startswith('stencil'):
                text = no_stencil(text, int(kind[-1]))
            else:
                text = swap(text, kind)
            open(new, 'wb').write(assemble(text))
            dxc('-dumpbin', new, '-setrootsignature', rs, '-Fo', done)
            b = sign(open(done, 'rb').read())
            if b[4:20] == bytes(16):
                raise SystemExit('the shader is not signed')
            table.append((rva, at - base, size, sum(map(len, code)), len(b)))
            code.append(b)
    code = b''.join(code)
    with open(out, 'w') as f:
        f.write('/* made by patch_shaders.py */\n#define SHADERS %d\n' % len(table))
        f.write('static const struct { DWORD pointer, old, old_size, at, size; } shader_table[SHADERS] = {\n')
        f.writelines('    {%#x, %#x, %d, %d, %d},\n' % x for x in table)
        f.write('};\nstatic const unsigned char shader_code[%d] = {' % len(code))
        f.writelines('%s%d,' % ('' if i % 24 else '\n', x) for i, x in enumerate(code))
        f.write('\n};\n')
    print('%s: %d shaders, %d bytes' % (out, len(table), len(code)))


if __name__ == '__main__':
    main(*sys.argv[1:])
