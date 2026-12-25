"""Which of the two keys in Emu.exe signed a XEX's header?

  python tools/xex_signature.py game.xex [more.xex ...]

Emu.exe (0x1400a5870 in Black's) tries two RSA-2048 public keys. A header signed with the first gets
the devkit's AES key, which is all zero, and one signed with the second gets the retail AES key.
Anything else is refused with C8004005. Whether the file is marked as devkit or retail plays no part."""
import hashlib, struct, sys
from pathlib import Path
from xeo3 import PE, SIDELOAD

# address of each public key in Black's Emu.exe
KEYS = {'devkit': 0x1400e6ac0, 'retail': 0x1400e69b0}
MASK = (1 << 64) - 1


def public_keys(emu=SIDELOAD / 'Emu.exe'):
    """(name, exponent, modulus) of both keys."""
    pe = PE(emu)
    for name, address in KEYS.items():
        raw = pe.d[pe.off(address - pe.base):][:0x110]
        size, e = struct.unpack_from('<II', raw)
        assert size == 0x20, f'no RSA-2048 key at {address:#x}; another version of Emu.exe?'
        yield name, e, int.from_bytes(raw[0x10:], 'little')


def rotate(x, n):
    return (x << n | x >> 64 - n) & MASK


def header_digest(data):
    """XeCryptRotSumSha: SHA-1 of the data between two copies of a checksum on either side."""
    a = b = c = d = 0
    for q, in struct.iter_unpack('>Q', data[:len(data) & ~7]):
        b += q
        a += b >> 64
        b = rotate(b & MASK, 29)
        d = d - q & MASK
        c -= d > q  # the original compares after subtracting
        d = rotate(d, 31)
    total = [x & MASK for x in (a, b, c, d)]
    start, end = struct.pack('>4Q', *total), struct.pack('>4Q', *(x ^ MASK for x in total))
    return hashlib.sha1(start * 2 + data + end * 2).digest()


def padded(digest, salt):
    """The number that a signature has to turn into."""
    h = hashlib.sha1(bytes(8) + digest + salt).digest()
    plain, out = bytes(0xe0) + b'\1' + salt, bytearray()
    s, j, k = list(range(256)), 0, 0
    for i in range(256):
        j = (j + s[i] + h[i % 20]) & 255
        s[i], s[j] = s[j], s[i]
    for n, byte in enumerate(plain, 1):
        k = (k + s[n & 255]) & 255
        s[n & 255], s[k] = s[k], s[n & 255]
        out.append(byte ^ s[(s[n & 255] + s[k]) & 255])
    out[0] &= 0x7f
    return int.from_bytes(bytes(out) + h + b'\xbc', 'big')


def signer(xex, keys):
    """'devkit', 'retail' or None"""
    assert xex[:4] == b'XEX2', 'not a XEX2 file'
    at = struct.unpack_from('>I', xex, 0x10)[0] + 8
    size, = struct.unpack_from('>I', xex, at + 0x100)
    digest = header_digest(xex[at + 0x100:at + size])
    signature = sum(q << 64 * i for i, q in enumerate(struct.unpack_from('>32Q', xex, at)))
    for name, e, n in keys:
        # the 360 multiplies in Montgomery form and leaves out the conversions
        got = pow(signature, e, n) * pow(1 << 2048, 1 - e, n) % n
        if any(got == padded(digest, salt) for salt in (b'XBOX360XEX', b'XBOXREVXEX')):
            return name


if __name__ == '__main__':
    if len(sys.argv) < 2 or {'-h', '--help'} & set(sys.argv[1:]):
        sys.exit(__doc__)
    keys = list(public_keys())
    for path in sys.argv[1:]:
        who = signer(Path(path).read_bytes(), keys)
        print(f'{path}: ' + (f'{who} key' if who else 'no valid signature, the emulator refuses it'))
