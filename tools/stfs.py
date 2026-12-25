"""Reads 360 content packages (STFS: CON, LIVE and PIRS files), such as title updates: their header fields
and the files inside. Read only.

  python tools/stfs.py <package> [--extract FOLDER]"""
import argparse, struct
from pathlib import Path

BLOCK = 0x1000
PER_TABLE = 0xAA                         # data blocks per level-0 hash table
PER_TABLE_1 = PER_TABLE * PER_TABLE      # data blocks per level-1 hash table


def int24le(d, o):
    return d[o] | d[o + 1] << 8 | d[o + 2] << 16


class Stfs:
    def __init__(self, path):
        self.d = d = Path(path).read_bytes()
        if d[:4] not in (b'CON ', b'LIVE', b'PIRS'):
            raise ValueError(f'{path}: not a 360 content package')
        (self.header_size, self.content_type, _, _, self.media_id, self.version, self.base_version,
         self.title_id) = struct.unpack_from('>IIIQIIII', d, 0x340)
        if struct.unpack_from('>I', d, 0x3a9)[0] != 0:       # descriptor type: 0 is STFS, 1 is SVOD
            raise ValueError(f'{path}: not an STFS package')
        v = 0x379
        separation = d[v + 2]
        self.table_blocks, = struct.unpack_from('<H', d, v + 3)
        self.table_block = int24le(d, v + 5)
        # a package whose hash tables come in pairs leaves room for the second copy
        self.shift = (~separation) & 1
        self.first = (self.header_size + BLOCK - 1) & ~(BLOCK - 1)
        self.display_name = d[0x411:0x411 + 0x80].decode('utf-16be', 'replace').split('\0')[0]
        self.files = self._file_table()

    def _backing(self, n):
        """The block in the file for data block n: hash tables sit between the data blocks."""
        b = (((n + PER_TABLE) // PER_TABLE) << self.shift) + n
        if n < PER_TABLE:
            return b
        b += ((n + PER_TABLE_1) // PER_TABLE_1) << self.shift
        return b if n < PER_TABLE_1 else b + (1 << self.shift)

    def _hash_entry(self, n):
        """The level-0 hash entry of data block n: SHA-1, status, the file's next block."""
        t = (n // PER_TABLE) * (PER_TABLE + (1 << self.shift))
        if n >= PER_TABLE:
            t += ((n // PER_TABLE_1) + 1) << self.shift
            if n >= PER_TABLE_1:
                t += 1 << self.shift
        return self.first + (t << 12) + (n % PER_TABLE) * 0x18

    def block(self, n):
        o = self.first + (self._backing(n) << 12)
        if o + BLOCK > len(self.d):
            raise ValueError(f'block {n} is past the end of the file')
        return self.d[o:o + BLOCK]

    def _next(self, n):
        o = self._hash_entry(n)
        if o + 0x18 > len(self.d):
            raise ValueError(f'the hash entry of block {n} is past the end of the file')
        return self.d[o + 0x15] << 16 | self.d[o + 0x16] << 8 | self.d[o + 0x17]

    def _blocks(self, start, count, consecutive):
        n = start
        for _ in range(count):
            yield self.block(n)
            n = n + 1 if consecutive else self._next(n)

    def _file_table(self):
        files, raw = [], b''.join(self._blocks(self.table_block, self.table_blocks, False))
        for o in range(0, len(raw), 0x40):
            e = raw[o:o + 0x40]
            flags = e[0x28]
            if not flags & 0x3f:
                break
            path, size = struct.unpack_from('>hI', e, 0x32)
            files.append({'name': e[:flags & 0x3f].decode('latin1'), 'directory': bool(flags & 0x80),
                          'consecutive': bool(flags & 0x40), 'blocks': int24le(e, 0x29),
                          'start': int24le(e, 0x2f), 'parent': path, 'size': size})
        for f in files:
            parts, p = [f['name']], f['parent']
            while p != -1:
                parts.insert(0, files[p]['name'])
                p = files[p]['parent']
            f['path'] = '/'.join(parts)
        return files

    def read(self, path):
        f = next((f for f in self.files if f['path'].lower() == path.lower() and not f['directory']), None)
        if f is None:
            raise KeyError(path)
        data = b''.join(self._blocks(f['start'], f['blocks'], f['consecutive']))
        return data[:f['size']]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('package', type=Path)
    p.add_argument('--extract', type=Path)
    a = p.parse_args()
    try:
        s = Stfs(a.package)
    except ValueError as error:
        raise SystemExit(str(error))
    print(f'{s.display_name}: type {s.content_type:08X}, title {s.title_id:08X}, media {s.media_id:08X}, '
          f'version {s.version:08X}, base version {s.base_version:08X}')
    for f in s.files:
        print(f'  {f["path"]}{"/" if f["directory"] else f"  {f["size"]} bytes"}')
        if a.extract and not f['directory']:
            target = a.extract / f['path']
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(s.read(f['path']))


if __name__ == '__main__':
    main()
