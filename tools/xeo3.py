"""Shared helpers: find the FuelRod folder, read PE files and Microsoft's translated
xeo3_*.dll files, and disassemble ranges with objdump.

Set FUELROD_DIR if this repository is not inside the FuelRod folder, and OBJDUMP if an
x86-64 GNU objdump is not on PATH."""
import os, re, shutil, struct, subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
FUELROD = Path(os.environ.get('FUELROD_DIR', REPO.parent))
SIDELOAD = FUELROD / 'FuelRod-Sideload'          # Emu.exe, the Flash folder and the xeo3_*.dll files
WORK = REPO / 'work'                             # unpacked guest images; ignored by git
DASH = 'xeo3_b013d98e_e49728b9_39de6127_2d25d452_3bd3a2a6'      # Title.BackCompatDash.XEX
DASH_BASE = 0x92000000
KERNEL_DLL, KERNEL_BASE = 'xeo3_5d12c3b3_00175344', 0x80040000      # xboxkrnlce.bin


def objdump():
    for c in (os.environ.get('OBJDUMP'), shutil.which('objdump'), r'C:\Strawberry\c\bin\objdump.exe'):
        if c and os.path.exists(c):
            return c
    raise SystemExit('no objdump found; set OBJDUMP')


class PE:
    def __init__(self, path):
        self.path = str(path)
        d = self.d = Path(path).read_bytes()
        p, = struct.unpack_from('<I', d, 0x3c)
        self.timestamp, = struct.unpack_from('<I', d, p + 8)
        n, = struct.unpack_from('<H', d, p + 6)
        oh, = struct.unpack_from('<H', d, p + 20)
        o = p + 24
        self.base, = struct.unpack_from('<Q', d, o + 24)
        self.size, = struct.unpack_from('<I', d, o + 56)
        self.dirs = [struct.unpack_from('<II', d, o + 112 + 8 * i) for i in range(16)]
        self.sections = [(d[o + oh + 40 * i:o + oh + 40 * i + 8].rstrip(b'\0').decode(),)
                         + struct.unpack_from('<4I', d, o + oh + 40 * i + 8) for i in range(n)]
        self.exports = {}
        if self.dirs[0][0]:
            b = self.off(self.dirs[0][0])
            nn, af, an, ao = struct.unpack_from('<4I', d, b + 24)
            for i in range(nn):
                name = self.cstr(struct.unpack_from('<I', d, self.off(an) + 4 * i)[0])
                k, = struct.unpack_from('<H', d, self.off(ao) + 2 * i)
                self.exports[name], = struct.unpack_from('<I', d, self.off(af) + 4 * k)

    def off(self, rva):
        for _, vs, va, rs, ro in self.sections:
            if va <= rva < va + rs:
                return rva - va + ro
        raise ValueError('RVA %#x is not in the file' % rva)

    def cstr(self, rva):
        o = self.off(rva)
        return self.d[o:self.d.index(b'\0', o)].decode()

    def imports(self):
        """Yields (dll, function or ordinal, RVA of the pointer slot)."""
        o = self.off(self.dirs[1][0])
        while True:
            ilt, _, _, name, iat = struct.unpack_from('<5I', self.d, o)
            if not name:
                return
            i = 0
            while (t := struct.unpack_from('<Q', self.d, self.off(ilt or iat) + 8 * i)[0]):
                yield self.cstr(name), (t & 0xffff if t >> 63 else self.cstr((t & 0xffffffff) + 2)), iat + 8 * i
                i += 1
            o += 20

    def image(self):
        """The file laid out as it is in memory (no relocations applied)."""
        m = bytearray(self.size)
        m[:0x400] = self.d[:0x400]
        for _, vs, va, rs, ro in self.sections:
            m[va:va + rs] = self.d[ro:ro + rs]
        return m


class TranslatedDll(PE):
    """One of Microsoft's xeo3_*.dll files. `table` is [(guest offset, RVA)], sorted."""

    def __init__(self, path):
        super().__init__(path)
        # InitPrecompiledDll stores the table address, then takes first-8 and the end to get the count
        va = self.exports['InitPrecompiledDll']
        code = self.d[self.off(va):self.off(va) + 0x80]
        lea = []
        i = 0
        while len(lea) < 3:
            i = code.index(b'\x48\x8d', i)
            if code[i + 2] & 0xc7 == 5:
                lea.append(va + i + 7 + struct.unpack_from('<i', code, i + 3)[0])
            i += 3
        self.table_rva = lea[0]
        count = (lea[2] - lea[1]) // 8 - 1
        o = self.off(lea[0])
        self.table = [struct.unpack_from('<II', self.d, o + 8 * i) for i in range(count)]
        assert all(a[0] < b[0] for a, b in zip(self.table, self.table[1:]))

    def import_thunks(self):
        """Guest addresses of the import thunks, from PrecompiledImportTable."""
        o = self.off(self.exports['PrecompiledImportTable'])
        r = []
        while (a := struct.unpack_from('<I', self.d, o + 8 * len(r))[0]):
            r.append(a)
        return r


def dash_dlls(folder=None):
    """Microsoft's (main, _no) translations of the dashboard. They may be in FuelRod-Sideload."""
    f = Path(folder or SIDELOAD)
    return TranslatedDll(f / (DASH + '.dll')), TranslatedDll(f / (DASH + '_no.dll'))


def disasm(pe, rva, size):
    """[(rva, text)] from objdump. The last few entries may be cut by the window's end."""
    if size <= 0:
        return []
    o = subprocess.run([objdump(), '-d', '-M', 'intel', '--no-show-raw-insn',
                        '--start-address=%#x' % (pe.base + rva), '--stop-address=%#x' % (pe.base + rva + size),
                        pe.path], capture_output=True, text=True, check=True).stdout
    return [(int(m[1], 16) - pe.base, m[2].split('#')[0].strip())
            for l in o.splitlines() if (m := re.match(r'\s*([0-9a-f]+):\s+(\S.*)', l))]
