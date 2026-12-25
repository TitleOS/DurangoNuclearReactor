/* kernelx.dll for the Windows emulator: the Xbox One's DLLs import kernelx.dll, whose functions are all in
   kernel32 (kernelx.def forwards them). It also corrects their time base: the Windows Emu.exe hands every DLL
   a scale and start for QueryPerformanceCounter ticks, but the Xbox One DLLs multiply that scale by rdtsc. So
   when it loads, this DLL measures the TSC against QueryPerformanceCounter and points the emulator's hand-out
   function (Emu.exe RVA 780c0, vtable slot +28h) at time_base, which gives out a TSC scale and start.

   It also adds the 360's window offset to the viewport in VGPUDX12.dll. A 360 game that draws a frame in strips
   (predicated tiling) moves the scene left by the strip's start with PA_SC_WINDOW_OFFSET and lets the GPU shift
   every vertex (PA_SU_SC_MODE_CNTL bit 16). The Xbox One's VGPUDX11 hands that register to the One's own GPU; the
   PC's VGPUDX12 only shifts the scissor, so every strip after the first is drawn unshifted. view_port() wraps
   the function that turns the 360's viewport registers into the D3D viewport and moves it by the offset.
   It also adds the half pixel that D3D9-style pixel centres need (PA_SU_VTX_CNTL bit 0 clear): VGPUDX12 only looks
   at that register for clears. Without it every copy of a picture is half a texel off and its edges are blended with
   what is next to it, which turns white into blue-grey where a game keeps a colour table in a strip of tiles.
   The other VGPUDX12.dll fixes are in patch_gpu() and texture_upload.h.

   Last, it copies the package's HDD folder to the emulated hard disk before the 360 starts, as startup/ does on the
   Xbox One: that is how the 360 profile gets there, and the plugins with their loader. Files below Content that
   are there already stay.

   FUELROD_PIX=<folder> in the environment takes PIX captures: one frame each time a file named "capture" appears
   in the folder, to frame_0.wpix and on. */
unsigned __int64 __rdtsc(void);
unsigned __int64 _umul128(unsigned __int64 a, unsigned __int64 b, unsigned __int64 *high);
unsigned __int64 _udiv128(unsigned __int64 high, unsigned __int64 low, unsigned __int64 d, unsigned __int64 *rem);
#pragma intrinsic(__rdtsc, _umul128, _udiv128)

typedef int BOOL;
typedef unsigned long DWORD;
typedef void *HANDLE;
typedef long long LONGLONG;
typedef union { LONGLONG QuadPart; } LARGE_INTEGER;
#define WINAPI __stdcall
#define TRUE 1
#define DLL_PROCESS_ATTACH 1
#define PAGE_EXECUTE_READWRITE 0x40
__declspec(dllimport) void *WINAPI GetModuleHandleW(const unsigned short *name);
__declspec(dllimport) BOOL WINAPI QueryPerformanceCounter(LARGE_INTEGER *t);
__declspec(dllimport) BOOL WINAPI QueryPerformanceFrequency(LARGE_INTEGER *f);
__declspec(dllimport) BOOL WINAPI VirtualProtect(void *at, unsigned __int64 size, DWORD protect, DWORD *old);
__declspec(dllimport) BOOL WINAPI FlushInstructionCache(HANDLE process, const void *at, unsigned __int64 size);
__declspec(dllimport) HANDLE WINAPI GetCurrentProcess(void);
__declspec(dllimport) void WINAPI OutputDebugStringA(const char *s);
__declspec(dllimport) DWORD WINAPI GetEnvironmentVariableA(const char *name, char *value, DWORD size);
__declspec(dllimport) void *WINAPI VirtualAlloc(void *at, unsigned __int64 size, DWORD type, DWORD protect);
__declspec(dllimport) void *WINAPI LoadLibraryW(const unsigned short *name);
__declspec(dllimport) void *WINAPI LoadLibraryExW(const unsigned short *name, HANDLE file, DWORD flags);
__declspec(dllimport) void *WINAPI GetProcAddress(void *module, const char *name);
__declspec(dllimport) HANDLE WINAPI CreateThread(void *attr, unsigned __int64 stack, DWORD (WINAPI *fn)(void *), void *arg, DWORD flags, DWORD *id);
__declspec(dllimport) void WINAPI Sleep(DWORD ms);
__declspec(dllimport) BOOL WINAPI SetEvent(HANDLE event);
__declspec(dllimport) BOOL WINAPI CloseHandle(HANDLE handle);
__declspec(dllimport) HANDLE WINAPI CreateFileW(const unsigned short *name, DWORD access, DWORD share, void *attr, DWORD how, DWORD flags, HANDLE like);
__declspec(dllimport) BOOL WINAPI WriteFile(HANDLE file, const void *from, DWORD size, DWORD *done, void *overlapped);
__declspec(dllimport) BOOL WINAPI ReadProcessMemory(HANDLE process, const void *from, void *to, unsigned __int64 size, unsigned __int64 *done);
__declspec(dllimport) BOOL WINAPI GetModuleHandleExW(DWORD flags, const void *address, void **module);
void *_AddressOfReturnAddress(void);
#pragma intrinsic(_AddressOfReturnAddress)
char _InterlockedExchange8(char volatile *to, char value);
#pragma intrinsic(_InterlockedExchange8)
long _InterlockedIncrement(long volatile *at);
#pragma intrinsic(_InterlockedIncrement)
void _mm_pause(void);
#pragma intrinsic(_mm_pause)
__declspec(dllimport) DWORD WINAPI GetEnvironmentVariableW(const unsigned short *name, unsigned short *value, DWORD size);
__declspec(dllimport) DWORD WINAPI GetModuleFileNameW(void *module, unsigned short *path, DWORD size);
__declspec(dllimport) DWORD WINAPI GetFileAttributesW(const unsigned short *path);
__declspec(dllimport) BOOL WINAPI DeleteFileW(const unsigned short *path);
__declspec(dllimport) BOOL WINAPI CreateDirectoryW(const unsigned short *path, void *attr);
__declspec(dllimport) BOOL WINAPI CopyFileW(const unsigned short *from, const unsigned short *to, BOOL keep);
typedef struct { DWORD attributes, times[6], size[2], reserved[2]; unsigned short name[260], short_name[14]; } FOUND;
__declspec(dllimport) HANDLE WINAPI FindFirstFileW(const unsigned short *path, FOUND *found);
__declspec(dllimport) BOOL WINAPI FindNextFileW(HANDLE search, FOUND *found);
__declspec(dllimport) BOOL WINAPI FindClose(HANDLE search);
#define MEM_COMMIT_RESERVE 0x3000
#define PAGE_READWRITE 0x04
#define PAGE_EXECUTE_READ 0x20

typedef unsigned __int64 u64;
int _fltused;                       /* the compiler asks for it once floats are used; no CRT here */
static u64 tsc_freq;
/* Emu.exe 6b011ac5: QueryPerformanceFrequency, the guest time base frequency, its QPC scale and start */
#define QPF 0x170b10
#define TB_FREQ 0x1602f8
#define START 0x170b18
#define HAND_OUT 0x780c0
#define LOG_LEVEL 0x1601e8   /* Emu.exe logs a line when its level is at most this; 1 by default */
static const unsigned char original[31] = {
    0x48, 0x8b, 0x05, 0x49, 0x8a, 0x0f, 0x00, 0x48, 0x89, 0x02, 0x48, 0x8b, 0x05, 0x57, 0x8a, 0x0f,
    0x00, 0x49, 0x89, 0x00, 0x48, 0x8b, 0x05, 0x3d, 0x8a, 0x0f, 0x00, 0x49, 0x89, 0x01, 0xc3};

static u64 muldiv(u64 a, u64 b, u64 c) {
    u64 high, low = _umul128(a, b, &high), rem;
    return _udiv128(high, low, c, &rem);
}

/* host->vtable[5](host, &other, &scale, &start): mftb = (rdtsc - start) * scale >> 16 */
static void time_base(void *host, u64 *other, u64 *scale, u64 *start) {
    char *emu = (char *)GetModuleHandleW(0);
    u64 qpf = *(u64 *)(emu + QPF), tb = *(u64 *)(emu + TB_FREQ), qstart = *(u64 *)(emu + START);
    LARGE_INTEGER now;
    u64 t;
    (void)host;
    QueryPerformanceCounter(&now);
    t = __rdtsc();
    *other = tsc_freq;
    *scale = ((tb << 16) + tsc_freq / 2) / tsc_freq;
    *start = t - muldiv((u64)(now.QuadPart - (LONGLONG)qstart), tsc_freq, qpf);
}


/* VGPUDX12.dll, time stamp 6b011a9d */
#define GPU_STAMP 0x6b011a9d
#define GPU_INDEX 0x0628a9           /* and ecx,80h: the 16/32-bit flag the vertex shader gets */
#define GPU_STAGED 0x69edf8          /* pool table: the size of CpuStagedResources, */
#define GPU_STAGED_GPU 0x69ee28      /* of GpuStagedResources, */
#define GPU_TARGETS 0x69edc8         /* and of RenderTargetHeap */
#define GPU_TARGETS_LIMIT 0x59e4d    /* shl rcx,1Ch: the 256 MB that the eviction limit is 80% of */
#define GPU_EXTENTS 0x0e36ef         /* je past "skip the screen extents": 74h, made jmp EBh */
#define GPU_CALL 0x6bdeb            /* call view_port_in: the one call, with the draw state */
#define GPU_VIEWPORT 0x6c16c        /* view_port_in(registers, state + 1E0h, viewport, NDC constants) */
#define REG(n) (0x2060 + 4 * (n))   /* register n in the register file VGPUDX12 keeps */
#define GPU_TYPED 0x69700           /* typed_store(settings, DXGI format): D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE */
#define GPU_PICK 0x69da8            /* pick_shader(kind, a, b, DXGI format): the texture conversion shader */
#define GPU_SHADERS 0x8312b0        /* its five shaders */
#define GPU_SETTINGS 0x82c950       /* the device's format support table */
static unsigned char *gpu;
static void patch_typed_store(unsigned char *stub);
static void patch_integer_resolves(unsigned char *stub);
static void patch_evictions(unsigned char *stub);
static void patch_readback(unsigned char *stub);
static void patch_filters(unsigned char *stub);
static void patch_integer_views(unsigned char *stub);
static void patch_overlay(unsigned char *stub);
static int debug;                 /* FUELROD_KX_DEBUG=1: counts in the debug output */
static char skip_list[128];        /* FUELROD_KX_SKIP=copies,uploads,...: the VGPUDX12 fixes to leave out, to compare */
static int skipped(const char *name) {
    const char *p = skip_list, *a, *b;
    while (*p) {
        for (a = p, b = name; *b && *a == *b; a++, b++) ;
        if (!*b && (!*a || *a == ',')) {
            OutputDebugStringA("kernelx: FUELROD_KX_SKIP leaves out ");
            OutputDebugStringA(name);
            OutputDebugStringA("\n");
            return 1;
        }
        while (*p && *p != ',') p++;
        if (*p) p++;
    }
    return 0;
}
typedef void (*VIEW_PORT)(unsigned char *regs, unsigned char *state, float *viewport, float *ndc);

static void hex(char **q, unsigned v) { int d; for (d = 28; d >= 0; d -= 4) *(*q)++ = "0123456789abcdef"[(v >> d) & 15]; *(*q)++ = ' '; }

/* state: +0 is 0 when the viewport is the D3D viewport, 1 when the NDC constants do the guest's transform
   (screen-space positions); +10h and +14h hold PA_SC_WINDOW_OFFSET's x and y, as VGPUDX12 decoded them. */
/* The 360's first 2x sample is 4/16 of a pixel left of the centre and 4/16 below it, D3D12's is right and below. A
   game that draws depth at 2x and compares it without antialiasing later moves the 2x picture by -1/4 and +1/4, which
   puts the 360's first sample where the later passes look. With D3D12's that depth is half a pixel off sideways, and
   a triangle that slopes the wrong way fails the comparison: X-Men Origins: Wolverine's lights left jagged patches on
   its skin. Half a pixel more to the right puts D3D12's first sample there; the second one ends up mirrored.
   SetSamplePositions would be the direct way, but on an AMD GPU the depth then came back wrong in 8x8 blocks. */
static int no_first_sample;         /* FUELROD_KX_SKIP=firstsample */
static int moved_for_sample(unsigned char *regs) {
    float x = *(float *)(regs + REG(0x2110)), y = *(float *)(regs + REG(0x2112));       /* PA_CL_VPORT_XOFFSET, YOFFSET */
    float w = *(float *)(regs + REG(0x210f)), h = *(float *)(regs + REG(0x2111));       /* and the scales */
    x -= w < 0 ? -w : w;
    y -= h < 0 ? -h : h;
    return (*(unsigned *)(regs + REG(0x2000)) >> 16 & 3) == 1       /* RB_SURFACE_INFO: 2x */
        && x > -8192 && x < 8192 && y > -8192 && y < 8192
        && x + 0.25f == (float)(int)(x + 0.25f) && y - 0.25f == (float)(int)(y - 0.25f);
}
static void view_port(unsigned char *regs, unsigned char *state, float *viewport, float *ndc) {
    static unsigned calls, moved;
    float x = 0, y = 0;
    ((VIEW_PORT)(gpu + GPU_VIEWPORT))(regs, state, viewport, ndc);
    calls++;
    if (*(unsigned *)(regs + REG(0x2205)) & 0x10000) {                   /* PA_SU_SC_MODE_CNTL: offset vertices */
        x = (float)*(int *)(state + 0x10);
        y = (float)*(int *)(state + 0x14);
    }
    if (!(*(unsigned *)(regs + REG(0x2302)) & 1)) {                      /* PA_SU_VTX_CNTL: pixel centres at 0, not 0.5 */
        x += 0.5f;
        y += 0.5f;
    }
    if (!no_first_sample && moved_for_sample(regs)) x += 0.5f;
    if (x != 0 || y != 0) {
        moved++;
        if (!state[0]) {
            viewport[0] += x;
            viewport[1] += y;
        } else {                                  /* ndc = position * ndc[0..1] + ndc[2..3] */
            ndc[2] += x * ndc[0];
            ndc[3] += y * ndc[1];
        }
    }
    if (debug && calls % 500 == 0) {
        char t[64], *q = t;
        const char *h = "kernelx: viewports, moved ";
        while (*h) *q++ = *h++;
        hex(&q, calls); hex(&q, moved);
        *q++ = '\n'; *q = 0;
        OutputDebugStringA(t);
    }
}

#include "texture_upload.h"

/* Writes code over bytes that have to be there. Returns 1 if it did. */
static int change(DWORD rva, const unsigned char *was, const unsigned char *now, int size) {
    unsigned char *at = gpu + rva;
    DWORD old;
    int i;
    for (i = 0; i < size; i++)
        if (at[i] != was[i]) return 0;
    if (!VirtualProtect(at, size, PAGE_EXECUTE_READWRITE, &old)) return 0;
    for (i = 0; i < size; i++) at[i] = now[i];
    VirtualProtect(at, size, old, &old);
    FlushInstructionCache(GetCurrentProcess(), at, size);
    return 1;
}

/* A call to a function at another RVA, as bytes */
static void call_bytes(unsigned char *b, DWORD at, u64 to) { b[0] = 0xe8; *(int *)(b + 1) = (int)(to - (at + 5)); }

/* jump: the stub that goes to texture_upload */
static void patch_uploads(unsigned char *jump) {
    static const unsigned char nop[5] = {0x0f, 0x1f, 0x44, 0, 0};
    unsigned char was[5], now[5];
    call_bytes(was, GPU_RELEASE_CALL1, GPU_RELEASE);
    if (!change(GPU_RELEASE_CALL1, was, nop, 5)) return;
    call_bytes(was, GPU_RELEASE_CALL2, GPU_RELEASE);
    if (!change(GPU_RELEASE_CALL2, was, nop, 5)) return;
    call_bytes(was, GPU_UPLOAD_CALL, GPU_UPLOAD);
    call_bytes(now, GPU_UPLOAD_CALL, (u64)(jump - gpu));
    if (change(GPU_UPLOAD_CALL, was, now, 5))
        OutputDebugStringA("kernelx: VGPUDX12.dll only uploads textures that changed\n");
}

/* Frame copies that go through a texture (antialiased ones, depth, 16_16 shadow maps) are written to guest memory by
   16 compute shaders that do not swap the bytes as the copy asked: green people in olive streets, broken shadows.
   shaders.h has the same shaders with the swap added; patch_shaders.py makes it. The colour one gets the byte order
   already. The depth ones do not: their "write to memory" constant is set to 1 at RVA f735e, and the stub here adds
   the order to it as bits 1-2. It takes it from the format word of the texture, which the caller has in rsi.
   shaders.h also has the sixteen EDRAM depth saves with 0 for the stencil, which they read from a view of the depth,
   and four of them without their stores to u1, which VGPUDX12 binds to the depth itself (patch_shaders.py says
   more). A reloaded depth came back wrong: Iron Man's fire showed only far away and explosions blacked the level. */
#include "shaders.h"
#define GPU_DEPTH_FLAG 0xf735e
static void patch_copies(unsigned char *stub) {
    static const unsigned char was[8] = {0x89, 0x45, 0xa8, 0x48, 0x8d, 0x54, 0x24, 0x60};
    static const unsigned char code[30] = {
        0x85, 0xc0, 0x74, 0x11,             /* test eax,eax; jz store */
        0x48, 0x8b, 0x45, 0x28,             /* mov rax,[rbp+28h]     the caller's rsi */
        0x8b, 0x40, 0x24,                   /* mov eax,[rax+24h] */
        0xc1, 0xe8, 0x06, 0x83, 0xe0, 0x03, /* shr eax,6; and eax,3 */
        0x8d, 0x44, 0x00, 0x01,             /* lea eax,[rax+rax+1] */
        0x89, 0x45, 0xa8,                   /* store: mov [rbp-58h],eax */
        0x48, 0x8d, 0x54, 0x24, 0x68, 0xc3};/* lea rdx,[rsp+68h]; ret     rsp+60h of the function */
    unsigned char now[8];
    u64 from[2], to[2];
    int i, done = 0;
    for (i = 0; i < 30; i++) ((volatile unsigned char *)stub)[i] = code[i];      /* volatile: no memcpy here */
    call_bytes(now, GPU_DEPTH_FLAG, (u64)(stub - gpu));
    now[5] = 0x0f; now[6] = 0x1f; now[7] = 0;
    if (!change(GPU_DEPTH_FLAG, was, now, 8)) return;
    for (i = 0; i < SHADERS; i++) {
        from[0] = (u64)(gpu + shader_table[i].old);
        from[1] = shader_table[i].old_size;
        to[0] = (u64)(shader_code + shader_table[i].at);
        to[1] = shader_table[i].size;
        done += change(shader_table[i].pointer, (unsigned char *)from, (unsigned char *)to, 16);
    }
    OutputDebugStringA(done == SHADERS ? "kernelx: VGPUDX12.dll copies frames in the 360's byte order\n"
                                       : "kernelx: not all of VGPUDX12.dll's copy shaders were as expected\n");
}

/* A texture fetch constant has an "integer" number format bit. The 360 ignores it for float formats; VGPUDX12
   copies it into the shader's texture patch word as bit 14 whatever the format, and the shader then turns the
   sample into an integer with uitofp of its bits. Iron Man reads its depth through a 32_FLOAT texture with the
   bit set, so its light volumes got positions near 1e9 and lit nothing but what sat at the camera. At RVA 6aba0
   the builder loads the bit's mask, 4000h, into r9d; the stub loads 0 instead when the format's entry in
   VGPUDX12's table (RVA 6c33a0, 40 bytes each, the format in the low 6 bits of esi) says float. Depth formats
   clear the bit on their own path. */
#define GPU_INTEGER_MASK 0x6aba0
#define GPU_FORMATS 0x6c33a0
static void patch_integer(unsigned char *stub) {
    static const unsigned char was[6] = {0x41, 0xb9, 0x00, 0x40, 0x00, 0x00};       /* mov r9d,4000h */
    static const unsigned char code[38] = {
        0x89, 0xf0,                         /* mov eax,esi */
        0x83, 0xe0, 0x3f,                   /* and eax,3Fh          the format */
        0x48, 0x8d, 0x04, 0x80,             /* lea rax,[rax+rax*4] */
        0x49, 0xb9, 0, 0, 0, 0, 0, 0, 0, 0, /* mov r9,<the table's float flags> */
        0x45, 0x8b, 0x0c, 0xc1,             /* mov r9d,[r9+rax*8] */
        0x45, 0x85, 0xc9,                   /* test r9d,r9d */
        0x41, 0xb9, 0x00, 0x40, 0x00, 0x00, /* mov r9d,4000h */
        0x74, 0x03,                         /* jz done */
        0x45, 0x31, 0xc9,                   /* xor r9d,r9d */
        0xc3};                              /* done: ret */
    unsigned char now[6];
    int i;
    for (i = 0; i < 38; i++) ((volatile unsigned char *)stub)[i] = code[i];
    for (i = 0; i < 8; i++) ((volatile unsigned char *)stub)[11 + i] = (unsigned char)((u64)(gpu + GPU_FORMATS + 0x20) >> 8 * i);
    call_bytes(now, GPU_INTEGER_MASK, (u64)(stub - gpu));
    now[5] = 0x90;
    if (change(GPU_INTEGER_MASK, was, now, 6))
        OutputDebugStringA("kernelx: VGPUDX12.dll ignores the integer bit of float textures\n");
}

/* A type-0 packet writes a run of registers. VGPUDX12 picks the function for the run by its first register only:
   d17fc for 2000h to 23FEh, whose table has 400h entries, 83084 for the shader constants, 63ac0 for the fetch
   constants, 7e810 and 7e218 for the boolean and loop constants. None of them checks where the run ends, except that
   the dispatcher splits at 4908h. When the reader ran off the end of a buffer in the 1888 dashboard (see GPU_OVERRUN),
   it read shader code as a packet from 2003h to 5009h, and d17fc jumped through a handler far past its table. type0()
   splits such a run at the same boundaries; registers 2400h to 3FFFh have no function and only go to the register
   file. Since the end-of-buffer fix no packet has needed it. */
#define GPU_TYPE0_CALL 0x63133      /* call d17fc in the type-0 dispatcher */
#define GPU_TYPE0_REGS 0xd17fc      /* (CP, first, count, data): registers 2000h to 23FFh */
#define GPU_CONSTANTS 0x83084
#define GPU_FETCH 0x63ac0
#define GPU_BOOLS 0x7e810
#define GPU_LOOPS 0x7e218
typedef char (*REGISTERS)(unsigned char *cp, DWORD first, DWORD count, const DWORD *data);
/* DXT3A and DXT5A textures have one channel, which the 360 returns in all four: Iron Man's font is DXT3A and its
   shaders take the glyphs' coverage from W. VGPUDX12 gives the texture one channel and W reads as 1, so each glyph
   is a solid block. fetch_constants() runs in place of the function that takes fetch constants from a type-0
   packet (63ac0, called at 632df): it passes a copy in which such a texture's swizzle reads X where it read Y, Z or
   W. The words are in the 360's byte order. */
#define GPU_FETCH_CALL 0x632df
static DWORD fetch_copy[0x1000];
static DWORD swap32(DWORD v) { return v >> 24 | (v >> 8 & 0xff00) | (v << 8 & 0xff0000) | v << 24; }
static char fetch_constants(unsigned char *cp, DWORD first, DWORD count, const DWORD *data) {
    static int told;
    DWORD i, k, sw, sel, w;
    int changed = 0;
    if (count > 0x1000 || first < 0x4800)
        return ((REGISTERS)(gpu + GPU_FETCH))(cp, first, count, data);
    for (i = 0; i < count; i++)
        fetch_copy[i] = data[i];
    for (k = (first - 0x4800 + 5) / 6 * 6 + 0x4800; k + 3 < first + count; k += 6) {
        if ((swap32(fetch_copy[k - first]) & 3) != 2) continue;                /* not a texture */
        w = swap32(fetch_copy[k + 1 - first]) & 0x3f;
        if (w != 0x3a && w != 0x3b) continue;                                  /* DXT3A, DXT5A */
        sw = swap32(fetch_copy[k + 3 - first]);
        for (i = 0; i < 4; i++) {
            sel = sw >> (1 + 3 * i) & 7;
            if (sel >= 1 && sel <= 3) sw &= ~(7u << (1 + 3 * i));             /* Y, Z or W: X */
        }
        fetch_copy[k + 3 - first] = swap32(sw);
        changed = 1;
    }
    if (changed && !told) {
        OutputDebugStringA("kernelx: a DXT3A or DXT5A texture reads its one channel in X, Y, Z and W\n");
        told = 1;
    }
    return ((REGISTERS)(gpu + GPU_FETCH))(cp, first, count, changed ? fetch_copy : data);
}

static char type0(unsigned char *cp, DWORD first, DWORD count, const DWORD *data) {
    static const DWORD end[6] = {0x2400, 0x4000, 0x4800, 0x48c0, 0x4900, 0x4908};
    static const DWORD run[6] = {GPU_TYPE0_REGS, 0, GPU_CONSTANTS, GPU_FETCH, 0, GPU_BOOLS};
    static int told;
    unsigned char *regs = *(unsigned char **)(cp + 0xa0);
    DWORD n, i, k;
    if (first + count <= 0x2400)
        return ((REGISTERS)(gpu + GPU_TYPE0_REGS))(cp, first, count, data);
    if (!told) {
        char t[80], *q = t;
        const char *h = "kernelx: split a register write, first and count ";
        while (*h) *q++ = *h++;
        hex(&q, first); hex(&q, count);
        *q++ = '\n'; *q = 0;
        OutputDebugStringA(t);
        told = 1;
    }
    while (count && first < 0x5000) {
        for (i = 0; i < 6 && first >= end[i]; i++) ;
        n = (i < 6 ? end[i] : 0x5000) - first;
        if (n > count) n = count;
        if (i == 6)
            ((REGISTERS)(gpu + GPU_LOOPS))(cp, first, n, data);
        else if (run[i] == GPU_FETCH)
            fetch_constants(cp, first, n, data);
        else if (run[i])
            ((REGISTERS)(gpu + run[i]))(cp, first, n, data);
        else
            for (k = 0; k < n; k++) {
                DWORD v = data[k];
                *(DWORD *)(regs + REG(first + k)) = v >> 24 | (v >> 8 & 0xff00) | (v << 8 & 0xff0000) | v << 24;
            }
        first += n;
        data += n;
        count -= n;
    }
    return 1;
}

/* The 1888 dashboard's D3D can give an indirect buffer a size that ends inside a packet; the rest of the buffer is
   left from an earlier frame. VGPUDX12 notices (RVA 632e9 logs "packet out of buffer") but reads the packet anyway,
   counts the bytes left below zero and reads on through memory, running stale data and garbage as commands until
   it crashes. patch_packets() sends that case to the code that ends a buffer (RVA 6313d), so the reader drops the
   cut packet and goes back to the buffer that called this one. The ring buffer itself (depth 0) keeps the old path,
   since a packet there can wrap around its end. */
#define GPU_OVERRUN 0x632e9         /* mov eax,[r15+1Ch]; mov [rsp+30h],eax: the start of the "out of buffer" path */
#define GPU_BUFFER_END 0x6313d
static void patch_packets(unsigned char *jump) {
    unsigned char was[5], now[5];
    call_bytes(was, GPU_TYPE0_CALL, GPU_TYPE0_REGS);
    call_bytes(now, GPU_TYPE0_CALL, (u64)(jump - gpu));
    if (change(GPU_TYPE0_CALL, was, now, 5))
        OutputDebugStringA("kernelx: VGPUDX12.dll splits register writes that cross its ranges\n");
    if (!skipped("swizzle")) {
        call_bytes(was, GPU_FETCH_CALL, GPU_FETCH);
        call_bytes(now, GPU_FETCH_CALL, (u64)(jump + 80 - gpu));     /* stub+112 */
        if (change(GPU_FETCH_CALL, was, now, 5))
            OutputDebugStringA("kernelx: VGPUDX12.dll reads DXT3A and DXT5A textures in all four channels\n");
    }
    {
        static const unsigned char overrun[8] = {0x41, 0x8b, 0x47, 0x1c, 0x89, 0x44, 0x24, 0x30};
        unsigned char jmp[8] = {0xe9, 0, 0, 0, 0, 0x90, 0x90, 0x90};
        *(int *)(jmp + 1) = (int)((u64)(jump + 32) - (u64)(gpu + GPU_OVERRUN + 5));
        if (change(GPU_OVERRUN, overrun, jmp, 8))
            OutputDebugStringA("kernelx: VGPUDX12.dll ends a command buffer at a packet that runs past it\n");
    }
}

/* Normalized 16- and 8-bit vertex data. VGPUDX12 opens these buffers as SNORM or UNORM views, which decode the bytes
   before the 360's byte swap, so its templates (HLSL in .rdata, FetchByID_BE_SHORT2N and its kin) turn each value back
   into its bits and swap those. They get the bits wrong: uint(v * 65535.0f) truncates, so a value just under a whole
   number loses one, and the signed ones add 32768 (128 for bytes) that is never taken off, which flips the top bit of
   the little-endian value read. After the swap that is bit 7 of the 360 value: Iron Man's terrain heights (SHORT2N,
   scaled to 1024) moved 4 units up or down. The camera sits under 4 units above the ground, so the ground near the
   player rose over it and covered the screen in flat planes. Rounding gives the bits back exactly, except the one
   SNORM value -32768 (-128), which the view reads as -32767 (-127). Each fix is padded with spaces to the old length. */
#define GPU_FETCH_TEXT 0x474a00     /* the BE fetch templates, UBYTE4N to USHORT4N */
#define GPU_FETCH_SIZE 0xf00
static int patch_fetch_text(void) {
    static const char *const fix[][2] = {
        {"uint(value.x * 32767.0f + 32768.0f)", "uint(int(round(value.x*32767.0f)))"},

        {"uint(value.y * 32767.0f + 32768.0f)", "uint(int(round(value.y*32767.0f)))"},

        {"uint(t.x * 32767.0f + 32768.0f)", "uint(int(round(t.x*32767.0f)))"},

        {"uint(t.y * 32767.0f + 32768.0f)", "uint(int(round(t.y*32767.0f)))"},

        {"uint(t1.x * 32767.0f + 32768.0f)", "uint(int(round(t1.x*32767.0f)))"},

        {"uint(t1.y * 32767.0f + 32768.0f)", "uint(int(round(t1.y*32767.0f)))"},

        {"uint(value.x * 65535.0f)", "uint(value.x*65535+0.5)"},

        {"uint(value.y * 65535.0f)", "uint(value.y*65535+0.5)"},

        {"uint(t.x * 65535.0f)", "uint(t.x*65535+0.5)"},

        {"uint(t.y * 65535.0f)", "uint(t.y*65535+0.5)"},

        {"uint(t1.x * 65535.0f)", "uint(t1.x*65535+0.5)"},

        {"uint(t1.y * 65535.0f)", "uint(t1.y*65535+0.5)"},

        {"uint(value.x * 255.0f)", "uint(value.x*255+0.5)"},

        {"uint(value.y * 255.0f)", "uint(value.y*255+0.5)"},

        {"uint(value.z * 255.0f)", "uint(value.z*255+0.5)"},

        {"uint(value.w * 255.0f)", "uint(value.w*255+0.5)"},

        {"uint(value.x * 127.0f + 128.0f)", "uint(int(round(value.x*127)))"},

        {"uint(value.y * 127.0f + 128.0f)", "uint(int(round(value.y*127)))"},

        {"uint(value.z * 127.0f + 128.0f)", "uint(int(round(value.z*127)))"},

        {"uint(value.w * 127.0f + 128.0f)", "uint(int(round(value.w*127)))"},

    };
    unsigned char *at = gpu + GPU_FETCH_TEXT;
    DWORD old;
    int i, k, n, done = 0;
    if (!VirtualProtect(at, GPU_FETCH_SIZE, PAGE_READWRITE, &old)) return 0;
    for (i = 0; i < (int)(sizeof fix / sizeof fix[0]); i++) {
        const char *was = fix[i][0], *now = fix[i][1];
        int len = 0, nlen = 0;
        while (was[len]) len++;
        while (now[nlen]) nlen++;
        for (k = 0; k + len <= GPU_FETCH_SIZE; k++) {
            for (n = 0; n < len && at[k + n] == (unsigned char)was[n]; n++) ;
            if (n < len) continue;
            for (n = 0; n < len; n++) at[k + n] = n < nlen ? (unsigned char)now[n] : ' ';
            done++;
        }
    }
    VirtualProtect(at, GPU_FETCH_SIZE, old, &old);
    if (done == (int)(sizeof fix / sizeof fix[0]))
        OutputDebugStringA("kernelx: VGPUDX12.dll turns normalized vertex data back into its bits exactly\n");
    else if (done)
        OutputDebugStringA("kernelx: VGPUDX12.dll's normalized vertex fetch fixed only in part\n");
    return done;
}

/* A piece of VGPUDX12's HLSL text, from the start of one string to the end of another, and new text in its place,
   padded with spaces. */
typedef struct { unsigned char *at; int size; } text_piece;
static int text_at(const unsigned char *at, const char *s) {        /* its length if it is there */
    int n;
    for (n = 0; s[n]; n++) if (at[n] != (unsigned char)s[n]) return 0;
    return n;
}
static text_piece find_text(DWORD rva, int size, const char *from, const char *to) {
    text_piece t = {0, 0};
    int k, n;
    for (k = 0; k < size; k++) {
        if (!t.at && text_at(gpu + rva + k, from)) t.at = gpu + rva + k;
        if (t.at && (n = text_at(gpu + rva + k, to)) != 0) { t.size = (int)(gpu + rva + k + n - t.at); break; }
    }
    return t;
}
static int fits(text_piece t, const char *now) {
    int n = 0;
    while (now[n]) n++;
    return t.size >= n;
}
static int replace_text(text_piece t, const char *now) {
    DWORD old;
    int k;
    if (!t.size || !fits(t, now) || !VirtualProtect(t.at, t.size, PAGE_READWRITE, &old)) return 0;
    for (k = 0; k < t.size; k++) t.at[k] = *now ? (unsigned char)*now++ : ' ';
    VirtualProtect(t.at, t.size, old, &old);
    return 1;
}

/* 16-bit float vertex data. VGPUDX12 opens these buffers as R16G16_FLOAT, so the GPU reads the halves before the
   360's byte swap, and f32tof16 turns them back into bits to swap. A half whose exponent bits are all ones, which
   here means a low byte of 7Ch to 7Fh or FCh to FFh in the 360's value, is read as a NaN and loses its other bits.
   X-Men Origins: Wolverine keeps texture coordinates this way: one vertex in 32 or so got a wrong one and drew a
   patch of rings on Wolverine's skin. An R16G16_UNORM view gives the bits back exactly, as in the fix above. The view
   format is in a std::map that the DLL has filled by the time this runs, so I change the two entries there. */
#define GPU_HALF_TEXT 0x472800
#define GPU_HALF_SIZE 0xa00
#define GPU_FETCH_MAP 0x82a928      /* 360 vertex format to fetch functions and view; the halves are 31Fh and 320h */
typedef struct map_node {
    struct map_node *left, *parent, *right;
    char color, is_end, pad[6];
    int key, pad2;                  /* +20h */
    u64 names[3];
    int info[6];                    /* +40h; the DXGI format is info[3] */
} map_node;
static int *half_view(int key) {
    map_node *end = *(map_node **)(gpu + GPU_FETCH_MAP), *n = end ? end->parent : 0;
    while (n && !n->is_end && n->key != key) n = key < n->key ? n->left : n->right;
    return n && !n->is_end && n->info[3] == 34 ? &n->info[3] : 0;      /* R16G16_FLOAT */
}
static int patch_half_text(void) {
    static const char le[] =
        "float2 FetchByID_LE_FLOAT16_2(Buffer<float2> vb,uint id,uint stride,uint offset)"
        "{return f16tof32(uint2(vb.Load(id*stride+offset)*65535+0.5));}\n"
        "float4 FetchByID_LE_FLOAT16_4(Buffer<float2> vb,uint id,uint stride,uint offset)"
        "{return float4(FetchByID_LE_FLOAT16_2(vb,id,stride,offset),FetchByID_LE_FLOAT16_2(vb,id,stride,offset+1));";
    static const char be[] =
        "float2 EndianSwapFloat16x2(float a,float b,uint endian)"
        "{return f16tof32(EndianSwapPack16x2(uint(a*65535+0.5),uint(b*65535+0.5),endian));}\n"
        "float4 EndianSwapFloat16x4(float a,float b,float c,float d,uint endian)"
        "{return float4(EndianSwapFloat16x2(a,b,endian),EndianSwapFloat16x2(c,d,endian));";
    text_piece l = find_text(GPU_HALF_TEXT, GPU_HALF_SIZE, "float2 FetchByID_LE_FLOAT16_2(", "return float4(t1, t2);");
    text_piece b = find_text(GPU_HALF_TEXT, GPU_HALF_SIZE, "float2 EndianSwapFloat16x2(", "f16tof32(result.w));");
    int *two = half_view(0x31f), *four = half_view(0x320);
    /* the views and the text have to change together */
    if (!two || !four || !fits(l, le) || !fits(b, be) || !replace_text(l, le) || !replace_text(b, be)) {
        OutputDebugStringA("kernelx: VGPUDX12.dll's 16-bit float vertex data is not as expected; left alone\n");
        return 0;
    }
    *two = *four = 35;              /* R16G16_UNORM */
    OutputDebugStringA("kernelx: VGPUDX12.dll swaps 16-bit float vertex data without losing bits\n");
    return 1;
}

/* Triangle strips with a reset index. VGPUDX12 draws a strip as a list: HostToGuestIndex (HLSL in .rdata) turns
   each host vertex into a guest index and takes the winding of triangle n from n & 1, counted from the start of the
   draw. On the 360 a reset index starts a new strip, and its first triangle has the winding of triangle 0 again.
   Where a strip holds an odd number of slots, the next one comes out mirrored and the back-face cull drops it:
   Iron Man's terrain lost every other row of each patch, which showed the sky, the patch skirts and black holes.
   I replace the function with the same code, written short, whose strip case walks back from the triangle to the
   last reset index (256 at most, then the old parity) and counts the winding from there. A strip without reset
   indices counts from the start of the draw, as before: I once let s follow the triangle there too, so every other
   triangle faced away, and X-Men Origins: Wolverine lost half of a full-screen pass. */
#define GPU_INDEX_TEXT 0x46c000     /* HostToGuestIndex in the shared HLSL text */
#define GPU_INDEX_SIZE 0x1000
static int patch_strip_text(void) {
    static const char was[] = "uint HostToGuestIndex(uint hostIndex)", end[] = "return guestIndex;\n}";
    static const char now[] =
        "uint HostToGuestIndex(uint hostIndex){const uint primitiveType=IbDescPrimType(PackedIbDesc);"
        "const bool useIndexBuf=IbDescUseIndexBuf(PackedIbDesc);const bool useResetIdx=IbDescUseResetIdx(PackedIbDesc);"
        "uint guestIndex=hostIndex;uint idx0,idx1,idx2,vertInPrim;switch(primitiveType){\n"
        "case 4:{uint primIndex=hostIndex/3;vertInPrim=hostIndex%3;idx0=primIndex*3;idx1=primIndex*3+1;"
        "idx2=primIndex*3+2;break;}\n"
        "case 5:{uint primIndex=hostIndex/3;vertInPrim=hostIndex%3;idx0=0;idx1=primIndex+1;idx2=primIndex+2;"
        "if(vertInPrim==0){guestIndex=0;}else{guestIndex=primIndex+vertInPrim;}break;}\n"
        "case 6:{uint primIndex=hostIndex/3;vertInPrim=hostIndex%3;uint s=0;if(useIndexBuf&&useResetIdx){"
        "s=primIndex;uint k=0;[loop]while(k<256&&s>0&&FetchIndexBuffer(s-1)!=ResetIndex){s--;k++;}if(k==256)s=0;}"
        "bool parity=((primIndex-s)&1)==1;idx0=primIndex;idx1=primIndex+(parity?2:1);idx2=primIndex+(parity?1:2);"
        "if(vertInPrim==0){guestIndex=idx0;}else if(vertInPrim==1){guestIndex=idx1;}else{guestIndex=idx2;}break;}\n"
        "case 13:{uint quadIndex=hostIndex/6;uint posInQuad=hostIndex%6;const uint guestVertexOffsets[6]={0,1,2,2,3,0};"
        "guestIndex=quadIndex*4+guestVertexOffsets[posInQuad];break;}\n"
        "default:break;}\n"
        "if(useIndexBuf){if(useResetIdx){guestIndex=GetTriangleIndexWithReset(idx0,idx1,idx2,vertInPrim);}"
        "else{guestIndex=FetchIndexBuffer(guestIndex);}}return guestIndex;}";
    if (!replace_text(find_text(GPU_INDEX_TEXT, GPU_INDEX_SIZE, was, end), now)) return 0;
    OutputDebugStringA("kernelx: VGPUDX12.dll starts the winding again after a strip's reset index\n");
    return 1;
}

/* Jumps on a predicate. In the HLSL that VGPUDX12 makes from a 360 shader, such a jump is taken if
   BallotAll(p, test) says so, and the PC's text has only "return 1" there: every one is taken, whatever the
   predicate. Minecraft's vertex shaders pick the kind of fog that way, so all of them got linear fog. With the fog
   off its two distances are 0, and 0 / 0 came out as full fog: the inventory's items were flat pale blue. BallotAny
   has the same stub, which I leave: it says whether a block can be passed over, and 1 only means that it can't. */
static int patch_jump_text(void) {
    if (!replace_text(find_text(GPU_INDEX_TEXT, 0x4000, "uint BallotAll(uint p, uint test)", "return 1;"),
                      "uint BallotAll(uint p, uint test){return p==test;")) return 0;
    OutputDebugStringA("kernelx: VGPUDX12.dll looks at the predicate before a jump\n");
    return 1;
}

/* VGPUDX12 keeps compiled shaders in %LOCALAPPDATA%\<package>\ShaderCache\XeO3_ShaderCache and loads them at the
   next start without looking at the HLSL text, so once I change that text I rename the folder: shaders built from
   the old text stay in the old folder. Bump GPU_CACHE_NAME after any change to the patches above or to shaders.h.
   The cache cannot tell a patched shader from an unpatched one either, so a run with FUELROD_KX_SKIP gets a folder
   of its own for each skip list (FuelRod_Skip<4 hex digits>): a test run once left Spider-Man's later runs with
   the unpatched copy shaders and a black screen. */
#define GPU_CACHE_DIR 0x460658      /* L"\\XeO3_ShaderCache" */
#define GPU_CACHE_NAME L"\\FuelRod_ShadersB"  /* the same length */
static void rename_shader_cache(void) {
    DWORD old, hash = 2166136261u;
    int n;
    static const unsigned short was[] = L"\\XeO3_ShaderCache";
    unsigned short now[] = GPU_CACHE_NAME;
    char say[80] = "kernelx: VGPUDX12.dll keeps its shaders in ShaderCache";     /* 54 characters */
    volatile unsigned short *dir = (volatile unsigned short *)(gpu + GPU_CACHE_DIR);
    if (skip_list[0]) {
        static const unsigned short skip[] = L"\\FuelRod_Skip";
        const char *p;
        for (p = skip_list; *p; p++) hash = (hash ^ (unsigned char)*p) * 16777619u;
        for (n = 0; n < 13; n++) now[n] = skip[n];
        for (n = 0; n < 4; n++) now[13 + n] = (unsigned short)"0123456789abcdef"[hash >> (12 - 4 * n) & 15];
    }
    for (n = 0; n < (int)(sizeof was / sizeof was[0]) && dir[n] == was[n]; n++) ;
    if (n == (int)(sizeof was / sizeof was[0]) && sizeof now == sizeof was &&
        VirtualProtect((void *)dir, sizeof now, PAGE_READWRITE, &old)) {
        for (n = 0; n < (int)(sizeof now / sizeof now[0]); n++) dir[n] = now[n];
        VirtualProtect((void *)dir, sizeof now, old, &old);
        for (n = 0; n < 17; n++) say[54 + n] = (char)now[n];
        say[54 + 17] = 0;
        OutputDebugStringA(say);
        OutputDebugStringA("\n");
    }
}

/* Loads of multisampled surfaces. When a surface takes over a part of EDRAM that another one drew, VGPUDX12 copies
   the contents with a full-screen draw for each sample (3c314 for color, 3c434 for depth). Its shader takes the sample
   from the constants, but both loops always put 0 there, and the pipeline writes every sample, so all of them end up
   with what sample 0 held. A game that draws its depth first and tests against it later loses the other samples
   wherever a triangle slopes the wrong way: half of Wolverine's skin was half as bright in X-Men Origins: Wolverine.
   I put the loop's sample in the constants and draw it with a pipeline that writes that sample only. VGPUDX12's own
   code makes those the first time one is needed, from copies of what it made the first pipeline from. */
#define GPU_LOAD 0x3e114            /* load(..., {root signature, pipeline}, constants, ...), called at */
#define GPU_LOAD_CALL1 0x3c3f5
#define GPU_LOAD_CALL2 0x3c561
#define GPU_LOAD_SAMPLE1 0x3c3e1    /* mov dword [rbp-41h],0 */
#define GPU_LOAD_SAMPLE2 0x3c4f6    /* the same, and mov dword [rbp-39h],0 */
#define GPU_MAKE_PIPELINE 0x5e268   /* make(this, entry), in a vtable at */
#define GPU_MAKE_SLOT 0x460d68
#define GPU_MAKE_DESC_CALL 0x5e2ec  /* its call to: */
#define GPU_PIPELINE 0x74130                /* a D3D12_GRAPHICS_PIPELINE_STATE_DESC with its defaults, for a format */
typedef struct {
    void *shader;
    u64 size, pad;
    int number, format;             /* +18h: 6 * kind + 0, 3 or 5 for 1x, 2x, 4x; +1Ch: DXGI format */
    int samples, special;           /* +20h: log2 */
    u64 depth;
    void *root, *pipeline;          /* +30h: the result */
    u64 more[2];
} load_entry;
typedef void (*make_t)(void *self, load_entry *e);
typedef void (*load_t)(void *a, void *b, void *c, void *d, u64 e, u64 f, u64 g, u64 h, void **use, int *constants, u64 k, u64 l);
static struct { void *pipeline; u64 self[20]; load_entry from, one[4], hdr[4]; } loads[256];
static volatile long load_count;
static int loads_patched;
static int load_hdr(int i, int sample, void ***use);

static void make_pipeline(void *self, load_entry *e) {
    ((make_t)(gpu + GPU_MAKE_PIPELINE))(self, e);
    if ((e->samples > 0 || e->format == 17 || e->format == 42) && e->samples >= 0 && e->samples < 3 && e->pipeline) {
        int k, i = _InterlockedIncrement(&load_count) - 1;
        if (i < 256) {              /* both are gone after this; the pipeline moves to a table */
            for (k = 0; k < 20; k++) loads[i].self[k] = ((u64 *)self)[k];
            loads[i].from = *e;
            loads[i].pipeline = e->pipeline;
        }
    }
}
/* the sample goes in bits 8 and up of the sample count, which only reaches this call */
static unsigned char *load_description(unsigned char *desc, int format, char depth, int samples) {
    typedef unsigned char *(*make_desc_t)(unsigned char *, int, char, int);
    desc = ((make_desc_t)(gpu + GPU_PIPELINE))(desc, format, depth, samples & 255);
    if (samples >> 8) *(DWORD *)(desc + 0x1c0) = 1u << ((samples >> 8) - 1);       /* SampleMask */
    return desc;
}
static void load_sample(void *a, void *b, void *c, void *d, u64 e, u64 f, u64 g, u64 h, void **use, int *constants, u64 k, u64 l) {
    static int count, next = -1;    /* the loops count down to sample 0 */
    int i, n, sample = constants[14];
    if (sample != next) count = sample + 1;
    next = sample - 1;
    n = load_count < 256 ? load_count : 256;
    for (i = 0; i < n && loads[i].pipeline != use[1]; i++) ;
    if (i < n && load_hdr(i, sample, &use)) {
        ;
    } else if (i < n && count > 1 && count == 1 << loads[i].from.samples) {
        load_entry *one = &loads[i].one[sample];
        if (!one->pipeline) {
            *one = loads[i].from;
            one->root = one->pipeline = 0;
            one->more[0] = one->more[1] = 0;
            one->samples |= (sample + 1) << 8;
            ((make_t)(gpu + GPU_MAKE_PIPELINE))(loads[i].self, one);
            if (one->pipeline) OutputDebugStringA("kernelx: made a pipeline that loads one sample\n");
        }
        if (one->pipeline && one->root) use = &one->root;
        else constants[14] = 0;
    } else constants[14] = 0;       /* as it was */
    ((load_t)(gpu + GPU_LOAD))(a, b, c, d, e, f, g, h, use, constants, k, l);
}
static void patch_sample_loads(unsigned char *stub) {
    static const unsigned char was1[7] = {0xc7, 0x45, 0xbf, 0, 0, 0, 0},
        now1[7] = {0x8d, 0x47, 0xff,                /* lea eax,[rdi-1]: rdi counts down from the samples */
                   0x89, 0x45, 0xbf, 0x90},         /* mov [rbp-41h],eax; nop */
        was2[14] = {0xc7, 0x45, 0xbf, 0, 0, 0, 0, 0xc7, 0x45, 0xc7, 0, 0, 0, 0},
        now2[14] = {0x89, 0x45, 0xc7,               /* mov [rbp-39h],eax (0) */
                    0x8b, 0x45, 0x5f, 0xff, 0xc8,   /* mov eax,[rbp+5Fh]; dec eax: this one counts there */
                    0x89, 0x45, 0xbf,               /* mov [rbp-41h],eax */
                    0x31, 0xc0, 0x90};              /* xor eax,eax; nop */
    static void *const to[2] = {(void *)load_sample, (void *)load_description};
    static const DWORD calls[3] = {GPU_LOAD_CALL1, GPU_LOAD_CALL2, GPU_MAKE_DESC_CALL};
    static const DWORD target[3] = {GPU_LOAD, GPU_LOAD, GPU_PIPELINE};
    unsigned char was[5], now[5];
    u64 slot = (u64)(gpu + GPU_MAKE_PIPELINE), mine = (u64)make_pipeline;
    volatile unsigned char *q = stub;
    int i, done = 0;
    for (i = 0; i < 2; i++) {
        q[16 * i] = 0xff; q[16 * i + 1] = 0x25; *(volatile int *)(q + 16 * i + 2) = 0;     /* jmp [rip+0] */
        *(volatile u64 *)(q + 16 * i + 6) = (u64)to[i];
    }
    for (i = 0; i < 3; i++) {
        call_bytes(was, calls[i], target[i]);
        call_bytes(now, calls[i], (u64)(stub + (i == 2 ? 16 : 0) - gpu));
        done += change(calls[i], was, now, 5);
    }
    done += change(GPU_MAKE_SLOT, (const unsigned char *)&slot, (const unsigned char *)&mine, 8);
    /* the samples last: load_sample puts 0 back when it can't draw one alone */
    if (done == 4 && change(GPU_LOAD_SAMPLE1, was1, now1, 7) && change(GPU_LOAD_SAMPLE2, was2, now2, 14)) {
        loads_patched = 1;
        OutputDebugStringA("kernelx: VGPUDX12.dll loads each sample of a multisampled surface\n");
    }
}

/* Samplers of vertex shaders. The draw state has 32 slots, 16 and up for vertex shaders, and a draw takes all slots up to
   the highest one that its shaders use. But sampler_table (RVA 66154), which copies them to the GPU's heap, has room
   for 16 on its stack and in its cache: Minecraft reads a texture in a vertex shader, and the 17th sampler went over
   the stack's guard value, which ends the emulator (C0000409). This does the same for more than 16. */
#define GPU_SAMPLERS 0x66154        /* sampler_table(cache, GPU handle, draw state, count, heaps) */
#define GPU_SAMPLERS_CALL 0x65f8f
#define GPU_TAKE 0x608a0            /* take(heap, {heap, first, end}, count) */
static DWORD sampler_table(unsigned char *cache, u64 *out, const unsigned char *state, DWORD count, unsigned char *heaps) {
    typedef DWORD (*table_t)(unsigned char *, u64 *, const unsigned char *, DWORD, unsigned char *);
    typedef void *(*take_t)(void *, u64 *, DWORD);
    typedef void (WINAPI *copy_t)(void *, DWORD, const u64 *, const DWORD *, DWORD, const u64 *, const DWORD *, int);
    static u64 last[32];
    static unsigned char *last_cache;
    static DWORD last_count;
    u64 handles[32], range[2], to, *heap;
    DWORD i;
    int kept;
    if (count <= 16) return ((table_t)(gpu + GPU_SAMPLERS))(cache, out, state, count, heaps);
    if (count > 32) count = 32;
    /* a count of -1 in the cache says that these samplers are the last ones; the original never writes that */
    kept = *(DWORD *)(cache + 0x1a0) == ~0u && last_cache == cache && last_count == count &&
           *(u64 *)(cache + 0x1b8) == *(u64 *)(heaps + 0x350);
    for (i = 0; i < count; i++) {
        const u64 *one = (const u64 *)(state + 0x80 + 24 * i);     /* CPU handle, ?, number */
        handles[i] = one[0];
        if (last[i] != one[2]) kept = 0;
        last[i] = one[2];
    }
    if (!kept) {
        void *device = *(void **)(gpu + 0x831408);
        ((take_t)(gpu + GPU_TAKE))(heaps + 0x2f0, range, count);
        heap = (u64 *)range[0];
        to = heap[3] + (DWORD)((DWORD)range[1] * (DWORD)heap[2]);
        ((copy_t)(*(void ***)device)[23])(device, 1, &to, &count, count, handles, 0, 1);    /* CopyDescriptors */
        *(u64 *)(cache + 0x1a8) = range[0];
        *(u64 *)(cache + 0x1b0) = range[1];
        *(u64 *)(cache + 0x1b8) = *(u64 *)(heaps + 0x350);
        *(DWORD *)(cache + 0x1a0) = ~0u;
        last_cache = cache;
        last_count = count;
    }
    heap = *(u64 **)(cache + 0x1a8);
    *out = heap[4] + (DWORD)(*(DWORD *)(cache + 0x1b0) * (DWORD)heap[2]);
    return 1;
}
static void patch_sampler_table(unsigned char *stub) {
    volatile unsigned char *q = stub;
    unsigned char was[5], now[5];
    q[0] = 0xff; q[1] = 0x25; *(volatile int *)(q + 2) = 0;     /* jmp [rip+0] */
    *(volatile u64 *)(q + 6) = (u64)sampler_table;
    call_bytes(was, GPU_SAMPLERS_CALL, GPU_SAMPLERS);
    call_bytes(now, GPU_SAMPLERS_CALL, (u64)(stub - gpu));
    if (change(GPU_SAMPLERS_CALL, was, now, 5))
        OutputDebugStringA("kernelx: VGPUDX12.dll takes more than 16 samplers\n");
}

/* HDR render targets. The 360's 2_10_10_10_FLOAT (color formats 3 and 12) goes up to 31.875. PC GPUs can't draw to it,
   and VGPUDX12 uses R10G10B10A2_UNORM, which stops at 1: X-Men Origins: Wolverine copies its scene out divided by 8
   and came out far too dark, with the bright parts cut off. R16G16B16A16_FLOAT holds the whole range.
   VGPUDX12 saves these surfaces to its EDRAM buffer and loads them back as raw 32-bit words, through an R32_UINT
   resource in the same memory. With 64 bits a pixel that covers the top half of the picture only, and squashed:
   Wolverine draws its distortion over the scene in EDRAM, repaints the pixels it touched and keeps the rest, so black
   shapes hung in the air down to the middle of the screen. The format table also says how a format moves (kind 0 is
   raw 32 bits, kind 1 raw 64 bits, through R32G32_UINT). I give these two formats kind 1, note the surface where the
   kind is read, and use my own shaders if it has 16-bit floats (edram_hdr.hlsl). They turn those into the 360's 10-bit
   floats and back. The format there does not say enough: the same surface also moves as plain 2_10_10_10. FUELROD_KX_SKIP=hdr turns all this off, FUELROD_KX_SKIP=hdredram only the moves. */
#define GPU_SAVE_KIND 0x3dcf9               /* mov r10d,[rax+rbx+71FA6Ch]: r9 is the target, r11d log2 of the samples */
#define GPU_LOAD_KIND 0x6b2ad               /* mov esi,[rax+rcx+71FA6Ch]: rbx is the target */
#define GPU_SAVE 0x3df78                    /* save(..., &root signature, &pipeline), called at */
#define GPU_SAVE_CALL 0x3de29
#define GPU_IID_PIPELINE 0x6c32d0           /* IID_ID3D12PipelineState */
#include "../work/kernelx/edram_hdr.h"
static unsigned char *save_target, *load_target;    /* +40h: the surface, which starts with its texture */
static DWORD save_samples;
static int hdr_moves;
typedef u64 (*save_t)(u64 a, u64 b, u64 c, u64 d, u64 e, u64 f, u64 g, u64 h, u64 i, u64 j, void **root, void **pipeline);

static int is_hdr(unsigned char *target) {
    struct { u64 dimension, alignment, width; DWORD height, layers, format, samples, quality, layout, flags, pad; } desc;
    void ***surface = hdr_moves && target ? *(void ****)(target + 0x40) : 0;
    if (!surface || !*surface || !**surface) return 0;
    desc.format = 0;
    (*(void *(***)(void *, void *))**surface)[10](**surface, &desc);                        /* GetDesc */
    return desc.format == 9;        /* R16G16B16A16_TYPELESS: only these two formats use it */
}
static u64 save_surface(u64 a, u64 b, u64 c, u64 d, u64 e, u64 f, u64 g, u64 h, u64 i, u64 j, void **root, void **pipeline) {
    static void *mine[3];
    if (is_hdr(save_target) && save_samples < 3) {
        if (!mine[save_samples]) {
            struct { void *root; const void *code; u64 size; u64 node, cached, cached_size, flags; } desc =
                {*root, hdr_save[save_samples].code, hdr_save[save_samples].size, 0, 0, 0, 0};
            void *device = *(void **)(gpu + 0x831408);
            if ((*(long (***)(void *, void *, void *, void **))device)[11](device, &desc, gpu + GPU_IID_PIPELINE, &mine[save_samples]) < 0) {
                mine[save_samples] = 0;
                OutputDebugStringA("kernelx: no pipeline to save an HDR surface\n");
            }
        }
        if (mine[save_samples]) pipeline = &mine[save_samples];
    }
    return ((save_t)(gpu + GPU_SAVE))(a, b, c, d, e, f, g, h, i, j, root, pipeline);
}
/* the same pipeline as VGPUDX12's for kind 1, with my shader: one for each sample */
static int load_hdr(int i, int sample, void ***use) {
    load_entry *one = &loads[i].hdr[sample];
    if (!is_hdr(load_target) || loads[i].from.format != 17 && loads[i].from.format != 42) return 0;
    if (!one->pipeline) {
        int samples = loads[i].from.samples;
        *one = loads[i].from;
        one->shader = (void *)hdr_load[samples].code;
        one->size = hdr_load[samples].size;
        one->format = 17;           /* R32G32_UINT */
        one->root = one->pipeline = 0;
        one->more[0] = one->more[1] = 0;
        if (samples) one->samples |= (sample + 1) << 8;
        ((make_t)(gpu + GPU_MAKE_PIPELINE))(loads[i].self, one);
        if (!one->pipeline) OutputDebugStringA("kernelx: no pipeline to load an HDR surface\n");
    }
    if (!one->pipeline || !one->root) return 0;
    *use = &one->root;
    return 1;
}
static void patch_hdr_moves(unsigned char *stub) {
    static const unsigned char save_was[8] = {0x44, 0x8b, 0x94, 0x18, 0x6c, 0xfa, 0x71, 0},
        load_was[7] = {0x8b, 0xb4, 0x08, 0x6c, 0xfa, 0x71, 0};
    volatile unsigned char *q = stub;
    unsigned char was[5], now[8];
    int k, n = 0;
    if (!loads_patched) return;
    call_bytes(was, GPU_SAVE_CALL, GPU_SAVE);
    for (k = 0; k < 8; k++) if (gpu[GPU_SAVE_KIND + k] != save_was[k]) return;
    for (k = 0; k < 7; k++) if (gpu[GPU_LOAD_KIND + k] != load_was[k]) return;
    for (k = 0; k < 5; k++) if (gpu[GPU_SAVE_CALL + k] != was[k]) return;
    /* stub: the instruction, then mov rax,r9; mov [save_target],rax; mov eax,r11d; mov [save_samples],eax; ret */
    for (k = 0; k < 8; k++) q[n++] = save_was[k];
    q[n++] = 0x4c; q[n++] = 0x89; q[n++] = 0xc8;
    q[n++] = 0x48; q[n++] = 0xa3; *(volatile u64 *)(q + n) = (u64)&save_target; n += 8;
    q[n++] = 0x44; q[n++] = 0x89; q[n++] = 0xd8;
    q[n++] = 0xa3; *(volatile u64 *)(q + n) = (u64)&save_samples; n += 8;
    q[n] = 0xc3;
    /* stub+48: the instruction, then mov rax,rbx; mov [load_target],rax; ret */
    for (n = 48, k = 0; k < 7; k++) q[n++] = load_was[k];
    q[n++] = 0x48; q[n++] = 0x89; q[n++] = 0xd8;
    q[n++] = 0x48; q[n++] = 0xa3; *(volatile u64 *)(q + n) = (u64)&load_target; n += 8;
    q[n] = 0xc3;
    q[80] = 0xff; q[81] = 0x25; *(volatile int *)(q + 82) = 0;                              /* jmp [rip+0] */
    *(volatile u64 *)(q + 86) = (u64)save_surface;
    for (k = 5; k < 8; k++) now[k] = 0x90;
    call_bytes(now, GPU_SAVE_KIND, (u64)(stub - gpu));
    n = change(GPU_SAVE_KIND, save_was, now, 8);
    call_bytes(now, GPU_LOAD_KIND, (u64)(stub + 48 - gpu));
    n += change(GPU_LOAD_KIND, load_was, now, 7);
    call_bytes(now, GPU_SAVE_CALL, (u64)(stub + 80 - gpu));
    n += change(GPU_SAVE_CALL, was, now, 5);
    hdr_moves = n == 3;
}
#define GPU_TARGET_FORMATS 0x71fa70         /* 32 bytes a format: typeless, typed, sRGB */
static void patch_float_targets(void) {
    int i, done = 0;
    for (i = 3; i <= 12; i += 9) {
        DWORD old, *f = (DWORD *)(gpu + GPU_TARGET_FORMATS + 32 * i);
        if (f[0] != 23 || f[1] != 24 || !VirtualProtect(f, 8, PAGE_READWRITE, &old)) continue;
        f[0] = 9; f[1] = 10;
        VirtualProtect(f, 8, old, &old);
        done++;
        if (hdr_moves && f[-1] == 0 && VirtualProtect(f - 1, 4, PAGE_READWRITE, &old)) {
            f[-1] = 1;
            VirtualProtect(f - 1, 4, old, &old);
        }
    }
    if (done == 2) OutputDebugStringA("kernelx: VGPUDX12.dll draws 7e3 targets as 16-bit floats\n");
}

static void patch_gpu(void) {
    static const unsigned char call_original[5] = {0xe8, 0x7c, 0x03, 0x00, 0x00};   /* call +37Ch: GPU_VIEWPORT */
    unsigned char *pe, *stub = 0, *at, *end;
    DWORD old;
    int i;
    if (gpu)
        return;
    at = (unsigned char *)GetModuleHandleW(L"VGPUDX12.dll");
    if (!at)
        return;
    gpu = at;
    pe = at + *(DWORD *)(at + 0x3c);
    if (*(DWORD *)(pe + 8) != GPU_STAMP) {
        OutputDebugStringA("kernelx: not the VGPUDX12.dll this is made for; window offset left alone\n");
        return;
    }
    for (i = 0; i < 5; i++)
        if (at[GPU_CALL + i] != call_original[i]) {
            OutputDebugStringA("kernelx: VGPUDX12.dll is not as expected; window offset left alone\n");
            return;
        }
    /* a call rel32 has to land within 2 GB: a jump stub just past the DLL */
    end = at + *(DWORD *)(pe + 24 + 56);
    for (i = 1; i < 0x7000 && !stub; i++)
        stub = VirtualAlloc((void *)(((u64)end + 0xffff & ~(u64)0xffff) + (u64)i * 0x10000), 0x1000,
                            MEM_COMMIT_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!stub) {
        OutputDebugStringA("kernelx: no memory near VGPUDX12.dll; window offset left alone\n");
        return;
    }
    stub[0] = 0xff; stub[1] = 0x25; *(int *)(stub + 2) = 0;      /* jmp [rip+0] */
    *(u64 *)(stub + 6) = (u64)view_port;
    stub[16] = 0xff; stub[17] = 0x25; *(int *)(stub + 18) = 0;
    *(u64 *)(stub + 22) = (u64)texture_upload;
    stub[32] = 0xff; stub[33] = 0x25; *(int *)(stub + 34) = 0;
    *(u64 *)(stub + 38) = (u64)type0;
    stub[112] = 0xff; stub[113] = 0x25; *(int *)(stub + 114) = 0;
    *(u64 *)(stub + 118) = (u64)fetch_constants;
    {   /* stub+64: the reader's "out of buffer" path. Inside a called buffer it ends that buffer; in the ring it runs
           the two instructions it replaced and goes on as before. */
        static const unsigned char code[40] = {
            0x85, 0xd2,                                 /* test edx,edx (the depth) */
            0x74, 0x0e,                                 /* jz ring */
            0xff, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,    /* jmp [rip]: the end of the buffer */
            0x41, 0x8b, 0x47, 0x1c,                     /* ring: mov eax,[r15+1Ch] */
            0x89, 0x44, 0x24, 0x30,                     /* mov [rsp+30h],eax */
            0xff, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0};   /* jmp [rip]: the rest of the old path */
        int k;
        for (k = 0; k < 40; k++) ((volatile unsigned char *)stub)[64 + k] = code[k];
        *(u64 *)(stub + 64 + 10) = (u64)(gpu + GPU_BUFFER_END);
        *(u64 *)(stub + 64 + 32) = (u64)(gpu + GPU_OVERRUN + 8);
    }
    if (!skipped("copies"))
        patch_copies(stub + 128);           /* fills its part of the stub page while it can be written */
    if (!skipped("integer"))
        patch_integer(stub + 160);
    if (!skipped("wide"))
        patch_typed_store(stub + 256);
    if (!skipped("resolves"))
        patch_integer_resolves(stub + 512);
    if (!skipped("evictions"))
        patch_evictions(stub + 768);
    if (!skipped("readback"))
        patch_readback(stub + 832);
    if (!skipped("filters"))
        patch_filters(stub + 1088);
    if (!skipped("smooth"))
        patch_integer_views(stub + 1216);
    if (!skipped("overlay"))
        patch_overlay(stub + 2048);
    if (!skipped("samples"))
        patch_sample_loads(stub + 2112);
    if (!skipped("vertex"))
        patch_sampler_table(stub + 2176);
    if (!skipped("hdr") && !skipped("hdredram"))
        patch_hdr_moves(stub + 2208);
    VirtualProtect(stub, 0x1000, PAGE_EXECUTE_READ, &old);
    no_first_sample = skipped("firstsample");
    if (!skipped("viewport")) {
        if (!VirtualProtect(at + GPU_CALL, 5, PAGE_EXECUTE_READWRITE, &old))
            return;
        *(int *)(at + GPU_CALL + 1) = (int)(stub - (at + GPU_CALL + 5));
        VirtualProtect(at + GPU_CALL, 5, old, &old);
        FlushInstructionCache(GetCurrentProcess(), at + GPU_CALL, 5);
        OutputDebugStringA("kernelx: VGPUDX12.dll moves the viewport by the 360's window offset\n");
    }
    {
        int changed = 0;
        if (!skipped("normalized")) changed += patch_fetch_text();
        if (!skipped("halves")) changed += patch_half_text();
        if (!skipped("strips")) changed += patch_strip_text();
        if (!skipped("jumps")) changed += patch_jump_text();
        if (changed || skip_list[0]) rename_shader_cache();
    }
    if (!skipped("hdr"))
        patch_float_targets();
    if (!skipped("uploads"))
        patch_uploads(stub + 16);
    if (!skipped("packets"))
        patch_packets(stub + 32);
    /* Texture uploads are placed in VGPUDX12's own 32 MB heap, CpuStagedResources; when it is full the create
       at RVA ff586 fails with E_OUTOFMEMORY and the caller reads a null pointer. Give it 256 MB. The size is
       in the pool table, which is read once when the pools are made. */
    if (!skipped("heap") && *(u64 *)(at + GPU_STAGED) == 0x2000000 && VirtualProtect(at + GPU_STAGED, 8, PAGE_READWRITE, &old)) {
        *(u64 *)(at + GPU_STAGED) = 0x10000000;
        VirtualProtect(at + GPU_STAGED, 8, old, &old);
        OutputDebugStringA("kernelx: VGPUDX12.dll staging heap is 256 MB\n");
    }
    /* The buffers that the GPU converts textures from come from GpuStagedResources, 128 MB, and the caller (6951c)
       reads a null pointer in the same way when that is full. */
    if (!skipped("heap") && *(u64 *)(at + GPU_STAGED_GPU) == 0x8000000 && VirtualProtect(at + GPU_STAGED_GPU, 8, PAGE_READWRITE, &old)) {
        *(u64 *)(at + GPU_STAGED_GPU) = 0x20000000;
        VirtualProtect(at + GPU_STAGED_GPU, 8, old, &old);
        OutputDebugStringA("kernelx: VGPUDX12.dll GPU staging heap is 512 MB\n");
    }
    /* The host surfaces for EDRAM come from RenderTargetHeap, 256 MB. When it is full, 3c678 evicts the idle ones
       and tries once more, and its caller (3cafb) uses the null resource if that fails too. Spider-Man: Edge of
       Time fills it with surfaces in use. Give it 1 GB, and have the eviction start at 80% of that. */
    {
        static const unsigned char was[4] = {0x48, 0xc1, 0xe1, 0x1c}, now[4] = {0x48, 0xc1, 0xe1, 0x1e};
        if (!skipped("heap") && *(u64 *)(at + GPU_TARGETS) == 0x10000000 && change(GPU_TARGETS_LIMIT, was, now, 4)
            && VirtualProtect(at + GPU_TARGETS, 8, PAGE_READWRITE, &old)) {
            *(u64 *)(at + GPU_TARGETS) = 0x40000000;
            VirtualProtect(at + GPU_TARGETS, 8, old, &old);
            OutputDebugStringA("kernelx: VGPUDX12.dll render target heap is 1 GB\n");
        }
    }
    /* Event 1Ah asks the GPU for the screen extents of what it drew. With its flag clear (+1D9h here, +1D1h on
       the Xbox One) either DLL writes fixed whole-screen extents. With it set, the One's writes a start value
       and keeps the address for a later result; this one writes nothing, so a predicated-tiling game drops its
       draws from every tile after the first. Writing the fixed extents always is a safe stand-in. */
    if (!skipped("extents") && at[GPU_EXTENTS] == 0x74 && VirtualProtect(at + GPU_EXTENTS, 1, PAGE_EXECUTE_READWRITE, &old)) {
        at[GPU_EXTENTS] = 0xeb;
        VirtualProtect(at + GPU_EXTENTS, 1, old, &old);
        FlushInstructionCache(GetCurrentProcess(), at + GPU_EXTENTS, 1);
        OutputDebugStringA("kernelx: VGPUDX12.dll always writes the screen extents\n");
    }
    /* VGPUDX12 opens a 16-bit index buffer as R16_UINT, one index per element, but its vertex shader reads the
       buffer as 32-bit words and halves the position, so it gets indices 0,0,1,0,2,0 where the game has
       0,1,2,0,3,1. Telling the shader that every index is 32-bit makes it read one element per index, which is
       right for both formats: an R16_UINT element comes out as a 32-bit value with the top half clear. */
    {
        static const unsigned char was[6] = {0x81, 0xe1, 0x80, 0, 0, 0}, now[6] = {0xb9, 0x80, 0, 0, 0, 0x90};
        if (!skipped("indices") && change(GPU_INDEX, was, now, 6))      /* mov ecx,80h; nop */
            OutputDebugStringA("kernelx: VGPUDX12.dll reads 16-bit indices one by one\n");
    }
}

/* --- the package's HDD folder --- */
#define PATH 600
#define STORAGE L"\\FuelRodPC\\VirtualDrive\\Harddisk\\Partition1"    /* below %LOCALAPPDATA%; the template's identity */
typedef unsigned short u16;
static unsigned append(u16 *path, unsigned n, const u16 *more) { while (*more && n < PATH - 1) path[n++] = *more++; path[n] = 0; return n; }

static void copy_folder(u16 *from, unsigned f, u16 *to, unsigned t, int content) {
    FOUND item;
    HANDLE search;
    CreateDirectoryW(to, 0);
    append(from, f, L"\\*");
    search = FindFirstFileW(from, &item);
    if (search == (HANDLE)-1) return;
    do {
        unsigned f2, t2, i;
        static const u16 name[] = L"content";
        if (item.name[0] == '.' && (!item.name[1] || item.name[1] == '.')) continue;
        f2 = append(from, append(from, f, L"\\"), item.name);
        t2 = append(to, append(to, t, L"\\"), item.name);
        for (i = 0; i < 7 && (item.name[i] | 0x20) == name[i]; i++) ;
        if (item.attributes & 0x10) copy_folder(from, f2, to, t2, content || (i == 7 && !item.name[7]));
        else if (CopyFileW(from, to, content)) OutputDebugStringA("kernelx: copied a file to the emulated hard disk\n");
    } while (FindNextFileW(search, &item));
    FindClose(search);
}

static void fill_hdd(void) {
    static u16 from[PATH], to[PATH];
    unsigned i, f = GetModuleFileNameW(0, from, 260), t = GetEnvironmentVariableW(L"LOCALAPPDATA", to, 260), base;
    while (f && from[f - 1] != '\\') f--;
    f = append(from, f, L"HDD");
    if (!t || t >= 260 || GetFileAttributesW(from) == ~0ul) return;
    base = t;
    t = append(to, t, STORAGE);
    for (i = base + 1; i < t; i++)                              /* make the folders above it */
        if (to[i] == '\\') { to[i] = 0; CreateDirectoryW(to, 0); to[i] = '\\'; }
    copy_folder(from, f, to, t, 0);
}

/* --- PIX captures --- */
static u16 pix_folder[300];
static void *capturer;
static DWORD WINAPI capture_later(void *arg) {
    typedef long (WINAPI *CAPTURE_NEXT)(const u16 *file, unsigned frames);
    static u16 name[PATH], asked[PATH];
    CAPTURE_NEXT next = (CAPTURE_NEXT)GetProcAddress(capturer, "CaptureNextFrame");
    unsigned n = append(name, append(name, 0, pix_folder), L"\\frame_0.wpix");
    (void)arg;
    append(asked, append(asked, 0, pix_folder), L"\\capture");
    for (;;) {
        Sleep(500);
        if (GetFileAttributesW(asked) == ~0ul) continue;
        DeleteFileW(asked);
        if (next && next(name, 1) >= 0) OutputDebugStringA("kernelx: PIX capture asked for\n");
        name[n - 6] = name[n - 6] == '9' ? '0' : name[n - 6] + 1;
    }
}
/* WinPixGpuCapturer.dll: the file FUELROD_PIX_DLL names, else the one of the newest PIX in Program Files, whose
   folders are named after their versions (2612.15). */
static void pix_dll(u16 *dll) {
    static u16 newest[260];
    FOUND item;
    HANDLE search;
    unsigned i, n = GetEnvironmentVariableW(L"FUELROD_PIX_DLL", dll, PATH);
    if (n && n < PATH) return;
    n = append(dll, 0, L"C:\\Program Files\\Microsoft PIX\\");
    append(dll, n, L"*");
    search = FindFirstFileW(dll, &item);
    if (search != (HANDLE)-1) {
        do {
            if (!(item.attributes & 0x10) || item.name[0] == '.') continue;
            for (i = 0; item.name[i] && item.name[i] == newest[i]; i++) ;
            if (item.name[i] > newest[i]) for (i = 0; (newest[i] = item.name[i]) != 0; i++) ;
        } while (FindNextFileW(search, &item));
        FindClose(search);
    }
    append(dll, append(dll, n, newest), L"\\WinPixGpuCapturer.dll");
}
static void pix(void) {          /* the capture layer has to be there before VGPUDX12 makes its D3D12 device */
    static u16 dll[PATH];
    if (!pix_folder[0] || capturer) return;
    pix_dll(dll);
    capturer = LoadLibraryW(dll);
    if (capturer) CreateThread(0, 0, capture_later, 0, 0, 0);
    else pix_folder[0] = 0;
}

/* --- 8-byte textures ---
   VGPUDX12 converts a texture either into a buffer that it then copies to the texture, or straight into the texture
   through a UAV whose format is the raw unsigned integer of the texel's size (RVA 85d88: R8, R16, R32, R32G32 or
   R32G32B32A32_UINT). It takes the second way when the format supports typed UAV stores. D3D12 lets an R32_UINT
   view onto any 4-byte format, but for 8 bytes only R32G32 textures take an R32G32_UINT view: on an R16G16B16A16
   one (Spider-Man: Edge of Time, at its first video) CreateUnorderedAccessView fails, D3D12 removes the device and
   VGPUDX12 later reads a null pointer (RVA 6951c). The Xbox One's D3D allows it.
   typed_store() is RVA 69700, the function that VGPUDX12 asks. When the upload path (RVA 68b28, the call at
   68b5b) asks about an R16G16B16A16 or R32G8X24 format it says no, so that the upload takes the buffer way. The
   other callers get the GPU's answer: texture creation (RVA 6a71a, 6a74f) decides from it whether a texture may
   have UAVs, and the resolves (fbdd9, fc57f) whether they write the texture through a UAV. Neither way of a
   resolve writes integers, see "Resolves into integer textures" below.
   VGPUDX12 was built with whole-program optimization, and its callers keep values in registers that the x64
   convention lets a callee change but 69700 does not (it changes only rax, rcx and r8; 69da8 keeps r9): after
   the call at 6a71a, which only 3D textures make, the call at 6a74f takes the format in edx and the device's table
   in r9 from before it. My first C version changed rdx there. keep_registers() puts a stub in front of each C
   function that saves and restores every register but rax, so that no caller depends on what the compiler did.
   A build that answered the upload path alone, without the stubs, made PIX captures with a black screen; I never
   found out why, and with the stubs it has not happened again.
   The conversion shader is picked apart from that, once per texture, by RVA 69da8 from the texture's kind
   (texture+0xd0): kind 0 gets a shader that writes a buffer, kind 1 one that writes a 2D texture, kind 2 asks
   typed_store(), kind 3 is 3D. A kind 1 texture whose format has no typed store was uploaded through a buffer view
   by the 2D texture shader, which wrote nothing there: Spider-Man's scene came out black, and sRGB textures go the
   same way on this GPU. pick_shader() is RVA 69da8 with kind 1 handled as kind 2, with the upload's answer. The
   table holds five shaders (RVA 8312b0, 16 bytes each). */
#define GPU_UPLOAD_ASKS 0x68b60     /* return address of the upload path's call to 69700 */
static int eight_byte(DWORD format) {
    return (format >= 9 && format <= 14) || (format >= 19 && format <= 22);  /* R16G16B16A16_*, R32G8X24 and kin */
}
static unsigned char supports_typed(unsigned char *settings, DWORD format) {
    if (format >= 0xc0)
        return 0;
    return (unsigned char)((*(DWORD *)(settings + 0xc4 + (u64)format * 12) >> 7) & 1);  /* FORMAT_SUPPORT2 0x80 */
}
static unsigned char typed_store(unsigned char *settings, DWORD format, unsigned char *caller) {   /* via a keeper */
    if (eight_byte(format) && caller == gpu + GPU_UPLOAD_ASKS)
        return 0;
    return supports_typed(settings, format);
}
static void *pick_shader(DWORD kind, unsigned char a, unsigned char b, DWORD format) {
    unsigned char *table = gpu + GPU_SHADERS;
    u64 both = (a && b) ? 0x10 : 0;
    if (kind == 1 || kind == 2)                 /* the upload's answer */
        return table + both + (!eight_byte(format) && supports_typed(*(unsigned char **)(gpu + GPU_SETTINGS), format)
                               ? 0x20 : 0);
    if (kind == 0)
        return table + both;
    if (kind == 3)
        return table + 0x40;
    return table;
}
static int jump_to(DWORD rva, const unsigned char *expected, void *to) {
    unsigned char *at = gpu + rva;
    DWORD old;
    int i;
    for (i = 0; i < 14; i++)
        if (at[i] != expected[i])
            return 0;
    if (!VirtualProtect(at, 14, PAGE_EXECUTE_READWRITE, &old))
        return 0;
    at[0] = 0xff; at[1] = 0x25; *(int *)(at + 2) = 0;               /* jmp [rip+0] */
    *(u64 *)(at + 6) = (u64)to;
    VirtualProtect(at, 14, old, &old);
    FlushInstructionCache(GetCurrentProcess(), at, 14);
    return 1;
}
/* Writes at `at` a stub that calls `to` and gives back rcx, rdx, r8 to r11 and xmm0 to xmm5 as they were. With
   pass_caller, `to` gets its caller's return address as the third argument. Returns the end of the stub. */
static unsigned char *keep_registers(unsigned char *at, void *to, int pass_caller) {
    static const unsigned char head[] = {
        0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53,     /* push rcx, rdx, r8, r9, r10, r11 */
        0x48, 0x81, 0xec, 0x88, 0x00, 0x00, 0x00,                        /* sub rsp,88h: rsp 16-aligned again */
        0xf3, 0x0f, 0x7f, 0x44, 0x24, 0x20, 0xf3, 0x0f, 0x7f, 0x4c, 0x24, 0x30,  /* movdqu [rsp+20h],xmm0 ... */
        0xf3, 0x0f, 0x7f, 0x54, 0x24, 0x40, 0xf3, 0x0f, 0x7f, 0x5c, 0x24, 0x50,
        0xf3, 0x0f, 0x7f, 0x64, 0x24, 0x60, 0xf3, 0x0f, 0x7f, 0x6c, 0x24, 0x70};
    static const unsigned char caller[] = {0x4c, 0x8b, 0x84, 0x24, 0xb8, 0x00, 0x00, 0x00};   /* mov r8,[rsp+0B8h] */
    static const unsigned char tail[] = {
        0xf3, 0x0f, 0x6f, 0x44, 0x24, 0x20, 0xf3, 0x0f, 0x6f, 0x4c, 0x24, 0x30,  /* movdqu xmm0,[rsp+20h] ... */
        0xf3, 0x0f, 0x6f, 0x54, 0x24, 0x40, 0xf3, 0x0f, 0x6f, 0x5c, 0x24, 0x50,
        0xf3, 0x0f, 0x6f, 0x64, 0x24, 0x60, 0xf3, 0x0f, 0x6f, 0x6c, 0x24, 0x70,
        0x48, 0x81, 0xc4, 0x88, 0x00, 0x00, 0x00,                        /* add rsp,88h */
        0x41, 0x5b, 0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59,     /* pop r11, r10, r9, r8, rdx, rcx */
        0xc3};
    volatile unsigned char *q = at;
    int i;
    for (i = 0; i < (int)sizeof head; i++) *q++ = head[i];
    if (pass_caller)
        for (i = 0; i < (int)sizeof caller; i++) *q++ = caller[i];
    *q++ = 0xff; *q++ = 0x15;                                           /* call [rip+tail]: the address after it */
    *(volatile int *)q = (int)sizeof tail; q += 4;
    for (i = 0; i < (int)sizeof tail; i++) *q++ = tail[i];
    *(volatile u64 *)q = (u64)to; q += 8;
    return (unsigned char *)q;
}
/* --- Resolves into integer textures ---
   A resolve whose texture is already on the host (RVA fc280, called only at fc1e9) runs one of VGPUDX12's
   ResolveSample shaders: they clamp the EDRAM value to +-32, multiply it by 2 to the copy's exponent bias and
   store a float4 into a UAV of the texture's resolve format (texture+178h). None of them writes integers, so into
   an R16G16B16A16_UINT view the float's bits clamp to FFFFh: Spider-Man resolves its bloom source that way (bias
   11, read back as integers times 2^-11) and its whole screen turned white. The resolves that write guest memory
   instead convert with fptoui and are right. color_resolve() gives such a resolve a UNORM view
   (SNORM for SINT) and 16 (15) off the bias, so that the stored 16 bits are the integer, within one: the texture is
   R16G16B16A16_TYPELESS, so the view is allowed. R16_UINT textures (R16_TYPELESS) go wrong in the same way: the
   level with the air vents resolves its fog into one, and all fog became 32 times full brightness. The bias is
   the second word of the resolve info, the copy's only use of it; the format is put back after the call. Other
   integer formats are left alone until a game shows one created typeless. */
#define GPU_COLOR_RESOLVE 0xfc280
#define GPU_COLOR_RESOLVE_CALL 0xfc1e9
typedef void (*COLOR_RESOLVE)(unsigned char *texture, DWORD *info, void *frame);
static void color_resolve(unsigned char *texture, DWORD *info, void *frame) {
    DWORD *format = (DWORD *)(texture + 0x178), was = *format, bias = info[1];
    DWORD now = was == 12 || was == 14 || was == 57 || was == 59 ? was - 1 : 0;     /* R16G16B16A16_UINT, _SINT and */
                                                            /* R16_UINT, _SINT: the _UNORM or _SNORM before it */
    if (now) {
        *format = now;
        info[1] = bias - (was == 12 || was == 57 ? 16 : 15);
    }
    ((COLOR_RESOLVE)(gpu + GPU_COLOR_RESOLVE))(texture, info, frame);
    if (now) {
        *format = was;
        info[1] = bias;
    }
}
/* stub: room for one keeper in the stub page, written before the page turns read-only */
static void patch_integer_resolves(unsigned char *stub) {
    unsigned char was[5], now[5];
    keep_registers(stub, (void *)(u64)color_resolve, 0);
    call_bytes(was, GPU_COLOR_RESOLVE_CALL, GPU_COLOR_RESOLVE);
    call_bytes(now, GPU_COLOR_RESOLVE_CALL, (u64)(stub - gpu));
    if (change(GPU_COLOR_RESOLVE_CALL, was, now, 5))
        OutputDebugStringA("kernelx: VGPUDX12.dll resolves into 16-bit integer textures through a normalized view\n");
}
/* --- Samplers of fetch instructions ---
   A 360 texture fetch can name its own filter, in place of the fetch constant's. The shader translator gives such a
   fetch a sampler of its own: the shader's list of samplers (3 bytes each: type, number, slot) has it as type 1, and
   the number picks a word at 34h in the shader, with the fetch constant in the low byte and the filters above it
   (RVA 10c3f4 packs them). The loop that fills the slots before a draw (RVA 65b4c) knows the type, but it only looks
   up a sampler for type 0, so a type 1 slot kept what an earlier draw had left in it. Spider-Man's shadow shader
   asks for single texels of the shadow map and blends 3x3 of them itself; it got a linear sampler, and all shadow
   edges had a comb pattern. Without the jump at 65c6d type 1 goes through the lookup too. fetch_sampler() stands in
   for the lookup (RVA 5b060, called at 65c94) and hands it a copy of the fetch constant with the instruction's
   filters. The loop compares the word with the one at 0BCh in the slot's record and never wrote that: it does now. */
#define GPU_SAMPLER 0x5b060
#define GPU_SAMPLER_CALL 0x65c94
#define GPU_SAMPLER_SKIP 0x65c6d
static void *fetch_sampler(void *context, void *out, const DWORD *fetch, const DWORD *own, DWORD *seen) {
    DWORD copy[6], word;
    int i;
    if (own) {
        for (i = 0; i < 6; i++) copy[i] = fetch[i];
        *seen = word = *own;
        if ((word >> 10 & 3) != 3) copy[3] = copy[3] & ~(3u << 19) | (word >> 10 & 3) << 19;      /* mag */
        if ((word >> 8 & 3) != 3) copy[3] = copy[3] & ~(3u << 21) | (word >> 8 & 3) << 21;        /* min */
        if ((word >> 12 & 3) != 3) copy[3] = copy[3] & ~(3u << 23) | (word >> 12 & 3) << 23;      /* mip */
        if ((word >> 18 & 7) != 7) copy[3] = copy[3] & ~(7u << 25) | (word >> 18 & 7) << 25;      /* anisotropy */
        fetch = copy;
    }
    return ((void *(*)(void *, void *, const DWORD *))(gpu + GPU_SAMPLER))(context, out, fetch);
}
/* The caller reloads or does not use the registers that a callee may change. */
static void patch_filters(unsigned char *stub) {
    static const unsigned char was[2] = {0x75, 0x51}, now[2] = {0x66, 0x90};    /* jne 65cc0; nop */
    static const unsigned char code[60] = {
        0x48, 0x83, 0xec, 0x38,                             /* sub rsp,38h */
        0x45, 0x31, 0xc9,                                   /* xor r9d,r9d */
        0x40, 0x84, 0xed,                                   /* test bpl,bpl         the type */
        0x74, 0x20,                                         /* jz go */
        0x48, 0x8b, 0x83, 0xc8, 0x00, 0x00, 0x00,           /* mov rax,[rbx+0C8h]   the shader */
        0x44, 0x0f, 0xb6, 0x4e, 0x01,                       /* movzx r9d,byte [rsi+1]   the number */
        0x4e, 0x8d, 0x4c, 0x88, 0x34,                       /* lea r9,[rax+r9*4+34h] */
        0x48, 0x8b, 0x83, 0xa8, 0x00, 0x00, 0x00,           /* mov rax,[rbx+0A8h] */
        0x48, 0x8d, 0x84, 0x38, 0xbc, 0x00, 0x00, 0x00,     /* lea rax,[rax+rdi+0BCh]   rdi: slot * 12 */
        0x48, 0x89, 0x44, 0x24, 0x20,                       /* go: mov [rsp+20h],rax */
        0xff, 0x15, 0x05, 0x00, 0x00, 0x00,                 /* call [rip+5] */
        0x48, 0x83, 0xc4, 0x38,                             /* add rsp,38h */
        0xc3};                                              /* ret */
    unsigned char call[5], to[5];
    int i;
    for (i = 0; i < 60; i++) ((volatile unsigned char *)stub)[i] = code[i];
    *(u64 *)(stub + 60) = (u64)fetch_sampler;
    call_bytes(call, GPU_SAMPLER_CALL, GPU_SAMPLER);
    call_bytes(to, GPU_SAMPLER_CALL, (u64)(stub - gpu));
    if (change(GPU_SAMPLER_CALL, call, to, 5) && change(GPU_SAMPLER_SKIP, was, now, 2))
        OutputDebugStringA("kernelx: VGPUDX12.dll uses the filters of fetch instructions\n");
}
/* The 360 does filter 16-bit textures whose fetch constant asks for integers: the texel counts as 0 to 65535 in place
   of 0 to 1. VGPUDX12 gives those a UINT view, and bit 14 of the texture's patch word has the shader turn the bits into
   a number; D3D12 has no filter for such a view. Spider-Man's bloom and fog layers are like that, a half to an eighth of
   the screen's size, and came out as blocks. texture_info() runs behind the function that fills in the texture's
   description (RVA 6a9e8, called at 6a446): it takes the bit out and multiplies the scale that the shader applies by
   65535. The stub gives the view of such a texture (6a6f2, from 48h in the description) the _UNORM format, which is
   the one before _UINT. The description keeps the UINT format, which color_resolve() goes by. */
#define GPU_TEXTURE_INFO 0x6a9e8
#define GPU_TEXTURE_INFO_CALL 0x6a446
#define GPU_VIEW_FORMATS 0x6a6f2
static void texture_info(unsigned char *info, void *fetch, int plain) {
    DWORD format;
    ((void (*)(unsigned char *, void *, int))(gpu + GPU_TEXTURE_INFO))(info, fetch, plain);
    format = *(DWORD *)(info + 0x48);
    if ((format == 12 || format == 36 || format == 57) && *(DWORD *)(info + 0xc) & 0x4000) {
        *(DWORD *)(info + 0xc) &= ~0x4000;
        *(float *)(info + 8) *= 65535;
    }
}
/* stub: 64 bytes, then room for a keeper */
static void patch_integer_views(unsigned char *stub) {
    static const unsigned char was[8] = {0x45, 0x8b, 0x78, 0x48,        /* mov r15d,[r8+48h] */
                                         0x41, 0x8b, 0x70, 0x4c};       /* mov esi,[r8+4Ch] */
    static const unsigned char code[37] = {
        0x45, 0x8b, 0x78, 0x48,                     /* mov r15d,[r8+48h] */
        0x41, 0x8b, 0x70, 0x4c,                     /* mov esi,[r8+4Ch] */
        0x41, 0xf6, 0x40, 0x0d, 0x40,               /* test byte [r8+0Dh],40h */
        0x75, 0x15,                                 /* jnz done */
        0x41, 0x83, 0xff, 0x0c,                     /* cmp r15d,12 */
        0x74, 0x0c,                                 /* je unorm */
        0x41, 0x83, 0xff, 0x24,                     /* cmp r15d,36 */
        0x74, 0x06,                                 /* je unorm */
        0x41, 0x83, 0xff, 0x39,                     /* cmp r15d,57 */
        0x75, 0x03,                                 /* jne done */
        0x41, 0xff, 0xcf,                           /* unorm: dec r15d */
        0xc3};                                      /* done: ret */
    unsigned char now[8] = {0, 0, 0, 0, 0, 0x0f, 0x1f, 0x00}, call[5], to[5];
    int i;
    for (i = 0; i < 37; i++) ((volatile unsigned char *)stub)[i] = code[i];
    keep_registers(stub + 64, (void *)(u64)texture_info, 0);
    call_bytes(now, GPU_VIEW_FORMATS, (u64)(stub - gpu));
    call_bytes(call, GPU_TEXTURE_INFO_CALL, GPU_TEXTURE_INFO);
    call_bytes(to, GPU_TEXTURE_INFO_CALL, (u64)(stub + 64 - gpu));
    if (change(GPU_VIEW_FORMATS, was, now, 8) && change(GPU_TEXTURE_INFO_CALL, call, to, 5))
        OutputDebugStringA("kernelx: VGPUDX12.dll can filter 16-bit integer textures\n");
}
/* --- The overlay ---
   The 360's display has a second picture that it lays over the main one, the registers D1OVL_*. XAM shows its pop-ups
   in it while a game runs. VGPUDX12 reads the registers (RVA 865c8) into its display object like the Xbox One's
   VGPUDX11, but where that one draws the overlay (RVA 33468) this one only saves and restores the state (db95a), so
   the pop-ups were heard and never seen. draw_picture() stands in for the function that draws a texture to the window
   (RVA 3d760) at its two calls in the present function, and draws the overlay with it after the main picture. The
   function still takes the overlay's blending (the last argument, 1) but goes on to use one pipeline that does not
   blend, made at RVA 5a6a0 and kept first in its object: the pop-ups came in a white box. blending() makes a second
   one in the same way, with the blend description that the last argument stands for (RVA 50dc20). */
#define GPU_DRAW 0x3d760
#define GPU_DRAW_CALL1 0x3f769              /* the whole main picture */
#define GPU_DRAW_CALL2 0xdb924              /* a part of it */
#define GPU_DISPLAY 0x7e87a8                /* the display object */
#define GPU_TEXTURES 0x7e8790               /* the host textures */
#define GPU_CONTEXT 0x7e8780                /* the D3D12 context; its command list is at +1C8h */
#define GPU_DESCRIBE 0x3c138                /* address, format, pitch, size to a fetch constant */
#define GPU_FIND_TEXTURE 0x3ed08            /* fetch constant to a counted host texture */
#define GPU_DROP_TEXTURE 0x5e040
#define GPU_BARRIER 0x60f28
#define GPU_DRAW_VS 0x4f3010                /* 8C8h bytes */
#define GPU_DRAW_PS 0x4f20a0                /* F70h bytes */
#define GPU_BLEND_OVERLAY 0x50dc20          /* a D3D12_BLEND_DESC, 148h bytes */
typedef struct { unsigned char *texture; void *count; } TEXTURE_REF;
typedef void (*DRAW)(void *blit, unsigned char *texture, void *target, u64 unused, const float *rect, const float *uv,
                     u64 unused2, u64 flag, u64 blend);
static void *blending(void) {
    static void *pipeline;
    static int tried;
    void *device = *(void **)(gpu + 0x831408);
    u64 made[0x290 / 8];
    unsigned char *desc;
    int i;
    if (tried || !device) return pipeline;
    tried = 1;
    desc = ((unsigned char *(*)(void *, DWORD, u64, u64))(gpu + GPU_PIPELINE))(made, 28, 0, 0);    /* R8G8B8A8_UNORM */
    *(void **)(desc + 8) = gpu + GPU_DRAW_VS;
    *(u64 *)(desc + 0x10) = 0x8c8;
    *(void **)(desc + 0x18) = gpu + GPU_DRAW_PS;
    *(u64 *)(desc + 0x20) = 0xf70;
    for (i = 0; i < 0x148; i += 4) *(volatile DWORD *)(desc + 0x78 + i) = *(DWORD *)(gpu + GPU_BLEND_OVERLAY + i);
    if ((*(long (***)(void *, void *, void *, void **))device)[10](device, desc, gpu + GPU_IID_PIPELINE, &pipeline) < 0)
        pipeline = 0;
    if (!pipeline) OutputDebugStringA("kernelx: no pipeline for the display's overlay\n");
    return pipeline;
}
static void draw_picture(void **blit, unsigned char *texture, void *target, u64 unused, const float *rect, const float *uv,
                         u64 unused2, u64 flag, u64 blend) {
    static const float whole[4] = {1, 1, 0, 0};
    unsigned char *display = *(unsigned char **)(gpu + GPU_DISPLAY);
    DRAW draw = (DRAW)(gpu + GPU_DRAW);
    DWORD *d = (DWORD *)display, fetch[6], barrier[5];
    void *opaque = blit[0], *pipeline;
    TEXTURE_REF found;
    float at[6], across, down;
    draw(blit, texture, target, unused, rect, uv, unused2, flag, blend);
    /* 1Ch, 20h: the main picture's size; 38h: the overlay's format, size, pitch, address, 50h: place, 58h: on */
    if (!display[0x58] || !d[0x48 / 4] || !d[0x1c / 4] || !d[0x20 / 4]) return;
    pipeline = blending();
    if (!pipeline) return;
    ((void (*)(u64, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD *))(gpu + GPU_DESCRIBE))
        (0, d[0x48 / 4], d[0x38 / 4], d[0x44 / 4], d[0x3c / 4], d[0x40 / 4], fetch);
    found.texture = 0;
    found.count = 0;
    ((void *(*)(void *, TEXTURE_REF *, DWORD *))(gpu + GPU_FIND_TEXTURE))(*(void **)(gpu + GPU_TEXTURES), &found, fetch);
    if (found.texture && *(void **)(found.texture + 8)) {
        barrier[0] = 1; barrier[1] = 1; barrier[2] = 2; barrier[3] = 0x80; barrier[4] = 6;      /* as for the main one */
        ((void (*)(void *, DWORD *, void *))(gpu + GPU_BARRIER))
            (*(void **)(found.texture + 8), barrier, *(unsigned char **)(gpu + GPU_CONTEXT) + 0x1c8);
        /* uv: the part of the main picture that fills rect, as a scale and an offset */
        across = rect[2] / (uv[0] * (float)(int)d[0x1c / 4]);       /* window pixels to one of the 360's */
        down = rect[3] / (uv[1] * (float)(int)d[0x20 / 4]);
        at[0] = rect[0] + (float)(int)d[0x50 / 4] * across - uv[2] / uv[0] * rect[2];
        at[1] = rect[1] + (float)(int)d[0x54 / 4] * down - uv[3] / uv[1] * rect[3];
        at[2] = (float)(int)d[0x3c / 4] * across;
        at[3] = (float)(int)d[0x40 / 4] * down;
        at[4] = 0;
        at[5] = 1;
        blit[0] = pipeline;
        draw(blit, found.texture, target, 0, at, whole, 0, 0, 1);
        blit[0] = opaque;
    }
    if (found.count) ((void (*)(void *))(gpu + GPU_DROP_TEXTURE))(found.count);
}
static void patch_overlay(unsigned char *stub) {
    unsigned char was[5], now[5];
    volatile unsigned char *q = stub;
    int done;
    q[0] = 0xff; q[1] = 0x25; *(volatile int *)(q + 2) = 0;         /* jmp [rip+0] */
    *(volatile u64 *)(q + 6) = (u64)draw_picture;
    call_bytes(was, GPU_DRAW_CALL1, GPU_DRAW);
    call_bytes(now, GPU_DRAW_CALL1, (u64)(stub - gpu));
    done = change(GPU_DRAW_CALL1, was, now, 5);
    call_bytes(was, GPU_DRAW_CALL2, GPU_DRAW);
    call_bytes(now, GPU_DRAW_CALL2, (u64)(stub - gpu));
    done += change(GPU_DRAW_CALL2, was, now, 5);
    if (done == 2) OutputDebugStringA("kernelx: VGPUDX12.dll draws the display's overlay\n");
}
/* stub: 256 bytes in the stub page, written before the page turns read-only */
static void patch_typed_store(unsigned char *stub) {
    static const unsigned char typed_original[14] = {0x4c, 0x8b, 0xc1, 0x81, 0xfa, 0xc0, 0x00, 0x00, 0x00, 0x73,
                                                     0x14, 0x8b, 0xc2, 0x48};
    static const unsigned char pick_original[14] = {0x48, 0x83, 0xec, 0x28, 0x45, 0x8a, 0xd0, 0x44, 0x8a, 0xda,
                                                    0x85, 0xc9, 0x74, 0x70};
    unsigned char *pick;
    int i;
    for (i = 0; i < 14; i++)
        if (gpu[GPU_TYPED + i] != typed_original[i] || gpu[GPU_PICK + i] != pick_original[i]) {
            OutputDebugStringA("kernelx: VGPUDX12.dll is not as expected; 8-byte textures left alone\n");
            return;
        }
    pick = keep_registers(stub, (void *)(u64)typed_store, 1);
    keep_registers(pick, (void *)(u64)pick_shader, 0);
    jump_to(GPU_TYPED, typed_original, stub);
    jump_to(GPU_PICK, pick_original, pick);
    OutputDebugStringA("kernelx: VGPUDX12.dll uploads 8-byte textures through a buffer\n");
}
/* --- FUELROD_DRED=1: why D3D12 removed the device ---
   D3D12's Device Removed Extended Data is turned on before VGPUDX12 makes its device. At VGPUDX12's first access
   violation (it does not check for a removed device) the handler prints the removal reason, the page fault with
   the allocations at it, and the operations of every command list the GPU did not finish, as kernelx: strings.
   D3D12 raises exception 87Ah when it removes the device over a call; the handler prints who made that call. All of
   it goes to kernelx-dred.txt in the current folder as well, since a debugger can freeze Emu.exe. */
typedef struct { DWORD a; unsigned short b, c; unsigned char d[8]; } GUID_;
static const GUID_ IID_DRED_SETTINGS = {0x82bc481c, 0x6b9b, 0x4030, {0xae, 0xdb, 0x7e, 0xe3, 0xd1, 0xdf, 0x1e, 0x63}};
static const GUID_ IID_DRED = {0x98931d33, 0x5ae8, 0x4791, {0xaa, 0x3c, 0x1a, 0x73, 0xa2, 0x93, 0x4e, 0x71}};
#define GPU_DEVICE 0x831408                 /* VGPUDX12's ID3D12Device */
#define VT(o, i) (((void **)*(void **)(o))[i])
static int dred_wanted, dred_tried;
static HANDLE dred_file;
static int same(const char *a, const char *b);
static void say(const char *a, const char *b, const unsigned short *w, const u64 *v, int n) {
    char line[200], *q = line;
    int i;
    for (; *a && q < line + 60; ) *q++ = *a++;
    if (b) for (i = 0; b[i] && q < line + 150; i++) *q++ = b[i];
    if (w) for (i = 0; w[i] && q < line + 150; i++) *q++ = (char)w[i];
    *q++ = ' ';
    for (i = 0; i < n; i++) { hex(&q, (unsigned)(v[i] >> 32)); q[-1] = '_'; hex(&q, (unsigned)v[i]); }
    *q++ = '\n'; *q = 0;
    OutputDebugStringA(line);
    if (dred_file) {
        DWORD done;
        WriteFile(dred_file, line, (DWORD)(q - line), &done, 0);
    }
}
static void say_stack(void) {
    typedef unsigned short (WINAPI *WALK)(DWORD skip, DWORD count, void **frames, DWORD *hash);
    void *frames[40], *m, *k = GetModuleHandleW(L"kernel32.dll");
    WALK walk = k ? (WALK)GetProcAddress(k, "RtlCaptureStackBackTrace") : 0;
    unsigned short path[260], *name;
    int i, n = walk ? walk(1, 40, frames, 0) : 0;
    DWORD j;
    for (i = 0; i < n; i++) {
        u64 v[1];
        m = 0;
        v[0] = (u64)frames[i];
        path[0] = 0; name = path;
        if (GetModuleHandleExW(6, frames[i], &m) && m) {       /* by address, leaving its count alone */
            v[0] -= (u64)m;
            GetModuleFileNameW(m, path, 260);
            for (j = 0; j < 259 && path[j]; j++) if (path[j] == '\\') name = path + j + 1;
        }
        say("kernelx: DRED:   from ", 0, name, v, 1);
    }
}
/* What VGPUDX12 counts as its video memory in use, as the eviction at 6da78 asks for it */
static u64 video_memory(void) {
    void *counter = *(void **)(*(unsigned char **)(gpu + 0x7e8780) + 0x46480);
    return ((u64 (*)(void *))VT(counter, 5))(counter);
}
/* --- Evicted render targets ---
   VGPUDX12 keeps the host surfaces for the 360's EDRAM in two lists: those with something in EDRAM, and idle ones.
   Past a share of the video memory or 256 idle surfaces, or when a resource can't be made, it deletes idle ones
   from the oldest on (RVA 6da78), and it doesn't ask whether one is bound. A bound surface is idle until the next
   change of render targets, which then takes the deleted one off a list (40061). This keeps the bound ones:
   the five slots at +78h, the five that the command list has at +0, and any found for the binding under way,
   which carry its number (+A0h, the pool's +F8h). */
#define GPU_EVICT 0xf67cc
typedef struct { u64 x[0x21]; } POOL;
static unsigned char *evict(POOL *pool, unsigned char *surface) {
    static unsigned kept, deleted;
    int i, bound = *(u64 *)(surface + 0xa0) == pool->x[0xf8 / 8];
    u64 v[4];
    for (i = 0; i < 5; i++)
        bound |= pool->x[i] == (u64)surface || pool->x[0x78 / 8 + i] == (u64)surface;
    if (bound ? ++kept <= 20 : ++deleted % 256 == 1) {
        v[0] = bound ? kept : deleted;
        v[1] = video_memory();
        v[2] = pool->x[0xe0 / 8];
        v[3] = pool->x[0xd0 / 8] & 0xffffffff;
        say(bound ? "kernelx: kept a bound surface (count, memory, limit, idle)"
                  : "kernelx: surfaces deleted (count, memory, limit, idle)", 0, 0, v, 4);
    }
    if (bound)
        return *(unsigned char **)(surface + 0x90);              /* the next older one, as the original returns */
    return ((unsigned char *(*)(POOL *, unsigned char *))(gpu + GPU_EVICT))(pool, surface);
}
/* The allocation at 69494 whose result nobody checks: says why it failed */
#define GPU_ALLOCATE 0x5dce0
#define GPU_ALLOCATE_STAGED 0x69494
static long allocate_staged(void *pools, int kind, u64 *desc, void **out, void *name) {
    static unsigned failed;
    long result = ((long (*)(void *, int, u64 *, void **, void *))(gpu + GPU_ALLOCATE))(pools, kind, desc, out, name);
    if ((result < 0 || !*out) && failed++ < 20) {
        u64 v[3];
        v[0] = (DWORD)result;
        v[1] = desc[2];                                          /* D3D12_RESOURCE_DESC: Width */
        v[2] = video_memory();
        say("kernelx: no GPU staging buffer (result, size, memory)", 0, 0, v, 3);
    }
    return result;
}
/* The eviction that 3c678 asks for when RenderTargetHeap has no room */
#define GPU_EVICTIONS 0x6da78
#define GPU_TARGETS_FULL 0x3c6ec
static void targets_full(POOL *pool) {
    static unsigned full;
    if (++full <= 20) {
        u64 v[4];
        v[0] = full;
        v[1] = video_memory();
        v[2] = pool->x[0xe0 / 8];
        v[3] = pool->x[0xd0 / 8] & 0xffffffff;
        say("kernelx: no room for a surface (count, memory, limit, idle)", 0, 0, v, 4);
    }
    ((void (*)(POOL *))(gpu + GPU_EVICTIONS))(pool);
}
static void patch_evictions(unsigned char *stub) {
    static const DWORD calls[2] = {0xe5e1e, 0xe5e55};
    unsigned char was[5], now[5];
    int i, done = 0;
    stub[0] = 0xff; stub[1] = 0x25; *(int *)(stub + 2) = 0;      /* jmp [rip+0] */
    *(u64 *)(stub + 6) = (u64)evict;
    for (i = 0; i < 2; i++) {
        call_bytes(was, calls[i], GPU_EVICT);
        call_bytes(now, calls[i], (u64)(stub - gpu));
        done += change(calls[i], was, now, 5);
    }
    stub[16] = 0xff; stub[17] = 0x25; *(int *)(stub + 18) = 0;
    *(u64 *)(stub + 22) = (u64)allocate_staged;
    call_bytes(was, GPU_ALLOCATE_STAGED, GPU_ALLOCATE);
    call_bytes(now, GPU_ALLOCATE_STAGED, (u64)(stub + 16 - gpu));
    change(GPU_ALLOCATE_STAGED, was, now, 5);
    stub[32] = 0xff; stub[33] = 0x25; *(int *)(stub + 34) = 0;
    *(u64 *)(stub + 38) = (u64)targets_full;
    call_bytes(was, GPU_TARGETS_FULL, GPU_EVICTIONS);
    call_bytes(now, GPU_TARGETS_FULL, (u64)(stub + 32 - gpu));
    change(GPU_TARGETS_FULL, was, now, 5);
    OutputDebugStringA(done == 2 ? "kernelx: VGPUDX12.dll keeps its bound surfaces\n"
                                 : "kernelx: VGPUDX12.dll's eviction is not as expected\n");
}
/* --- Textures resolved by the CPU ---
   fd278 copies a resolved texture to a readback buffer, maps it and converts it into guest memory. It sizes the
   buffer for the texture's own rows, but maps as much as the 360's layout takes, which is more when the layout pads
   the height (my reading of the code; the report line below gives both sizes).
   D3D12 fails a Map whose range ends past the buffer (E_INVALIDARG), and the converter then reads a null pointer:
   Spider-Man: Edge of Time, after its first fight. readback_map() maps the whole buffer in that case and gives
   the converter a copy of it with the missing rows as zeros. */
#define GPU_READBACK_MAP 0xfd80c
/* readback_map: begin */
static long readback_map(void *resource, const u64 *range, void **data) {
    static unsigned char *copy;
    static u64 room;
    static unsigned short_;
    u64 desc[7], size, need = range[1], i, v[4];
    void *all = 0;
    long result = ((long (*)(void *, unsigned, const u64 *, void **))VT(resource, 8))(resource, 0, range, data), again;
    if (result >= 0 && *data)
        return result;
    ((void *(*)(void *, u64 *))VT(resource, 10))(resource, desc);    /* GetDesc */
    size = desc[2];                                                  /* Width: a buffer's size */
    again = ((long (*)(void *, unsigned, const u64 *, void **))VT(resource, 8))(resource, 0, 0, &all);
    if (++short_ <= 20) {
        v[0] = (DWORD)result;
        v[1] = (DWORD)again;
        v[2] = size;
        v[3] = need;
        say("kernelx: readback past its buffer (result, again, size, asked)", 0, 0, v, 4);
    }
    if (need > room) {
        u64 larger = (need + 0xfffff) & ~(u64)0xfffff;
        unsigned char *more = VirtualAlloc(0, larger, MEM_COMMIT_RESERVE, PAGE_READWRITE);
        if (!more)
            return result;
        copy = more;                    /* the smaller one stays: this happens a few times at most */
        room = larger;
    }
    if (again < 0 || !all || need < size)
        size = again < 0 || !all ? 0 : need;
    for (i = 0; i + 8 <= size; i += 8) *(u64 *)(copy + i) = *(u64 *)((unsigned char *)all + i);
    for (; i < size; i++) copy[i] = ((unsigned char *)all)[i];
    for (; i < need; i++) ((volatile unsigned char *)copy)[i] = 0;
    *data = copy;
    return 0;
}
/* readback_map: end */
/* Stands in for the call and the instruction after it, mov rax,[rsp+68h] */
static u64 readback_call(void *resource, unsigned part, const u64 *range, void **data) {
    u64 *caller = (u64 *)_AddressOfReturnAddress() + 1;
    (void)part;
    readback_map(resource, range, data);
    return caller[0x68 / 8];
}
static void patch_readback(unsigned char *stub) {
    static const unsigned char was[8] = {0xff, 0x50, 0x40, 0x48, 0x8b, 0x44, 0x24, 0x68};
    unsigned char now[8] = {0, 0, 0, 0, 0, 0x0f, 0x1f, 0x00};       /* call, 3-byte nop */
    stub[0] = 0xff; stub[1] = 0x25; *(int *)(stub + 2) = 0;      /* jmp [rip+0] */
    *(u64 *)(stub + 6) = (u64)readback_call;
    call_bytes(now, GPU_READBACK_MAP, (u64)(stub - gpu));
    if (change(GPU_READBACK_MAP, was, now, 8))
        OutputDebugStringA("kernelx: VGPUDX12.dll maps no more than a readback buffer holds\n");
}
static void dred_report(void) {
    typedef long (WINAPI *REASON)(void *);
    typedef long (WINAPI *QI)(void *, const GUID_ *, void **);
    typedef long (WINAPI *OUT)(void *, void *);
    void *dev = *(void **)(gpu + GPU_DEVICE), *dr = 0;
    u64 v[3], pf[3] = {0}, head = 0, node;
    int i, k;
    if (!dev) { OutputDebugStringA("kernelx: DRED: VGPUDX12 has no device\n"); return; }
    v[0] = (u64)(unsigned long)((REASON)VT(dev, 37))(dev);     /* GetDeviceRemovedReason */
    say("kernelx: DRED: removed reason", 0, 0, v, 1);
    if (((QI)VT(dev, 0))(dev, &IID_DRED, &dr) < 0 || !dr) {
        OutputDebugStringA("kernelx: DRED: no data; it was not on when the device was made\n");
        return;
    }
    if (((OUT)VT(dr, 4))(dr, pf) >= 0) {                       /* GetPageFaultAllocationOutput */
        say("kernelx: DRED: page fault at", 0, 0, pf, 1);
        for (k = 1; k <= 2; k++)
            for (node = pf[k], i = 0; node && i < 24; node = *(u64 *)(node + 24), i++) {
                v[0] = *(DWORD *)(node + 16);                  /* D3D12_DRED_ALLOCATION_TYPE */
                say(k == 1 ? "kernelx: DRED:   there: " : "kernelx: DRED:   freed: ",
                    *(char **)node, *(char **)node ? 0 : *(unsigned short **)(node + 8), v, 1);
            }
    } else OutputDebugStringA("kernelx: DRED: no page fault data\n");
    if (((OUT)VT(dr, 3))(dr, &head) >= 0)                      /* GetAutoBreadcrumbsOutput */
        for (node = head, i = 0; node && i < 64; node = *(u64 *)(node + 72), i++) {
            DWORD count = *(DWORD *)(node + 48), *last = *(DWORD **)(node + 56), *ops = *(DWORD **)(node + 64), done, j;
            done = last ? *last : 0;
            if (done >= count) continue;
            v[0] = count; v[1] = done; v[2] = *(u64 *)(node + 32);
            say("kernelx: DRED: unfinished list (ops, done, list) on queue ", *(char **)(node + 16),
                *(char **)(node + 16) ? 0 : *(unsigned short **)(node + 24), v, 3);
            for (j = done > 12 ? done - 12 : 0; ops && j < count && j < done + 6; j++) {
                v[0] = j; v[1] = ops[j];                       /* D3D12_AUTO_BREADCRUMB_OP */
                say(j == done ? "kernelx: DRED:   >> op" : "kernelx: DRED:      op", 0, 0, v, 2);
            }
        }
}
static long WINAPI dred_fault(void **pointers) {
    DWORD *rec = (DWORD *)pointers[0];
    unsigned char *where = *(unsigned char **)((char *)rec + 16);
    static int done, removed;
    if (rec[0] == 0x87a && removed < 4) {
        u64 *a = (u64 *)((char *)rec + 32), got;
        DWORD i, j, n = rec[6] < 15 ? rec[6] : 15;
        char text[120];
        removed++;
        say("kernelx: DRED: exception 87A, arguments", 0, 0, a, n < 6 ? (int)n : 6);
        for (i = 0; i < n; i++)
            if (a[i] > 0x10000 && ReadProcessMemory(GetCurrentProcess(), (void *)a[i], text, sizeof text - 1, &got)) {
                for (j = 0; j < sizeof text - 1 && text[j] >= ' ' && text[j] < 127; j++) ;
                text[j] = 0;
                if (j > 5) say("kernelx: DRED:   ", text, 0, 0, 0);
            }
        say_stack();
        return 0;
    }
    if (rec[0] != 0xc0000005 || done || !gpu) return 0;
    if (where < gpu || where >= gpu + *(DWORD *)(gpu + *(DWORD *)(gpu + 0x3c) + 24 + 56)) return 0;
    done = 1;
    {   /* rip, then rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi, r8 to r15 */
        u64 *c = (u64 *)((char *)pointers[1] + 0x78), v = (u64)(where - gpu);
        int i;
        say("kernelx: DRED: VGPUDX12 faults at", 0, 0, &v, 1);
        for (i = 0; i < 16; i += 4) say("kernelx: DRED:   registers", 0, 0, c + i, 4);
        v = video_memory();
        say("kernelx: DRED:   video memory", 0, 0, &v, 1);
        say_stack();
    }
    dred_report();
    return 0;                                                  /* EXCEPTION_CONTINUE_SEARCH */
}
static void dred(void) {          /* like the PIX layer, before VGPUDX12 makes its D3D12 device */
    typedef long (WINAPI *GET_DEBUG)(const GUID_ *iid, void **out);
    typedef void (WINAPI *SET)(void *self, int enablement);
    typedef void *(WINAPI *ADD)(DWORD first, long (WINAPI *handler)(void **));
    void *d3d, *s = 0, *k;
    GET_DEBUG get;
    ADD add;
    if (!dred_wanted || dred_tried) return;
    dred_tried = 1;
    dred_file = CreateFileW(L"kernelx-dred.txt", 0x40000000, 1, 0, 2, 0x80, 0);   /* write, others may read, start afresh */
    if (dred_file == (HANDLE)-1) dred_file = 0;
    {   /* FUELROD_D3D12_SDK=<n>: the Agility SDK version Emu.exe asks for (its export D3D12SDKVersion, 619), for
           a D3D12Core.dll and d3d12SDKLayers.dll of another version, such as PIX's. D3D12 reads it at its first call. */
        char v[8];
        DWORD n = GetEnvironmentVariableA("FUELROD_D3D12_SDK", v, sizeof v), i, want = 0, old;
        unsigned char *base = (unsigned char *)GetModuleHandleW(0), *pe = base + *(DWORD *)(base + 0x3c);
        DWORD *dir = (DWORD *)(base + *(DWORD *)(pe + 24 + 112)), *names = (DWORD *)(base + dir[8]), *funcs = (DWORD *)(base + dir[7]);
        unsigned short *ords = (unsigned short *)(base + dir[9]);
        for (i = 0; n && n < sizeof v && i < n; i++) want = want * 10 + (DWORD)(v[i] - '0');
        for (i = 0; want && i < dir[6]; i++)
            if (same((char *)base + names[i], "D3D12SDKVersion")) {
                DWORD *at = (DWORD *)(base + funcs[ords[i]]);
                if (VirtualProtect(at, 4, PAGE_READWRITE, &old)) { *at = want; VirtualProtect(at, 4, old, &old); }
                OutputDebugStringA("kernelx: D3D12SDKVersion set from FUELROD_D3D12_SDK\n");
            }
    }
    d3d = LoadLibraryW(L"d3d12.dll");
    get = d3d ? (GET_DEBUG)GetProcAddress(d3d, "D3D12GetDebugInterface") : 0;
    if (get && get(&IID_DRED_SETTINGS, &s) >= 0 && s) {
        ((SET)VT(s, 3))(s, 2);                                 /* auto-breadcrumbs: D3D12_DRED_ENABLEMENT_FORCED_ON */
        ((SET)VT(s, 4))(s, 2);                                 /* page faults */
        OutputDebugStringA("kernelx: DRED is on\n");
    } else OutputDebugStringA("kernelx: DRED could not be turned on\n");
    if (dred_wanted == 2) {        /* the debug layer too: d3d12SDKLayers.dll of D3D12Core.dll's own version */
        static const GUID_ IID_DEBUG = {0x344488b7, 0x6846, 0x474b, {0xb9, 0x89, 0xf0, 0x27, 0x44, 0x82, 0x45, 0xe0}};
        typedef void (WINAPI *ENABLE)(void *self);
        void *d = 0;
        if (get && get(&IID_DEBUG, &d) >= 0 && d) {
            ((ENABLE)VT(d, 3))(d);                             /* ID3D12Debug::EnableDebugLayer */
            OutputDebugStringA("kernelx: the D3D12 debug layer is on\n");
        } else OutputDebugStringA("kernelx: the D3D12 debug layer could not be turned on\n");
    }
    k = GetModuleHandleW(L"kernel32.dll");
    add = k ? (ADD)GetProcAddress(k, "AddVectoredExceptionHandler") : 0;
    if (add) add(1, dred_fault);
}

/* In case VGPUDX12.dll is not loaded yet: Emu.exe's imports of LoadLibraryW and LoadLibraryExW */
static void *__stdcall load_library(const unsigned short *name) {
    void *m;
    pix();
    dred();
    m = LoadLibraryW(name);
    patch_gpu();
    return m;
}
static void *__stdcall load_library_ex(const unsigned short *name, HANDLE file, DWORD flags) {
    void *m;
    pix();
    dred();
    m = LoadLibraryExW(name, file, flags);
    patch_gpu();
    return m;
}

static int same(const char *a, const char *b) { while (*a && *a == *b) a++, b++; return *a == *b; }

static void hook_loads(unsigned char *base, unsigned char *pe) {
    DWORD rva = *(DWORD *)(pe + 24 + 112 + 8), old;
    DWORD *d;
    for (d = (DWORD *)(base + rva); d[3]; d += 5) {
        u64 *names = (u64 *)(base + (d[0] ? d[0] : d[4])), *thunks = (u64 *)(base + d[4]);
        for (; *names; names++, thunks++) {
            void *to;
            if (*names >> 63) continue;
            if (same((char *)base + *names + 2, "LoadLibraryW")) to = (void *)load_library;
            else if (same((char *)base + *names + 2, "LoadLibraryExW")) to = (void *)load_library_ex;
            else continue;
            if (VirtualProtect(thunks, 8, PAGE_READWRITE, &old)) {
                *thunks = (u64)to;
                VirtualProtect(thunks, 8, old, &old);
            }
        }
    }
}

/* --- XMA audio ---
   On the Xbox One, Emu.exe hands 360 XMA decoding to the console's audio hardware. The Windows build decodes
   in software, on a thread it only starts with the launch option xma (it sets the byte at RVA 170556). That
   thread (RVA 9ca50) waits on an event (RVA db1280) and runs one pass over the 320 contexts each time it is set,
   and only the guest's XMA calls and register writes set it, so a context decodes only as fast as the game
   happens to touch it. xma_pump() sets the event every millisecond, the way the hardware decodes all the time.
   DriverGetXmaContext and DriverSetXmaContext (RVA 9ce00, 9cc00) wait with Sleep(10) while the thread holds
   their context, about 16 ms at Windows' default timer, three of the 360's audio frames: they wait 1 ms, with
   the timer at 1 ms. Not enough yet: with xma, Spider-Man: Edge of Time's menu sound still comes and goes, and
   its first cutscene, which waits for its sound, stays silent and stands still, with or without this. */
#define XMA_EVENT 0xdb1280
static const DWORD xma_waits[2] = { 0x9cc00, 0x9ce00 };
static unsigned char *emu_base;
static DWORD WINAPI xma_pump(void *unused) {      /* off the loader lock, so it may load winmm */
    typedef unsigned (WINAPI *PERIOD)(unsigned);
    HANDLE *event = (HANDLE *)(emu_base + XMA_EVENT);
    void *winmm = LoadLibraryW(L"winmm.dll");
    PERIOD period = winmm ? (PERIOD)GetProcAddress(winmm, "timeBeginPeriod") : 0;
    (void)unused;
    if (period)
        period(1);
    for (;;) {
        if (*event)
            SetEvent(*event);
        Sleep(1);
    }
}
static void patch_xma(unsigned char *base) {
    static const unsigned char wait[5] = { 0xb9, 0x0a, 0, 0, 0 };    /* mov ecx, 10 */
    DWORD old;
    int i, j;
    for (i = 0; i < 2; i++)
        for (j = 0; j < 5; j++)
            if (base[xma_waits[i] + j] != wait[j]) {
                OutputDebugStringA("kernelx: Emu.exe's XMA waits are not as expected; XMA left alone\n");
                return;
            }
    emu_base = base;
    for (i = 0; i < 2; i++)
        if (VirtualProtect(base + xma_waits[i], 5, PAGE_EXECUTE_READWRITE, &old)) {
            base[xma_waits[i] + 1] = 1;
            VirtualProtect(base + xma_waits[i], 5, old, &old);
            FlushInstructionCache(GetCurrentProcess(), base + xma_waits[i], 5);
        }
    CloseHandle(CreateThread(0, 0, xma_pump, 0, 0, 0));
    OutputDebugStringA("kernelx: Emu.exe decodes XMA every millisecond\n");
}

#include "xma_packets.h"

static void patch(void) {
    unsigned char *at = (unsigned char *)GetModuleHandleW(0) + HAND_OUT;
    LARGE_INTEGER f, a, b;
    u64 r0, r1;
    DWORD old;
    int i;
    unsigned char *base = at - HAND_OUT;
    unsigned char *pe = base + *(DWORD *)(base + 0x3c);
    if (*(DWORD *)(pe + 8) != 0x6b011ac5) {           /* the Windows Emu.exe this is made for */
        OutputDebugStringA("kernelx: not the Windows Emu.exe 6b011ac5; time base left alone\n");
        return;
    }
    for (i = 0; i < sizeof original; i++)
        if (at[i] != original[i]) {
            OutputDebugStringA("kernelx: not the Emu.exe this is made for; time base left alone\n");
            return;
        }
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&a);
    r0 = __rdtsc();
    do QueryPerformanceCounter(&b); while (b.QuadPart - a.QuadPart < f.QuadPart / 20);
    r1 = __rdtsc();
    tsc_freq = muldiv(r1 - r0, (u64)f.QuadPart, (u64)(b.QuadPart - a.QuadPart));
    if (!VirtualProtect(at, 12, PAGE_EXECUTE_READWRITE, &old))
        return;
    at[0] = 0x48; at[1] = 0xb8;                       /* mov rax, time_base */
    *(u64 *)(at + 2) = (u64)time_base;
    at[10] = 0xff; at[11] = 0xe0;                     /* jmp rax */
    VirtualProtect(at, 12, old, &old);
    FlushInstructionCache(GetCurrentProcess(), at, 12);
    OutputDebugStringA("kernelx: Xbox One DLLs get a TSC time base\n");
    {
        char v[4];
        debug = GetEnvironmentVariableA("FUELROD_KX_DEBUG", v, sizeof v) == 1 && v[0] == '1';
        if (GetEnvironmentVariableA("FUELROD_KX_SKIP", skip_list, sizeof skip_list) >= sizeof skip_list)
            skip_list[0] = 0;
        if (GetEnvironmentVariableA("FUELROD_DRED", v, sizeof v) == 1 && (v[0] == '1' || v[0] == '2'))
            dred_wanted = v[0] - '0';
    }
    patch_gpu();
    if (GetEnvironmentVariableW(L"FUELROD_PIX", pix_folder, 260) >= 260)
        pix_folder[0] = 0;
    if (!gpu || pix_folder[0] || dred_wanted)
        hook_loads(base, pe);
    fill_hdd();
    if (!skipped("xma"))
        patch_xma(base);
    if (!skipped("xmapackets"))
        OutputDebugStringA(patch_xma_packets(base) ? "kernelx: Emu.exe's XMA codec gets its packets one by one\n"
                                                   : "kernelx: Emu.exe's XMA pass is not as expected; left alone\n");
    {   /* FUELROD_EMU_LOG=1..5 sets the emulator's log level (stdout.txt) */
        char v[4];
        if (GetEnvironmentVariableA("FUELROD_EMU_LOG", v, sizeof v) == 1 && v[0] >= '1' && v[0] <= '5')
            *(int *)(base + LOG_LEVEL) = v[0] - '0';
    }
}

BOOL WINAPI DllMain(void *dll, DWORD reason, void *reserved) {
    (void)dll; (void)reserved;
    if (reason == DLL_PROCESS_ATTACH)
        patch();
    return TRUE;
}
