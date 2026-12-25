/* Start-up code for a FuelRod package. It takes the place of the 360 kernel's DLL, which Emu.exe loads
   first and keeps, and passes everything on to the real one, renamed to fuelrod_kernel.dll. Before the
   360 starts, it deletes the files that HDD-delete.txt lists from the emulated hard disk, copies the package's
   HDD folder and plugins to it, and network.h
   goes between the 360's network card and the driver, for the bridge. With `make_game.py --verbose` it also
   contains logger.h; dump.h and fps.h are turned on by files in the package. make_game.py builds and installs this. */
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long long u64;
typedef void *handle;

#define IMPORT __declspec(dllimport)
IMPORT void __stdcall OutputDebugStringA(const char *);
IMPORT handle __stdcall LoadLibraryW(const u16 *);
IMPORT int __stdcall FreeLibrary(handle);
IMPORT void *__stdcall GetProcAddress(handle, const char *);
IMPORT u32 __stdcall GetModuleFileNameW(handle, u16 *, u32);
IMPORT int __stdcall GetModuleHandleExW(u32, const void *, handle *);
IMPORT handle __stdcall CreateThread(void *, u64, u32(__stdcall *)(void *), void *, u32, u32 *);
typedef struct { u64 base, allocation; u32 first_protect, partition; u64 size; u32 state, protect, type, pad; } region;
IMPORT handle __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, handle);
IMPORT int __stdcall ReadFile(handle, void *, u32, u32 *, void *);
IMPORT int __stdcall WriteFile(handle, const void *, u32, u32 *, void *);
IMPORT int __stdcall CreateDirectoryW(const u16 *, void *);
IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
IMPORT int __stdcall DeleteFileW(const u16 *);
typedef struct { u32 attributes, pad[10]; u16 name[260], short_name[14]; } found;
IMPORT handle __stdcall FindFirstFileW(const u16 *, found *);
IMPORT int __stdcall FindNextFileW(handle, found *);
IMPORT int __stdcall FindClose(handle);
IMPORT u64 __stdcall VirtualQuery(const void *, region *, u64);
IMPORT void *__stdcall VirtualAlloc(void *, u64, u32, u32);
IMPORT void __stdcall Sleep(u32);
IMPORT u32 __stdcall GetCurrentThreadId(void);
IMPORT handle __stdcall GetCurrentThread(void);
IMPORT handle __stdcall GetCurrentProcess(void);
IMPORT int __stdcall DuplicateHandle(handle, handle, handle, handle *, u32, int, u32);
IMPORT int __stdcall CloseHandle(handle);
IMPORT int __stdcall SetThreadPriority(handle, int);
IMPORT u32 __stdcall SuspendThread(handle);
IMPORT u32 __stdcall ResumeThread(handle);
IMPORT int __stdcall GetThreadContext(handle, void *);
long _InterlockedCompareExchange(long volatile *, long, long);
long _InterlockedExchange(long volatile *, long);
#pragma intrinsic(_InterlockedCompareExchange, _InterlockedExchange)
extern u8 __ImageBase;
#ifndef SYSTEM
#define SYSTEM L"kernelx.dll"      /* the PC build uses kernel32.dll */
#endif

/* Emu.exe fetches these two by name and fills them in; the real DLL's code uses them. */
#pragma comment(linker, "/EXPORT:PrecompiledPointers=fuelrod_kernel.PrecompiledPointers")
#pragma comment(linker, "/EXPORT:PrecompiledImportTable=fuelrod_kernel.PrecompiledImportTable")

static handle real;

/* --- text --- */
static char *put(char *p, const char *s) { while (*s) *p++ = *s++; return p; }
static char *hex(char *p, u64 v)
{
    int i = 60;
    while (i && !(v >> i)) i -= 4;
    for (; i >= 0; i -= 4) *p++ = "0123456789abcdef"[v >> i & 15];
    return p;
}

static void say(char *msg, char *end) { *end++ = '\n'; *end = 0; OutputDebugStringA(msg); }


/* --- the 360's hard disk --- */
#define PATH 600
#ifndef STORAGE
#define STORAGE L"T:\\SharedStorage\\Harddisk\\Partition1"     /* where Emu.exe keeps Hdd1 */
#endif

static u32 append(u16 *path, u32 n, const u16 *more) { while (*more && n < PATH - 1) path[n++] = *more++; return n; }

/* The path of something in the package's folder. Returns its length. */
static u32 beside_us(u16 *path, const u16 *name, handle us)
{
    u32 i, at = 0, n = GetModuleFileNameW(us, path, 260);
    for (i = 0; i < n; i++) if (path[i] == '\\') at = i + 1;
    return append(path, at, name);
}

typedef int(__stdcall *mover)(const u16 *, const u16 *, u32);
static mover move;                                              /* MoveFileExW */

static int copy_file(const u16 *from, const u16 *to)
{
    static u8 block[0x10000];
    u16 part[PATH];
    u32 n = 0, written = 0;
    int ok = 0;
    handle in, out;
    part[append(part, append(part, 0, to), L".part")] = 0;      /* so that no half file gets the real name */
    in = CreateFileW(from, 0x80000000, 1, 0, 3, 0x80, 0);
    if (in == (handle)-1) return 0;
    out = CreateFileW(part, 0x40000000, 0, 0, 2, 0x80, 0);
    if (out != (handle)-1) {
        while ((ok = ReadFile(in, block, sizeof block, &n, 0)) != 0 && n)
            if (!WriteFile(out, block, n, &written, 0) || written != n) { ok = 0; break; }
        CloseHandle(out);
        if (ok) ok = move(part, to, 1);                         /* 1: replace */
        if (!ok) DeleteFileW(part);
    }
    CloseHandle(in);
    return ok;
}

static void copy_and_say(const u16 *from, const u16 *to, u32 shown)
{
    char msg[PATH + 64], *p = put(msg, "FUELROD: ");
    p = put(p, copy_file(from, to) ? "copied " : "cannot copy ");
    for (from += shown; *from; from++) *p++ = (char)*from;
    say(msg, p);
}

/* Copies a folder. Files below Content are profiles and saves, which the 360 changes, so one that is
   already there stays. */
static void copy_folder(u16 *from, u32 f, u16 *to, u32 t, int content)
{
    found item;
    handle search;
    to[t] = 0;
    CreateDirectoryW(to, 0);
    from[append(from, f, L"\\*")] = 0;
    search = FindFirstFileW(from, &item);
    if (search == (handle)-1) return;
    do {
        u32 f2, t2, i;
        if (item.name[0] == '.' && (!item.name[1] || item.name[1] == '.')) continue;
        f2 = append(from, append(from, f, L"\\"), item.name);
        t2 = append(to, append(to, t, L"\\"), item.name);
        from[f2] = to[t2] = 0;
        if (item.attributes & 0x10) {
            static const u16 name[] = L"content";
            for (i = 0; i < 7 && (item.name[i] | 0x20) == name[i]; i++) ;
            copy_folder(from, f2, to, t2, content || (i == 7 && !item.name[7]));
        } else if (!content || GetFileAttributesW(to) == ~0u) {
            copy_and_say(from, to, f);
        }
    } while (FindNextFileW(search, &item));
    FindClose(search);
}

/* Copies one thing from the package to the emulated hard disk, if it is there. */
static void copy_item(const u16 *name, const u16 *target)
{
    u16 from[PATH], to[PATH];
    u32 i, kind, f = beside_us(from, name, &__ImageBase), t, disk;
    from[f] = 0;
    kind = GetFileAttributesW(from);
    if (kind == ~0u) return;
#ifdef PC
    t = beside_us(to, STORAGE, &__ImageBase);
#else
    t = append(to, 0, STORAGE);
#endif
    to[t] = '\\';                                               /* make the folders above it */
    for (i = 3; i <= t; i++) if (to[i] == '\\') { to[i] = 0; CreateDirectoryW(to, 0); to[i] = '\\'; }
    disk = t;
    t = append(to, t, target);
    to[t] = 0;
    if (kind & 0x10) copy_folder(from, f, to, t, 0);
    else copy_and_say(from, to, f - (t - disk));                /* show "\\name" */
}

/* Deletes the files that the package's HDD-delete.txt lists from the emulated hard disk: one path a
   line, from the top of the disk, such as Content\0000000000000000\4156082F\000B0000\tu00000001_00000000.
   Lines that start with # are notes. Only plain ASCII paths without a drive or "..", and only files. */
static void delete_listed(void)
{
    static u8 text[0x4000];
    u16 path[PATH];
    char msg[PATH + 64], *p;
    u32 n = 0, i = 0, j, t, disk;
    handle in;
    path[beside_us(path, L"HDD-delete.txt", &__ImageBase)] = 0;
    in = CreateFileW(path, 0x80000000, 1, 0, 3, 0x80, 0);
    if (in == (handle)-1) return;
    if (!ReadFile(in, text, sizeof text - 1, &n, 0)) n = 0;
    CloseHandle(in);
    text[n] = '\n';                                             /* the last line ends too */
    if (n >= 3 && text[0] == 0xef && text[1] == 0xbb && text[2] == 0xbf) i = 3;
#ifdef PC
    disk = beside_us(path, STORAGE, &__ImageBase);
#else
    disk = append(path, 0, STORAGE);
#endif
    while (i < n) {
        u32 start = i, end, ok = 1;
        while (text[i] != '\n') i++;
        end = i++;
        while (end > start && (text[end - 1] == '\r' || text[end - 1] == ' ' || text[end - 1] == '\t')) end--;
        while (start < end && (text[start] == ' ' || text[start] == '\t' || text[start] == '\\' || text[start] == '/')) start++;
        if (start == end || text[start] == '#') continue;
        t = disk;
        path[t++] = '\\';
        for (j = start; j < end && t < PATH - 1; j++) {
            u8 c = text[j] == '/' ? '\\' : text[j];
            if (c < 32 || c > 126 || c == ':' || (c == '.' && j + 1 < end && text[j + 1] == '.')) ok = 0;
            path[t++] = c;
        }
        path[t] = 0;
        p = put(msg, "FUELROD: ");
        if (!ok || j < end) {
            p = put(p, "HDD-delete.txt: refused ");
            for (j = start; j < end && j < start + PATH; j++) *p++ = text[j] >= 32 && text[j] <= 126 ? (char)text[j] : '?';
        } else {
            p = put(p, GetFileAttributesW(path) == ~0u ? "nothing to delete at " : DeleteFileW(path) ? "deleted " : "cannot delete ");
            for (j = disk; j < t; j++) *p++ = (char)path[j];
        }
        say(msg, p);
    }
}

/* Copies files to the emulated hard disk, before the 360 starts. */
static void fill_hdd(void)
{
    handle k = LoadLibraryW(SYSTEM);
    delete_listed();
    move = k ? (mover)GetProcAddress(k, "MoveFileExW") : 0;
    if (!move) { OutputDebugStringA("FUELROD: no MoveFileExW, so nothing is copied to the hard disk\n"); return; }
    copy_item(L"HDD", L"");
    copy_item(L"Plugins", L"\\Plugins");
    copy_item(L"plugins.ini", L"\\plugins.ini");
    copy_item(L"XamUIAutomation.xex", L"\\XamUIAutomation.xex");      /* both from loader/ */
    copy_item(L"launch.xex", L"\\launch.xex");
}

/* --- Emu.exe: the offsets are for Black's Emu.exe (1.0.1906.25001) --- */
static u8 *emu;

/* `host` is the object that Emu.exe gives to InitPrecompiledDll, at a fixed place in its image. */
static void find_emu(void *host)
{
    u8 *base = (u8 *)host - 0x16a868;
    if (!((u64)base & 0xffff) && base[0] == 'M' && base[1] == 'Z' && *(u32 *)(base + 0x148244) == 1) emu = base;
}

#ifdef VERBOSE
#include "logger.h"
#endif
#include "network.h"
#include "dump.h"
#include "fps.h"

/* The real table has offsets into the real DLL, but Emu.exe would count them from this one. It also
   takes absolute addresses, in entries of 16 bytes whose second dword is 0. */
typedef struct { u32 guest, zero; u64 code; } entry;
static entry *absolute(const u32 (*rows)[2], u64 count)
{
    entry *out = VirtualAlloc(0, count * sizeof *out, 0x3000, 4);
    u64 i;
    for (i = 0; out && i < count; i++) {
        out[i].guest = rows[i][0];
        out[i].code = (u64)real + rows[i][1];
    }
    return out;
}

typedef int(*init)(void *, u64 *, void *, void *);
__declspec(dllexport) int InitPrecompiledDll(void **table, u64 *count, void *host, void *info)
{
    int version;
    static int started;
    init next = real ? (init)GetProcAddress(real, "InitPrecompiledDll") : 0;
    if (!next) {
        OutputDebugStringA("FUELROD: fuelrod_kernel.dll is missing\n");
        return 0;
    }
    if (!started) {
        handle self;
        started = 1;
        GetModuleHandleExW(5, &__ImageBase, &self);             /* never unload: code of ours stays in use */
        find_emu(host);
        start_network();
#ifdef VERBOSE
        start_logging(host);
#endif
        fill_hdd();
        start_dumps();
        start_fps();
    }
    version = next(table, count, host, info);
    *table = absolute(*table, *count);
    return *table ? version : 0;
}

__declspec(dllexport) void CleanupPrecompiledDll(void)
{
    void (*next)(void) = real ? (void (*)(void))GetProcAddress(real, "CleanupPrecompiledDll") : 0;
    if (next) next();
}

int __stdcall DllMain(void *module, u32 reason, void *reserved)
{
    (void)reserved;
    if (reason == 1) {                                          /* loaded */
        u16 path[PATH];
        path[beside_us(path, L"fuelrod_kernel.dll", module)] = 0;
        real = LoadLibraryW(path);                              /* it needs no other DLLs of ours */
    }
#ifdef VERBOSE
    if (reason == 1 || reason == 2) thread_starts();
    if (reason == 3) thread_ends();
#endif
    return 1;
}
