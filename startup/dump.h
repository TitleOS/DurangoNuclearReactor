/* Memory dumps of the guest, part of startup.c, for finding out what a game left in memory. Off unless the
   package has dump.txt (make_game.py --memory-dump). Then a thread waits for the file T:\fuelrod\dump_now,
   which the PC copies to the kit (xbcp /x:<kit IP>/title), and writes every readable page of the guest's memory to
   T:\fuelrod\dump_<n>.bin, then deletes dump_now. The PC copies the dump back the same way.

   dump_now may say what to dump: "ppc" for the 360 side (xefu's memory) instead of the guest's, then "map" for
   only the list of regions or a hexadecimal START and SIZE for part of it, or "faults" for the counts of write
   faults (below) instead of memory, or "protection [START SIZE]" for the state and protection of each region.

   The file is records of { u64 guest address, u64 size, then the bytes }. tools/memory_dump.py reads it. */
#define GUEST_BASE 0x20000000000ull     /* r15 of translated x86 code (Black's Emu.exe, original Xbox mode) */
#define PPC_BASE 0x100000000ull         /* r15 of translated 360 code */
#define DUMP_DIR L"T:\\fuelrod"

static u32 dump_write(handle out, const void *p, u64 n)
{
    u32 done;
    while (n) {
        u32 part = n > 0x100000 ? 0x100000 : (u32)n;
        if (!WriteFile(out, p, part, &done, 0) || done != part) return 0;
        p = (const u8 *)p + part;
        n -= part;
    }
    return 1;
}

/* Writes the readable regions of [base + from, base + to). With `map`, only the records' heads, their sizes
   with the top bit set: no bytes follow. Returns the bytes covered, or 0. */
static u64 dump_range(handle out, u64 base, u64 from, u64 to, int map)
{
    u64 at = base + from, total = 0;
    region r;
    while (at < base + to && VirtualQuery((void *)at, &r, sizeof r)) {
        u64 end = r.base + r.size;
        if (end > base + to) end = base + to;
        if (r.state == 0x1000 && !(r.protect & 0x101) && r.protect) {           /* committed, readable */
            u64 head[2];
            head[0] = at - base;
            head[1] = (end - at) | (u64)map << 63;
            if (!dump_write(out, head, sizeof head) || (!map && !dump_write(out, (void *)at, end - at))) return 0;
            total += end - at;
        }
        if (end <= at) break;
        at = end;
    }
    return total;
}

/* The protection of every region in [base + from, base + to), as one record at address 0 of 32-byte entries:
   u64 start (from base), u64 size, u32 state, u32 protect, u32 type, u32 0. Returns the bytes written, or 0. */
static u64 dump_protection(handle out, u64 base, u64 from, u64 to)
{
    static u64 list[4 * 65536];
    u64 at = base + from, n = 0, head[2];
    region r;
    while (at < base + to && n < 65536 && VirtualQuery((void *)at, &r, sizeof r)) {
        u64 end = r.base + r.size;
        if (end <= at) break;
        list[4 * n] = at - base;
        list[4 * n + 1] = (end > base + to ? base + to : end) - at;
        list[4 * n + 2] = r.state | (u64)r.protect << 32;
        list[4 * n + 3] = r.type;
        n++;
        at = end;
    }
    head[0] = 0;
    head[1] = n * 32;
    return dump_write(out, head, sizeof head) && dump_write(out, list, n * 32) ? n * 32 + 16 : 0;
}

/* A hexadecimal number in the text at *p, which moves past it and the spaces after it. */
static u64 dump_number(const char **p)
{
    u64 v = 0;
    for (;; (*p)++) {
        char c = **p;
        if (c >= '0' && c <= '9') v = v << 4 | (u64)(c - '0');
        else if ((c | 0x20) >= 'a' && (c | 0x20) <= 'f') v = v << 4 | (u64)((c | 0x20) - 'a' + 10);
        else if (c != 'x' && c != 'X') break;
    }
    while (**p == ' ') (*p)++;
    return v;
}

/* Write faults in the guest's memory, per 64 KB of each of its three 64 MB views: 0, 80000000h and F0000000h.
   "faults" in dump_now writes them instead of memory: 3 x 1024 counts, then 3 x 1024 code addresses (the
   first write that faulted there), as one record at address 0. */
static volatile u32 fault_counts[3][1024];
static volatile u64 fault_first[3][1024];

static long __stdcall count_fault(void **info)
{
    const u8 *record = info[0];
    u64 at, rip;
    int view;
    if (*(u32 *)record != 0xC0000005u || *(u32 *)(record + 0x18) < 2 || !*(u64 *)(record + 0x20)) return 0;
    at = *(u64 *)(record + 0x28) - GUEST_BASE;
    view = at < 0x4000000 ? 0 : at - 0x80000000ull < 0x4000000 ? 1 : at - 0xF0000000ull < 0x4000000 ? 2 : -1;
    if (view < 0) return 0;
    at = (at & 0x3ffffff) >> 16;
    rip = *(u64 *)((const u8 *)info[1] + 0xf8);
    if (!fault_counts[view][at]++) fault_first[view][at] = rip;
    return 0;                                                   /* on to the emulator's own handler */
}

static u64 dump_faults(handle out)
{
    u64 head[2];
    head[0] = 0;
    head[1] = sizeof fault_counts + sizeof fault_first;
    return dump_write(out, head, sizeof head) && dump_write(out, (const void *)fault_counts, sizeof fault_counts) &&
           dump_write(out, (const void *)fault_first, sizeof fault_first) ? head[1] : 0;
}

/* dump_now says what to dump: [og|ppc] [map | START SIZE], numbers in hexadecimal. Empty: all of the
   guest's memory. */
static u32 __stdcall dump_thread(void *unused)
{
    u16 now[PATH], path[PATH];
    u32 count = 0;
    (void)unused;
    now[append(now, append(now, 0, DUMP_DIR), L"\\dump_now")] = 0;
    CreateDirectoryW(DUMP_DIR, 0);
    for (;;) {
        char word[64], msg[160], *p;           /* no = {0}: that would need memset */
        const char *w = word;
        u32 n = 0, i;
        u64 bytes, base = GUEST_BASE, from = 0, to = 0x100000000ull;
        int map = 0;
        handle f, out;
        Sleep(250);
        f = CreateFileW(now, 0x80000000, 1, 0, 3, 0x80, 0);
        if (f == (handle)-1) continue;
        if (!ReadFile(f, word, sizeof word - 1, &n, 0)) n = 0;
        word[n] = 0;
        CloseHandle(f);
        if (w[0] == 'p' && w[1] == 'p' && w[2] == 'c') { base = PPC_BASE; w += 3; }
        else if (w[0] == 'o' && w[1] == 'g') w += 2;
        while (*w == ' ') w++;
        if (w[0] == 'm' && w[1] == 'a' && w[2] == 'p') map = 1;
        else if (w[0] == 'f' && w[1] == 'a' && w[2] == 'u') map = 2;
        else if (w[0] == 'p' && w[1] == 'r' && w[2] == 'o') map = 3;
        if (map == 3) { while (*w && *w != ' ') w++; while (*w == ' ') w++; }
        if (map != 1 && map != 2 && ((*w >= '0' && *w <= '9') || ((*w | 0x20) >= 'a' && (*w | 0x20) <= 'f'))) {
            from = dump_number(&w);
            to = from + dump_number(&w);
            if (to > 0x100000000ull || to <= from) to = 0x100000000ull;
        }
        i = append(path, append(path, 0, DUMP_DIR), L"\\dump_");
        path[i++] = (u16)('0' + count / 10 % 10);
        path[i++] = (u16)('0' + count % 10);
        path[append(path, i, L".bin")] = 0;
        count++;
        out = CreateFileW(path, 0x40000000, 0, 0, 2, 0x80, 0);
        bytes = out == (handle)-1 ? 0 : map == 2 ? dump_faults(out) : map == 3 ? dump_protection(out, base, from, to) :
                dump_range(out, base, from, to, map);
        if (out != (handle)-1) CloseHandle(out);
        DeleteFileW(now);
        p = put(msg, "FUELROD: memory dump ");
        p = hex(p, count - 1);
        p = put(p, base == PPC_BASE ? " (360 side)" : "");
        p = put(p, map == 3 ? ", protection: " : map == 2 ? ", fault counts: " : map ? ", map only: " : ": ");
        p = hex(p, bytes);
        p = put(p, bytes ? " bytes" : " failed");
        say(msg, p);
    }
}

static void start_dumps(void)
{
    u16 path[PATH];
    path[beside_us(path, L"dump.txt", &__ImageBase)] = 0;
    if (GetFileAttributesW(path) == ~0u) return;
    {
        typedef void *(__stdcall *add)(u32, long(__stdcall *)(void **));
        handle k = LoadLibraryW(SYSTEM);
        add add_handler = k ? (add)GetProcAddress(k, "AddVectoredExceptionHandler") : 0;
        if (!add_handler || !add_handler(1, count_fault)) OutputDebugStringA("FUELROD: write faults are not counted\n");
    }
    CreateThread(0, 0, dump_thread, 0, 0, 0);
    OutputDebugStringA("FUELROD: memory dumps are on: copy a file to T:\\fuelrod\\dump_now\n");
}
