/* Debug aid, part of startup.c with `make_game.py --verbose`. It

   - turns on Emu.exe's own log, which otherwise needs a debugger
   - reports faults
   - reports where every thread is, whenever that changed
   - reports network frames of the 360: all new TCP connections and pings, and the first other ones
     (network.h passes them here)

   through OutputDebugStringA. tools/read_log.py adds the guest addresses. */
#define ROUND_MS 4000
#define THREADS 256
#define DEPTH 2048          /* stack words looked at */
#define CALLS 14            /* return addresses shown */

static struct { volatile long used; u32 id; handle h; u64 last_sum; } threads[THREADS];
typedef struct { u8 context[1232 + 16]; u64 stack[DEPTH]; long turn; } buffers;
static volatile long turn, looking_at, steps;       /* of the thread that looks at the others */
static u32 watcher_id;

/* Does this file name start like that? `start` is in lower case. */
static int is(const u16 *name, const u16 *start)
{
    for (; *start; name++, start++) if ((*name | 0x20) != *start && *name != *start) return 0;
    return 1;
}

/* Adds "module+offset", or the bare address. Returns 1 for translated code, 0 for the emulator and
   its libraries, -1 for Windows, this DLL and no module. */
static int where(char **p, u64 address)
{
    handle module = 0;
    u16 path[300];
    u32 i, n, name = 0, translated, windows;
    if (!GetModuleHandleExW(4, (void *)address, &module)) {     /* 4: find by address */
        *p = hex(*p, address);
        return -1;
    }
    n = GetModuleFileNameW(module, path, 299);
    for (i = 0; i < n; i++) if (path[i] == '\\') name = i + 1;
    path[n] = 0;
    translated = module == real || is(path + name, L"xeo3_");
    windows = module == (handle)&__ImageBase || is(path + name, L"kernel") || is(path + name, L"ntdll");
    i = is(path + name, L"xeo3_") && n - name > 20 ? name + 13 : n;     /* enough of the hash to know it */
    while (name < i) *(*p)++ = (char)path[name++];
    if (i < n && is(path + n - 7, L"_no")) *p = put(*p, "_no");
    *(*p)++ = '+';
    *p = hex(*p, address - (u64)module);
    FreeLibrary(module);
    return windows ? -1 : (int)translated;
}

/* --- Emu.exe's log: the offsets are for Black's Emu.exe (1.0.1906.25001); emu is found in startup.c --- */
static void emu_log_on(void)
{
    static int said;                    /* keep_log_on calls this every 10 ms: say it once */
    if (!said++) OutputDebugStringA(emu ? "FUELROD: Emu.exe's log is on\n" : "FUELROD: unknown Emu.exe, its log stays off\n");
    if (!emu) return;
    *(u32 *)(emu + 0x148244) = 4;       /* level: 1 errors ... 4 everything */
    emu[0x148275] = 1;                  /* send to OutputDebugStringA */
}

/* --- threads --- */
static void thread_starts(void)
{
    int i;
    for (i = 0; i < THREADS; i++) {
        if (_InterlockedCompareExchange(&threads[i].used, 1, 0)) continue;
        threads[i].id = GetCurrentThreadId();
        threads[i].last_sum = 0;
        if (DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &threads[i].h, 0, 0, 2))
            _InterlockedExchange(&threads[i].used, 2);
        return;
    }
}

static void thread_ends(void)
{
    int i;
    u32 id = GetCurrentThreadId();
    for (i = 0; i < THREADS; i++) {
        if (threads[i].used != 2 || threads[i].id != id) continue;
        /* 3 keeps the watcher away; if it is busy with this thread, leave the slot to it */
        if (_InterlockedCompareExchange(&threads[i].used, 3, 2) == 2) {
            CloseHandle(threads[i].h);
            _InterlockedExchange(&threads[i].used, 0);
        }
        return;
    }
}

/* Bytes that can be read from `at` on; only in code if `code`. */
static u64 readable(u64 at, int code)
{
    region r;
    if (!VirtualQuery((void *)at, &r, sizeof r) || r.state != 0x1000) return 0;     /* not committed */
    if (r.protect & 0x101 || (code && !(r.protect & 0xf0))) return 0;               /* guard, no access */
    return r.base + r.size - at;
}

/* Stack words from rsp up, at most DEPTH. A thread of the 360 may not use the host's stack. */
static u32 stack_words(u64 rsp)
{
    u64 n = rsp & 7 ? 0 : readable(rsp, 0) / 8;
    return n < DEPTH ? (u32)n : DEPTH;
}

static int after_call(const u8 *p) { return readable((u64)p - 6, 1) > 6 &&
    ( p[-5] == 0xe8 || p[-2] == 0xff || p[-3] == 0xff || p[-6] == 0xff); }

/* Adds the return addresses among `n` stack words. Returns how many are in translated code. */
static u32 callers(char **p, const u64 *words, u32 n, u64 *sum)
{
    u64 near_us = (u64)&__ImageBase >> 32;
    u32 i, shown = 0, translated = 0;       /* a stack holds leftovers too, so not all are real */
    *p = put(*p, " called from");
    for (i = 0; i < n && shown < CALLS; i++) {
        char *before = *p;
        u64 v = words[i];
        int t;
        if ((v >> 32) - near_us + 1 > 2) continue;              /* all modules are close together */
        *(*p)++ = ' ';
        t = where(p, v);
        if (t < 0 || !after_call((u8 *)v)) { *p = before; continue; }
        shown++;
        translated += t;
        *sum = *sum * 31 + v;
    }
    return translated;
}

static void show_thread(int slot, buffers *b)
{
    char msg[1600], *p = msg;
    u8 *context = (u8 *)(((u64)b->context + 15) & ~15ull);
    u64 rip = 0, sum;
    u32 n = 0, i;
    handle h = threads[slot].h;
    *(u32 *)(context + 0x30) = 0x100003;                        /* control and integer registers */
    if (SuspendThread(h) == ~0u) return;
    /* nothing here may take a lock that the stopped thread could hold */
    if (GetThreadContext(h, context)) {
        const u64 *rsp = *(const u64 **)(context + 0x98);
        n = stack_words((u64)rsp);
        for (i = 0; i < n; i++) b->stack[i] = rsp[i];
        rip = *(u64 *)(context + 0xf8);
    }
    ResumeThread(h);
    if (b->turn != turn) return;                                /* this took too long */
    p = put(p, "FUELROD: thread "); p = hex(p, threads[slot].id); p = put(p, " at "); where(&p, rip);
    sum = rip;
    if (!callers(&p, b->stack, n, &sum) || sum == threads[slot].last_sum) return;   /* no 360 code, or nothing new */
    threads[slot].last_sum = sum;
    say(msg, p);
}

/* Windows may keep GetThreadContext waiting for a thread that is inside the system. So this runs on
   a thread of its own, and the watcher starts another one if it stops making progress. */
static u32 __stdcall look(void *unused)
{
    buffers *b = VirtualAlloc(0, sizeof *b, 0x3000, 4);
    (void)unused;
    if (!b) return 0;
    SetThreadPriority(GetCurrentThread(), 15);                  /* as high as the 360's threads, which rarely pause */
    b->turn = turn;
    while (b->turn == turn) {
        int i = looking_at;
        if (i >= THREADS) { Sleep(50); continue; }
        if (threads[i].id != watcher_id && threads[i].id != GetCurrentThreadId()
            && _InterlockedCompareExchange(&threads[i].used, 4, 2) == 2) {
            show_thread(i, b);
            _InterlockedExchange(&threads[i].used, 2);
        }
        if (b->turn != turn) break;
        steps++;
        looking_at = i + 1;
    }
    return 0;
}

/* Emu.exe switches its log off as it starts. */
static u32 __stdcall keep_log_on(void *unused)
{
    (void)unused;
    SetThreadPriority(GetCurrentThread(), 15);
    for (;; Sleep(10)) emu_log_on();
}

static u32 __stdcall watch(void *unused)
{
    u32 round;
    (void)unused;
    SetThreadPriority(GetCurrentThread(), 15);
    watcher_id = GetCurrentThreadId();
    looking_at = THREADS;
    CreateThread(0, 0, look, 0, 0, 0);
    for (round = 1;; round++) {
        char msg[96], *p = put(msg, "FUELROD: round ");
        long before;
        Sleep(ROUND_MS);
        say(msg, hex(p, round));
        looking_at = 0;
        do {
            before = steps;
            Sleep(1000);
            if (looking_at < THREADS && steps == before) {
                p = put(msg, "FUELROD: cannot look at thread ");
                say(msg, hex(p, threads[looking_at].id));
                turn++;
                looking_at++;
                CreateThread(0, 0, look, 0, 0, 0);
            }
        } while (looking_at < THREADS);
    }
}

/* --- faults: each address once, then the normal handlers run --- */
static long __stdcall on_exception(void **info)
{
    static volatile u64 seen[64];
    const u8 *record = info[0], *c = info[1];
    u32 code = *(u32 *)record, i;
    u64 rip = *(u64 *)(c + 0xf8);
    u64 rsp = *(u64 *)(c + 0x98), sum = 0;
    char msg[2000], *p;
    if (code < 0x80000000u || code == 0xE06D7363u) return 0;    /* debug prints and C++ exceptions */
    for (i = 0; i < 64 && seen[i]; i++) if (seen[i] == rip) return 0;
    if (i == 64) return 0;
    seen[i] = rip;
    p = put(msg, "FUELROD: FAULT "); p = hex(p, code);
    p = put(p, " in thread "); p = hex(p, GetCurrentThreadId());
    p = put(p, " at "); i = where(&p, rip);
    if (*(u32 *)(record + 0x18) >= 2) {
        p = put(p, *(u64 *)(record + 0x20) ? " writing " : " reading ");
        p = hex(p, *(u64 *)(record + 0x28));
    }
    p = put(p, " rax "); p = hex(p, *(u64 *)(c + 0x78));
    p = put(p, " rcx "); p = hex(p, *(u64 *)(c + 0x80));
    p = put(p, " rdx "); p = hex(p, *(u64 *)(c + 0x88));
    p = put(p, " rbx "); p = hex(p, *(u64 *)(c + 0x90));
    p = put(p, " r15 "); p = hex(p, *(u64 *)(c + 0xf0));
    if ((int)i > 0) {                                           /* rbx is the guest's registers */
        p = put(p, " guest lr "); p = hex(p, *(u32 *)(*(u64 *)(c + 0x90) - 0x20));
        p = put(p, " ctr "); p = hex(p, *(u32 *)(*(u64 *)(c + 0x90) - 0x18));
    }
    p = put(p, " rsp "); p = hex(p, rsp);
    say(msg, p);                                                /* first, in case the rest fails */
    p = put(msg, "FUELROD: that code was");
    callers(&p, (u64 *)rsp, stack_words(rsp), &sum);
    say(msg, p);
    return 0;
}

/* --- network frames, reported by network.h's hooks --- */
#define OTHER_FRAMES 150

static char *decimal(char *p, u32 v) { if (v > 9) p = decimal(p, v / 10); *p++ = (char)('0' + v % 10); return p; }
static char *address(char *p, const u8 *ip, const u8 *port)
{
    int i;
    for (i = 0; i < 4; i++) { if (i) *p++ = '.'; p = decimal(p, ip[i]); }
    if (port) { *p++ = ':'; p = decimal(p, port[0] << 8 | port[1]); }
    return p;
}

static void show_frame(const char *direction, const u8 *f, u32 size)
{
    static volatile long others;
    const u8 *ip = f + 14, *l4;
    char msg[160], *p = put(msg, "FUELROD: net ");
    int ports;
    if (size < 34) return;
    p = put(p, direction);
    if (f[12] != 8 || f[13]) {                                  /* not IPv4 */
        if (others >= OTHER_FRAMES) return;
        others++;
        p = put(p, " ethertype "); p = hex(p, f[12] << 8 | f[13]);
        if (f[12] == 8 && f[13] == 6 && size >= 42) { p = put(p, " ARP for "); p = address(p, f + 38, 0); }
        say(msg, p);
        return;
    }
    l4 = ip + (ip[0] & 15) * 4;
    ports = (ip[9] == 6 || ip[9] == 17) && l4 + 14 <= f + size;
    if (!(ip[9] == 6 && ports && l4[13] & 2) && ip[9] != 1) {   /* neither SYN nor ICMP */
        if (others >= OTHER_FRAMES) return;
        others++;
    }
    p = put(p, ip[9] == 6 ? " TCP " : ip[9] == 17 ? " UDP " : ip[9] == 1 ? " ICMP " : " IP ");
    p = address(p, ip + 12, ports ? l4 : 0);
    p = put(p, " > ");
    p = address(p, ip + 16, ports ? l4 + 2 : 0);
    if (ip[9] == 6 && ports) { p = put(p, " flags "); p = hex(p, l4[13]); }
    say(msg, p);
}

static void start_logging(void *host)
{
    typedef void *(__stdcall * add)(u32, long(__stdcall *)(void **));
    handle k = LoadLibraryW(SYSTEM);
    add add_handler = k ? (add)GetProcAddress(k, "AddVectoredExceptionHandler") : 0;
    (void)host;
    emu_log_on();
    CreateThread(0, 0, keep_log_on, 0, 0, 0);
    if (!add_handler || !add_handler(1, on_exception)) OutputDebugStringA("FUELROD: faults are not reported\n");
    if (!CreateThread(0, 0, watch, 0, 0, 0)) OutputDebugStringA("FUELROD: threads are not reported\n");
}
