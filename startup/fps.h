/* An on-screen frame counter, when the package has fps.txt (make_game.py --fps-counter).

   Every picture the emulator shows, of a 360 or an original Xbox game, goes out through one call to
   DXGIXPresentArray in its graphics DLL, VGPUDX11.dll. We take that call's place in the DLL's import table,
   count the calls, and each second work out how many there were. Before passing each call on, we draw that
   number into the top left of the picture with ClearView: rectangles in one colour, no shaders, shaped like
   the digits of a clock.

   The calls go through the Xbox One's D3D11.x. Its objects begin with a pointer to their table of functions,
   as COM objects do, except the device context, which holds its table itself. The offsets below are from
   d3d11_x.h in the GDK (2021, D3D11 SDK 2.18). Black's VGPUDX11.dll (2019) calls its context at
   offsets that header gives to Flush (0x750), FlushGpuCacheRange (0x8a8), InsertWaitOnPresent (0xae8),
   InsertWaitOnMemory (0xbc0) and WriteTimestampToMemory (0xbc8), so the layout is the same. */

#define FPS_GET_BUFFER        0x48      /* IDXGISwapChain::GetBuffer */
#define FPS_GET_DEVICE        0x18      /* ID3D11DeviceChild::GetDevice */
#define FPS_TEXTURE_DESC      0x68      /* ID3D11Texture2D::GetDesc */
#define FPS_CREATE_RTV        0x48      /* ID3D11Device::CreateRenderTargetView */
#define FPS_GET_CONTEXT       0x148     /* ID3D11Device::GetImmediateContext */
#define FPS_RELEASE           0x10      /* IUnknown::Release */
#define FPS_CLEAR_VIEW        0x7f8     /* in the context: m_Function (0x3d0) + ClearView */
#define FPS_FLUSH             0x750     /* in the context: m_Function + Flush */

long long _InterlockedExchange64(long long volatile *, long long);
#pragma intrinsic(_InterlockedExchange64)

typedef long(*fps_present)(u32, u32, u32, u32, void *const *, const void *);
typedef struct { long left, top, right, bottom; } fps_rect;

static fps_present real_present;
static void *fps_context;
static struct { void *texture, *view; } fps_views[8];
static int (__stdcall *fps_counter)(u64 *);
static u64 fps_frequency, fps_since, fps_frames;
static u32 fps_shown = ~0u, fps_failed;

/* A function in an object's table, or in the context's own table. */
#define FPS_FN(object, offset) (*(void ***)(object))[(offset) / 8]
#define FPS_CONTEXT_FN(offset) (*(void **)((u8 *)fps_context + (offset)))

static void fps_fail(const char *why)
{
    char msg[128], *p = put(msg, "FUELROD: no frame counter: ");
    fps_failed = 1;
    p = put(p, why);
    say(msg, p);
}

/* The view to draw into this back buffer with, made once per buffer. */
static void *fps_view(void *texture)
{
    u32 i;
    void *device = 0, *view = 0;
    for (i = 0; i < 8; i++) if (fps_views[i].texture == texture) return fps_views[i].view;
    ((void (*)(void *, void **))FPS_FN(texture, FPS_GET_DEVICE))(texture, &device);
    if (!device) { fps_fail("the back buffer has no device"); return 0; }
    if (!fps_context) ((void (*)(void *, void **))FPS_FN(device, FPS_GET_CONTEXT))(device, &fps_context);
    if (((long (*)(void *, void *, const void *, void **))FPS_FN(device, FPS_CREATE_RTV))(device, texture, 0, &view) < 0 || !view) {
        ((u32 (*)(void *))FPS_FN(device, FPS_RELEASE))(device);
        fps_fail("cannot draw into the back buffer (CreateRenderTargetView)");
        return 0;
    }
    ((u32 (*)(void *))FPS_FN(device, FPS_RELEASE))(device);
    for (i = 0; i < 8 && fps_views[i].texture; i++) {}
    if (i == 8) i = 0;                          /* more buffers than we keep: the oldest goes */
    fps_views[i].texture = texture;
    fps_views[i].view = view;                   /* kept, and with it the texture: Emu keeps its buffers too */
    return view;
}

/* Segments a to g of a clock digit, top, top right, bottom right, bottom, bottom left, top left, middle.
   Bits 0-6 of each entry. 10 is F, 11 is P (S is 5). */
static const u8 fps_shapes[12] = { 0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f, 0x71, 0x73 };

static u32 fps_digit(fps_rect *r, u32 shape, long x, long y, long w, long h, long t)
{
    u32 n = 0, s = fps_shapes[shape];
    long m = y + h / 2;
    if (s & 0x01) { r[n].left = x;         r[n].top = y;         r[n].right = x + w; r[n].bottom = y + t;     n++; }
    if (s & 0x02) { r[n].left = x + w - t; r[n].top = y;         r[n].right = x + w; r[n].bottom = m + t / 2; n++; }
    if (s & 0x04) { r[n].left = x + w - t; r[n].top = m - t / 2; r[n].right = x + w; r[n].bottom = y + h;     n++; }
    if (s & 0x08) { r[n].left = x;         r[n].top = y + h - t; r[n].right = x + w; r[n].bottom = y + h;     n++; }
    if (s & 0x10) { r[n].left = x;         r[n].top = m - t / 2; r[n].right = x + t; r[n].bottom = y + h;     n++; }
    if (s & 0x20) { r[n].left = x;         r[n].top = y;         r[n].right = x + t; r[n].bottom = m + t / 2; n++; }
    if (s & 0x40) { r[n].left = x;         r[n].top = m - t / 2; r[n].right = x + w; r[n].bottom = m + t / 2; n++; }
    return n;
}

static void fps_draw(void *swap_chain)
{
    static const u8 iid_texture2d[16] = { 0xf2, 0xaa, 0x15, 0x6f, 0x08, 0xd2, 0x89, 0x4e,
                                          0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c };
    static const float green[4] = { 0.2f, 1.0f, 0.2f, 1.0f }, black[4] = { 0, 0, 0, 1 };
    fps_rect box, seg[7 * 7];
    u32 desc[13], shapes[7], count = 0, n = 0, i, v = fps_shown;
    long s, w, h, t, gap, x, y;
    void *texture = 0, *view;
    if (((long (*)(void *, u32, const void *, void **))FPS_FN(swap_chain, FPS_GET_BUFFER))(swap_chain, 0, iid_texture2d, &texture) < 0 || !texture) {
        fps_fail("no back buffer (GetBuffer)");
        return;
    }
    view = fps_view(texture);
    ((void (*)(void *, void *))FPS_FN(texture, FPS_TEXTURE_DESC))(texture, desc);     /* width, height, ... */
    ((u32 (*)(void *))FPS_FN(texture, FPS_RELEASE))(texture);
    if (!view || !fps_context) return;
    s = desc[1] >= 1080 ? 3 : desc[1] >= 720 ? 2 : 1;  /* the size of one unit, for the buffer's height */
    w = 10 * s; h = 18 * s; t = 3 * s; gap = 4 * s; x = 24 * s; y = 24 * s;
    if (v > 999) v = 999;
    do shapes[count++] = v % 10; while (v /= 10);
    for (i = 0; i < count / 2; i++) { u32 k = shapes[i]; shapes[i] = shapes[count - 1 - i]; shapes[count - 1 - i] = k; }
    shapes[count++] = 10; shapes[count++] = 11; shapes[count++] = 5;                  /* FPS */
    box.left = x - gap; box.top = y - gap;
    box.right = x + (long)count * (w + gap) + gap; box.bottom = y + h + gap;           /* one more gap before FPS */
    for (i = 0; i < count; i++) n += fps_digit(seg + n, shapes[i], x + (long)i * (w + gap) + (i >= count - 3) * gap, y, w, h, t);
    ((void (*)(void *, void *, const float *, const fps_rect *, u32))FPS_CONTEXT_FN(FPS_CLEAR_VIEW))(fps_context, view, black, &box, 1);
    ((void (*)(void *, void *, const float *, const fps_rect *, u32))FPS_CONTEXT_FN(FPS_CLEAR_VIEW))(fps_context, view, green, seg, n);
    ((void (*)(void *))FPS_CONTEXT_FN(FPS_FLUSH))(fps_context);
}

static long our_present(u32 interval, u32 threshold, u32 flags, u32 chains, void *const *chain, const void *parameters)
{
    u64 now;
    fps_frames++;
    if (fps_counter(&now)) {
        if (!fps_since) fps_since = now;
        else if (now - fps_since >= fps_frequency) {
            fps_shown = (u32)((fps_frames * fps_frequency + (now - fps_since) / 2) / (now - fps_since));
            fps_frames = 0;
            fps_since = now;
        }
    }
    if (!fps_failed && fps_shown != ~0u && chains && chain && chain[0]) fps_draw(chain[0]);
    return real_present(interval, threshold, flags, chains, chain, parameters);
}

/* The import table slot of DXGIXPresentArray in a loaded DLL, or 0. */
static void **fps_slot(u8 *base)
{
    u8 *nt = base + *(u32 *)(base + 0x3c);
    u32 *d = (u32 *)(base + *(u32 *)(nt + 0x90));      /* the import directory (PE32+) */
    if (!*(u32 *)(nt + 0x90)) return 0;
    for (; d[3]; d += 5) {
        u64 *names = (u64 *)(base + (d[0] ? d[0] : d[4]));
        void **slots = (void **)(base + d[4]);
        for (; *names; names++, slots++) {
            const char *a = (const char *)(base + (u32)*names + 2), *b = "DXGIXPresentArray";
            if (*names >> 63) continue;                /* by ordinal */
            while (*a && *a == *b) a++, b++;
            if (!*a && !*b) return slots;
        }
    }
    return 0;
}

static u32 __stdcall fps_thread(void *unused)
{
    typedef int(__stdcall *protect)(void *, u64, u32, u32 *);
    handle k = LoadLibraryW(SYSTEM), gpu = 0;
    protect change = k ? (protect)GetProcAddress(k, "VirtualProtect") : 0;
    int (__stdcall *frequency)(u64 *) = k ? (int (__stdcall *)(u64 *))GetProcAddress(k, "QueryPerformanceFrequency") : 0;
    void **slot;
    u32 i, old;
    (void)unused;
    fps_counter = k ? (int (__stdcall *)(u64 *))GetProcAddress(k, "QueryPerformanceCounter") : 0;
    if (!change || !frequency || !fps_counter || !frequency(&fps_frequency) || !fps_frequency) {
        fps_fail("kernelx has no VirtualProtect or performance counter");
        return 0;
    }
    for (i = 0; i < 1200 && !gpu; i++) {               /* the emulator loads its graphics DLL itself: 2 minutes */
        if (!GetModuleHandleExW(2, L"VGPUDX11.dll", &gpu) && !GetModuleHandleExW(2, L"VGPUDX11TRIDENT.dll", &gpu)) gpu = 0;
        if (!gpu) Sleep(100);
    }
    slot = gpu ? fps_slot((u8 *)gpu) : 0;
    if (!slot) { fps_fail(gpu ? "VGPUDX11.dll does not import DXGIXPresentArray" : "VGPUDX11.dll is not loaded"); return 0; }
    if (!change(slot, 8, 4, &old)) { fps_fail("cannot change VGPUDX11.dll's import table"); return 0; }
    real_present = (fps_present)*slot;
    _InterlockedExchange64((long long volatile *)slot, (long long)our_present);
    change(slot, 8, old, &old);
    OutputDebugStringA("FUELROD: the frame counter is on\n");
    return 0;
}

static void start_fps(void)
{
    u16 path[PATH];
    path[beside_us(path, L"fps.txt", &__ImageBase)] = 0;
    if (GetFileAttributesW(path) == ~0u) return;
    CreateThread(0, 0, fps_thread, 0, 0, 0);
}
