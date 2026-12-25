/* --- XMA packets ---
   XMA data comes in 2048-byte packets, each with a 4-byte header: how many frames start in it (6 bits), where the
   first of them starts (15 bits), 3 bits of metadata, and how many packets to skip to the next one of the same
   stream (8 bits). Up to several streams are woven into one buffer, and each has its own context. The last frame
   that starts in a packet goes on in the stream's next one.
   Emu.exe's codec takes one packet at a time and asks for the next when it runs out. The pass over the contexts
   (RVA 9bc50) gets that wrong: it hands over the whole buffer in one call (9c1fa) and counts it as read, and when
   the codec asks again it answers that there is no more (9c0d4). So only the first packet of each buffer was
   decoded: Spider-Man: Edge of Time's menu sound came and went.
   Here each request reaches xma_input(), which hands over the packet at the read offset, or the stream's next one
   when the codec has had that. The read offset stays at the packet that the codec has, and goes to the buffer's end
   when the stream has no more packets in it; then the pass ends the buffer as before. Games that stream slide the
   packets down in the buffer and set the read offset back, so the packet is known by its data. The codec is made
   for XMA1, whose header has a sequence number (4 bits), a bit for "a frame starts here" and a splice bit in place
   of the number of frames, so it gets a copy of the packet with such a header.
   The pass also wrote on when the output ring was full, over samples that the game had not read (9c72d: with the
   write offset at the read offset there is no room left, not a whole ring). And at its end it took equal offsets
   for a full ring even when it was empty (9c856); a ring that fills is marked at 9c7e8.

   A game can give a sound two buffers and refill the one that the decoder is done with. FMOD does, with one packet in
   each, and Iron Man's voices went silent early. At the end of a buffer the codec was told that the
   sound was over, so it dropped the frame that goes on in the next packet and had no state from which to ask for more.
   Now, when the other buffer is valid, the codec keeps what it has and the context rests (state 0) until the pass
   comes back to it, with the buffers switched. There xma_resume lets a codec that wants input go on.
   The packet in the other buffer is new even when its data is the same as the last one's: long silences are made of
   equal packets, and Ultimate Alliance 2's cutscenes have them.
   FMOD also plays sound after sound from the same context, buffers and read offset, so nothing showed that a sound
   was new and it began with the end of the last one. The kernel's XMAInitializeContext clears all 64 bytes, so now
   the game gets its context with a mark in the last word, which nothing uses. A context that comes back without it
   and with its ring offsets at 0 is a new sound.

   The game's calls had faults too, which showed once a buffer lasted longer than one call:
   - A disable or a status read (9cd60) gave the game the first 8 bytes of its context, without the read offset, so
     the next enable (9cb60) took the sound back to its start. A short line of speech repeated for ever.
   - A disable left the context running, so the sound that came before the next enable was lost.
   - An enable let the pass at the context before the new contents were in it.
   - The pass writes down which context it is at and then reads whether that one is active (9bccf, 9bce3), without a
     fence between them. The processor can do the read first, so a disable could see the pass elsewhere while it was
     about to work on the context. The game then got the old write offset, and its next enable put that back: the pass
     decoded on over the same part of the ring, and the sound skipped, repeated or ran too fast.
   - An enable (9b41d) loaded the whole context from the game's memory, also for one that was running. The console
     keeps its contexts in that memory, so there an enable changes nothing for those; Emu.exe writes to it only when
     the game asks. Spider-Man enables all its sounds in one go, several times in a row. Each of those put the
     decoder back to where the game had last seen it, 14,000 times in half a minute of play. Now a running context
     takes only the fields that the game has changed since (xma_merge).
   - When the game had a whole frame skipped (9c2cd), the pass took the empty codec for an error (9c453). The codec
     started again and the context didn't, and the next pass ended Emu.exe: "audecDecode() failed hr=8004000a". */
#define XMA_INPUT 0x9d830
#define XMA_INPUT_CALL 0x9c1fa
#define XMA_PEEK 0xa1bc0                 /* the codec's bit readers for a stream that goes on: they stop at the */
#define XMA_NEED 0xa1ce0                 /* packet's end and keep the bits that are left */
#define XMA_CURRENT 0x160344             /* the index of the context that the pass is at */
#define XMA_CONTEXTS 320
#define XMA_TABLE 0xdb1290               /* the contexts, 0xa8 bytes each: the game's 64 bytes, then Emu.exe's own */
#define XMA_CODEC 0x58
#define XMA_STATE 0x60                   /* 1: the codec wants input */
#define XMA_ACTIVE 0xa5                  /* the pass works on it */
#define XMA_OFFSET 0x3ffffff
#define XMA_RESET 0xa0240
#define XMA_FREE_CODEC 0x9f4b0
#define XMA_FREE 0xd8af8                 /* the import of free() */
#define XMA_GET 0x9cd60
#define XMA_SET 0x9cb60
#define XMA_MARK 0x46524f44              /* in the last word of a context that the game got back */
#define XMA_HAS 0x264                    /* in the codec: its last 4 bytes, which nothing uses and creation clears */
typedef unsigned (*XMA_INPUT_FN)(unsigned char *codec, unsigned char *data, unsigned len, unsigned flag,
                                 u64 a5, u64 a6, u64 a7, u64 a8);
static unsigned char *xma_context(DWORD i) { return emu_base + XMA_TABLE + i * 0xa8; }
static unsigned char (*xma_packet)[0x800];       /* the packet that each context's codec reads from */
static unsigned xma_input(unsigned char *codec, unsigned char *data, unsigned len, unsigned flag,
                          u64 a5, u64 a6, u64 a7, u64 a8) {
    XMA_INPUT_FN input = (XMA_INPUT_FN)(emu_base + XMA_INPUT);
    DWORD i = *(DWORD *)(emu_base + XMA_CURRENT), *has = (DWORD *)(codec + XMA_HAS);
    DWORD *offset = (DWORD *)((unsigned char *)_AddressOfReturnAddress() + 8 + 0xe8);
    DWORD bits = *offset & 0x3ffffff, at = bits >> 14, count, header, r;
    unsigned char *buffer = data - (bits >> 3), *from;
    volatile unsigned char *to;                  /* volatile: no memcpy here */
    int k;
    if (i >= XMA_CONTEXTS || !len)
        return input(codec, data, len, flag, a5, a6, a7, a8);
    count = (len + (bits >> 3)) >> 11;
    if (*has & 0x100 && at < count) {            /* the codec's packet may have moved: see whether this is it */
        from = buffer + at * 0x800;
        for (k = 4; k < 0x800 && xma_packet[i][k] == from[k]; k++);
        if (k == 0x800)
            at += 1 + from[3];
    }
    if (at >= count && *has && offset[-2] >> (offset[2] >> 31 ? 20 : 21) & 1) {     /* it goes on in the other buffer */
        *(DWORD *)(xma_context(i) + XMA_STATE) = 0;
        *has = 0x200 | (*has & 15);              /* the next packet is new, even if its data is the same (silence) */
        return 0;
    }
    if (at >= count) {                           /* 9c215 moves the read offset to the end */
        *has = 0;
        return input(codec, data, 0, flag, a5, a6, a7, a8);
    }
    from = buffer + at * 0x800;
    to = xma_packet[i];
    for (k = 4; k < 0x800; k++)
        to[k] = from[k];
    header = (DWORD)from[0] << 24 | (DWORD)from[1] << 16 | (DWORD)from[2] << 8 | from[3];
    header = (*has & 15) << 28 | (header >> 26 ? 1u << 27 : 0) | (header & 0x3ffffff);
    for (k = 0; k < 4; k++)
        to[k] = (unsigned char)(header >> (24 - 8 * k));
    r = input(codec, xma_packet[i], 0x800, flag, a5, a6, a7, a8);
    *has = 0x100 | ((*has + 1) & 15);
    *(DWORD *)(codec + 0x190) = 0;               /* more may come, so it has to ask */
    *(u64 *)(codec + 0xe8) = (u64)(emu_base + XMA_PEEK);
    *(u64 *)(codec + 0xf0) = (u64)(emu_base + XMA_NEED);
    *offset = (*offset & 0xfc000000) | (((at << 14 | 0x20) - len * 8) & 0x3ffffff);     /* 9c215 adds len * 8 */
    return r;
}
static DWORD xma_chosen[XMA_CONTEXTS];           /* the last read offset that the game chose */
static DWORD xma_seen[XMA_CONTEXTS][5];          /* the start of each context as the game's memory had it last */
static unsigned xma_reset(unsigned char *codec) {
    unsigned r = ((unsigned (*)(unsigned char *))(emu_base + XMA_RESET))(codec);
    *(DWORD *)(xma_context(*(DWORD *)(emu_base + XMA_CURRENT)) + XMA_STATE) = 1;
    return r;
}
static void xma_pause(DWORD i) {
    _InterlockedExchange8((char *)xma_context(i) + XMA_ACTIVE, 0);
    while (*(volatile DWORD *)(emu_base + XMA_CURRENT) == i)
        _mm_pause();
}
static void xma_note(DWORD i, const DWORD *now) {
    volatile DWORD *seen = xma_seen[i];
    int k;
    for (k = 0; k < 5; k++)
        seen[k] = now[k];
}
/* the fields that the pass changes: from the game if it changed them, or else from the pass */
static void xma_merge(DWORD i, DWORD *now) {
    static const struct { DWORD word, bits; } fields[] = {
        { 0, 0x000ff000 }, { 0, 1 << 20 }, { 0, 1 << 21 }, { 0, 0xf8000000 },   /* loops, inputs valid, write offset */
        { 1, 0x00f00000 }, { 1, 0x07000000 }, { 1, 0x80000000 },                /* subframes, output valid */
        { 2, XMA_OFFSET }, { 4, 0x80000000 },                                   /* read offset, which input */
    };
    const DWORD *c = (const DWORD *)xma_context(i);
    int k;
    for (k = 0; k < sizeof fields / sizeof *fields; k++) {
        DWORD w = fields[k].word, bits = fields[k].bits;
        if (w == 2 && !(c[0] >> 20 & 3))         /* no input left, so the game chooses the next offset */
            continue;
        if (!((now[w] ^ xma_seen[i][w]) & bits))
            now[w] = (now[w] & ~bits) | (c[w] & bits);
    }
}
static int xma_get(DWORD i, DWORD *to, u64 a3, u64 a4) {
    int r = ((int (*)(DWORD, DWORD *, u64, u64))(emu_base + XMA_GET))(i, to, a3, a4);
    if (r >= 0 && i < XMA_CONTEXTS) {
        DWORD *c = (DWORD *)xma_context(i), offset = xma_chosen[i];
        if (to[0] >> 20 & 3) {                   /* a buffer is left: where the codec is in it, and which it is */
            offset = c[2] & XMA_OFFSET;
            to[4] = (to[4] & 0x7fffffff) | (c[4] & 0x80000000);
        }
        to[2] = (to[2] & ~XMA_OFFSET) | offset;
        to[15] = XMA_MARK;
        xma_note(i, to);
    }
    return r;
}
static int xma_disable(DWORD i, DWORD *to, u64 a3, u64 a4) {
    if (i < XMA_CONTEXTS)
        xma_pause(i);
    return xma_get(i, to, a3, a4);
}
static int xma_status(DWORD i, DWORD *to, u64 a3, u64 a4) {     /* the same for a context that goes on: XMA_GET would */
    int r, active = i < XMA_CONTEXTS && xma_context(i)[XMA_ACTIVE];     /* sleep for 10 ms if the pass was at it */
    if (active)
        xma_pause(i);
    r = xma_get(i, to, a3, a4);
    if (active) {
        _InterlockedExchange8((char *)xma_context(i) + XMA_ACTIVE, 1);
        SetEvent(*(HANDLE *)(emu_base + XMA_EVENT));
    }
    return r;
}
static int xma_set(DWORD i, DWORD *from, u64 a3, u64 in0, u64 in1, u64 out) {
    unsigned char *c = xma_context(i), *codec;
    int r, fresh, running;
    DWORD game[5];
    if (i < XMA_CONTEXTS) {
        DWORD offset = from[2] & XMA_OFFSET;
        fresh = offset != (xma_seen[i][2] & XMA_OFFSET);
        running = c[XMA_ACTIVE];
        if (!running && from[15] != XMA_MARK)    /* new if it also has its offsets in the ring and its input at 0 */
            fresh |= !(from[0] >> 27 | (from[9] & 31) | from[4] >> 31);
        for (r = 0; r < 5; r++)
            ((volatile DWORD *)game)[r] = from[r];
        xma_pause(i);
        if (running)
            xma_merge(i, from);                  /* from is the caller's copy of the game's memory */
        xma_note(i, game);
        fresh |= (from[4] >> 31 ? in1 != *(u64 *)(c + 0x48) : in0 != *(u64 *)(c + 0x40));
        if (fresh)
            xma_chosen[i] = offset;
        codec = *(unsigned char **)(c + XMA_CODEC);
        if (fresh && codec) {                    /* another sound, or another place in it: the pass makes a new one */
            ((unsigned (*)(unsigned char *))(emu_base + XMA_FREE_CODEC))(codec);
            (*(void (**)(void *))(emu_base + XMA_FREE))(codec);
            *(unsigned char **)(c + XMA_CODEC) = 0;
        }
    }
    r = ((int (*)(DWORD, DWORD *, u64, u64, u64, u64))(emu_base + XMA_SET))(i, from, a3, in0, in1, out);
    if (r >= 0 && i < XMA_CONTEXTS) {
        _InterlockedExchange8((char *)c + XMA_ACTIVE, 1);
        SetEvent(*(HANDLE *)(emu_base + XMA_EVENT));
    }
    return r;
}
/* {call, where it went, where it goes} */
static const struct { DWORD call, was; void *now; } xma_calls[6] = {
    { XMA_INPUT_CALL, XMA_INPUT, xma_input }, { 0x9c7b1, XMA_RESET, xma_reset }, { 0x9c7f8, XMA_RESET, xma_reset },
    { 0x9ad43, XMA_GET, xma_status }, { 0x9b755, XMA_GET, xma_disable }, { 0x9b4c8, XMA_SET, xma_set },
};
/* Goes in at 9c453, where the codec has no sound ready: the context takes the codec's state and goes on (9c73e). If
   the codec has none, it starts again (9c7f5). */
#define XMA_NOT_READY 0x9c453
static const unsigned char xma_not_ready[25] = {
    0x41, 0x8b, 0x86, 0x84, 0x01, 0x00, 0x00,    /* mov eax, [r14+184h] */
    0x85, 0xc0, 0x74, 0x09,                      /* test eax, eax; jz */
    0x41, 0x89, 0x45, 0x00, 0xe9, 0, 0, 0, 0,    /* mov [r13], eax; jmp 9c73e */
    0xe9, 0, 0, 0, 0,                            /* jmp 9c7f5 */
};
/* Goes in at 9bccf: the same store, then a fence if the context is active. */
#define XMA_VISIT 0x9bccf
static const unsigned char xma_visit[33] = {
    0x89, 0x35, 0, 0, 0, 0,                      /* mov [XMA_CURRENT], esi */
    0x42, 0x80, 0xbc, 0x3f, 0xa5, 0, 0, 0, 0,    /* cmp byte [rdi+r15+XMA_ACTIVE], 0 */
    0x74, 0x05,                                  /* je */
    0xf0, 0x83, 0x0c, 0x24, 0x00,                /* lock or dword [rsp], 0 */
    0x41, 0xbb, 0xd6, 0x10, 0x00, 0x00,          /* mov r11d, 10d6h */
    0xe9, 0, 0, 0, 0,                            /* jmp 9bcdb */
};
/* Goes in at 9c017, where each step begins: a context at rest whose codec wants input goes on, if its ring has room. */
#define XMA_STEP 0x9c017
static const unsigned char xma_resume[42] = {
    0x41, 0x8b, 0x45, 0x00,                      /* mov eax, [r13] */
    0x85, 0xc0, 0x75, 0x19,                      /* test eax, eax; jnz go */
    0x45, 0x85, 0xe4, 0x74, 0x14,                /* test r12d, r12d; jz go */
    0x41, 0x83, 0xbe, 0x84, 0x01, 0x00, 0x00, 0x01, 0x75, 0x0a,     /* cmp dword [r14+184h], 1; jne go */
    0xb8, 0x01, 0x00, 0x00, 0x00,                /* mov eax, 1 */
    0x41, 0x89, 0x45, 0x00, 0x90,                /* mov [r13], eax; nop */
    0x83, 0xf8, 0x01,                            /* go: cmp eax, 1 */
    0xe9, 0, 0, 0, 0,                            /* jmp 9c01e */
    0x90,
};
/* {RVA, bytes, changed to, size} */
static const struct { DWORD rva; unsigned char was[5], now[5]; int size; } xma_changes[7] = {
    { 0x9c0d4, { 0x75, 0x5e }, { 0xeb, 0x5e }, 2 },                             /* each request gets input */
    { 0x9c72d, { 0x44, 0x0f, 0x42, 0xe0 }, { 0x44, 0x0f, 0x46, 0xe0 }, 4 },     /* cmovb -> cmovbe */
    { 0x9c856, { 0x75, 0x2a }, { 0xeb, 0x2a }, 2 },
    { 0x9cc32 + 7, { 0x01 }, { 0x00 }, 1 },                                     /* xma_set() makes it active */
    { XMA_NOT_READY, { 0xbf, 0x0a, 0x00, 0x04, 0x80 }, { 0xe9 }, 5 },
    { XMA_VISIT, { 0x89, 0x35, 0x6f, 0x46, 0x0c }, { 0xe9 }, 5 },
    { XMA_STEP, { 0x41, 0x8b, 0x45, 0x00, 0x83 }, { 0xe9 }, 5 },
};
static int patch_xma_packets(unsigned char *base) {
    unsigned char *pe = base + *(DWORD *)(base + 0x3c), *end = base + *(DWORD *)(pe + 24 + 56), *stub = 0, *at;
    DWORD old;
    int i, k;
    for (i = 0; i < 6; i++) {
        at = base + xma_calls[i].call;
        if (at[0] != 0xe8 || at + 5 + *(int *)(at + 1) != base + xma_calls[i].was)
            return 0;
    }
    for (i = 0; i < 7; i++)
        for (k = 0; k < xma_changes[i].size; k++)
            if (base[xma_changes[i].rva + k] != xma_changes[i].was[k])
                return 0;
    xma_packet = VirtualAlloc(0, XMA_CONTEXTS * 0x800, MEM_COMMIT_RESERVE, PAGE_READWRITE);
    for (i = 1; i < 0x7000 && !stub; i++)        /* a call rel32 has to land within 2 GB */
        stub = VirtualAlloc((void *)(((u64)end + 0xffff & ~(u64)0xffff) + (u64)i * 0x10000), 0x1000,
                            MEM_COMMIT_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!xma_packet || !stub || !VirtualProtect(base + 0x9a000, 0x3000, PAGE_EXECUTE_READWRITE, &old))
        return 0;
    emu_base = base;
    for (i = 0; i < 7; i++)
        for (k = 0; k < xma_changes[i].size; k++)
            base[xma_changes[i].rva + k] = xma_changes[i].now[k];
    for (i = 0; i < 6; i++) {
        unsigned char *to = stub + 16 * i;
        to[0] = 0xff; to[1] = 0x25; *(int *)(to + 2) = 0;        /* jmp [rip+0]: the arguments stay as they are */
        *(u64 *)(to + 6) = (u64)xma_calls[i].now;
        at = base + xma_calls[i].call;
        *(int *)(at + 1) = (int)(to - (at + 5));
    }
    stub += 16 * 6;
    for (k = 0; k < sizeof xma_not_ready; k++)
        stub[k] = xma_not_ready[k];
    *(int *)(stub + 16) = (int)(base + 0x9c73e - (stub + 20));
    *(int *)(stub + 21) = (int)(base + 0x9c7f5 - (stub + 25));
    at = base + XMA_NOT_READY;
    *(int *)(at + 1) = (int)(stub - (at + 5));
    for (k = 0; k < sizeof xma_visit; k++)
        stub[32 + k] = xma_visit[k];
    *(int *)(stub + 34) = (int)(base + XMA_CURRENT - (stub + 38));
    *(int *)(stub + 61) = (int)(base + 0x9bcdb - (stub + 65));
    at = base + XMA_VISIT;
    *(int *)(at + 1) = (int)(stub + 32 - (at + 5));
    for (k = 0; k < sizeof xma_resume; k++)
        stub[80 + k] = xma_resume[k];
    *(int *)(stub + 80 + 37) = (int)(base + 0x9c01e - (stub + 80 + 41));
    at = base + XMA_STEP;
    *(int *)(at + 1) = (int)(stub + 80 - (at + 5));
    VirtualProtect(base + 0x9a000, 0x3000, old, &old);
    VirtualProtect(stub, 0x1000 - 16 * 6, PAGE_EXECUTE_READ, &old);
    FlushInstructionCache(GetCurrentProcess(), base + 0x9a000, 0x3000);
    return 1;
}
