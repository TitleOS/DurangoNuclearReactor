"""Gives an xbdm.xex the module ID of Microsoft's, for make_game.py.

A game built for development imports functions from xbdm.xex, and its import table names the ID of the module
it was linked with. The emulator compares that with the ID in the module's export table (0x1400a675b in Black's
Emu.exe) and refuses the game with C0000225 if they differ. The xbdm.xex for modified retail consoles was built
from other sources and has an ID of its own. Once loaded, the emulator keeps the ID encrypted, so it has to be
right in the file: this changes it, redoes the checksums and has xextool sign the result with the devkit key."""
import hashlib, struct, subprocess, tempfile
from pathlib import Path
from xex import Xex

MICROSOFT = struct.pack('>2I', 0xeceb, 0x8109)      # in the SDK's xbdm.lib and all of Microsoft's xbdm.xex that were looked at


def page_digests(x, image):
    """{offset in the header: SHA-1}. Each one covers a run of pages and the record of the next run."""
    sec, = struct.unpack_from('>I', x.d, 0x10)
    flags, = struct.unpack_from('>I', x.d, sec + 0x10c)
    page = 0x1000 if flags & 0x10000000 else 0x10000
    at, runs = 0, []
    for i in range(struct.unpack_from('>I', x.d, sec + 0x180)[0]):
        word, = struct.unpack_from('>I', x.d, sec + 0x184 + 24 * i)
        runs.append((sec + 0x188 + 24 * i, word, image[at:at + (word >> 4) * page]))
        at += (word >> 4) * page
    assert at == len(image)
    digest, out = bytes(20), {}
    for where, word, data in reversed(runs):
        out[where] = digest
        digest = hashlib.sha1(data + struct.pack('>I', word) + digest).digest()
    out[sec + 0x114] = digest
    return out


def file_offset(x, offset):
    """Where the image's byte at this offset is in an uncompressed file."""
    at, image_at = x.data, 0
    for i in range((x.format_size - 8) // 8):
        size, zeros = struct.unpack_from('>II', x.d, x.opt[0x3ff] + 8 + 8 * i)
        if image_at <= offset < image_at + size:
            return at + offset - image_at
        at += size
        image_at += size + zeros
    raise ValueError(f'{offset:#x} is not in the file')


def set_microsoft_id(path, xextool):
    """Changes the file, if its ID is another one. Returns whether it was."""
    with tempfile.TemporaryDirectory() as folder:
        plain, signed = Path(folder) / 'plain.xex', Path(folder) / 'signed.xex'

        def convert(source, target, *options):
            subprocess.run([xextool, *options, '-o', target, source], check=True, stdout=subprocess.DEVNULL)
        convert(path, plain, '-c', 'u', '-e', 'u')
        x = Xex(plain)
        image = x.unpack()
        if any(x.d[at:at + 20] != digest for at, digest in page_digests(x, image).items()):
            raise SystemExit(f'{path}: its checksums are not right')
        sec, = struct.unpack_from('>I', x.d, 0x10)
        table, = struct.unpack_from('>I', x.d, sec + 0x160)
        if not table:
            raise SystemExit(f'{path} has no exports, so it is not an xbdm.xex')
        at = table - x.base + 12
        if image[at:at + 8] == MICROSOFT:
            return False
        d, where = bytearray(x.d), file_offset(x, at)
        d[where:where + 8] = MICROSOFT
        for where, digest in page_digests(x, image[:at] + MICROSOFT + image[at + 8:]).items():
            d[where:where + 20] = digest
        d[sec + 0x164:sec + 0x178] = hashlib.sha1(d[sec + 0x17c:x.data] + d[:sec + 8]).digest()
        plain.write_bytes(d)
        convert(plain, signed, '-m', 'd')
        path.write_bytes(signed.read_bytes())
    return True
