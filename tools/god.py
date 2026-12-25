"""Extracts the disc inside a Games on Demand package (an SVOD package with a <name>.data folder of
Data0000, Data0001... files), such as the original Xbox games in Microsoft's back-compat packages.

  python tools/god.py <package> <out folder>

Only the "enhanced" layout of Microsoft's packages is handled: the disc's volume descriptor (sector 32)
is the first data block, and every 204 data blocks of 4 KB follow a hash block, after one master hash
block at the start of each data file."""
import struct, sys
from pathlib import Path

BLOCK, GROUP, PER_FILE = 0x1000, 204, 203 * 204
SECTOR = 0x800


class God:
    def __init__(self, package):
        self.files = sorted(Path(str(package) + '.data').iterdir())
        if not self.files:
            raise ValueError(f'{package}.data has no data files')
        if self.read(0x10000, 20) != b'MICROSOFT*XBOX*MEDIA':
            raise ValueError(f'{package}: no disc found at the start of the data')

    def read(self, offset, n):
        """n bytes of the disc image from offset."""
        out = bytearray()
        while n:
            block, inside = divmod(offset - 0x10000, BLOCK)
            index, b = divmod(block, PER_FILE)
            at = BLOCK + (b // GROUP + 1) * BLOCK + b * BLOCK + inside
            k = min(n, BLOCK - inside)
            with open(self.files[index], 'rb') as f:
                f.seek(at)
                out += f.read(k)
            offset += k
            n -= k
        return bytes(out)

    def walk(self, sector=None, size=None, path=''):
        """Yields (path, sector, size, is_folder) for everything on the disc."""
        if sector is None:
            sector, size = struct.unpack_from('<II', self.read(0x10000, SECTOR), 20)
        d = self.read(sector * SECTOR, size)
        stack = [0]
        while stack:
            o = stack.pop() * 4
            if o + 14 > len(d):
                continue
            left, right, sec, n, attr, length = struct.unpack_from('<HHIIBB', d, o)
            if left == 0xffff:
                continue
            name = d[o + 14:o + 14 + length].decode('latin1')
            if left:
                stack.append(left)
            if right:
                stack.append(right)
            yield path + name, sec, n, bool(attr & 0x10)
            if attr & 0x10 and n:
                yield from self.walk(sec, n, path + name + '/')

    def extract(self, out):
        out = Path(out)
        count = 0
        for name, sec, n, folder in self.walk():
            target = out / name
            if folder:
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            with open(target, 'wb') as f:
                for at in range(0, n, 0x100000):
                    f.write(self.read(sec * SECTOR + at, min(0x100000, n - at)))
            count += 1
        return count


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    print(God(sys.argv[1]).extract(sys.argv[2]), 'files')


if __name__ == '__main__':
    main()
