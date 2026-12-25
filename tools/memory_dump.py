"""Copies of a running game's memory, from a package made with make_game.py --memory-dump (startup/dump.h).

  python tools/memory_dump.py take OUT.bin [--ppc] [--map | --range START SIZE] [--console IP]
                                                                     asks the kit for a dump and copies it here
  python tools/memory_dump.py regions DUMP.bin                       lists what the dump holds
  python tools/memory_dump.py find DUMP.bin HEX                      guest addresses of a byte string

The dump has every readable page of the guest's memory (original Xbox: the x86 side; --ppc: the 360 side) as
records of { u64 guest address, u64 size, bytes }. --map lists the regions only: their sizes have the top bit set and no
bytes follow. --range dumps part of the memory (hexadecimal guest addresses). It goes through the title's own T: drive, which the GDK's
xbcp reaches with /title. xbcp is in the GDK's bin folder."""
import argparse, os, struct, subprocess, tempfile, time
from pathlib import Path

XBCP = Path(os.environ.get('GameDK', r'C:\Program Files (x86)\Microsoft GDK')) / 'bin' / 'xbcp.exe'
KIT_DIR = r'xt:\fuelrod'


class Dump:
    def __init__(self, path):
        self.d = Path(path).read_bytes()
        self.regions = []                       # (guest address, size, offset in the file)
        at = 0
        while at + 16 <= len(self.d):
            addr, size = struct.unpack_from('<QQ', self.d, at)
            if size >> 63:                      # --map: no bytes
                self.regions.append((addr, size & ~(1 << 63), None))
                at += 16
                continue
            self.regions.append((addr, size, at + 16))
            at += 16 + size

    def read(self, addr, n):
        for a, size, off in self.regions:
            if off is not None and a <= addr and addr + n <= a + size:
                return self.d[off + addr - a:off + addr - a + n]
        return None

    def find(self, data, limit=50):
        hits = []
        for a, size, off in self.regions:
            if off is None:
                continue
            i = self.d.find(data, off, off + size)
            while i >= 0 and len(hits) < limit:
                hits.append(a + i - off)
                i = self.d.find(data, i + 1, off + size)
        return hits


def xbcp(console, *args):
    command = [str(XBCP), '/x:' + (console or '') + '/title', *args]    # /title: the game's partition
    return subprocess.run(command, capture_output=True, text=True)


def take(out, ppc, console, wait=1800, what=''):
    with tempfile.TemporaryDirectory() as folder:
        trigger = Path(folder) / 'dump_now'
        trigger.write_text(('ppc ' if ppc else 'og ') + what)
        before = time.time()
        r = xbcp(console, str(trigger), KIT_DIR + '\\dump_now')
        if r.returncode:
            raise SystemExit(f'xbcp could not copy the trigger to the kit: {(r.stdout + r.stderr).strip()}')
        while time.time() - before < wait:                      # the title deletes it when the dump is done
            time.sleep(3)
            if xbcp(console, KIT_DIR + '\\dump_now', str(Path(folder) / 'check')).returncode:
                break
        else:
            raise SystemExit('the kit did not take the dump; is the package made with --memory-dump running?')
        got = Path(folder) / 'got'
        got.mkdir()
        r = xbcp(console, KIT_DIR + '\\dump_*.bin', str(got))
        dumps = sorted(got.glob('dump_*.bin'))
        if not dumps:
            raise SystemExit(f'no dump came back: {(r.stdout + r.stderr).strip()}')
        Path(out).write_bytes(dumps[-1].read_bytes())
        subprocess.run([str(XBCP.with_name('xbdel.exe')), '/x:' + (console or '') + '/title', KIT_DIR + '\\dump_*.bin'],
                       capture_output=True)                        # they are big: do not keep them on the kit
    print(f'{out}: {Path(out).stat().st_size:,} bytes, from {dumps[-1].name} ({time.time() - before:.0f} s)')


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest='command', required=True)
    t = sub.add_parser('take'); t.add_argument('out'); t.add_argument('--ppc', action='store_true')
    t.add_argument('--console')
    t.add_argument('--map', action='store_true')
    t.add_argument('--faults', action='store_true', help='counts of write faults per 64 KB instead of memory')
    t.add_argument('--protection', action='store_true', help='state and protection of each region instead of memory')
    t.add_argument('--range', nargs=2, metavar=('START', 'SIZE'))
    r = sub.add_parser('regions'); r.add_argument('dump')
    f = sub.add_parser('find'); f.add_argument('dump'); f.add_argument('hex')
    a = p.parse_args()
    if a.command == 'take':
        take(a.out, a.ppc, a.console, what=('protection ' + ' '.join(a.range or [])).strip() if a.protection else 'faults' if a.faults else 'map' if a.map else ' '.join(a.range) if a.range else '')
    elif a.command == 'regions':
        for addr, size, off in Dump(a.dump).regions:
            print(f'{addr:08x}-{addr + size:08x}  {size:,}' + ('' if off is not None else '  (map only)'))
    else:
        for addr in Dump(a.dump).find(bytes.fromhex(a.hex)):
            print(f'{addr:08x}')


if __name__ == '__main__':
    main()
