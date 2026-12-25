"""LZX decompression as the 360 uses it, also with reference data (LZX delta), as in title update patches:
a .xexp's delta patches rebuild the new XEX header and image from the old ones. Follows libmspack's lzxd.c.

  decompress(data, out_size, window_size, reference=b'')

Slow (pure Python): meant for headers and small images."""

MIN_MATCH = 2
NUM_CHARS = 256
PRETREE_ELEMENTS = 20
ALIGNED_ELEMENTS = 8
PRIMARY_LENGTHS = 7
SECONDARY_LENGTHS = 249
FRAME = 0x8000
POSITION_SLOTS = {15: 30, 16: 32, 17: 34, 18: 36, 19: 38, 20: 42, 21: 50}

EXTRA_BITS, POSITION_BASE = [], []
_base = 0
for _i in range(51):
    _extra = 0 if _i < 4 else min((_i - 2) >> 1, 17)
    EXTRA_BITS.append(_extra)
    POSITION_BASE.append(_base)
    _base += 1 << _extra


class LzxError(Exception):
    pass


class Bits:
    """16-bit little-endian words, read from their most significant bit. Words are fetched only when
    needed, as in libmspack, which matters where an uncompressed block switches to reading bytes."""
    def __init__(self, data):
        self.d, self.o, self.buf, self.left = data, 0, 0, 0

    def ensure(self, n):
        while self.left < n:
            w = self.d[self.o] | self.d[self.o + 1] << 8 if self.o + 1 < len(self.d) else 0
            self.o += 2                        # past the end: zeros, as libmspack does
            self.buf = self.buf << 16 | w
            self.left += 16

    def peek(self, n):
        self.ensure(n)
        return self.buf >> (self.left - n)

    def remove(self, n):
        self.left -= n
        self.buf &= (1 << self.left) - 1

    def read(self, n):
        if n > 16:
            return self.read(16) << (n - 16) | self.read(n - 16)
        if n == 0:
            return 0
        v = self.peek(n)
        self.remove(n)
        return v

    def align_bytes(self):
        """Before an uncompressed block: drop 1 to 16 bits, then read bytes."""
        if self.left == 0:
            self.ensure(16)
        self.buf = self.left = 0

    def raw_bytes(self, n):
        out = self.d[self.o:self.o + n]
        self.o += n
        return out


class Huffman:
    def __init__(self, lengths):
        self.max = max(lengths) if lengths else 0
        self.table = {}
        code = 0
        for length in range(1, self.max + 1):
            for symbol, l in enumerate(lengths):
                if l == length:
                    self.table[(length, code)] = symbol
                    code += 1
            code <<= 1
        self.empty = self.max == 0

    def decode(self, bits):
        if self.empty:
            raise LzxError('symbol from an empty table')
        word = bits.peek(16)
        for length in range(1, self.max + 1):
            s = self.table.get((length, word >> (16 - length)))
            if s is not None:
                bits.remove(length)
                return s
        raise LzxError('bad Huffman code')


def read_lengths(bits, lengths, first, last):
    pre = Huffman([bits.read(4) for _ in range(PRETREE_ELEMENTS)])
    x = first
    while x < last:
        z = pre.decode(bits)
        if z == 17:
            run = bits.read(4) + 4
            lengths[x:x + run] = [0] * run
            x += run
        elif z == 18:
            run = bits.read(5) + 20
            lengths[x:x + run] = [0] * run
            x += run
        elif z == 19:
            run = bits.read(1) + 4
            z = pre.decode(bits)
            z = (lengths[x] - z) % 17
            lengths[x:x + run] = [z] * run
            x += run
        else:
            lengths[x] = (lengths[x] - z) % 17
            x += 1


def decompress(data, out_size, window_size, reference=b''):
    window_bits = window_size.bit_length() - 1
    if 1 << window_bits != window_size or window_bits not in POSITION_SLOTS:
        raise LzxError(f'window size {window_size:#x}')
    main_elements = NUM_CHARS + (POSITION_SLOTS[window_bits] << 3)
    window = bytearray(window_size)
    if reference:                      # LZX delta: the old data sits at the end of the window
        window[window_size - len(reference):] = reference
    bits = Bits(data)
    main_len = [0] * (main_elements + 64)
    length_len = [0] * (SECONDARY_LENGTHS + 64)
    r0 = r1 = r2 = 1
    pos, out = 0, bytearray()
    if bits.read(1):
        raise LzxError('Intel E8 translation is not supported')
    block_type, remaining = None, 0
    main = length = aligned = None
    while len(out) < out_size:
        frame_end = min(len(out) + FRAME, out_size)
        while len(out) < frame_end:
            if remaining == 0:
                block_type = bits.read(3)
                remaining = bits.read(24)
                if block_type == 2:
                    aligned = Huffman([bits.read(3) for _ in range(ALIGNED_ELEMENTS)])
                if block_type in (1, 2):
                    read_lengths(bits, main_len, 0, NUM_CHARS)
                    read_lengths(bits, main_len, NUM_CHARS, main_elements)
                    main = Huffman(main_len[:main_elements])
                    read_lengths(bits, length_len, 0, SECONDARY_LENGTHS)
                    length = Huffman(length_len[:SECONDARY_LENGTHS])
                elif block_type == 3:
                    block_length = remaining
                    bits.align_bytes()
                    raw = bits.raw_bytes(12)
                    r0, r1, r2 = (int.from_bytes(raw[i:i + 4], 'little') for i in (0, 4, 8))
                else:
                    raise LzxError(f'block type {block_type}')
            run = min(remaining, frame_end - len(out))
            if block_type == 3:
                chunk = bits.raw_bytes(run)
                for b in chunk:
                    window[pos] = b
                    pos = (pos + 1) % window_size
                out += chunk
                remaining -= run
                if remaining == 0 and block_length & 1:
                    bits.raw_bytes(1)          # odd-sized blocks are padded to a word
                continue
            while run > 0:
                e = main.decode(bits)
                if e < NUM_CHARS:
                    window[pos] = e
                    pos = (pos + 1) % window_size
                    out.append(e)
                    run -= 1
                    remaining -= 1
                    continue
                e -= NUM_CHARS
                match_length = e & PRIMARY_LENGTHS
                if match_length == PRIMARY_LENGTHS:
                    match_length += length.decode(bits)
                match_length += MIN_MATCH
                slot = e >> 3
                if slot == 0:
                    offset = r0
                elif slot == 1:
                    offset, r1, r0 = r1, r0, r1
                elif slot == 2:
                    offset, r2, r0 = r2, r0, r2
                else:
                    extra = EXTRA_BITS[slot]
                    offset = POSITION_BASE[slot] - 2
                    if block_type == 2 and extra >= 3:
                        if extra > 3:
                            offset += bits.read(extra - 3) << 3
                        offset += aligned.decode(bits)
                    elif extra:
                        offset += bits.read(extra)
                    elif block_type == 2:
                        offset = 1
                    r2, r1, r0 = r1, r0, offset
                src = (pos - offset) % window_size
                for _ in range(match_length):
                    b = window[src]
                    window[pos] = b
                    out.append(b)
                    pos = (pos + 1) % window_size
                    src = (src + 1) % window_size
                run -= match_length
                remaining -= match_length
            if run < 0:
                raise LzxError('a match runs past the frame')
        # each frame ends on a 16-bit boundary
        if bits.left > 0:
            bits.ensure(16)
        if bits.left & 15:
            bits.remove(bits.left & 15)
    return bytes(out[:out_size])
