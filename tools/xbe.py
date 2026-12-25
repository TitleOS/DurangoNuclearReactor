"""Reads original Xbox executables (XBE): the header, the certificate, the sections, the entry point and
the kernel import thunks, and lays the image out as it is in memory.

  python tools/xbe.py <default.xbe>     prints what the file says, and the name of the DLL that the
                                        emulator wants for it (xefu_<SHA-1 of the signature>)"""
import hashlib, struct, sys
from pathlib import Path

# The entry point and the kernel thunk address are stored XORed with one of these keys. 'none' is for the
# package's copy of an XBE that the kernel takes without checking its signature (tools/og.py): the 360 side only
# removes the key when the signature checks out.
ENTRY_KEYS = {'retail': 0xA8FC57AB, 'debug': 0x94859D4B, 'beta': 0xE682F45B, 'none': 0}
THUNK_KEYS = {'retail': 0x5B6D40B6, 'debug': 0xEFB1F152, 'beta': 0x46437DCD, 'none': 0}


class Xbe:
    def __init__(self, path):
        d = self.d = Path(path).read_bytes()
        if d[:4] != b'XBEH':
            raise ValueError(f'{path}: not an XBE')
        self.base, self.headers_size, self.image_size, self.header_size, self.timestamp, cert, n, sections = \
            struct.unpack_from('<8I', d, 0x104)
        entry, = struct.unpack_from('<I', d, 0x128)
        thunk, = struct.unpack_from('<I', d, 0x158)
        self.kind = next((k for k, key in ENTRY_KEYS.items()
                          if self.base <= entry ^ key < self.base + self.image_size), 'retail')
        self.entry = entry ^ ENTRY_KEYS[self.kind]
        self.thunk = thunk ^ THUNK_KEYS[self.kind]
        c = cert - self.base
        self.title_id, = struct.unpack_from('<I', d, c + 8)
        self.title_name = d[c + 0xc:c + 0xc + 80].decode('utf-16le').split('\0')[0]
        self.regions, self.ratings, self.disc, self.version = struct.unpack_from('<4I', d, c + 0xa0)
        self.sections = []
        for i in range(n):
            o = sections - self.base + 0x38 * i
            flags, va, vsize, raw, rsize, name = struct.unpack_from('<6I', d, o)
            self.sections.append((self.cstr(name), flags, va, vsize, raw, rsize))
        self.dll_name = 'xefu_' + '_'.join('%08x' % v for v in struct.unpack('<5I', hashlib.sha1(d[4:0x104]).digest()))

    def cstr(self, va):
        o = va - self.base
        return self.d[o:self.d.index(b'\0', o)].decode('latin1')

    def code_ranges(self):
        """(va, size) of the sections marked executable (flag 4)."""
        return [(va, vsize) for name, flags, va, vsize, raw, rsize in self.sections if flags & 4]

    def image(self):
        """The image from its base: the headers, then every section at its address."""
        m = bytearray(self.image_size)
        m[:self.headers_size] = self.d[:self.headers_size]
        for name, flags, va, vsize, raw, rsize in self.sections:
            m[va - self.base:va - self.base + min(rsize, vsize)] = self.d[raw:raw + min(rsize, vsize)]
        return m

    def kernel_imports(self):
        """[(thunk address, kernel export ordinal)] from the thunk table, which ends with 0."""
        im, r = self.image(), []
        while (v := struct.unpack_from('<I', im, self.thunk - self.base + 4 * len(r))[0]):
            r.append((self.thunk + 4 * len(r), v & 0x7fffffff))
        return r


def main():
    if len(sys.argv) != 2 or sys.argv[1] in ('-h', '--help'):
        sys.exit(__doc__)
    x = Xbe(sys.argv[1])
    print(f'{x.title_name!r}, title ID {x.title_id:08X}, version {x.version:x}, {x.kind} keys')
    print(f'base {x.base:08x}, image {x.image_size:#x} bytes, entry {x.entry:08x}, kernel thunks {x.thunk:08x} '
          f'({len(x.kernel_imports())} imports)')
    for name, flags, va, vsize, raw, rsize in x.sections:
        print(f'  {name:10} {va:08x} {vsize:#9x} flags {flags:x}')
    print('the emulator wants', x.dll_name + '.dll')


if __name__ == '__main__':
    main()
