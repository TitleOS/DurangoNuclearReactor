"""Explains the log of a package made with `make_game.py --verbose`.

  python tools/read_log.py <log file> [--package FOLDER]

Adds the 360 address to every place in translated code, and the module's name where it is known."""
import argparse, bisect, re, struct
from pathlib import Path
from xeo3 import KERNEL_BASE, KERNEL_DLL, PE, SIDELOAD, TranslatedDll
from xex import Xex


def table(path):
    """[(RVA, guest offset)] of a translated DLL, in the order of the code."""
    pe = PE(path)
    init = pe.off(pe.exports['InitPrecompiledDll'])
    if pe.dirs[1][0]:         # Microsoft's DLLs import functions, ours do not
        rows = TranslatedDll(path).table
    else:
        rows = our_table(pe, init)
    return sorted((code, guest) for guest, code in rows)


def our_table(pe, init):
    code = pe.d[init:init + 0x80]
    at = code.index(b'\x48\x8d\x05')
    start = pe.exports['InitPrecompiledDll'] + at + 7 + struct.unpack_from('<i', code, at + 3)[0]
    o, rows = pe.off(start), []
    while True:
        guest, rva = struct.unpack_from('<II', pe.d, o + 8 * len(rows))
        if rows and guest <= rows[-1][0]:
            return rows
        rows.append((guest, rva))


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('log', type=Path)
    p.add_argument('--package', type=Path, default=SIDELOAD)
    a = p.parse_args()
    modules = {KERNEL_DLL: ('kernel', KERNEL_BASE), 'fuelrod_kernel': ('kernel', KERNEL_BASE)}
    for f in a.package.rglob('*'):
        if f.suffix.lower() == '.xex':
            try:
                x = Xex(f)
                modules[x.dll_name] = f.stem, x.base
            except Exception as e:
                print(f'note: {f} left out: {e}')
    modules = {name[:13] if name.startswith('xeo3_') else name + '.dll': (name, *m) for name, m in modules.items()}       # the log has that much of it
    tables = {}

    def explain(m):
        short, no, rva = m[1], m[2] or '', int(m[3], 16)
        if short not in modules:
            return m[0]
        file, name, base = modules[short]
        if file + no not in tables:
            tables[file + no] = table(a.package / f'{file}{no}.dll')
        rows = tables[file + no]
        i = bisect.bisect_right(rows, (rva, 1 << 32)) - 1
        # Microsoft's tables have an entry per function and per return, so this is at or after it
        return f'{name}:{base + rows[i][1]:08x}' if i >= 0 else m[0]

    for line in a.log.read_text(errors='replace').splitlines():
        print(re.sub(r'\b(xeo3_[0-9a-f]{8}|fuelrod_kernel\.dll)(_no)?\+([0-9a-f]+)', explain, line))


if __name__ == '__main__':
    main()
